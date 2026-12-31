//! `stride` binary entrypoint (`#[tauten::startup]` capability minting & CLI dispatch,
//! RFC-0004, Milestone M3).
//!
//! Strictly `effects = ["fs.read", "fs.write", "clock", "env"]` — ZERO `"process"` forks,
//! ZERO `"net"` sockets, `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

#![forbid(unsafe_code)]

mod cli_args;
mod cli_init;
mod cmd_doctor;
mod cmd_doctor_reel;
mod cmd_run;
mod cmd_theme;
mod fs_atomic;
mod git_probe;
mod tier2_fs;
mod tty_drawer;
mod wal;
mod wal_import;
mod wal_query;

use std::env;
use std::io::{self, Write};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use collet_cli::{ColorChoice, STRIDE_SPEC, render_help_path, render_version, resolve_env_theme};
use collet_index::PromptStyle;
use collet_schema::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE};
use collet_term::ColorTier;
use rustix::fs::{Mode, OFlags, open};
use rustix::process::getuid;
use rustix::time::{ClockId, clock_gettime};

use crate::cli_args::{StrideCmd, parse_stride_args};
use crate::cli_init::{InitBashOpts, render_bash_init};
use crate::cmd_doctor::run_doctor;
use crate::cmd_run::{
    resolve_theme, run_complete, run_history_or_search, run_hook, run_import, run_jump, run_pick,
    run_prompt,
};
use crate::cmd_theme::run_theme;
use crate::git_probe::read_string_bounded;

/// Explicit wall + monotonic clock capability minted at `#[tauten::startup]`.
#[derive(Clone, Copy, Debug)]
pub struct StrideClock {
    _private: (),
}

impl StrideClock {
    const fn mint() -> Self {
        Self { _private: () }
    }

    pub fn now_unix_ms(&self) -> u64 {
        let ts = clock_gettime(ClockId::Realtime);
        let secs = u64::try_from(ts.tv_sec).unwrap_or(0);
        let nsec = u64::try_from(ts.tv_nsec).unwrap_or(0);
        secs.saturating_mul(1_000).saturating_add(nsec / 1_000_000)
    }
}

/// `reel` environment flags captured once at `#[tauten::startup]` (`3` fields <= 12).
#[derive(Debug, Clone, Default)]
pub struct ReelDoctorEnv {
    pub opt_in: bool,
    pub disabled: bool,
    pub runtime_collet_dir: PathBuf,
}

/// Terminal & doctor environment strings captured once at startup (`11` fields <= 12).
#[derive(Debug, Clone)]
pub struct TermSnapshot {
    pub no_color: bool,
    pub term: Option<String>,
    pub colorterm: Option<String>,
    pub theme_hint: Option<String>,
    pub stdout_is_tty: bool,
    pub theme_dir: PathBuf,
    pub config_dir: PathBuf,
    pub stride_init: Option<String>,
    pub stride_lib: Option<String>,
    pub collet_theme: Option<String>,
    pub reel: ReelDoctorEnv,
}

/// Host & badge context captured at startup (`8` fields <= 12).
#[derive(Debug, Clone)]
pub struct HostCtx {
    pub cols: u16,
    pub gripsack_env: Option<String>,
    pub grove_id: Option<String>,
    pub container_runtime: Option<String>,
    pub ssh_host: Option<String>,
    pub cross_fs: bool,
    pub prompt_stamp: Option<String>,
    pub prompt_style: PromptStyle,
}

/// Tier 2 completion environment captured once in `#[tauten::startup]`.
#[derive(Debug, Clone)]
pub struct CompleteEnv {
    pub path_env: String,
    pub env_var_names: Vec<String>,
    pub specs_dir: PathBuf,
    pub comp_line: Option<String>,
    pub comp_point: Option<usize>,
}

/// Startup environment snapshot captured once in `#[tauten::startup]` (10 fields <= 12).
#[derive(Debug, Clone)]
pub struct StartupEnv {
    pub home_dir: String,
    pub cwd: PathBuf,
    pub db_path: PathBuf,
    pub index_path: PathBuf,
    pub stride_bin: String,
    pub pid: u32,
    pub stride_skip: bool,
    pub term: TermSnapshot,
    pub host: HostCtx,
    pub complete: CompleteEnv,
}

#[tauten::startup]
fn capture_startup_env() -> StartupEnv {
    let home_dir = env::var("HOME").unwrap_or_default();
    let cwd = env::var_os("PWD")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("/"));
    let db_path = resolve_db_path(&home_dir);
    let index_path = resolve_index_path(&home_dir);
    let stride_bin = env::args()
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "stride".to_string());
    let pid = std::process::id();
    let stride_skip = env::var("STRIDE_SKIP").ok().as_deref() == Some("1");

    let config_dir = if let Ok(cfg) = env::var("XDG_CONFIG_HOME")
        && !cfg.is_empty()
    {
        PathBuf::from(cfg)
    } else {
        PathBuf::from(&home_dir).join(".config")
    };
    let theme_dir = config_dir.join("collet").join("theme");
    let tool_theme = env::var("STRIDE_THEME").ok();
    let collet_theme = env::var("COLLET_THEME").ok();
    let collet_palette = env::var("COLLET_PALETTE").ok();
    let alder_theme = env::var("ALDER_THEME").ok();
    let stride_init = env::var("COLLET_STRIDE_INIT")
        .ok()
        .filter(|s| !s.is_empty());
    let stride_lib = env::var("STRIDE_LIB").ok().filter(|s| !s.is_empty());
    let runtime_collet_dir = match env::var("XDG_RUNTIME_DIR").ok().filter(|s| !s.is_empty()) {
        Some(rt) => PathBuf::from(rt).join("collet"),
        None => PathBuf::from(format!("/dev/shm/collet-{}", getuid().as_raw())),
    };
    let reel = ReelDoctorEnv {
        opt_in: env::var("COLLET_REEL").ok().as_deref() == Some("1"),
        disabled: env::var("COLLET_NO_REEL").ok().as_deref() == Some("1"),
        runtime_collet_dir,
    };
    let term = TermSnapshot {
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
        stdout_is_tty: rustix::termios::isatty(rustix::stdio::stdout()),
        theme_dir,
        config_dir,
        stride_init,
        stride_lib,
        collet_theme,
        reel,
    };
    let cols = env::var("COLUMNS")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(80);
    let gripsack_env = env::var("GRIPSACK_SHELL")
        .ok()
        .or_else(|| env::var("GRIPSACK_ENV").ok())
        .filter(|s| !s.is_empty());
    let grove_id = env::var("CONTAINER_ID").ok().filter(|s| !s.is_empty());
    let container_runtime = detect_container_runtime(grove_id.is_some());
    let ssh_host = env::var("SSH_CONNECTION")
        .ok()
        .filter(|s| !s.is_empty())
        .and_then(|_| read_short_hostname());
    let cross_fs = env::var("STRIDE_CROSS_FS").ok().as_deref() == Some("1");
    let prompt_stamp = env::var("STRIDE_STAMP").ok().filter(|s| !s.is_empty());
    let prompt_style = env::var("STRIDE_STYLE")
        .ok()
        .and_then(|s| PromptStyle::from_name(&s))
        .unwrap_or(PromptStyle::KilnStamp);
    let complete = capture_complete_env(&home_dir);

    StartupEnv {
        home_dir,
        cwd,
        db_path,
        index_path,
        stride_bin,
        pid,
        stride_skip,
        term,
        host: HostCtx {
            cols,
            gripsack_env,
            grove_id,
            container_runtime,
            ssh_host,
            cross_fs,
            prompt_stamp,
            prompt_style,
        },
        complete,
    }
}

#[tauten::startup]
fn capture_complete_env(home_dir: &str) -> CompleteEnv {
    let path_env = env::var("PATH").unwrap_or_default();
    let mut env_var_names: Vec<String> = env::vars().map(|(k, _)| k).collect();
    env_var_names.sort();
    let specs_dir = if let Ok(cfg) = env::var("XDG_CONFIG_HOME")
        && !cfg.is_empty()
    {
        PathBuf::from(cfg).join("collet").join("specs")
    } else {
        PathBuf::from(home_dir)
            .join(".config")
            .join("collet")
            .join("specs")
    };
    let comp_line = env::var("COMP_LINE").ok();
    let comp_point = env::var("COMP_POINT")
        .ok()
        .and_then(|s| s.parse::<usize>().ok());
    CompleteEnv {
        path_env,
        env_var_names,
        specs_dir,
        comp_line,
        comp_point,
    }
}

#[tauten::startup]
fn resolve_db_path(home_dir: &str) -> PathBuf {
    if let Ok(explicit) = env::var("STRIDE_DB")
        && !explicit.is_empty()
    {
        return PathBuf::from(explicit);
    }
    if let Ok(xdg) = env::var("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("collet").join("stride-v1.sqlite");
    }
    PathBuf::from(home_dir)
        .join(".local")
        .join("share")
        .join("collet")
        .join("stride-v1.sqlite")
}

#[tauten::startup]
fn resolve_index_path(home_dir: &str) -> PathBuf {
    if let Ok(explicit) = env::var("STRIDE_INDEX")
        && !explicit.is_empty()
    {
        return PathBuf::from(explicit);
    }
    if let Ok(rt) = env::var("XDG_RUNTIME_DIR")
        && !rt.is_empty()
    {
        return PathBuf::from(rt).join("collet").join("stride-index.bin");
    }
    if let Ok(cache) = env::var("XDG_CACHE_HOME")
        && !cache.is_empty()
    {
        return PathBuf::from(cache).join("collet").join("stride-index.bin");
    }
    PathBuf::from(home_dir)
        .join(".cache")
        .join("collet")
        .join("stride-index.bin")
}

fn detect_container_runtime(in_grove: bool) -> Option<String> {
    if in_grove {
        return None;
    }
    if Path::new("/run/.containerenv").exists() {
        return Some("podman".to_string());
    }
    if Path::new("/.dockerenv").exists() {
        return Some("docker".to_string());
    }
    None
}

fn read_short_hostname() -> Option<String> {
    let raw = read_string_bounded(Path::new("/proc/sys/kernel/hostname"), 512)?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let short = trimmed.split('.').next().unwrap_or(trimmed);
    Some(short.to_string())
}

fn exit_from(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

fn dispatch(
    args: &[String],
    env_snap: &StartupEnv,
    clock: StrideClock,
    reel_dir_fd: Option<BorrowedFd<'_>>,
) -> i32 {
    let cmd = match parse_stride_args(args) {
        Ok(c) => c,
        Err(err) => {
            let _ = writeln!(io::stderr(), "{}", err.format_cli());
            return EXIT_USAGE;
        }
    };
    let result = match cmd {
        StrideCmd::Help(path) => {
            let (tokens, tier) = resolve_theme(env_snap, None, ColorChoice::Auto, false);
            let help_tier = if env_snap.term.stdout_is_tty {
                tier
            } else {
                ColorTier::NoColor
            };
            let text = render_help_path(
                &STRIDE_SPEC,
                &path,
                env_snap.host.cols.min(80),
                &tokens,
                help_tier,
            );
            let _ = io::stdout().lock().write_all(text.as_bytes());
            return EXIT_OK;
        }
        StrideCmd::Version => {
            let _ = io::stdout()
                .lock()
                .write_all(render_version(&STRIDE_SPEC).as_bytes());
            return EXIT_OK;
        }
        StrideCmd::Prompt(c) => run_prompt(env_snap, &c, clock).map(|()| EXIT_OK),
        StrideCmd::Hook(c) => run_hook(env_snap, &c, clock, true).map(|()| EXIT_OK),
        StrideCmd::Record(c) => run_hook(env_snap, &c, clock, false).map(|()| EXIT_OK),
        StrideCmd::History(c) => run_history_or_search(env_snap, &c, clock),
        StrideCmd::Jump(c) => run_jump(env_snap, &c, clock),
        StrideCmd::Pick(c) => run_pick(env_snap, &c, clock),
        StrideCmd::Complete(c) => run_complete(env_snap, &c),
        StrideCmd::Theme(c) => run_theme(env_snap, &c),
        StrideCmd::Doctor(c) => run_doctor(env_snap, &c, clock, reel_dir_fd),
        StrideCmd::Import(c) => run_import(env_snap, &c, clock).map(|()| EXIT_OK),
        StrideCmd::Init(c) => {
            let script = render_bash_init(&InitBashOpts {
                with_z: c.with_z,
                verbs: c.verbs,
                cd_cmd: c.cd_cmd,
                stride_bin: env_snap.stride_bin.clone(),
            });
            io::stdout()
                .lock()
                .write_all(script.as_bytes())
                .map(|()| EXIT_OK)
                .map_err(|e| e.to_string())
        }
    };
    match result {
        Ok(code) => code,
        Err(err) => {
            let _ = writeln!(io::stderr(), "stride: {err}");
            EXIT_FAILURE
        }
    }
}

#[tauten::startup]
fn open_optional_dir_ro(path: &Path) -> Option<OwnedFd> {
    open(
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
    )
    .ok()
}

#[tauten::startup]
fn main() -> ExitCode {
    let clock = StrideClock::mint();
    let env_snap = capture_startup_env();
    let args: Vec<String> = env::args().skip(1).collect();
    let reel_dir_fd = if args.first().map(String::as_str) == Some("doctor") {
        open_optional_dir_ro(&env_snap.term.reel.runtime_collet_dir)
    } else {
        None
    };
    exit_from(dispatch(
        &args,
        &env_snap,
        clock,
        reel_dir_fd.as_ref().map(AsFd::as_fd),
    ))
}
