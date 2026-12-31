//! `gauge` binary entrypoint (`#[tauten::startup]` capability minting & CLI dispatch,
//! RFC-0002 §3, §6.2).

#![forbid(unsafe_code)]

mod cli;
mod cmd_signal;
mod event_loop;
mod pidfd;
mod procfs;
mod procfs_sys;

use std::io::{self, Write};
use std::os::fd::OwnedFd;
use std::process::ExitCode;

use collet_cli::{GAUGE_SPEC, render_help_path, render_version, resolve_env_theme};
use collet_proc::{
    GaugeState, build_ports_envelope, build_ports_jsonl_records, build_procs_jsonl_records,
    build_snapshot_envelope, build_summary_envelope, compute_frame, format_ports_plain,
    format_summary,
};
use collet_schema::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE, to_canonical_json, to_jsonl_line};
use collet_term::{ColorTier, SemanticTokens, TermCaps, TermEnv};
use rustix::fs::{Mode, OFlags, open};

use crate::cli::{CliConfig, RunMode, parse_args};
use crate::cmd_signal::run_signal_cmd;
use crate::event_loop::{
    GaugeClock, run_interactive, run_jsonl, sleep_ms, timed_scan, write_stdout_epipe_safe,
};
use crate::pidfd::RustixPidfds;
use crate::procfs::{ProcScanner, ScanOptions};
use crate::procfs_sys::ProcDirCaps;

struct StartupEnv {
    no_color: bool,
    term: Option<String>,
    colorterm: Option<String>,
    theme_hint: Option<String>,
    active_grove: Option<String>,
    cols: u16,
}

fn open_dir_cap(path: &str) -> io::Result<OwnedFd> {
    open(
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(io::Error::from)
}

fn format_one_shot_output(
    cfg: &CliConfig,
    curr: &collet_proc::SystemSnapshot,
    computed: &collet_proc::ComputedFrame,
    user_hz: u64,
    color_tier: ColorTier,
    tokens: &SemanticTokens,
) -> io::Result<String> {
    let map_err =
        |e: collet_schema::SchemaError| io::Error::new(io::ErrorKind::InvalidData, e.to_string());
    match cfg.mode {
        RunMode::Summary => Ok(format_summary(
            curr,
            computed,
            color_tier,
            tokens,
            cfg.verbose,
        )),
        RunMode::Ports => Ok(format_ports_plain(curr, color_tier, tokens)),
        RunMode::PortsJson => {
            let mut j = to_canonical_json(&build_ports_envelope(curr)).map_err(map_err)?;
            j.push('\n');
            Ok(j)
        }
        RunMode::PortsJsonl => {
            let mut out = String::new();
            for rec in build_ports_jsonl_records(curr) {
                out.push_str(&to_jsonl_line(&rec).map_err(map_err)?);
            }
            Ok(out)
        }
        RunMode::ProcsJsonl => {
            let grove_name = cfg.view.grove_filter.as_ref().map(|g| g.display_name());
            let mut out = String::new();
            for rec in build_procs_jsonl_records(curr, computed) {
                if grove_name.as_deref().is_none_or(|w| rec.grove == w) {
                    out.push_str(&to_jsonl_line(&rec).map_err(map_err)?);
                }
            }
            Ok(out)
        }
        RunMode::SummaryJson => {
            let mut j =
                to_canonical_json(&build_summary_envelope(curr, computed)).map_err(map_err)?;
            j.push('\n');
            Ok(j)
        }
        RunMode::Json => {
            let mut j = to_canonical_json(&build_snapshot_envelope(curr, computed, user_hz))
                .map_err(map_err)?;
            j.push('\n');
            Ok(j)
        }
        _ => Ok(String::new()),
    }
}

fn run_one_shot(
    cfg: &CliConfig,
    scanner: &mut ProcScanner,
    clock: GaugeClock,
    color_tier: ColorTier,
    tokens: &SemanticTokens,
) -> io::Result<()> {
    let is_ports = matches!(
        cfg.mode,
        RunMode::Ports | RunMode::PortsJson | RunMode::PortsJsonl
    );
    let is_procs_jsonl = matches!(cfg.mode, RunMode::ProcsJsonl);
    let is_summary = matches!(cfg.mode, RunMode::Summary | RunMode::SummaryJson);
    let default_ms = if is_ports || is_procs_jsonl {
        0
    } else if is_summary {
        25
    } else {
        100
    };
    let sample_ms = cfg.sample_ms.unwrap_or(default_ms);

    let opts = ScanOptions {
        include_io: !is_summary && !is_ports,
        include_threads: cfg.view.show_threads,
        include_mounts: is_summary,
        include_ports: is_ports,
    };

    let (prev, curr) = if sample_ms > 0 {
        let t0 = clock.monotonic_us();
        let first = if is_summary {
            scanner.scan_cpu_baseline(clock.now_unix_ms())?
        } else {
            timed_scan(
                scanner,
                clock,
                1,
                ScanOptions {
                    include_io: opts.include_io,
                    include_threads: false,
                    include_mounts: false,
                    include_ports: false,
                },
            )?
        };
        let elapsed_ms = clock.monotonic_us().saturating_sub(t0) / 1000;
        if sample_ms > elapsed_ms {
            sleep_ms(sample_ms - elapsed_ms);
        }
        let dt_us = clock.monotonic_us().saturating_sub(t0).max(1);
        let second = timed_scan(scanner, clock, dt_us, opts)?;
        (Some(first), second)
    } else {
        let snap = timed_scan(scanner, clock, 1, opts)?;
        (None, snap)
    };

    let computed = compute_frame(prev.as_ref(), &curr, scanner.user_hz());
    let output =
        format_one_shot_output(cfg, &curr, &computed, scanner.user_hz(), color_tier, tokens)?;
    let _ = write_stdout_epipe_safe(output.as_bytes())?;
    Ok(())
}

fn exit_from_code(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

#[tauten::startup]
fn main() -> ExitCode {
    let clock = GaugeClock::mint();
    let tool_theme = std::env::var("GAUGE_THEME").ok();
    let collet_theme = std::env::var("COLLET_THEME").ok();
    let collet_palette = std::env::var("COLLET_PALETTE").ok();
    let alder_theme = std::env::var("ALDER_THEME").ok();
    let startup_env = StartupEnv {
        no_color: std::env::var("NO_COLOR").is_ok_and(|v| !v.is_empty()),
        term: std::env::var("TERM").ok(),
        colorterm: std::env::var("COLORTERM").ok(),
        theme_hint: resolve_env_theme(
            tool_theme.as_deref(),
            collet_theme.as_deref(),
            collet_palette.as_deref(),
            alder_theme.as_deref(),
        )
        .map(str::to_string),
        active_grove: std::env::var("CONTAINER_ID")
            .ok()
            .map(|s| collet_term::sanitize(&s))
            .filter(|s| !s.is_empty()),
        cols: std::env::var("COLUMNS")
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(80),
    };

    let stdout_is_tty = rustix::termios::isatty(rustix::stdio::stdout());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = match parse_args(&args, stdout_is_tty) {
        Ok(c) => c,
        Err(err) => {
            let _ = writeln!(io::stderr().lock(), "{}", err.format_cli());
            return exit_from_code(EXIT_USAGE);
        }
    };

    let caps = TermCaps::detect(&TermEnv {
        no_color: cfg.no_color || startup_env.no_color,
        term: startup_env.term.as_deref(),
        colorterm: startup_env.colorterm.as_deref(),
        is_tty: stdout_is_tty || matches!(cfg.mode, RunMode::Interactive),
        alder_theme: cfg.theme.as_deref().or(startup_env.theme_hint.as_deref()),
    });
    let tokens = SemanticTokens::for_palette(caps.preferred_palette);
    let color_tier = cfg.color.resolve_tier(cfg.no_color, caps.color_tier);

    match &cfg.mode {
        RunMode::Help(path) => {
            let help_tier = if stdout_is_tty {
                color_tier
            } else {
                ColorTier::NoColor
            };
            let text = render_help_path(
                &GAUGE_SPEC,
                path,
                startup_env.cols.min(80),
                &tokens,
                help_tier,
            );
            let _ = write_stdout_epipe_safe(text.as_bytes());
            return exit_from_code(EXIT_OK);
        }
        RunMode::Version => {
            let line = render_version(&GAUGE_SPEC);
            let _ = write_stdout_epipe_safe(line.as_bytes());
            return exit_from_code(EXIT_OK);
        }
        _ => {}
    }

    let proc_dir = match open_dir_cap("/proc") {
        Ok(fd) => fd,
        Err(e) => {
            let _ = writeln!(io::stderr().lock(), "gauge: failed to open /proc: {e}");
            return exit_from_code(EXIT_FAILURE);
        }
    };
    let dir_caps = ProcDirCaps {
        proc_dir,
        sys_dir: open_dir_cap("/sys").ok(),
        etc_dir: open_dir_cap("/etc").ok(),
    };
    let page_size = u64::try_from(rustix::param::page_size()).unwrap_or(4096);
    let user_hz = rustix::param::clock_ticks_per_second();
    let mut scanner = ProcScanner::from_caps(
        dir_caps,
        page_size,
        user_hz,
        startup_env.active_grove.clone(),
    );

    if let RunMode::Signal(sig_cfg) = cfg.mode {
        let sig_proc = match open_dir_cap("/proc") {
            Ok(fd) => fd,
            Err(e) => {
                let _ = writeln!(io::stderr().lock(), "gauge: failed to open /proc: {e}");
                return exit_from_code(EXIT_FAILURE);
            }
        };
        let pidfds = RustixPidfds::from_caps(sig_proc, open_dir_cap("/sys/fs/cgroup").ok());
        return match run_signal_cmd(sig_cfg, &pidfds, clock) {
            Ok(code) => exit_from_code(code),
            Err(e) => {
                let _ = writeln!(io::stderr().lock(), "gauge: {e}");
                exit_from_code(EXIT_FAILURE)
            }
        };
    }

    let result = match cfg.mode {
        RunMode::Summary
        | RunMode::SummaryJson
        | RunMode::Ports
        | RunMode::PortsJson
        | RunMode::PortsJsonl
        | RunMode::ProcsJsonl
        | RunMode::Json => run_one_shot(&cfg, &mut scanner, clock, color_tier, &tokens),
        RunMode::Jsonl { interval_ms, count } => run_jsonl(
            &mut scanner,
            clock,
            interval_ms,
            count,
            cfg.view.show_threads,
        ),
        RunMode::Interactive => {
            let sig_proc = match open_dir_cap("/proc") {
                Ok(fd) => fd,
                Err(e) => {
                    let _ = writeln!(io::stderr().lock(), "gauge: failed to open /proc: {e}");
                    return exit_from_code(EXIT_FAILURE);
                }
            };
            let pidfds = RustixPidfds::from_caps(sig_proc, open_dir_cap("/sys/fs/cgroup").ok());
            let mut state = GaugeState::new(scanner.user_hz(), startup_env.active_grove, cfg.view);
            if let Some(q) = cfg.initial_filter {
                state.ui.filter_field = collet_tui::LineField::from_text(&q);
            }
            run_interactive(state, &mut scanner, clock, &pidfds, tokens, color_tier)
        }
        RunMode::Help(_) | RunMode::Version | RunMode::Signal(_) => Ok(()),
    };

    match result {
        Ok(()) => exit_from_code(EXIT_OK),
        Err(e) => {
            let _ = writeln!(io::stderr().lock(), "gauge: {e}");
            exit_from_code(EXIT_FAILURE)
        }
    }
}
