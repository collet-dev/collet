//! Command execution handlers for `stride` subcommands (RFC-0004 §6, Issue #20).

use std::io::{self, Read, Write};

use collet_cli::ColorChoice;
use collet_index::{
    DrawerKind, DrawerState, PickItemWire, PickRecord, PickReportWire, PromptBudgetCols,
    PromptContextWire, PromptInputs, PromptLayout, PromptStyleOpts, PromptTelemetryWire,
    build_history_envelope, build_history_item_envelope, build_jump_envelope, build_pick_envelope,
    build_pick_records, build_prompt_envelope, emit_selected_records, fit_prompt,
    format_emitted_record, split_input_records,
};
use collet_schema::{EXIT_NEGATIVE, EXIT_OK, EXIT_SIGINT, to_canonical_json};
use collet_term::{ColorTier, PaletteId, SemanticTokens, TermCaps, TermEnv};
use rustix::fs::{Access, AtFlags, CWD, accessat};

use crate::cli_args::{
    CompleteArgs, HistoryArgs, HookArgs, ImportSource, JumpCmd, PickArgs, PromptArgs,
};
use crate::git_probe::{monotonic_us, probe_git_prompt};
use crate::tier2_fs::{Tier2Env, complete_line_tier2};
use crate::tty_drawer::{
    DrawerOutcome, DrawerRenderOpts, HistoryDrawerCtx, refilter_pick, run_history_drawer,
    run_jump_drawer, run_pick_drawer,
};
use crate::wal::{HistoryQueryParams, RecordInput, StrideStore};
use crate::wal_import::{import_atuin_sqlite, import_bash_history};
use crate::{StartupEnv, StrideClock};

pub fn resolve_theme(
    env_snap: &StartupEnv,
    palette_override: Option<PaletteId>,
    color: ColorChoice,
    no_color_flag: bool,
) -> (SemanticTokens, ColorTier) {
    let suppress_color = no_color_flag || env_snap.term.no_color;
    let term_env = TermEnv {
        is_tty: true,
        no_color: suppress_color,
        term: env_snap.term.term.as_deref(),
        colorterm: env_snap.term.colorterm.as_deref(),
        alder_theme: env_snap.term.theme_hint.as_deref(),
    };
    let caps = TermCaps::detect(&term_env);
    let palette_id = palette_override.unwrap_or(caps.preferred_palette);
    let tokens = SemanticTokens::for_palette(palette_id);
    let tier = color.resolve_tier(suppress_color, caps.color_tier);
    (tokens, tier)
}

pub fn run_prompt(
    env_snap: &StartupEnv,
    cfg: &PromptArgs,
    clock: StrideClock,
) -> Result<(), String> {
    let t0 = monotonic_us();
    let cwd_path = cfg.cwd_override.as_deref().unwrap_or(&env_snap.cwd);
    let cwd_writable = accessat(CWD, cwd_path, Access::WRITE_OK, AtFlags::empty()).is_ok();
    let git = probe_git_prompt(cwd_path, cfg.stat_budget_us, env_snap.host.cross_fs);
    let probe_elapsed_us = monotonic_us().saturating_sub(t0);

    let (tokens, tier) = resolve_theme(env_snap, cfg.palette, cfg.color, cfg.no_color);
    let context = PromptContextWire {
        gripsack_env: env_snap.host.gripsack_env.clone(),
        grove_id: env_snap.host.grove_id.clone(),
        container_runtime: env_snap.host.container_runtime.clone(),
        ssh_host: env_snap.host.ssh_host.clone(),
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
            layout: if cfg.style.compact {
                PromptLayout::Compact
            } else {
                PromptLayout::TwoLine
            },
            style: cfg.style.style.unwrap_or(env_snap.host.prompt_style),
            stamp_label: cfg
                .style
                .stamp_label
                .clone()
                .or_else(|| env_snap.host.prompt_stamp.clone()),
            min_duration_ms: 2_000,
            clock_hhmm: cfg.style.clock_hhmm.clone(),
        },
    };
    let budget = PromptBudgetCols::clamped(cfg.cols_override.unwrap_or(env_snap.host.cols));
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
        let text = to_canonical_json(&env_json).map_err(|e| e.to_string())?;
        writeln!(out, "{text}").map_err(|e| e.to_string())?;
    } else {
        out.write_all(rendered.rendered.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())
}

pub fn run_hook(
    env_snap: &StartupEnv,
    cfg: &HookArgs,
    clock: StrideClock,
    render_prompt: bool,
) -> Result<(), String> {
    let cwd_path = cfg.prompt.cwd_override.as_deref().unwrap_or(&env_snap.cwd);
    let cwd_str = cwd_path.to_string_lossy().into_owned();
    let now_ms = clock.now_unix_ms();
    let git = probe_git_prompt(cwd_path, cfg.prompt.stat_budget_us, env_snap.host.cross_fs);
    let repo_root = git.as_ref().map_or("", |g| g.repo_root.as_str());
    let grove_id = env_snap.host.grove_id.as_deref().unwrap_or("");

    if let Ok(mut store) = StrideStore::open(
        &env_snap.db_path,
        Some(env_snap.index_path.clone()),
        env_snap.pid,
    ) {
        let _ = store.touch_directory(&cwd_str, now_ms);
        if let Some(ref raw_cmd) = cfg.cmd
            && !raw_cmd.is_empty()
        {
            let _ = store.record_command(&RecordInput {
                raw_cmd,
                exit_code: cfg.prompt.status,
                duration_ms: cfg.prompt.duration_ms,
                cwd: &cwd_str,
                repo_root,
                grove_id,
                session_id: cfg.session_id,
                now_ms,
                env_skip: env_snap.stride_skip,
                max_events: cfg.max_events,
            });
        }
    }
    if render_prompt {
        run_prompt(env_snap, &cfg.prompt, clock)?;
    }
    Ok(())
}

pub fn run_history_or_search(
    env_snap: &StartupEnv,
    cfg: &HistoryArgs,
    clock: StrideClock,
) -> Result<i32, String> {
    let store = StrideStore::open(&env_snap.db_path, None, env_snap.pid)?;
    let now_ms = clock.now_unix_ms();
    let cwd_str = env_snap.cwd.to_string_lossy().into_owned();
    let git = probe_git_prompt(&env_snap.cwd, 800, env_snap.host.cross_fs);
    let repo_root = git.as_ref().map_or(String::new(), |g| g.repo_root.clone());
    let grove_id = env_snap.host.grove_id.clone().unwrap_or_default();

    if cfg.inline {
        let (tokens, tier) = resolve_theme(env_snap, cfg.palette, cfg.color, cfg.no_color);
        let ctx = HistoryDrawerCtx {
            initial_query: cfg.query.clone(),
            scope: cfg.scope,
            exit_zero_only: cfg.exit_zero_only,
            cwd: cwd_str,
            repo_root,
            grove_id,
            session_id: cfg.session_id,
            now_ms,
            home: env_snap.home_dir.clone(),
        };
        let outcome = run_history_drawer(
            &store,
            &ctx,
            DrawerRenderOpts {
                height: cfg.height,
                tier,
                tokens,
            },
        )?;
        if outcome.cancelled {
            return Ok(EXIT_SIGINT);
        }
        if let Some(first) = outcome.selected.first() {
            let mut out = io::stdout().lock();
            writeln!(out, "{}", first.label).map_err(|e| e.to_string())?;
        }
        return Ok(EXIT_OK);
    }

    let (report, _) = store.query_history(&HistoryQueryParams {
        query: &cfg.query,
        scope: cfg.scope,
        exit_zero_only: cfg.exit_zero_only,
        cwd: &cwd_str,
        repo_root: &repo_root,
        grove_id: &grove_id,
        session_id: cfg.session_id,
        now_ms,
        limit: cfg.limit,
    })?;

    let mut out = io::stdout().lock();
    if cfg.jsonl {
        for item in report.items {
            let env_line = build_history_item_envelope(item, now_ms);
            let line = to_canonical_json(&env_line).map_err(|e| e.to_string())?;
            writeln!(out, "{line}").map_err(|e| e.to_string())?;
        }
    } else if cfg.json {
        let env_json = build_history_envelope(report, now_ms);
        let text = to_canonical_json(&env_json).map_err(|e| e.to_string())?;
        writeln!(out, "{text}").map_err(|e| e.to_string())?;
    } else {
        for item in report.items {
            writeln!(out, "{}", item.cmd_text).map_err(|e| e.to_string())?;
        }
    }
    Ok(EXIT_OK)
}

pub fn run_jump(env_snap: &StartupEnv, cmd: &JumpCmd, clock: StrideClock) -> Result<i32, String> {
    let mut store = StrideStore::open(&env_snap.db_path, None, env_snap.pid)?;
    let now_ms = clock.now_unix_ms();
    match cmd {
        JumpCmd::Add { path } => {
            store.touch_directory(&path.to_string_lossy(), now_ms)?;
            Ok(EXIT_OK)
        }
        JumpCmd::Query { terms, json } => {
            let report = store.query_directories(terms, now_ms, 20, true)?;
            let mut out = io::stdout().lock();
            if *json {
                let env_json = build_jump_envelope(report, now_ms);
                let text = to_canonical_json(&env_json).map_err(|e| e.to_string())?;
                writeln!(out, "{text}").map_err(|e| e.to_string())?;
                return Ok(EXIT_OK);
            }
            if let Some(best) = report.items.first() {
                writeln!(out, "{}", best.dir_path).map_err(|e| e.to_string())?;
                Ok(EXIT_OK)
            } else {
                Ok(EXIT_NEGATIVE)
            }
        }
        JumpCmd::List { limit, json } => {
            let report = store.query_directories(&[], now_ms, *limit, false)?;
            let mut out = io::stdout().lock();
            if *json {
                let env_json = build_jump_envelope(report, now_ms);
                let text = to_canonical_json(&env_json).map_err(|e| e.to_string())?;
                writeln!(out, "{text}").map_err(|e| e.to_string())?;
            } else {
                for item in report.items {
                    writeln!(out, "{}\t{}", item.visit_count, item.dir_path)
                        .map_err(|e| e.to_string())?;
                }
            }
            Ok(EXIT_OK)
        }
        JumpCmd::Interactive {
            query,
            height,
            palette,
            color,
            no_color,
        } => {
            let (tokens, tier) = resolve_theme(env_snap, *palette, *color, *no_color);
            let outcome = run_jump_drawer(
                &mut store,
                query,
                now_ms,
                DrawerRenderOpts {
                    height: *height,
                    tier,
                    tokens,
                },
            )?;
            if outcome.cancelled {
                return Ok(EXIT_SIGINT);
            }
            if let Some(first) = outcome.selected.first() {
                let mut out = io::stdout().lock();
                writeln!(out, "{}", first.label).map_err(|e| e.to_string())?;
            }
            Ok(EXIT_OK)
        }
    }
}

pub fn run_import(
    env_snap: &StartupEnv,
    src: &ImportSource,
    clock: StrideClock,
) -> Result<(), String> {
    let mut store = StrideStore::open(
        &env_snap.db_path,
        Some(env_snap.index_path.clone()),
        env_snap.pid,
    )?;
    let now_ms = clock.now_unix_ms();
    let count = match src {
        ImportSource::BashHistory(path) => import_bash_history(&mut store, path, now_ms)?,
        ImportSource::AtuinSqlite(path) => import_atuin_sqlite(&mut store, path, now_ms)?,
    };
    let mut out = io::stdout().lock();
    writeln!(out, "imported {count} commands").map_err(|e| e.to_string())
}

const MAX_PICK_BYTES: u64 = 32 * 1024 * 1024;
const MAX_PICK_LINES: usize = 200_000;

/// Execute `stride pick [--multi] [--json] [--query Q]` (choice morphism `χ`, Issue #25 & #44).
pub fn run_pick(env_snap: &StartupEnv, cfg: &PickArgs, clock: StrideClock) -> Result<i32, String> {
    let raw_lines = read_pick_stdin(cfg.record.read0)?;
    let records = build_pick_records(raw_lines, &cfg.record.mode);
    let total_input = u32::try_from(records.len()).unwrap_or(u32::MAX);
    let now_ms = clock.now_unix_ms();

    let (outcome, user_cancelled) = if records.is_empty() {
        (
            DrawerOutcome {
                selected: Vec::new(),
                execute_now: false,
                cancelled: true,
                final_query: cfg.query.clone(),
            },
            false,
        )
    } else if cfg.filter_only {
        let mut st = DrawerState::new(DrawerKind::Pick { multi: cfg.multi }, &cfg.query);
        refilter_pick(&records, &mut st);
        let cancelled = st.items.is_empty();
        let final_query = st.query().to_string();
        (
            DrawerOutcome {
                selected: st.items,
                execute_now: false,
                cancelled,
                final_query,
            },
            false,
        )
    } else {
        let mut preview = DrawerState::new(DrawerKind::Pick { multi: cfg.multi }, &cfg.query);
        refilter_pick(&records, &mut preview);
        if cfg.select_one && preview.items.len() == 1 {
            let final_query = preview.query().to_string();
            (
                DrawerOutcome {
                    selected: preview.items,
                    execute_now: false,
                    cancelled: false,
                    final_query,
                },
                false,
            )
        } else {
            let (tokens, tier) = resolve_theme(env_snap, cfg.palette, cfg.color, cfg.no_color);
            let out = run_pick_drawer(
                &records,
                &cfg.query,
                cfg.multi,
                DrawerRenderOpts {
                    height: cfg.height,
                    tier,
                    tokens,
                },
            )?;
            let was_cancelled = out.cancelled;
            (out, was_cancelled)
        }
    };

    emit_pick_output(cfg, &records, total_input, &outcome, user_cancelled, now_ms)
}

fn read_pick_stdin(read0: bool) -> Result<Vec<String>, String> {
    let stdin = io::stdin();
    let mut limited = stdin.lock().take(MAX_PICK_BYTES);
    let mut buf = Vec::new();
    limited
        .read_to_end(&mut buf)
        .map_err(|e| format!("read stdin failed: {e}"))?;
    Ok(split_input_records(&buf, read0, MAX_PICK_LINES))
}

fn emit_pick_output(
    cfg: &PickArgs,
    records: &[PickRecord],
    total_input: u32,
    outcome: &DrawerOutcome,
    user_cancelled: bool,
    now_ms: u64,
) -> Result<i32, String> {
    let mut out = io::stdout().lock();
    if cfg.json {
        let selected: Vec<PickItemWire> = outcome
            .selected
            .iter()
            .map(|c| {
                let idx = usize::try_from(c.id).unwrap_or(usize::MAX);
                let line = records.get(idx).map_or_else(
                    || c.label.clone(),
                    |r| format_emitted_record(&r.raw, &cfg.record.mode),
                );
                PickItemWire {
                    index: u32::try_from(c.id).unwrap_or(0),
                    score: c.score,
                    line,
                }
            })
            .collect();
        let report = PickReportWire {
            query: outcome.final_query.clone(),
            multi: cfg.multi,
            total_input,
            cancelled: outcome.cancelled,
            selected,
        };
        let env_json = build_pick_envelope(report, now_ms);
        let text = to_canonical_json(&env_json).map_err(|e| e.to_string())?;
        writeln!(out, "{text}").map_err(|e| e.to_string())?;
    } else if !outcome.cancelled {
        let chosen: Vec<usize> = outcome
            .selected
            .iter()
            .filter_map(|c| usize::try_from(c.id).ok())
            .collect();
        let emitted = emit_selected_records(records, &cfg.record.mode, &chosen);
        let term = if cfg.record.print0 { "\0" } else { "\n" };
        for item in emitted {
            write!(out, "{item}{term}").map_err(|e| e.to_string())?;
        }
    }
    if user_cancelled {
        Ok(EXIT_SIGINT)
    } else if outcome.cancelled {
        Ok(EXIT_NEGATIVE)
    } else {
        Ok(EXIT_OK)
    }
}

/// Execute `stride complete` (Tier 2 native Rust completions for Stage A `complete -C` and tests).
pub fn run_complete(env_snap: &StartupEnv, cfg: &CompleteArgs) -> Result<i32, String> {
    let line = cfg
        .line
        .as_deref()
        .or(env_snap.complete.comp_line.as_deref())
        .unwrap_or("");
    let cursor = cfg
        .cursor
        .or(env_snap.complete.comp_point)
        .unwrap_or(line.len());
    let env_t2 = Tier2Env {
        cwd: &env_snap.cwd,
        home_dir: &env_snap.home_dir,
        path_env: &env_snap.complete.path_env,
        env_var_names: &env_snap.complete.env_var_names,
        specs_dir: &env_snap.complete.specs_dir,
        cross_fs: env_snap.host.cross_fs,
        path_budget_us: 25_000,
    };
    let (_ctx, items) = complete_line_tier2(line, cursor, &env_t2, cfg.limit);
    let mut out = io::stdout().lock();
    if cfg.json {
        let mut pairs = Vec::with_capacity(items.len());
        for item in &items {
            pairs.push((&item.insert, &item.display, &item.desc, item.score));
        }
        let text = to_canonical_json(&pairs).map_err(|e| e.to_string())?;
        writeln!(out, "{text}").map_err(|e| e.to_string())?;
    } else {
        for item in items {
            writeln!(out, "{}", item.insert).map_err(|e| e.to_string())?;
        }
    }
    Ok(EXIT_OK)
}
