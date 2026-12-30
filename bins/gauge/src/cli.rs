//! Zero-dependency CLI argument parser for `gauge` (RFC-0002 §3.4, Issue #26).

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    Interactive,
    Summary,
    SummaryJson,
    Ports,
    PortsJson,
    Signal(SignalCliArgs),
    Json,
    Jsonl {
        interval_ms: u64,
        count: Option<u64>,
    },
    Help,
    Version,
}

/// Parsed CLI configuration (`7` fields, within budget).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliConfig {
    pub mode: RunMode,
    pub sample_ms: Option<u64>,
    pub verbose: bool,
    pub theme: Option<String>,
    pub no_color: bool,
    pub view: ViewConfig,
    pub initial_filter: Option<String>,
}

/// CLI usage text printed by `--help` / `-h`.
pub const HELP_TEXT: &str = "\
gauge — Linux & WSL2 process, cgroups v2, PSI, ports & grove observatory

USAGE:
  gauge [OPTIONS]
  gauge --ports [--json]
  gauge signal --pid <PID> --start-ticks <TICKS> [--sig TERM|KILL|INT|HUP|STOP|CONT] [--json]
  gauge signal --stdin-jsonl [--sig TERM] [--json]

MODES:
  (default)             Interactive AltScreen TUI on /dev/tty (auto --json if stdout is piped)
  --summary             One-shot 6-line terminal health summary (default --sample-ms 25)
  --ports               One-shot listening TCP / bound UDP port table with owning ProcessRef
  --json                Emit deterministic gauge.snapshot.v1 (or gauge.summary.v1 / gauge.ports.v1)
  --jsonl               Stream newline-delimited gauge.snapshot.v1 JSON envelopes
  signal                Deliver a 3-step pidfd-verified signal to (pid, start_ticks) target(s)

OPTIONS:
  --sample-ms <MS>      CPU delta sample window in ms (default: 25 for --summary, 100 for --json; 0 disables wait)
  -i, --interval-ms <N> Interval in ms for --jsonl or interactive sampling (default: 1000)
  -n, --count <N>       Maximum frames to emit in --jsonl mode
  --filter <QUERY>      Pre-fill live process filter
  --grove <NAME>        Filter processes to a specific grove name
  --tree                Start in F5 parent-child tree view
  --group-by-grove      Start in G group-by-grove rollup view
  --sort <COL>          Sort column: cpu | mem | io | pid | time | grove
  --threads             Show user-space threads (TIDs)
  --theme <NAME>        Theme: collet-dark | collet-light | alder-dark | alder-light | strop | ansi
  --no-color            Disable ANSI color output
  --verbose             Show unavailable optional telemetry notes in --summary
  -h, --help            Print this help text
  -V, --version         Print version
";

fn parse_sort_col(val: &str) -> Result<SortColumn, String> {
    match val {
        "cpu" => Ok(SortColumn::Cpu),
        "mem" => Ok(SortColumn::Mem),
        "io" => Ok(SortColumn::Io),
        "pid" => Ok(SortColumn::Pid),
        "time" => Ok(SortColumn::Time),
        "grove" => Ok(SortColumn::Grove),
        other => Err(format!("invalid --sort column '{other}'")),
    }
}

fn next_val(args: &[String], idx: &mut usize, flag: &str) -> Result<String, String> {
    *idx += 1;
    args.get(*idx)
        .cloned()
        .ok_or_else(|| format!("missing value for {flag}"))
}

fn parse_u64_arg(args: &[String], idx: &mut usize, flag: &str) -> Result<u64, String> {
    let raw = next_val(args, idx, flag)?;
    raw.parse::<u64>()
        .map_err(|_| format!("invalid integer '{raw}' for {flag}"))
}

fn parse_signal_subcommand(args: &[String]) -> Result<CliConfig, String> {
    let mut cfg = SignalCliArgs {
        pid: None,
        start_ticks: None,
        signal: SignalKind::Term,
        stdin_jsonl: false,
        json: false,
    };
    let mut idx: usize = 0;
    while let Some(arg) = args.get(idx).map(String::as_str) {
        match arg {
            "-h" | "--help" => return Ok(quick_mode(RunMode::Help)),
            "--stdin-jsonl" => cfg.stdin_jsonl = true,
            "--json" => cfg.json = true,
            "--pid" => {
                let v = parse_u64_arg(args, &mut idx, arg)?;
                cfg.pid = Some(u32::try_from(v).map_err(|_| format!("invalid --pid '{v}'"))?);
            }
            "--start-ticks" => cfg.start_ticks = Some(parse_u64_arg(args, &mut idx, arg)?),
            "--sig" | "-s" => {
                let name = next_val(args, &mut idx, arg)?;
                cfg.signal = SignalKind::from_name(&name)
                    .ok_or_else(|| format!("unknown signal '{name}'"))?;
            }
            other => return Err(format!("unknown signal argument '{other}'")),
        }
        idx += 1;
    }
    if !cfg.stdin_jsonl && (cfg.pid.is_none() || cfg.start_ticks.is_none()) {
        return Err("gauge signal requires --pid <P> --start-ticks <T> or --stdin-jsonl".into());
    }
    if cfg.stdin_jsonl && (cfg.pid.is_some() || cfg.start_ticks.is_some()) {
        return Err("--stdin-jsonl cannot be combined with --pid / --start-ticks".into());
    }
    Ok(quick_mode(RunMode::Signal(cfg)))
}

#[derive(Default)]
struct RawFlags {
    summary: bool,
    ports: bool,
    json: bool,
    jsonl: bool,
    interval_ms: Option<u64>,
    count: Option<u64>,
    sample_ms: Option<u64>,
    verbose: bool,
    theme: Option<String>,
    no_color: bool,
    initial_filter: Option<String>,
}

fn resolve_mode(raw: &RawFlags, stdout_is_tty: bool) -> Result<RunMode, String> {
    if raw.jsonl && (raw.summary || raw.ports || raw.json) {
        return Err("--jsonl cannot be combined with --summary, --ports, or --json".into());
    }
    if raw.summary && raw.ports {
        return Err("--summary and --ports cannot be combined".into());
    }
    if raw.jsonl {
        return Ok(RunMode::Jsonl {
            interval_ms: raw.interval_ms.unwrap_or(1000).max(10),
            count: raw.count,
        });
    }
    if raw.ports && raw.json {
        return Ok(RunMode::PortsJson);
    }
    if raw.ports {
        return Ok(RunMode::Ports);
    }
    if raw.summary && raw.json {
        return Ok(RunMode::SummaryJson);
    }
    if raw.summary {
        return Ok(RunMode::Summary);
    }
    if raw.json || !stdout_is_tty {
        return Ok(RunMode::Json);
    }
    Ok(RunMode::Interactive)
}

/// Parse CLI arguments (excluding `argv[0]`) into a validated [`CliConfig`].
pub fn parse_args(args: &[String], stdout_is_tty: bool) -> Result<CliConfig, String> {
    if args.first().map(String::as_str) == Some("signal") {
        return parse_signal_subcommand(args.get(1..).unwrap_or(&[]));
    }

    let mut raw = RawFlags::default();
    let mut view = ViewConfig::default();
    let mut idx: usize = 0;

    while let Some(arg) = args.get(idx).map(String::as_str) {
        match arg {
            "-h" | "--help" => return Ok(quick_mode(RunMode::Help)),
            "-V" | "--version" => return Ok(quick_mode(RunMode::Version)),
            "--summary" => raw.summary = true,
            "--ports" => raw.ports = true,
            "--json" => raw.json = true,
            "--jsonl" => raw.jsonl = true,
            "--verbose" => raw.verbose = true,
            "--no-color" => raw.no_color = true,
            "--tree" => view.tab = GaugeTab::Tree,
            "--group-by-grove" => view.tab = GaugeTab::Groups,
            "--threads" => view.show_threads = true,
            "--sample-ms" => raw.sample_ms = Some(parse_u64_arg(args, &mut idx, arg)?),
            "-i" | "--interval-ms" => {
                let ms = parse_u64_arg(args, &mut idx, arg)?;
                raw.interval_ms = Some(ms);
                view.sample_interval_ms = ms.clamp(100, 60_000);
            }
            "-n" | "--count" => raw.count = Some(parse_u64_arg(args, &mut idx, arg)?),
            "--filter" => raw.initial_filter = Some(next_val(args, &mut idx, arg)?),
            "--grove" => {
                let g = next_val(args, &mut idx, arg)?;
                view.grove_filter = Some(GroupKey::Grove(g));
            }
            "--sort" => {
                let col = parse_sort_col(&next_val(args, &mut idx, arg)?)?;
                view.sort_col = col;
                view.sort_desc = !matches!(col, SortColumn::Pid | SortColumn::Grove);
            }
            "--theme" => raw.theme = Some(next_val(args, &mut idx, arg)?),
            other => return Err(format!("unknown argument '{other}' (try --help)")),
        }
        idx += 1;
    }

    let mode = resolve_mode(&raw, stdout_is_tty)?;
    Ok(CliConfig {
        mode,
        sample_ms: raw.sample_ms,
        verbose: raw.verbose,
        theme: raw.theme,
        no_color: raw.no_color,
        view,
        initial_filter: raw.initial_filter,
    })
}

fn quick_mode(mode: RunMode) -> CliConfig {
    CliConfig {
        mode,
        sample_ms: None,
        verbose: false,
        theme: None,
        no_color: false,
        view: ViewConfig::default(),
        initial_filter: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piped_stdout_defaults_to_json_and_explicit_flags_parse() {
        let piped = parse_args(&[], false).expect("piped default");
        assert_eq!(piped.mode, RunMode::Json);

        let tty = parse_args(&[], true).expect("tty default");
        assert_eq!(tty.mode, RunMode::Interactive);

        let ports = parse_args(&["--ports".into(), "--json".into()], true).expect("ports json");
        assert_eq!(ports.mode, RunMode::PortsJson);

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
    }
}
