//! Argument parsers for all `stride` CLI subcommands (RFC-0004 §6, Issue #20).

use std::path::PathBuf;

use collet_index::{HistoryScopeWire, PromptStyle};
use collet_term::PaletteId;

#[derive(Debug, Clone, Default)]
pub struct PromptStyleArgs {
    pub compact: bool,
    pub style: Option<PromptStyle>,
    pub stamp_label: Option<String>,
    pub clock_hhmm: Option<String>,
}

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
}

#[derive(Debug, Clone)]
pub enum JumpCmd {
    Add { path: PathBuf },
    Query { terms: Vec<String>, json: bool },
    List { limit: usize, json: bool },
    Interactive { query: String, height: u16 },
}

#[derive(Debug, Clone)]
pub enum ImportSource {
    BashHistory(PathBuf),
    AtuinSqlite(PathBuf),
}

#[derive(Debug, Clone)]
pub struct InitArgs {
    pub with_z: bool,
    pub cd_cmd: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PickArgs {
    pub multi: bool,
    pub json: bool,
    pub query: String,
    pub height: u16,
    pub filter_only: bool,
    pub select_one: bool,
}

#[derive(Debug, Clone)]
pub struct CompleteArgs {
    pub line: Option<String>,
    pub cursor: Option<usize>,
    pub limit: usize,
    pub json: bool,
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

pub fn next_val<'a>(args: &'a [String], idx: usize, flag: &str) -> Result<&'a str, String> {
    args.get(idx)
        .map(String::as_str)
        .ok_or_else(|| format!("missing value for {flag}"))
}

pub fn parse_prompt_args(args: &[String]) -> Result<PromptArgs, String> {
    let mut cfg = PromptArgs::default();
    let mut i: usize = 0;
    while i < args.len() {
        let flag = args.get(i).map_or("", String::as_str);
        i = parse_one_prompt_flag(&mut cfg, args, i, flag)?;
        i = i.saturating_add(1);
    }
    Ok(cfg)
}

fn parse_one_prompt_flag(
    cfg: &mut PromptArgs,
    args: &[String],
    mut i: usize,
    flag: &str,
) -> Result<usize, String> {
    match flag {
        "--json" => cfg.json = true,
        "--vi-normal" => cfg.vi_normal = true,
        "--compact" => cfg.style.compact = true,
        "--style" => {
            i = i.saturating_add(1);
            let name = next_val(args, i, flag)?;
            cfg.style.style = Some(
                PromptStyle::from_name(name)
                    .ok_or_else(|| format!("unknown prompt style: {name}"))?,
            );
        }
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
            cfg.style.stamp_label = Some(next_val(args, i, flag)?.to_string());
        }
        "--clock" => {
            i = i.saturating_add(1);
            cfg.style.clock_hhmm = Some(next_val(args, i, flag)?.to_string());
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
    Ok(i)
}

pub fn parse_hook_args(args: &[String]) -> Result<HookArgs, String> {
    let mut prompt = PromptArgs::default();
    let mut cmd: Option<String> = None;
    let mut session_id: u64 = 0;
    let mut max_events: u64 = crate::wal::DEFAULT_MAX_EVENTS;
    let mut i: usize = 0;
    while i < args.len() {
        let flag = args.get(i).map_or("", String::as_str);
        match flag {
            "--cmd" => {
                i = i.saturating_add(1);
                cmd = Some(next_val(args, i, flag)?.to_string());
            }
            "--session" => {
                i = i.saturating_add(1);
                session_id = next_val(args, i, flag)?
                    .parse::<u64>()
                    .map_err(|_| "invalid --session integer".to_string())?;
            }
            "--max-events" => {
                i = i.saturating_add(1);
                max_events = next_val(args, i, flag)?
                    .parse::<u64>()
                    .map_err(|_| "invalid --max-events integer".to_string())?;
            }
            _ => {
                i = parse_one_prompt_flag(&mut prompt, args, i, flag)?;
            }
        }
        i = i.saturating_add(1);
    }
    Ok(HookArgs {
        prompt,
        cmd,
        session_id,
        max_events,
    })
}

pub fn parse_history_args(args: &[String]) -> Result<HistoryArgs, String> {
    let mut cfg = HistoryArgs {
        query: String::new(),
        scope: HistoryScopeWire::Global,
        exit_zero_only: false,
        session_id: None,
        limit: 50,
        inline: false,
        height: 10,
        json: false,
        jsonl: false,
    };
    let mut i: usize = 0;
    while i < args.len() {
        let flag = args.get(i).map_or("", String::as_str);
        i = parse_one_history_flag(&mut cfg, args, i, flag)?;
        i = i.saturating_add(1);
    }
    Ok(cfg)
}

fn parse_one_history_flag(
    cfg: &mut HistoryArgs,
    args: &[String],
    mut i: usize,
    flag: &str,
) -> Result<usize, String> {
    match flag {
        "--json" => cfg.json = true,
        "--jsonl" => cfg.jsonl = true,
        "--inline" => cfg.inline = true,
        "--exit-zero" => cfg.exit_zero_only = true,
        "--query" | "-q" => {
            i = i.saturating_add(1);
            cfg.query = next_val(args, i, flag)?.to_string();
        }
        "--scope" => {
            i = i.saturating_add(1);
            let s = next_val(args, i, flag)?;
            cfg.scope = parse_scope(s).ok_or_else(|| format!("unknown scope: {s}"))?;
        }
        "--session" => {
            i = i.saturating_add(1);
            cfg.session_id = Some(
                next_val(args, i, flag)?
                    .parse::<u64>()
                    .map_err(|_| "invalid --session integer".to_string())?,
            );
        }
        "--limit" | "-n" => {
            i = i.saturating_add(1);
            cfg.limit = next_val(args, i, flag)?
                .parse::<usize>()
                .map_err(|_| "invalid --limit integer".to_string())?;
        }
        "--height" => {
            i = i.saturating_add(1);
            cfg.height = next_val(args, i, flag)?
                .parse::<u16>()
                .map_err(|_| "invalid --height integer".to_string())?;
        }
        other if !other.starts_with('-') => {
            if !cfg.query.is_empty() {
                cfg.query.push(' ');
            }
            cfg.query.push_str(other);
        }
        other => return Err(format!("unknown history/search option: {other}")),
    }
    Ok(i)
}

pub fn parse_jump_args(args: &[String]) -> Result<JumpCmd, String> {
    let sub = args.first().map_or("list", String::as_str);
    let rest = args.get(1..).unwrap_or(&[]);
    match sub {
        "add" => {
            let p = rest
                .first()
                .ok_or_else(|| "jump add requires a directory path".to_string())?;
            Ok(JumpCmd::Add {
                path: PathBuf::from(p),
            })
        }
        "query" => parse_jump_query(rest),
        "list" => parse_jump_list(rest),
        "interactive" => parse_jump_interactive(rest),
        other => Err(format!("unknown jump subcommand: {other}")),
    }
}

fn parse_jump_query(args: &[String]) -> Result<JumpCmd, String> {
    let mut terms = Vec::new();
    let mut json = false;
    for arg in args {
        if arg == "--json" {
            json = true;
        } else {
            terms.push(arg.clone());
        }
    }
    Ok(JumpCmd::Query { terms, json })
}

fn parse_jump_list(args: &[String]) -> Result<JumpCmd, String> {
    let mut limit: usize = 50;
    let mut json = false;
    let mut i: usize = 0;
    while i < args.len() {
        let flag = args.get(i).map_or("", String::as_str);
        match flag {
            "--json" => json = true,
            "--limit" | "-n" => {
                i = i.saturating_add(1);
                limit = next_val(args, i, flag)?
                    .parse::<usize>()
                    .map_err(|_| "invalid --limit integer".to_string())?;
            }
            other => return Err(format!("unknown jump list option: {other}")),
        }
        i = i.saturating_add(1);
    }
    Ok(JumpCmd::List { limit, json })
}

fn parse_jump_interactive(args: &[String]) -> Result<JumpCmd, String> {
    let mut query = String::new();
    let mut height: u16 = 10;
    let mut i: usize = 0;
    while i < args.len() {
        let flag = args.get(i).map_or("", String::as_str);
        match flag {
            "--query" | "-q" => {
                i = i.saturating_add(1);
                query = next_val(args, i, flag)?.to_string();
            }
            "--height" => {
                i = i.saturating_add(1);
                height = next_val(args, i, flag)?
                    .parse::<u16>()
                    .map_err(|_| "invalid --height integer".to_string())?;
            }
            other if !other.starts_with('-') => {
                if !query.is_empty() {
                    query.push(' ');
                }
                query.push_str(other);
            }
            other => return Err(format!("unknown jump interactive option: {other}")),
        }
        i = i.saturating_add(1);
    }
    Ok(JumpCmd::Interactive { query, height })
}

pub fn parse_import_args(args: &[String]) -> Result<ImportSource, String> {
    let flag = args.first().map_or("", String::as_str);
    let val = next_val(args, 1, flag)?;
    match flag {
        "--bash" => Ok(ImportSource::BashHistory(PathBuf::from(val))),
        "--atuin" => Ok(ImportSource::AtuinSqlite(PathBuf::from(val))),
        other => Err(format!(
            "expected --bash <file> or --atuin <db>, got {other}"
        )),
    }
}

pub fn parse_init_args(args: &[String]) -> Result<InitArgs, String> {
    let shell = args.first().map_or("", String::as_str);
    if shell != "bash" {
        return Err(format!(
            "only 'stride init bash' is supported, got '{shell}'"
        ));
    }
    let mut with_z = false;
    let mut cd_cmd: Option<String> = None;
    let mut i: usize = 1;
    while i < args.len() {
        let flag = args.get(i).map_or("", String::as_str);
        match flag {
            "--with-z" => with_z = true,
            "--cmd" => {
                i = i.saturating_add(1);
                cd_cmd = Some(next_val(args, i, flag)?.to_string());
            }
            other => return Err(format!("unknown init bash option: {other}")),
        }
        i = i.saturating_add(1);
    }
    Ok(InitArgs { with_z, cd_cmd })
}

pub fn parse_pick_args(args: &[String]) -> Result<PickArgs, String> {
    let mut cfg = PickArgs {
        multi: false,
        json: false,
        query: String::new(),
        height: 10,
        filter_only: false,
        select_one: false,
    };
    let mut i: usize = 0;
    while i < args.len() {
        let flag = args.get(i).map_or("", String::as_str);
        match flag {
            "--multi" | "-m" => cfg.multi = true,
            "--json" => cfg.json = true,
            "--filter" => cfg.filter_only = true,
            "--select-1" | "-1" => cfg.select_one = true,
            "--query" | "-q" => {
                i = i.saturating_add(1);
                cfg.query = next_val(args, i, flag)?.to_string();
            }
            "--height" => {
                i = i.saturating_add(1);
                cfg.height = next_val(args, i, flag)?
                    .parse::<u16>()
                    .map_err(|_| "invalid --height integer".to_string())?;
            }
            other => return Err(format!("unknown pick option: {other}")),
        }
        i = i.saturating_add(1);
    }
    Ok(cfg)
}

pub fn parse_complete_args(args: &[String]) -> Result<CompleteArgs, String> {
    let mut cfg = CompleteArgs {
        line: None,
        cursor: None,
        limit: 50,
        json: false,
    };
    let mut i: usize = 0;
    while i < args.len() {
        let flag = args.get(i).map_or("", String::as_str);
        match flag {
            "--json" => cfg.json = true,
            "--line" => {
                i = i.saturating_add(1);
                cfg.line = Some(next_val(args, i, flag)?.to_string());
            }
            "--cursor" => {
                i = i.saturating_add(1);
                cfg.cursor = Some(
                    next_val(args, i, flag)?
                        .parse::<usize>()
                        .map_err(|_| "invalid --cursor integer".to_string())?,
                );
            }
            "--limit" | "-n" => {
                i = i.saturating_add(1);
                cfg.limit = next_val(args, i, flag)?
                    .parse::<usize>()
                    .map_err(|_| "invalid --limit integer".to_string())?;
            }
            _ => {}
        }
        i = i.saturating_add(1);
    }
    Ok(cfg)
}
