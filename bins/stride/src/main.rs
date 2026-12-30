//! `stride` binary entrypoint (`#[tauten::startup]` capability minting & CLI dispatch,
//! RFC-0004, Milestone M3).
//!
//! Strictly `effects = ["fs.read", "fs.write", "clock", "env"]` — ZERO `"process"` forks,
//! ZERO `"net"` sockets, `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

#![forbid(unsafe_code)]

mod git_probe;

use std::env;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use collet_index::{
    PromptBudgetCols, PromptContextWire, PromptInputs, PromptLayout, PromptStyleOpts,
    PromptTelemetryWire, build_prompt_envelope, fit_prompt,
};
use collet_schema::{EXIT_ERROR, EXIT_OK, EXIT_USAGE, to_canonical_json};
use collet_term::{ColorTier, PaletteId, SemanticTokens, TermCaps, TermEnv};
use rustix::fs::{Access, AtFlags, CWD, accessat};
use rustix::time::{ClockId, clock_gettime};

use crate::git_probe::{monotonic_us, probe_git_prompt, read_string_bounded};

/// Explicit wall + monotonic clock capability minted at `#[tauten::startup]`.
#[derive(Clone, Copy, Debug)]
struct StrideClock {
    _private: (),
}

impl StrideClock {
    const fn mint() -> Self {
        Self { _private: () }
    }

    fn now_unix_ms(&self) -> u64 {
        let ts = clock_gettime(ClockId::Realtime);
        let secs = u64::try_from(ts.tv_sec).unwrap_or(0);
        let nsec = u64::try_from(ts.tv_nsec).unwrap_or(0);
        secs.saturating_mul(1_000).saturating_add(nsec / 1_000_000)
    }
}

/// Terminal environment strings captured at startup.
#[derive(Debug, Clone)]
struct TermSnapshot {
    no_color: bool,
    term: Option<String>,
    colorterm: Option<String>,
    alder_theme: Option<String>,
    palette_hint: Option<String>,
}

/// Startup environment snapshot captured once in `#[tauten::startup]`.
#[derive(Debug, Clone)]
struct StartupEnv {
    home_dir: String,
    cwd: PathBuf,
    term: TermSnapshot,
    cols: u16,
    gripsack_env: Option<String>,
    grove_id: Option<String>,
    container_runtime: Option<String>,
    ssh_host: Option<String>,
    cross_fs: bool,
}

#[derive(Debug, Clone)]
struct PromptArgs {
    status: i32,
    duration_ms: u64,
    jobs: u16,
    cwd_override: Option<PathBuf>,
    cols_override: Option<u16>,
    vi_normal: bool,
    compact: bool,
    stamp_label: Option<String>,
    clock_hhmm: Option<String>,
    palette: Option<PaletteId>,
    stat_budget_us: u64,
    json: bool,
}

impl Default for PromptArgs {
    fn default() -> Self {
        Self {
            status: 0,
            duration_ms: 0,
            jobs: 0,
            cwd_override: None,
            cols_override: None,
            vi_normal: false,
            compact: false,
            stamp_label: None,
            clock_hhmm: None,
            palette: None,
            stat_budget_us: 800,
            json: false,
        }
    }
}

#[tauten::startup]
fn capture_startup_env() -> StartupEnv {
    let home_dir = env::var("HOME").unwrap_or_default();
    let cwd = env::var_os("PWD")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("/"));
    let term = TermSnapshot {
        no_color: env::var_os("NO_COLOR").is_some(),
        term: env::var("TERM").ok(),
        colorterm: env::var("COLORTERM").ok(),
        alder_theme: env::var("ALDER_THEME").ok(),
        palette_hint: env::var("COLLET_PALETTE").ok(),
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
    StartupEnv {
        home_dir,
        cwd,
        term,
        cols,
        gripsack_env,
        grove_id,
        container_runtime,
        ssh_host,
        cross_fs,
    }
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

fn parse_palette(name: &str) -> Option<PaletteId> {
    match name {
        "collet-dark" => Some(PaletteId::ColletDark),
        "collet-light" => Some(PaletteId::ColletLight),
        "alder-dark" => Some(PaletteId::AlderDark),
        "alder-light" => Some(PaletteId::AlderLight),
        "strop-copper" => Some(PaletteId::StropCopper),
        "ansi-inherited" => Some(PaletteId::AnsiInherited),
        _ => None,
    }
}

fn parse_prompt_args(args: &[String]) -> Result<PromptArgs, String> {
    let mut cfg = PromptArgs::default();
    let mut i: usize = 0;
    while i < args.len() {
        let flag = args.get(i).map_or("", String::as_str);
        match flag {
            "--json" => cfg.json = true,
            "--vi-normal" => cfg.vi_normal = true,
            "--compact" => cfg.compact = true,
            "--status" => {
                i = i.saturating_add(1);
                cfg.status = next_val(args, i, flag)?
                    .parse::<i32>()
                    .map_err(|_| "invalid --status integer".to_string())?;
            }
            "--duration-ms" => {
                i = i.saturating_add(1);
                cfg.duration_ms = next_val(args, i, flag)?
                    .parse::<u64>()
                    .map_err(|_| "invalid --duration-ms integer".to_string())?;
            }
            "--jobs" => {
                i = i.saturating_add(1);
                cfg.jobs = next_val(args, i, flag)?
                    .parse::<u16>()
                    .map_err(|_| "invalid --jobs integer".to_string())?;
            }
            "--cwd" => {
                i = i.saturating_add(1);
                cfg.cwd_override = Some(PathBuf::from(next_val(args, i, flag)?));
            }
            "--cols" => {
                i = i.saturating_add(1);
                cfg.cols_override = Some(
                    next_val(args, i, flag)?
                        .parse::<u16>()
                        .map_err(|_| "invalid --cols integer".to_string())?,
                );
            }
            "--stamp" => {
                i = i.saturating_add(1);
                cfg.stamp_label = Some(next_val(args, i, flag)?.to_string());
            }
            "--clock" => {
                i = i.saturating_add(1);
                cfg.clock_hhmm = Some(next_val(args, i, flag)?.to_string());
            }
            "--palette" => {
                i = i.saturating_add(1);
                let name = next_val(args, i, flag)?;
                cfg.palette =
                    Some(parse_palette(name).ok_or_else(|| format!("unknown palette: {name}"))?);
            }
            "--git-budget-us" => {
                i = i.saturating_add(1);
                cfg.stat_budget_us = next_val(args, i, flag)?
                    .parse::<u64>()
                    .map_err(|_| "invalid --git-budget-us integer".to_string())?;
            }
            other => return Err(format!("unknown prompt option: {other}")),
        }
        i = i.saturating_add(1);
    }
    Ok(cfg)
}

fn next_val<'a>(args: &'a [String], idx: usize, flag: &str) -> Result<&'a str, String> {
    args.get(idx)
        .map(String::as_str)
        .ok_or_else(|| format!("missing value for {flag}"))
}

fn run_prompt(env_snap: &StartupEnv, cfg: &PromptArgs, clock: StrideClock) -> io::Result<()> {
    let t0 = monotonic_us();
    let cwd_path = cfg.cwd_override.as_deref().unwrap_or(&env_snap.cwd);
    let cwd_writable = accessat(CWD, cwd_path, Access::WRITE_OK, AtFlags::empty()).is_ok();
    let git = probe_git_prompt(cwd_path, cfg.stat_budget_us, env_snap.cross_fs);
    let probe_elapsed_us = monotonic_us().saturating_sub(t0);

    let term_env = TermEnv {
        is_tty: true,
        no_color: env_snap.term.no_color,
        term: env_snap.term.term.as_deref(),
        colorterm: env_snap.term.colorterm.as_deref(),
        alder_theme: env_snap.term.alder_theme.as_deref(),
    };
    let caps = TermCaps::detect(&term_env);
    let palette_id = cfg
        .palette
        .or_else(|| {
            env_snap
                .term
                .palette_hint
                .as_deref()
                .and_then(parse_palette)
        })
        .unwrap_or(caps.preferred_palette);
    let tokens = SemanticTokens::for_palette(palette_id);
    let tier = if env_snap.term.no_color {
        ColorTier::NoColor
    } else {
        caps.color_tier
    };

    let context = PromptContextWire {
        gripsack_env: env_snap.gripsack_env.clone(),
        grove_id: env_snap.grove_id.clone(),
        container_runtime: env_snap.container_runtime.clone(),
        ssh_host: env_snap.ssh_host.clone(),
        vi_normal_mode: cfg.vi_normal,
    };
    let inputs = PromptInputs {
        cwd: cwd_path.to_string_lossy().into_owned(),
        home_dir: env_snap.home_dir.clone(),
        cwd_writable,
        exit_code: cfg.status,
        duration_ms: cfg.duration_ms,
        background_jobs: cfg.jobs,
        git: git.clone(),
        context: context.clone(),
        style: PromptStyleOpts {
            layout: if cfg.compact {
                PromptLayout::Compact
            } else {
                PromptLayout::TwoLine
            },
            stamp_label: cfg.stamp_label.clone(),
            min_duration_ms: 2_000,
            clock_hhmm: cfg.clock_hhmm.clone(),
        },
    };
    let budget = PromptBudgetCols::clamped(cfg.cols_override.unwrap_or(env_snap.cols));
    let rendered = fit_prompt(budget, &inputs, tokens, tier);

    let mut out = io::stdout().lock();
    if cfg.json {
        let telemetry = PromptTelemetryWire {
            cwd: inputs.cwd,
            cwd_writable,
            last_exit_code: cfg.status,
            last_duration_ms: cfg.duration_ms,
            background_jobs: cfg.jobs,
            visible_line1_cols: u16::try_from(rendered.line1.visible_width).unwrap_or(u16::MAX),
            probe_elapsed_us,
            git,
            context,
        };
        let env_json = build_prompt_envelope(telemetry, clock.now_unix_ms());
        let text = to_canonical_json(&env_json)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        writeln!(out, "{text}")?;
    } else {
        out.write_all(rendered.rendered.as_bytes())?;
    }
    out.flush()
}

fn exit_from(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

#[tauten::startup]
fn main() -> ExitCode {
    let clock = StrideClock::mint();
    let env_snap = capture_startup_env();
    let args: Vec<String> = env::args().skip(1).collect();
    let sub = args.first().map_or("", String::as_str);

    match sub {
        "" | "-h" | "--help" => {
            let mut out = io::stdout().lock();
            let _ = writeln!(
                out,
                "stride {} — Collet zero-fork Bash shell companion\nUsage: stride <prompt|...> [options]",
                env!("CARGO_PKG_VERSION")
            );
            exit_from(EXIT_OK)
        }
        "-V" | "--version" => {
            let mut out = io::stdout().lock();
            let _ = writeln!(out, "stride {}", env!("CARGO_PKG_VERSION"));
            exit_from(EXIT_OK)
        }
        "prompt" => {
            let rest = args.get(1..).unwrap_or(&[]);
            let cfg = match parse_prompt_args(rest) {
                Ok(c) => c,
                Err(msg) => {
                    let _ = writeln!(io::stderr(), "stride prompt: {msg}");
                    return exit_from(EXIT_USAGE);
                }
            };
            match run_prompt(&env_snap, &cfg, clock) {
                Ok(()) => exit_from(EXIT_OK),
                Err(err) => {
                    let _ = writeln!(io::stderr(), "stride prompt: {err}");
                    exit_from(EXIT_ERROR)
                }
            }
        }
        other => {
            let _ = writeln!(io::stderr(), "stride: unknown subcommand '{other}'");
            exit_from(EXIT_USAGE)
        }
    }
}
