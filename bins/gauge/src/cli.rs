//! Declarative CLI argument parser for `gauge` backed by `collet-cli` (RFC-0002 §3.4, RFC-0011).

use collet_cli::{ColorChoice, GAUGE_SPEC, ParseAction, Parsed, UsageError, gauge_flags, parse};
use collet_proc::{GaugeTab, GroupKey, SignalKind, SortColumn, ViewConfig};

/// Parsed arguments for `gauge signal` race-free `pidfd` subcommand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignalCliArgs {
    pub pid: Option<u32>,
    pub start_ticks: Option<u64>,
    pub signal: SignalKind,
    pub stdin_jsonl: bool,
    pub json: bool,
}

/// Top-level execution mode selected by CLI flags and TTY detection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunMode {
    Interactive,
    Summary,
    SummaryJson,
    Ports,
    PortsJson,
    PortsJsonl,
    ProcsJsonl,
    Signal(SignalCliArgs),
    Json,
    Jsonl {
        interval_ms: u64,
        count: Option<u64>,
    },
    Help(Vec<&'static str>),
    Version,
}

/// Parsed CLI configuration (`8` fields <= 12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliConfig {
    pub mode: RunMode,
    pub sample_ms: Option<u64>,
    pub verbose: bool,
    pub theme: Option<String>,
    pub color: ColorChoice,
    pub no_color: bool,
    pub view: ViewConfig,
    pub initial_filter: Option<String>,
}

fn parse_sort_col(val: &str) -> Result<SortColumn, UsageError> {
    match val {
        "cpu" => Ok(SortColumn::Cpu),
        "mem" => Ok(SortColumn::Mem),
        "io" => Ok(SortColumn::Io),
        "pid" => Ok(SortColumn::Pid),
        "time" => Ok(SortColumn::Time),
        "grove" => Ok(SortColumn::Grove),
        other => Err(UsageError::new(
            "gauge",
            format!("invalid value '{other}' for '--sort' (expected cpu|mem|io|pid|time|grove)"),
        )),
    }
}

fn build_signal_config(parsed: &Parsed) -> Result<CliConfig, UsageError> {
    let pid = parsed.u32_val(gauge_flags::SIG_PID);
    let start_ticks = parsed.u64_val(gauge_flags::SIG_START_TICKS);
    let stdin_jsonl = parsed.has(gauge_flags::SIG_STDIN_JSONL);
    let json = parsed.has(gauge_flags::JSON);
    let signal = match parsed.value(gauge_flags::SIG_NAME) {
        Some(name) => SignalKind::from_name(name).ok_or_else(|| {
            UsageError::new(
                "gauge",
                format!(
                    "invalid value '{name}' for '--sig' (expected TERM|KILL|INT|HUP|STOP|CONT|USR1|USR2)"
                ),
            )
        })?,
        None => SignalKind::Term,
    };
    if !stdin_jsonl && (pid.is_none() || start_ticks.is_none()) {
        return Err(UsageError::with_hint(
            "gauge",
            "gauge signal requires --pid <P> --start-ticks <T> or --stdin-jsonl",
            "see 'gauge signal --help'.",
        ));
    }
    if stdin_jsonl && (pid.is_some() || start_ticks.is_some()) {
        return Err(UsageError::with_hint(
            "gauge",
            "--stdin-jsonl cannot be combined with --pid or --start-ticks",
            "see 'gauge signal --help'.",
        ));
    }
    let mut cfg = quick_mode(RunMode::Signal(SignalCliArgs {
        pid,
        start_ticks,
        signal,
        stdin_jsonl,
        json,
    }));
    apply_global_style(parsed, &mut cfg);
    Ok(cfg)
}

fn resolve_mode(parsed: &Parsed, stdout_is_tty: bool) -> Result<RunMode, UsageError> {
    let summary = parsed.has(gauge_flags::SUMMARY);
    let ports = parsed.has(gauge_flags::PORTS);
    let procs = parsed.has(gauge_flags::PROCS);
    let json = parsed.has(gauge_flags::JSON);
    let jsonl = parsed.has(gauge_flags::JSONL);

    if jsonl && (summary || json) {
        return Err(UsageError::with_hint(
            "gauge",
            "--jsonl cannot be combined with --summary or --json",
            "see 'gauge --help'.",
        ));
    }
    let mode_count = u8::from(summary) + u8::from(ports) + u8::from(procs);
    if mode_count > 1 {
        return Err(UsageError::with_hint(
            "gauge",
            "--summary, --ports, and --procs cannot be combined",
            "see 'gauge --help'.",
        ));
    }
    if ports && jsonl {
        return Ok(RunMode::PortsJsonl);
    }
    if procs && jsonl {
        return Ok(RunMode::ProcsJsonl);
    }
    if jsonl {
        return Ok(RunMode::Jsonl {
            interval_ms: parsed
                .u64_val(gauge_flags::INTERVAL_MS)
                .unwrap_or(1000)
                .max(10),
            count: parsed.u64_val(gauge_flags::COUNT),
        });
    }
    if ports && json {
        return Ok(RunMode::PortsJson);
    }
    if ports {
        return Ok(RunMode::Ports);
    }
    if summary && json {
        return Ok(RunMode::SummaryJson);
    }
    if summary {
        return Ok(RunMode::Summary);
    }
    if procs || json || !stdout_is_tty {
        return Ok(RunMode::Json);
    }
    Ok(RunMode::Interactive)
}

fn apply_global_style(parsed: &Parsed, cfg: &mut CliConfig) {
    cfg.theme = parsed.value(gauge_flags::THEME).map(str::to_string);
    cfg.no_color = parsed.has(gauge_flags::NO_COLOR);
    cfg.color = parsed
        .value(gauge_flags::COLOR)
        .and_then(ColorChoice::from_name)
        .unwrap_or(ColorChoice::Auto);
}

/// Parse CLI arguments (excluding `argv[0]`) into a validated [`CliConfig`].
pub fn parse_args(args: &[String], stdout_is_tty: bool) -> Result<CliConfig, UsageError> {
    let parsed = match parse(&GAUGE_SPEC, args)? {
        ParseAction::Help(path) => return Ok(quick_mode(RunMode::Help(path))),
        ParseAction::Version => return Ok(quick_mode(RunMode::Version)),
        ParseAction::Run(p) => p,
    };
    if parsed.subcommand() == Some("signal") {
        return build_signal_config(&parsed);
    }

    let mut view = ViewConfig::default();
    if parsed.has(gauge_flags::TREE) {
        view.tab = GaugeTab::Tree;
    }
    if parsed.has(gauge_flags::GROUP_BY_GROVE) {
        view.tab = GaugeTab::Groups;
    }
    if parsed.has(gauge_flags::THREADS) {
        view.show_threads = true;
    }
    if let Some(ms) = parsed.u64_val(gauge_flags::INTERVAL_MS) {
        view.sample_interval_ms = ms.clamp(100, 60_000);
    }
    if let Some(g) = parsed.value(gauge_flags::GROVE) {
        view.grove_filter = Some(GroupKey::Grove(g.to_string()));
    }
    if let Some(col_name) = parsed.value(gauge_flags::SORT) {
        let col = parse_sort_col(col_name)?;
        view.sort_col = col;
        view.sort_desc = !matches!(col, SortColumn::Pid | SortColumn::Grove);
    }

    let mode = resolve_mode(&parsed, stdout_is_tty)?;
    let mut cfg = CliConfig {
        mode,
        sample_ms: parsed.u64_val(gauge_flags::SAMPLE_MS),
        verbose: parsed.has(gauge_flags::VERBOSE),
        theme: None,
        color: ColorChoice::Auto,
        no_color: false,
        view,
        initial_filter: parsed.value(gauge_flags::FILTER).map(str::to_string),
    };
    apply_global_style(&parsed, &mut cfg);
    Ok(cfg)
}

fn quick_mode(mode: RunMode) -> CliConfig {
    CliConfig {
        mode,
        sample_ms: None,
        verbose: false,
        theme: None,
        color: ColorChoice::Auto,
        no_color: false,
        view: ViewConfig::default(),
        initial_filter: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gauge_spec_is_valid_and_all_modes_parse_cleanly() {
        assert_eq!(collet_cli::check_spec(&GAUGE_SPEC), Ok(()));

        let piped = parse_args(&[], false).expect("piped default");
        assert_eq!(piped.mode, RunMode::Json);

        let tty = parse_args(&[], true).expect("tty default");
        assert_eq!(tty.mode, RunMode::Interactive);

        let ports = parse_args(&["--ports".into(), "--json".into()], true).expect("ports json");
        assert_eq!(ports.mode, RunMode::PortsJson);

        let ports_jl =
            parse_args(&["--ports".into(), "--jsonl".into()], false).expect("ports jsonl");
        assert_eq!(ports_jl.mode, RunMode::PortsJsonl);

        let procs_jl =
            parse_args(&["--procs".into(), "--jsonl".into()], false).expect("procs jsonl");
        assert_eq!(procs_jl.mode, RunMode::ProcsJsonl);

        let sig = parse_args(
            &[
                "signal".into(),
                "--pid".into(),
                "1234".into(),
                "--start-ticks".into(),
                "99999".into(),
                "--sig".into(),
                "KILL".into(),
            ],
            false,
        )
        .expect("signal cli");
        assert_eq!(
            sig.mode,
            RunMode::Signal(SignalCliArgs {
                pid: Some(1234),
                start_ticks: Some(99999),
                signal: SignalKind::Kill,
                stdin_jsonl: false,
                json: false,
            })
        );

        let batch = parse_args(&["signal".into(), "--stdin-jsonl".into()], false).expect("batch");
        assert!(matches!(
            batch.mode,
            RunMode::Signal(SignalCliArgs {
                stdin_jsonl: true,
                ..
            })
        ));

        let help = parse_args(&["signal".into(), "--help".into()], true).expect("signal help");
        assert_eq!(help.mode, RunMode::Help(vec!["signal"]));
    }
}
