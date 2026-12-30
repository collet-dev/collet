//! `stride` binary entrypoint (`#[tauten::startup]` capability minting & CLI dispatch,
//! RFC-0004, Milestone M3).
//!
//! Strictly `effects = ["fs.read", "fs.write", "clock", "env"]` — ZERO `"process"` forks,
//! ZERO `"net"` sockets, `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

#![forbid(unsafe_code)]

mod cli_args;
mod cli_init;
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
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use collet_index::PromptStyle;
use collet_schema::{EXIT_ERROR, EXIT_OK, EXIT_USAGE};
use rustix::time::{ClockId, clock_gettime};

use crate::cli_args::{
    parse_complete_args, parse_history_args, parse_hook_args, parse_import_args, parse_init_args,
    parse_jump_args, parse_pick_args, parse_prompt_args,
};
use crate::cli_init::{InitBashOpts, render_bash_init};
use crate::cmd_run::{
    run_complete, run_history_or_search, run_hook, run_import, run_jump, run_pick, run_prompt,
};
use crate::cmd_theme::{parse_theme_args, run_theme};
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

/// Terminal environment strings captured at startup.
#[derive(Debug, Clone)]
pub struct TermSnapshot {
    pub no_color: bool,
    pub term: Option<String>,
    pub colorterm: Option<String>,
    pub alder_theme: Option<String>,
    pub palette_hint: Option<String>,
    pub theme_dir: PathBuf,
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

    let theme_dir = if let Ok(cfg) = env::var("XDG_CONFIG_HOME")
        && !cfg.is_empty()
    {
        PathBuf::from(cfg).join("collet").join("theme")
    } else {
        PathBuf::from(&home_dir)
            .join(".config")
            .join("collet")
            .join("theme")
    };
    let term = TermSnapshot {
        no_color: env::var_os("NO_COLOR").is_some(),
        term: env::var("TERM").ok(),
        colorterm: env::var("COLORTERM").ok(),
        alder_theme: env::var("COLLET_THEME")
            .ok()
            .or_else(|| env::var("ALDER_THEME").ok()),
        palette_hint: env::var("COLLET_PALETTE").ok(),
        theme_dir,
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

fn print_help() {
    let mut out = io::stdout().lock();
    let _ = writeln!(
        out,
        "stride {} — Collet zero-fork Bash shell companion\n\
         Usage: stride <prompt|hook|record|history|search|jump|pick|complete|theme|import|init> [options]",
        env!("CARGO_PKG_VERSION")
    );
}

fn dispatch(sub: &str, rest: &[String], env_snap: &StartupEnv, clock: StrideClock) -> i32 {
    match sub {
        "" | "-h" | "--help" => {
            print_help();
            EXIT_OK
        }
        "-V" | "--version" => {
            let _ = writeln!(io::stdout().lock(), "stride {}", env!("CARGO_PKG_VERSION"));
            EXIT_OK
        }
        "prompt" => run_sub(parse_prompt_args(rest), |c| {
            run_prompt(env_snap, &c, clock).map(|()| EXIT_OK)
        }),
        "hook" => run_sub(parse_hook_args(rest), |c| {
            run_hook(env_snap, &c, clock, true).map(|()| EXIT_OK)
        }),
        "record" => run_sub(parse_hook_args(rest), |c| {
            run_hook(env_snap, &c, clock, false).map(|()| EXIT_OK)
        }),
        "history" | "search" => run_sub(parse_history_args(rest), |c| {
            run_history_or_search(env_snap, &c, clock)
        }),
        "jump" => run_sub(parse_jump_args(rest), |c| run_jump(env_snap, &c, clock)),
        "pick" => run_sub(parse_pick_args(rest), |c| run_pick(env_snap, &c, clock)),
        "complete" => run_sub(parse_complete_args(rest), |c| run_complete(env_snap, &c)),
        "theme" => run_sub(parse_theme_args(rest), |c| run_theme(env_snap, &c)),
        "import" => run_sub(parse_import_args(rest), |c| {
            run_import(env_snap, &c, clock).map(|()| EXIT_OK)
        }),
        "init" => run_sub(parse_init_args(rest), |c| {
            let script = render_bash_init(&InitBashOpts {
                with_z: c.with_z,
                cd_cmd: c.cd_cmd,
                stride_bin: env_snap.stride_bin.clone(),
            });
            io::stdout()
                .lock()
                .write_all(script.as_bytes())
                .map(|()| EXIT_OK)
                .map_err(|e| e.to_string())
        }),
        other => {
            let _ = writeln!(io::stderr(), "stride: unknown subcommand '{other}'");
            EXIT_USAGE
        }
    }
}

fn run_sub<T>(parsed: Result<T, String>, exec: impl FnOnce(T) -> Result<i32, String>) -> i32 {
    let cfg = match parsed {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(io::stderr(), "stride: {msg}");
            return EXIT_USAGE;
        }
    };
    match exec(cfg) {
        Ok(code) => code,
        Err(err) => {
            let _ = writeln!(io::stderr(), "stride: {err}");
            EXIT_ERROR
        }
    }
}

#[tauten::startup]
fn main() -> ExitCode {
    let clock = StrideClock::mint();
    let env_snap = capture_startup_env();
    let args: Vec<String> = env::args().skip(1).collect();
    let sub = args.first().map_or("", String::as_str);
    let rest = args.get(1..).unwrap_or(&[]);
    exit_from(dispatch(sub, rest, &env_snap, clock))
}
