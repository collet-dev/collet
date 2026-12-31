//! `reel` binary entrypoint (`#[tauten::startup]` capability minting, CLI dispatch,
//! zero-emulation PTY relay & zero-fork query commands; RFC-0013, Milestone M9, Issue #48).
//!
//! Strictly `#![forbid(unsafe_code)]`, zero panics, zero slice indexing, ZERO new
//! `tauten-startup-ratchet.toml` entries.

#![forbid(unsafe_code)]

mod guards;
mod pty_spawn;
mod queries;
mod relay;
mod ring_fs;

use std::env;
use std::io::{self, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::ExitCode;

use collet_cli::{
    ParseAction, Parsed, REEL_SPEC, parse, render_help_path, render_version, resolve_env_theme,
};
use collet_reel::{Osc133Segmenter, ReelRing, ReelSessionV1};
use collet_schema::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE};
use collet_term::ColorTier;
use rustix::fs::{Mode, OFlags, fchmod, mkdir, open};
use rustix::io::{Errno, dup};
use rustix::process::getuid;
use rustix::stdio::{stdin, stdout};
use rustix::termios::{isatty, tcgetwinsize};
use rustix::time::{ClockId, clock_gettime};

use crate::guards::{RawTermiosGuard, RingDirGuard};
use crate::pty_spawn::{
    PTY_CHILD_MARKER, allocate_pty_pair, exec_plain_shell_fallback, run_pty_child_trampoline,
    spawn_pty_child,
};
use crate::queries::{
    QueryEnv, cmd_last, cmd_list, cmd_locs, cmd_out, cmd_status, fail_no_session, resolve_theme,
    write_stdout_epipe_safe,
};
use crate::relay::{RelayContext, run_relay_loop};
use crate::ring_fs::{RingStore, is_nested_live_session, read_proc_stat_at, ring_dir_name};

struct StartupCaps {
    no_reel: bool,
    stdin_is_tty: bool,
    query_env: QueryEnv,
    runtime_dir_path: PathBuf,
}

#[tauten::startup]
fn clock_now_unix_ms() -> u64 {
    let ts = clock_gettime(ClockId::Realtime);
    let secs = u64::try_from(ts.tv_sec).unwrap_or(0);
    let nsec = u64::try_from(ts.tv_nsec).unwrap_or(0);
    secs.saturating_mul(1_000).saturating_add(nsec / 1_000_000)
}

#[tauten::startup]
fn capture_startup() -> StartupCaps {
    let no_reel = env::var("COLLET_NO_REEL").ok().as_deref() == Some("1");
    let reel_key = env::var("COLLET_REEL_KEY").ok().filter(|s| !s.is_empty());
    // Bash does not export `COLUMNS`, so ask the terminal before assuming 80.
    let cols = env::var("COLUMNS")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .or_else(|| tcgetwinsize(stdout()).ok().map(|ws| ws.ws_col))
        .filter(|&cols| cols > 0)
        .unwrap_or(80);
    let tool_theme = env::var("REEL_THEME").ok();
    let collet_theme = env::var("COLLET_THEME").ok();
    let collet_palette = env::var("COLLET_PALETTE").ok();
    let alder_theme = env::var("ALDER_THEME").ok();

    let runtime_dir_path = match env::var("XDG_RUNTIME_DIR").ok().filter(|s| !s.is_empty()) {
        Some(rt) => PathBuf::from(rt).join("collet"),
        None => {
            let uid = getuid().as_raw();
            PathBuf::from(format!("/dev/shm/collet-{uid}"))
        }
    };

    let query_env = QueryEnv {
        reel_key,
        my_pid: std::process::id(),
        now_ms: clock_now_unix_ms(),
        cols,
        stdout_is_tty: isatty(stdout()),
        no_color: env::var_os("NO_COLOR").is_some(),
        term: env::var("TERM").ok(),
        colorterm: env::var("COLORTERM").ok(),
        theme_hint: resolve_env_theme(
            tool_theme.as_deref(),
            collet_theme.as_deref(),
            collet_palette.as_deref(),
            alder_theme.as_deref(),
        )
        .map(str::to_string),
    };

    StartupCaps {
        no_reel,
        stdin_is_tty: isatty(stdin()),
        query_env,
        runtime_dir_path,
    }
}

#[tauten::startup]
fn open_proc_cap() -> io::Result<OwnedFd> {
    open(
        "/proc",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(io::Error::from)
}

#[tauten::startup]
fn open_runtime_parent_cap(dir: &PathBuf, create: bool) -> io::Result<OwnedFd> {
    if create {
        if let Some(parent) = dir.parent()
            && !parent.as_os_str().is_empty()
            && parent.as_os_str() != "/"
        {
            let _ = mkdir(parent, Mode::RWXU);
        }
        match mkdir(dir, Mode::RWXU) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(err) => return Err(io::Error::from(err)),
        }
    }
    let fd = open(
        dir,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
    )
    .map_err(io::Error::from)?;
    if create {
        let _ = fchmod(&fd, Mode::RWXU);
    }
    Ok(fd)
}

struct PreparedRelay {
    master: OwnedFd,
    store: RingStore,
    ring_guard: RingDirGuard,
    child: std::process::Child,
    session_nonce: String,
    tty_nr: u32,
}

#[tauten::startup]
fn prepare_relay(caps: &StartupCaps, target_cmd: &[String]) -> Result<PreparedRelay, String> {
    let proc_fd = open_proc_cap().map_err(|e| format!("open /proc failed ({e})"))?;
    let parent_fd = open_runtime_parent_cap(&caps.runtime_dir_path, true).map_err(|e| {
        format!(
            "runtime dir {} unavailable ({e})",
            caps.runtime_dir_path.display()
        )
    })?;
    if is_nested_live_session(
        parent_fd.as_fd(),
        proc_fd.as_fd(),
        caps.query_env.reel_key.as_deref(),
    ) {
        return Err("active relay already wraps this PTY; executing directly".to_string());
    }
    let self_stat = read_proc_stat_at(proc_fd.as_fd(), "self/stat")
        .ok_or_else(|| "/proc/self/stat unreadable".to_string())?;
    let pty = allocate_pty_pair().map_err(|e| format!("PTY allocation failed ({e})"))?;
    let session = ReelSessionV1 {
        relay_pid: caps.query_env.my_pid,
        tty_nr: pty.slave_tty_nr,
        start_ticks: self_stat.start_ticks,
    };
    let guard_parent_fd =
        dup(parent_fd.as_fd()).map_err(|e| format!("dup runtime fd failed ({e})"))?;
    let store = RingStore::init(parent_fd.as_fd(), proc_fd.as_fd(), &session)
        .map_err(|e| format!("ring init failed ({e})"))?;
    let ring_guard = RingDirGuard::new(guard_parent_fd, ring_dir_name(session.tty_nr));
    let child = match spawn_pty_child(pty.slave, &session, &pty.session_nonce, target_cmd) {
        Ok(c) => c,
        Err(e) => {
            drop(store);
            ring_guard.finish();
            return Err(format!("spawn failed ({e})"));
        }
    };
    Ok(PreparedRelay {
        master: pty.master,
        store,
        ring_guard,
        child,
        session_nonce: pty.session_nonce,
        tty_nr: session.tty_nr,
    })
}

#[tauten::startup]
fn run_relay_entry(caps: &StartupCaps, target_cmd: &[String]) -> ExitCode {
    if caps.no_reel {
        return exec_plain_shell_fallback(target_cmd);
    }
    if !caps.stdin_is_tty || !caps.query_env.stdout_is_tty {
        let _ = writeln!(
            io::stderr(),
            "reel: non-TTY stdio; falling back to plain shell"
        );
        return exec_plain_shell_fallback(target_cmd);
    }
    let mut prepared = match prepare_relay(caps, target_cmd) {
        Ok(p) => p,
        Err(reason) => {
            let _ = writeln!(io::stderr(), "reel: {reason}; falling back");
            return exec_plain_shell_fallback(target_cmd);
        }
    };

    let raw_guard = match dup(stdin())
        .map_err(io::Error::from)
        .and_then(RawTermiosGuard::enter)
    {
        Ok(g) => g,
        Err(e) => {
            drop(prepared.master);
            drop(prepared.store);
            prepared.ring_guard.finish();
            let _ = prepared.child.wait();
            let _ = writeln!(io::stderr(), "reel: raw mode failed: {e}");
            return exit_from(EXIT_FAILURE);
        }
    };

    let mut seg = Osc133Segmenter::new(prepared.session_nonce);
    let mut ring = ReelRing::new();
    if let (Some(in_fd), Some(winch_fd), Some(term_fd)) = (
        raw_guard.stdin_fd(),
        raw_guard.sigwinch_fd(),
        raw_guard.sigterm_fd(),
    ) {
        let ctx = RelayContext {
            stdin_fd: in_fd,
            stdout_fd: stdout(),
            master_fd: prepared.master.as_fd(),
            sigwinch_fd: winch_fd,
            sigterm_fd: term_fd,
            tty_nr: prepared.tty_nr,
        };
        run_relay_loop(&ctx, &mut seg, &mut ring, &prepared.store, || {
            let ts = clock_gettime(ClockId::Realtime);
            let secs = u64::try_from(ts.tv_sec).unwrap_or(0);
            let nsec = u64::try_from(ts.tv_nsec).unwrap_or(0);
            secs.saturating_mul(1_000).saturating_add(nsec / 1_000_000)
        });
    }

    let _ = raw_guard.finish();
    drop(prepared.master);
    drop(prepared.store);
    prepared.ring_guard.finish();

    let exit_code = match prepared.child.wait() {
        Ok(status) => status
            .code()
            .or_else(|| status.signal().map(|sig| 128i32.saturating_add(sig)))
            .unwrap_or(EXIT_FAILURE),
        Err(_) => EXIT_FAILURE,
    };
    exit_from(exit_code)
}

#[tauten::startup]
fn run_query_entry(sub: &str, parsed: &Parsed, caps: &StartupCaps) -> ExitCode {
    let proc_fd = match open_proc_cap() {
        Ok(fd) => fd,
        Err(e) => {
            let _ = writeln!(io::stderr(), "reel: open /proc failed: {e}");
            return exit_from(EXIT_FAILURE);
        }
    };
    let parent_fd = match open_runtime_parent_cap(&caps.runtime_dir_path, false) {
        Ok(fd) => fd,
        Err(_) => return exit_from(fail_no_session("no active reel session")),
    };
    let code = match sub {
        "last" => cmd_last(parsed, parent_fd.as_fd(), proc_fd.as_fd(), &caps.query_env),
        "out" => cmd_out(parsed, parent_fd.as_fd(), proc_fd.as_fd(), &caps.query_env),
        "list" => cmd_list(parsed, parent_fd.as_fd(), proc_fd.as_fd(), &caps.query_env),
        "locs" => cmd_locs(parsed, parent_fd.as_fd(), proc_fd.as_fd(), &caps.query_env),
        "status" => cmd_status(parsed, parent_fd.as_fd(), proc_fd.as_fd(), &caps.query_env),
        _ => EXIT_USAGE,
    };
    exit_from(code)
}

fn collect_exec_cmd(parsed: &Parsed) -> Vec<String> {
    let mut cmd = Vec::new();
    cmd.extend(parsed.positionals().iter().cloned());
    cmd.extend(parsed.after_dashdash().iter().cloned());
    cmd
}

fn exit_from(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

#[tauten::startup]
fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some(PTY_CHILD_MARKER) {
        return run_pty_child_trampoline(&args);
    }

    let caps = capture_startup();
    match parse(&REEL_SPEC, &args) {
        Err(err) => {
            let _ = writeln!(io::stderr(), "{}", err.format_cli());
            exit_from(EXIT_USAGE)
        }
        Ok(ParseAction::Help(path)) => {
            let (tokens, tier) = resolve_theme(&caps.query_env, None);
            let help_tier = if caps.query_env.stdout_is_tty {
                tier
            } else {
                ColorTier::NoColor
            };
            let text = render_help_path(
                &REEL_SPEC,
                &path,
                caps.query_env.cols.min(80),
                &tokens,
                help_tier,
            );
            let _ = write_stdout_epipe_safe(text.as_bytes());
            exit_from(EXIT_OK)
        }
        Ok(ParseAction::Version) => {
            let _ = write_stdout_epipe_safe(render_version(&REEL_SPEC).as_bytes());
            exit_from(EXIT_OK)
        }
        Ok(ParseAction::Run(parsed)) => match parsed.subcommand() {
            None => run_relay_entry(&caps, &[]),
            Some("exec") => {
                let target = collect_exec_cmd(&parsed);
                run_relay_entry(&caps, &target)
            }
            Some(sub) => run_query_entry(sub, &parsed, &caps),
        },
    }
}
