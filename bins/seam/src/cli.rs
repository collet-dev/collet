//! CLI argument parser and invocation mode resolver for `seam` (RFC-0003 §7.3).

use collet_diff::{ContextRadius, ViewMode, WhitespaceMode};

/// Concise `--help` reference text.
pub const HELP_TEXT: &str = "\
seam — Native Rust git diff reviewer & streaming terminal pager

USAGE:
  seam [OPTIONS] [TARGET...]
  seam --staged [-- PATH...]
  seam <FILE_A> <FILE_B>
  seam <FILE>
  <cmd> | seam

OPTIONS:
  -s, --split                 Start in Split diff layout (default when width >= 80)
  -u, --unified               Start in Unified diff layout
      --staged, --cached      Diff .git/index against HEAD (in-process, 0 forks)
  -U, --unified-context <N>   Context lines around hunks [default: 3]
  -w, --ignore-all-space      Ignore all ASCII whitespace differences
      --ignore-cr             Ignore trailing CR line-ending differences
  -F, --quit-if-one-screen    Print directly without AltScreen if output fits 1 screen
      --no-sidebar            Start with Changed Files sidebar hidden
      --theme <PALETTE>       collet-dark | collet-light | alder-dark | alder-light | strop-copper | ansi
      --no-color              Disable ANSI color output
      --json[=compact|full]   Emit deterministic seam.diff.v1 JSON envelope and exit
      --jsonl                 Stream deterministic seam.file_diff.v1 JSONL and exit
      --inline                Render directly to stdout without AltScreen / /dev/tty
      --paging=<never|auto|always> Control pager mode (--paging=never == --inline)
      --hex                   Force O(1) 16-byte Hex inspector view
      --exit-code             Exit 1 when differences exist, 0 when clean
      --pick-hunk             Mark hunks (Space) and emit clean unified patch (Y/Enter) to stdout
      --locate                Print path:line:col to stdout on Enter for zero-fork $EDITOR handoff
  -h, --help                  Show this help text
  -V, --version               Show version
";

/// Machine or inline output format selection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OutputMode {
    #[default]
    Interactive,
    Inline,
    JsonCompact,
    JsonFull,
    Jsonl,
}

/// Resolved CLI configuration (`12` fields <= 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliConfig {
    pub show_help: bool,
    pub show_version: bool,
    pub output_mode: OutputMode,
    pub initial_mode: ViewMode,
    pub staged: bool,
    pub context_radius: ContextRadius,
    pub whitespace: WhitespaceMode,
    pub quit_if_one_screen: bool,
    pub flags: CliFlags,
    pub theme: Option<String>,
    pub targets: Vec<String>,
    pub pathspecs: Vec<String>,
}

/// Auxiliary boolean CLI switches (`6` fields <= 12).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CliFlags {
    pub no_sidebar: bool,
    pub no_color: bool,
    pub exit_code: bool,
    pub pick_hunk: bool,
    pub hex: bool,
    pub locate: bool,
}

impl Default for CliConfig {
    fn default() -> Self {
        Self {
            show_help: false,
            show_version: false,
            output_mode: OutputMode::Interactive,
            initial_mode: ViewMode::Split,
            staged: false,
            context_radius: ContextRadius::DEFAULT,
            whitespace: WhitespaceMode::Exact,
            quit_if_one_screen: false,
            flags: CliFlags::default(),
            theme: None,
            targets: Vec::new(),
            pathspecs: Vec::new(),
        }
    }
}

/// Parse CLI arguments (`argv[1..]`) into [`CliConfig`].
pub fn parse_args(args: &[String]) -> Result<CliConfig, String> {
    let mut cfg = CliConfig::default();
    let mut i = 0usize;
    let mut after_dashdash = false;

    while let Some(arg) = args.get(i) {
        if after_dashdash {
            cfg.pathspecs.push(arg.clone());
            i = i.saturating_add(1);
            continue;
        }
        if arg == "--" {
            after_dashdash = true;
            i = i.saturating_add(1);
            continue;
        }
        if arg == "-" || !arg.starts_with('-') {
            cfg.targets.push(arg.clone());
            i = i.saturating_add(1);
            continue;
        }
        i = parse_option(args, i, &mut cfg)?;
    }
    Ok(cfg)
}

fn parse_option(args: &[String], i: usize, cfg: &mut CliConfig) -> Result<usize, String> {
    let arg = args.get(i).map(String::as_str).unwrap_or("");
    if let Some(next_i) = parse_flag_only(arg, i, cfg) {
        return Ok(next_i);
    }
    if let Some(val) = arg.strip_prefix("--json=") {
        cfg.output_mode = match val {
            "compact" => OutputMode::JsonCompact,
            "full" => OutputMode::JsonFull,
            other => {
                return Err(format!(
                    "invalid --json mode '{other}' (expected compact|full)"
                ));
            }
        };
        return Ok(i.saturating_add(1));
    }
    if let Some(val) = arg.strip_prefix("--paging=") {
        parse_paging_val(val, cfg)?;
        return Ok(i.saturating_add(1));
    }
    if let Some(val) = arg.strip_prefix("--theme=") {
        cfg.theme = Some(val.to_string());
        return Ok(i.saturating_add(1));
    }
    if let Some(val) = arg.strip_prefix("--unified-context=") {
        cfg.context_radius = parse_context_val(val)?;
        return Ok(i.saturating_add(1));
    }
    if let Some(val) = arg.strip_prefix("-U")
        && !val.is_empty()
    {
        cfg.context_radius = parse_context_val(val)?;
        return Ok(i.saturating_add(1));
    }
    parse_value_option(args, i, arg, cfg)
}

fn parse_flag_only(arg: &str, i: usize, cfg: &mut CliConfig) -> Option<usize> {
    match arg {
        "-h" | "--help" => cfg.show_help = true,
        "-V" | "--version" => cfg.show_version = true,
        "-s" | "--split" => cfg.initial_mode = ViewMode::Split,
        "-u" | "--unified" => cfg.initial_mode = ViewMode::Unified,
        "--staged" | "--cached" => cfg.staged = true,
        "-w" | "--ignore-all-space" => cfg.whitespace = WhitespaceMode::IgnoreAll,
        "--ignore-cr" => cfg.whitespace = WhitespaceMode::IgnoreCr,
        "-F" | "--quit-if-one-screen" => cfg.quit_if_one_screen = true,
        "--no-sidebar" => cfg.flags.no_sidebar = true,
        "--no-color" => cfg.flags.no_color = true,
        "--json" => cfg.output_mode = OutputMode::JsonCompact,
        "--jsonl" => cfg.output_mode = OutputMode::Jsonl,
        "--inline" => cfg.output_mode = OutputMode::Inline,
        "--hex" => cfg.flags.hex = true,
        "--locate" => cfg.flags.locate = true,
        "--exit-code" => cfg.flags.exit_code = true,
        "--pick-hunk" => cfg.flags.pick_hunk = true,
        _ => return None,
    }
    Some(i.saturating_add(1))
}

fn parse_value_option(
    args: &[String],
    i: usize,
    arg: &str,
    cfg: &mut CliConfig,
) -> Result<usize, String> {
    match arg {
        "-U" | "--unified-context" => {
            let val = args
                .get(i.saturating_add(1))
                .ok_or_else(|| format!("missing value for {arg}"))?;
            cfg.context_radius = parse_context_val(val)?;
            Ok(i.saturating_add(2))
        }
        "--theme" => {
            let val = args
                .get(i.saturating_add(1))
                .ok_or_else(|| "missing value for --theme".to_string())?;
            cfg.theme = Some(val.clone());
            Ok(i.saturating_add(2))
        }
        "--paging" => {
            let val = args
                .get(i.saturating_add(1))
                .ok_or_else(|| "missing value for --paging".to_string())?;
            parse_paging_val(val, cfg)?;
            Ok(i.saturating_add(2))
        }
        other => Err(format!("unrecognized option '{other}' (try --help)")),
    }
}

fn parse_paging_val(val: &str, cfg: &mut CliConfig) -> Result<(), String> {
    match val {
        "never" => cfg.output_mode = OutputMode::Inline,
        "auto" => cfg.quit_if_one_screen = true,
        "always" => cfg.output_mode = OutputMode::Interactive,
        other => {
            return Err(format!(
                "invalid --paging mode '{other}' (expected never|auto|always)"
            ));
        }
    }
    Ok(())
}

fn parse_context_val(val: &str) -> Result<ContextRadius, String> {
    let n = val
        .parse::<u16>()
        .map_err(|_| format!("invalid context line count '{val}'"))?;
    Ok(ContextRadius::clamped(n))
}
