//! Declarative argument parsers for all `stride` CLI subcommands backed by `collet-cli`
//! (RFC-0004 §6, RFC-0011).

use std::path::PathBuf;

use collet_cli::{ColorChoice, ParseAction, Parsed, STRIDE_SPEC, UsageError, parse, stride_flags};
use collet_index::{
    HistoryScopeWire, PickInputMode, PromptStyle, parse_col_list, parse_emit_cols,
    parse_show_fields,
};
use collet_term::PaletteId;

use crate::cmd_theme::ThemeCmd;

#[derive(Debug, Clone, Default)]
pub struct PromptStyleArgs {
    pub compact: bool,
    pub style: Option<PromptStyle>,
    pub stamp_label: Option<String>,
    pub clock_hhmm: Option<String>,
}

/// Prompt rendering options (`12` fields <= 12).
#[derive(Debug, Clone)]
pub struct PromptArgs {
    pub status: i32,
    pub duration_ms: u64,
    pub jobs: u16,
    pub cwd_override: Option<PathBuf>,
    pub cols_override: Option<u16>,
    pub vi_normal: bool,
    pub style: PromptStyleArgs,
    pub palette: Option<PaletteId>,
    pub color: ColorChoice,
    pub no_color: bool,
    pub stat_budget_us: u64,
    pub json: bool,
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
            style: PromptStyleArgs::default(),
            palette: None,
            color: ColorChoice::Auto,
            no_color: false,
            stat_budget_us: 800,
            json: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct HookArgs {
    pub prompt: PromptArgs,
    pub cmd: Option<String>,
    pub session_id: u64,
    pub max_events: u64,
}

/// History/search options (`12` fields <= 12).
#[derive(Debug, Clone)]
pub struct HistoryArgs {
    pub query: String,
    pub scope: HistoryScopeWire,
    pub exit_zero_only: bool,
    pub session_id: Option<u64>,
    pub limit: usize,
    pub inline: bool,
    pub height: u16,
    pub json: bool,
    pub jsonl: bool,
    pub palette: Option<PaletteId>,
    pub color: ColorChoice,
    pub no_color: bool,
}

#[derive(Debug, Clone)]
pub enum JumpCmd {
    Add {
        path: PathBuf,
    },
    Query {
        terms: Vec<String>,
        json: bool,
    },
    List {
        limit: usize,
        json: bool,
    },
    Interactive {
        query: String,
        height: u16,
        palette: Option<PaletteId>,
        color: ColorChoice,
        no_color: bool,
    },
}

#[derive(Debug, Clone)]
pub enum ImportSource {
    BashHistory(PathBuf),
    AtuinSqlite(PathBuf),
}

#[derive(Debug, Clone)]
pub struct InitArgs {
    pub with_z: bool,
    pub verbs: bool,
    pub cd_cmd: Option<String>,
}

/// Record-preserving input/output configuration for `stride pick` (`3` fields <= 12).
#[derive(Debug, Clone, Default)]
pub struct PickRecordArgs {
    pub mode: PickInputMode,
    pub read0: bool,
    pub print0: bool,
}

/// Generic fuzzy stdin picker options (`10` fields <= 12).
#[derive(Debug, Clone)]
pub struct PickArgs {
    pub multi: bool,
    pub json: bool,
    pub query: String,
    pub height: u16,
    pub filter_only: bool,
    pub select_one: bool,
    pub record: PickRecordArgs,
    pub palette: Option<PaletteId>,
    pub color: ColorChoice,
    pub no_color: bool,
}

#[derive(Debug, Clone)]
pub struct CompleteArgs {
    pub line: Option<String>,
    pub cursor: Option<usize>,
    pub limit: usize,
    pub json: bool,
}

#[derive(Debug, Clone)]
pub struct DoctorArgs {
    pub json: bool,
    pub palette: Option<PaletteId>,
    pub color: ColorChoice,
    pub no_color: bool,
}

/// Resolved top-level `stride` CLI command (`13` variants <= 16).
#[derive(Debug, Clone)]
pub enum StrideCmd {
    Help(Vec<&'static str>),
    Version,
    Prompt(PromptArgs),
    Hook(HookArgs),
    Record(HookArgs),
    History(HistoryArgs),
    Jump(JumpCmd),
    Pick(PickArgs),
    Complete(CompleteArgs),
    Theme(ThemeCmd),
    Doctor(DoctorArgs),
    Import(ImportSource),
    Init(InitArgs),
}

pub fn parse_palette(name: &str) -> Option<PaletteId> {
    PaletteId::from_name(name)
}

pub fn parse_scope(name: &str) -> Option<HistoryScopeWire> {
    match name {
        "global" | "all" => Some(HistoryScopeWire::Global),
        "cwd" | "dir" => Some(HistoryScopeWire::Cwd),
        "repo" | "git" => Some(HistoryScopeWire::Repo),
        "session" => Some(HistoryScopeWire::Session),
        _ => None,
    }
}

/// Parse top-level `stride` arguments (`argv[1..]`) via `collet-cli`.
pub fn parse_stride_args(args: &[String]) -> Result<StrideCmd, UsageError> {
    if args.is_empty() {
        return Ok(StrideCmd::Help(Vec::new()));
    }
    let parsed = match parse(&STRIDE_SPEC, args)? {
        ParseAction::Help(path) => return Ok(StrideCmd::Help(path)),
        ParseAction::Version => return Ok(StrideCmd::Version),
        ParseAction::Run(p) => p,
    };
    match parsed.subcommand() {
        None => Ok(StrideCmd::Help(Vec::new())),
        Some("prompt") => Ok(StrideCmd::Prompt(build_prompt(&parsed)?)),
        Some("hook") => Ok(StrideCmd::Hook(build_hook(&parsed)?)),
        Some("record") => Ok(StrideCmd::Record(build_hook(&parsed)?)),
        Some("history" | "search") => Ok(StrideCmd::History(build_history(&parsed)?)),
        Some("jump") => Ok(StrideCmd::Jump(build_jump(&parsed)?)),
        Some("pick") => Ok(StrideCmd::Pick(build_pick(&parsed)?)),
        Some("complete") => Ok(StrideCmd::Complete(build_complete(&parsed))),
        Some("theme") => Ok(StrideCmd::Theme(build_theme(&parsed)?)),
        Some("doctor") => Ok(StrideCmd::Doctor(build_doctor(&parsed))),
        Some("import") => Ok(StrideCmd::Import(build_import(&parsed)?)),
        Some("init") => Ok(StrideCmd::Init(build_init(&parsed)?)),
        Some(other) => Err(UsageError::with_hint(
            "stride",
            format!("unknown command '{other}'"),
            "see 'stride --help'.",
        )),
    }
}

fn color_choice(parsed: &Parsed) -> ColorChoice {
    parsed
        .value(stride_flags::COLOR)
        .and_then(ColorChoice::from_name)
        .unwrap_or(ColorChoice::Auto)
}

fn flag_palette(parsed: &Parsed) -> Option<PaletteId> {
    parsed.value(stride_flags::THEME).and_then(parse_palette)
}

fn build_prompt(parsed: &Parsed) -> Result<PromptArgs, UsageError> {
    let mut cfg = PromptArgs::default();
    if let Some(s) = parsed.i32_val(stride_flags::STATUS) {
        cfg.status = s;
    }
    if let Some(d) = parsed.u64_val(stride_flags::DURATION_MS) {
        cfg.duration_ms = d;
    }
    if let Some(j) = parsed.u16_val(stride_flags::JOBS) {
        cfg.jobs = j;
    }
    if let Some(cwd) = parsed.value(stride_flags::CWD) {
        cfg.cwd_override = Some(PathBuf::from(cwd));
    }
    cfg.cols_override = parsed.u16_val(stride_flags::COLS);
    cfg.vi_normal = parsed.has(stride_flags::VI_NORMAL);
    cfg.style.compact = parsed.has(stride_flags::COMPACT);
    if let Some(name) = parsed.value(stride_flags::STYLE) {
        cfg.style.style = Some(PromptStyle::from_name(name).ok_or_else(|| {
            UsageError::new(
                "stride",
                format!("invalid value '{name}' for '--style' (expected kiln|hairline)"),
            )
        })?);
    }
    cfg.style.stamp_label = parsed.value(stride_flags::STAMP).map(str::to_string);
    cfg.style.clock_hhmm = parsed.value(stride_flags::CLOCK).map(str::to_string);
    if let Some(b) = parsed.u64_val(stride_flags::GIT_BUDGET_US) {
        cfg.stat_budget_us = b;
    }
    cfg.json = parsed.has(stride_flags::JSON);
    cfg.palette = flag_palette(parsed);
    cfg.color = color_choice(parsed);
    cfg.no_color = parsed.has(stride_flags::NO_COLOR);
    Ok(cfg)
}

fn build_hook(parsed: &Parsed) -> Result<HookArgs, UsageError> {
    let prompt = build_prompt(parsed)?;
    Ok(HookArgs {
        prompt,
        cmd: parsed.value(stride_flags::CMD).map(str::to_string),
        session_id: parsed.u64_val(stride_flags::SESSION).unwrap_or(0),
        max_events: parsed
            .u64_val(stride_flags::MAX_EVENTS)
            .unwrap_or(crate::wal::DEFAULT_MAX_EVENTS),
    })
}

fn build_history(parsed: &Parsed) -> Result<HistoryArgs, UsageError> {
    let mut query = parsed.value(stride_flags::QUERY).unwrap_or("").to_string();
    for pos in parsed.positionals() {
        if !query.is_empty() {
            query.push(' ');
        }
        query.push_str(pos);
    }
    let scope = match parsed.value(stride_flags::SCOPE) {
        Some(s) => parse_scope(s).ok_or_else(|| {
            UsageError::new(
                "stride",
                format!("invalid value '{s}' for '--scope' (expected global|cwd|repo|session)"),
            )
        })?,
        None => HistoryScopeWire::Global,
    };
    Ok(HistoryArgs {
        query,
        scope,
        exit_zero_only: parsed.has(stride_flags::EXIT_ZERO),
        session_id: parsed.u64_val(stride_flags::SESSION),
        limit: parsed.usize_val(stride_flags::LIMIT).unwrap_or(50),
        inline: parsed.has(stride_flags::INLINE),
        // Header, ten results, hairline, detail row and key rail.
        height: parsed.u16_val(stride_flags::HEIGHT).unwrap_or(14),
        json: parsed.has(stride_flags::JSON),
        jsonl: parsed.has(stride_flags::JSONL),
        palette: flag_palette(parsed),
        color: color_choice(parsed),
        no_color: parsed.has(stride_flags::NO_COLOR),
    })
}

fn build_jump(parsed: &Parsed) -> Result<JumpCmd, UsageError> {
    let sub = parsed.subcommand_path().get(1).copied().unwrap_or("list");
    match sub {
        "add" => {
            let p = parsed.positionals().first().ok_or_else(|| {
                UsageError::with_hint(
                    "stride",
                    "missing required argument '<DIR>' for 'stride jump add'",
                    "see 'stride jump add --help'.",
                )
            })?;
            Ok(JumpCmd::Add {
                path: PathBuf::from(p),
            })
        }
        "query" => Ok(JumpCmd::Query {
            terms: parsed.positionals().to_vec(),
            json: parsed.has(stride_flags::JSON),
        }),
        "list" => Ok(JumpCmd::List {
            limit: parsed.usize_val(stride_flags::LIMIT).unwrap_or(50),
            json: parsed.has(stride_flags::JSON),
        }),
        "interactive" => {
            let mut query = parsed.value(stride_flags::QUERY).unwrap_or("").to_string();
            for pos in parsed.positionals() {
                if !query.is_empty() {
                    query.push(' ');
                }
                query.push_str(pos);
            }
            Ok(JumpCmd::Interactive {
                query,
                height: parsed.u16_val(stride_flags::HEIGHT).unwrap_or(10),
                palette: flag_palette(parsed),
                color: color_choice(parsed),
                no_color: parsed.has(stride_flags::NO_COLOR),
            })
        }
        other => Err(UsageError::with_hint(
            "stride",
            format!("unknown command '{other}'"),
            "see 'stride jump --help'.",
        )),
    }
}

fn pick_usage_err(msg: &str) -> UsageError {
    UsageError::with_hint("stride", msg, "see 'stride pick --help'.")
}

fn build_pick_mode(parsed: &Parsed) -> Result<PickInputMode, UsageError> {
    let is_jsonl = parsed.has(stride_flags::JSONL);
    let delim_opt = parsed.value(stride_flags::DELIMITER);
    let show_opt = parsed.value(stride_flags::SHOW);
    let emit_opt = parsed.value(stride_flags::EMIT);

    if is_jsonl && delim_opt.is_some() {
        return Err(pick_usage_err("--jsonl and --delimiter cannot be combined"));
    }
    if is_jsonl {
        if emit_opt.is_some() {
            return Err(pick_usage_err(
                "--emit is only valid with --delimiter (JSONL always preserves full records)",
            ));
        }
        let show_fields = show_opt.map_or_else(Vec::new, parse_show_fields);
        return Ok(PickInputMode::Jsonl { show_fields });
    }
    if let Some(delimiter) = delim_opt {
        let show_cols = show_opt
            .map(|s| parse_col_list(s).map_err(|e| UsageError::new("stride", e)))
            .transpose()?
            .unwrap_or_default();
        let emit_cols = emit_opt
            .map(|s| parse_emit_cols(s).map_err(|e| UsageError::new("stride", e)))
            .transpose()?
            .flatten();
        return Ok(PickInputMode::Delimited {
            delimiter: delimiter.to_string(),
            show_cols,
            emit_cols,
        });
    }
    if emit_opt.is_some() || show_opt.is_some() {
        return Err(pick_usage_err(
            "--show and --emit require either --jsonl or --delimiter <STR>",
        ));
    }
    Ok(PickInputMode::Lines)
}

fn build_pick(parsed: &Parsed) -> Result<PickArgs, UsageError> {
    let mode = build_pick_mode(parsed)?;
    let mut query = parsed
        .value(stride_flags::QUERY)
        .or_else(|| parsed.value(stride_flags::FILTER))
        .unwrap_or("")
        .to_string();
    for pos in parsed.positionals() {
        if !query.is_empty() {
            query.push(' ');
        }
        query.push_str(pos);
    }
    Ok(PickArgs {
        multi: parsed.has(stride_flags::MULTI),
        json: parsed.has(stride_flags::JSON),
        query,
        height: parsed.u16_val(stride_flags::HEIGHT).unwrap_or(10),
        filter_only: parsed.has(stride_flags::FILTER),
        select_one: parsed.has(stride_flags::SELECT_ONE),
        record: PickRecordArgs {
            mode,
            read0: parsed.has(stride_flags::READ0),
            print0: parsed.has(stride_flags::PRINT0),
        },
        palette: flag_palette(parsed),
        color: color_choice(parsed),
        no_color: parsed.has(stride_flags::NO_COLOR),
    })
}

fn build_complete(parsed: &Parsed) -> CompleteArgs {
    CompleteArgs {
        line: parsed.value(stride_flags::LINE).map(str::to_string),
        cursor: parsed.usize_val(stride_flags::CURSOR),
        limit: parsed.usize_val(stride_flags::LIMIT).unwrap_or(50),
        json: parsed.has(stride_flags::JSON),
    }
}

fn resolve_theme_palette(parsed: &Parsed) -> Result<Option<PaletteId>, UsageError> {
    if let Some(p) = flag_palette(parsed) {
        return Ok(Some(p));
    }
    if let Some(pos) = parsed.positionals().first() {
        let p = parse_palette(pos).ok_or_else(|| {
            UsageError::new(
                "stride",
                format!(
                    "invalid value '{pos}' for '[PALETTE]' (expected {})",
                    collet_cli::PALETTE_HELP_LIST
                ),
            )
        })?;
        return Ok(Some(p));
    }
    Ok(None)
}

fn build_theme(parsed: &Parsed) -> Result<ThemeCmd, UsageError> {
    let sub = parsed.subcommand_path().get(1).copied().unwrap_or("list");
    let dir = parsed.value(stride_flags::DIR).map(PathBuf::from);
    let json = parsed.has(stride_flags::JSON);
    match sub {
        "env" => Ok(ThemeCmd::Env {
            palette: resolve_theme_palette(parsed)?,
            config_dir: dir,
        }),
        "apply" => Ok(ThemeCmd::Apply {
            palette: resolve_theme_palette(parsed)?,
            dir,
            dry_run: parsed.has(stride_flags::DRY_RUN),
        }),
        "adopt" => Ok(ThemeCmd::Adopt {
            palette: resolve_theme_palette(parsed)?,
            dir,
            write: parsed.has(stride_flags::WRITE),
        }),
        "osc" => Ok(ThemeCmd::Osc {
            palette: resolve_theme_palette(parsed)?,
        }),
        "check" => Ok(ThemeCmd::Check {
            palette: resolve_theme_palette(parsed)?,
            json,
        }),
        "list" => Ok(ThemeCmd::List { json }),
        other => Err(UsageError::with_hint(
            "stride",
            format!("unknown command '{other}'"),
            "see 'stride theme --help'.",
        )),
    }
}

fn build_doctor(parsed: &Parsed) -> DoctorArgs {
    DoctorArgs {
        json: parsed.has(stride_flags::JSON),
        palette: flag_palette(parsed),
        color: color_choice(parsed),
        no_color: parsed.has(stride_flags::NO_COLOR),
    }
}

fn build_import(parsed: &Parsed) -> Result<ImportSource, UsageError> {
    match (
        parsed.value(stride_flags::BASH),
        parsed.value(stride_flags::ATUIN),
    ) {
        (Some(p), None) => Ok(ImportSource::BashHistory(PathBuf::from(p))),
        (None, Some(p)) => Ok(ImportSource::AtuinSqlite(PathBuf::from(p))),
        (Some(_), Some(_)) => Err(UsageError::with_hint(
            "stride",
            "--bash and --atuin cannot be combined",
            "see 'stride import --help'.",
        )),
        (None, None) => Err(UsageError::with_hint(
            "stride",
            "missing import source (expected --bash <FILE> or --atuin <DB>)",
            "see 'stride import --help'.",
        )),
    }
}

fn build_init(parsed: &Parsed) -> Result<InitArgs, UsageError> {
    let shell = parsed.positionals().first().map_or("", String::as_str);
    if shell != "bash" {
        return Err(UsageError::with_hint(
            "stride",
            format!("invalid value '{shell}' for '<SHELL>' (expected bash)"),
            "see 'stride init --help'.",
        ));
    }
    Ok(InitArgs {
        with_z: parsed.has(stride_flags::WITH_Z),
        verbs: parsed.has(stride_flags::VERBS),
        cd_cmd: parsed.value(stride_flags::CMD).map(str::to_string),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn stride_spec_is_valid_and_subcommand_help_works() {
        assert_eq!(collet_cli::check_spec(&STRIDE_SPEC), Ok(()));

        assert!(matches!(
            parse_stride_args(&args(&["pick", "--help"])),
            Ok(StrideCmd::Help(ref p)) if p == &["pick"]
        ));
        assert!(matches!(
            parse_stride_args(&args(&["help", "search"])),
            Ok(StrideCmd::Help(ref p)) if p == &["search"]
        ));
        assert!(matches!(
            parse_stride_args(&args(&["jump", "query", "-h"])),
            Ok(StrideCmd::Help(ref p)) if p == &["jump", "query"]
        ));
        assert!(matches!(
            parse_stride_args(&args(&["theme", "--help"])),
            Ok(StrideCmd::Help(ref p)) if p == &["theme"]
        ));
        assert!(matches!(
            parse_stride_args(&args(&["prompt", "--palette", "copper"])),
            Ok(StrideCmd::Prompt(ref p)) if p.palette == Some(PaletteId::StropCopper)
        ));
        assert!(matches!(
            parse_stride_args(&args(&["prompt", "--theme", "alder-olive"])),
            Ok(StrideCmd::Prompt(ref p)) if p.palette == Some(PaletteId::AlderOlive)
        ));
    }
}
