//! Interactive non-alt-screen `SurfaceMode::InlineDrawer` runner over `/dev/tty`
//! for `Ctrl-R` history, `zi` jump, and `stride pick` (RFC-0004 §2.2, Issues #20 & #25).

use collet_index::{
    DrawerAction, DrawerCandidate, DrawerKind, DrawerState, HistoryScopeWire, eval_query,
    format_duration_ms, render_drawer_grid,
};
use collet_term::{ColorTier, SemanticTokens};
use collet_tty::TtyGuard;
use collet_tui::{CellGrid, InputEvent, KeyDecoder, SurfaceMode, ViewportHeight, diff_frames};

use crate::fs_atomic::format_relative_age;
use crate::git_probe::monotonic_us;
use crate::wal::{HistoryQueryParams, StrideStore};

/// Result of running the interactive inline drawer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawerOutcome {
    pub selected: Vec<DrawerCandidate>,
    pub execute_now: bool,
    pub cancelled: bool,
    pub final_query: String,
}

/// Terminal rendering options for the inline drawer.
#[derive(Debug, Clone, Copy)]
pub struct DrawerRenderOpts {
    pub height: u16,
    pub tier: ColorTier,
    pub tokens: SemanticTokens,
}

/// Context for interactive `Ctrl-R` history drawer queries.
#[derive(Debug, Clone)]
pub struct HistoryDrawerCtx {
    pub initial_query: String,
    pub scope: HistoryScopeWire,
    pub exit_zero_only: bool,
    pub cwd: String,
    pub repo_root: String,
    pub grove_id: String,
    pub session_id: Option<u64>,
    pub now_ms: u64,
}

/// Run the 10-row `SurfaceMode::InlineDrawer` for `Ctrl-R` history over `/dev/tty`.
pub fn run_history_drawer(
    store: &StrideStore,
    ctx: &HistoryDrawerCtx,
    opts: DrawerRenderOpts,
) -> Result<DrawerOutcome, String> {
    let mut state = DrawerState::new(DrawerKind::History, &ctx.initial_query);
    state.scope = ctx.scope;
    state.exit_zero_only = ctx.exit_zero_only;
    refilter_history(store, ctx, &mut state)?;
    run_drawer_loop(&mut state, opts, &mut |st| refilter_history(store, ctx, st))
}

/// Run the `SurfaceMode::InlineDrawer` for `zi` directory jump over `/dev/tty`.
pub fn run_jump_drawer(
    store: &mut StrideStore,
    initial_query: &str,
    now_ms: u64,
    opts: DrawerRenderOpts,
) -> Result<DrawerOutcome, String> {
    let mut state = DrawerState::new(DrawerKind::Jump, initial_query);
    refilter_jump(store, now_ms, &mut state)?;
    run_drawer_loop(&mut state, opts, &mut |st| refilter_jump(store, now_ms, st))
}

/// Run the `SurfaceMode::InlineDrawer` for `stride pick` over `/dev/tty`.
pub fn run_pick_drawer(
    lines: &[String],
    initial_query: &str,
    multi: bool,
    opts: DrawerRenderOpts,
) -> Result<DrawerOutcome, String> {
    let mut state = DrawerState::new(DrawerKind::Pick { multi }, initial_query);
    refilter_pick(lines, &mut state);
    run_drawer_loop(&mut state, opts, &mut |st| {
        refilter_pick(lines, st);
        Ok(())
    })
}

/// Pure fuzzy filter for `stride pick` (used interactively and in `--filter` mode).
pub fn refilter_pick(lines: &[String], state: &mut DrawerState) {
    let t0 = monotonic_us();
    let mut ranked: Vec<DrawerCandidate> = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let Some(m) = eval_query(&state.query, line) else {
            continue;
        };
        ranked.push(DrawerCandidate {
            id: u64::try_from(idx).unwrap_or(0),
            label: line.clone(),
            meta: String::new(),
            score: m.score,
            positions: m
                .positions
                .into_iter()
                .filter_map(|p| u16::try_from(p).ok())
                .collect(),
        });
    }
    ranked.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
    let elapsed_us = monotonic_us().saturating_sub(t0);
    state.set_items(ranked, lines.len(), elapsed_us);
}

fn refilter_history(
    store: &StrideStore,
    ctx: &HistoryDrawerCtx,
    state: &mut DrawerState,
) -> Result<(), String> {
    let (report, rows) = store.query_history(&HistoryQueryParams {
        query: &state.query,
        scope: state.scope,
        exit_zero_only: state.exit_zero_only,
        cwd: &ctx.cwd,
        repo_root: &ctx.repo_root,
        grove_id: &ctx.grove_id,
        session_id: ctx.session_id,
        now_ms: ctx.now_ms,
        limit: 200,
    })?;
    let candidates: Vec<DrawerCandidate> = rows
        .into_iter()
        .map(|r| {
            let age = format_relative_age(ctx.now_ms, r.wire.last_seen_unix_ms);
            let dur = format_duration_ms(r.wire.last_duration_ms);
            let status_tag = if r.wire.last_exit_code == 0 {
                "ok".to_string()
            } else {
                format!("!{}", r.wire.last_exit_code)
            };
            let meta = if dur.is_empty() {
                format!("{status_tag} {age}")
            } else {
                format!("{status_tag} {dur} {age}")
            };
            DrawerCandidate {
                id: r.wire.cmd_id,
                label: r.wire.cmd_text,
                meta,
                score: u32::try_from(r.wire.rank_score.min(u64::from(u32::MAX))).unwrap_or(0),
                positions: r.positions,
            }
        })
        .collect();
    let total = usize::try_from(report.total_matched).unwrap_or(candidates.len());
    state.set_items(candidates, total, report.elapsed_us);
    Ok(())
}

fn refilter_jump(
    store: &mut StrideStore,
    now_ms: u64,
    state: &mut DrawerState,
) -> Result<(), String> {
    let t0 = monotonic_us();
    let terms: Vec<String> = state.query.split_whitespace().map(str::to_string).collect();
    let report = store.query_directories(&terms, now_ms, 200, false)?;
    let candidates: Vec<DrawerCandidate> = report
        .items
        .into_iter()
        .enumerate()
        .map(|(i, item)| {
            let age = format_relative_age(now_ms, item.last_seen_unix_ms);
            let positions = eval_query(&state.query, &item.dir_path).map_or_else(Vec::new, |m| {
                m.positions
                    .into_iter()
                    .filter_map(|p| u16::try_from(p).ok())
                    .collect()
            });
            DrawerCandidate {
                id: u64::try_from(i.saturating_add(1)).unwrap_or(0),
                label: item.dir_path,
                meta: format!("{}x {age}", item.visit_count),
                score: u32::try_from(item.rank_score.min(u64::from(u32::MAX))).unwrap_or(0),
                positions,
            }
        })
        .collect();
    let total = usize::try_from(report.total_matched).unwrap_or(candidates.len());
    let elapsed_us = monotonic_us().saturating_sub(t0);
    state.set_items(candidates, total, elapsed_us);
    Ok(())
}

fn run_drawer_loop(
    state: &mut DrawerState,
    opts: DrawerRenderOpts,
    refilter: &mut dyn FnMut(&mut DrawerState) -> Result<(), String>,
) -> Result<DrawerOutcome, String> {
    let height = ViewportHeight::clamped(opts.height.clamp(4, 24));
    let mode = SurfaceMode::InlineDrawer { height };
    let mut guard = TtyGuard::open_dev_tty(mode)
        .map_err(|e| format!("open /dev/tty inline drawer failed: {e}"))?;

    let mut decoder = KeyDecoder::new();
    let mut prev_grid: Option<CellGrid> = None;
    let mut frame_buf = Vec::with_capacity(4096);
    let mut read_buf = [0u8; 256];

    let loop_res = drive_drawer_events(
        &mut guard,
        mode,
        state,
        opts,
        refilter,
        &mut decoder,
        &mut prev_grid,
        &mut frame_buf,
        &mut read_buf,
    );
    let finish_res = guard
        .finish()
        .map_err(|e| format!("tty restore failed: {e}"));
    let outcome = loop_res?;
    finish_res?;
    Ok(outcome)
}

#[allow(clippy::too_many_arguments)]
fn drive_drawer_events(
    guard: &mut TtyGuard,
    mode: SurfaceMode,
    state: &mut DrawerState,
    opts: DrawerRenderOpts,
    refilter: &mut dyn FnMut(&mut DrawerState) -> Result<(), String>,
    decoder: &mut KeyDecoder,
    prev_grid: &mut Option<CellGrid>,
    frame_buf: &mut Vec<u8>,
    read_buf: &mut [u8; 256],
) -> Result<DrawerOutcome, String> {
    let mut geom = guard.size().map_err(|e| format!("tty size failed: {e}"))?;
    let drawer_rows = opts.height.clamp(4, 24).min(geom.rows.max(4));
    flush_drawer_frame(
        guard,
        mode,
        state,
        geom.cols,
        drawer_rows,
        opts,
        prev_grid,
        frame_buf,
    )?;

    loop {
        let poll = guard
            .poll(None, 50)
            .map_err(|e| format!("tty poll failed: {e}"))?;
        let mut dirty = false;
        if poll.resized
            && let Ok(next) = guard.size()
        {
            geom = next;
            *prev_grid = None;
            dirty = true;
        }
        if poll.tty_readable {
            let n = guard
                .read_bytes(read_buf)
                .map_err(|e| format!("tty read failed: {e}"))?;
            if n == 0 {
                return Ok(DrawerOutcome {
                    selected: Vec::new(),
                    execute_now: false,
                    cancelled: true,
                    final_query: state.query.clone(),
                });
            }
            let slice = read_buf.get(..n).unwrap_or(b"");
            let events = decoder.feed(slice);
            let vis = usize::from(drawer_rows.saturating_sub(2)).max(1);
            if let Some(outcome) = apply_drawer_events(&events, state, vis, refilter)? {
                return Ok(outcome);
            }
            dirty = true;
        } else if let Some(esc) = decoder.flush_pending() {
            let vis = usize::from(drawer_rows.saturating_sub(2)).max(1);
            if let Some(outcome) = apply_drawer_events(&[esc], state, vis, refilter)? {
                return Ok(outcome);
            }
            dirty = true;
        }
        if dirty {
            let rows_now = opts.height.clamp(4, 24).min(geom.rows.max(4));
            flush_drawer_frame(
                guard, mode, state, geom.cols, rows_now, opts, prev_grid, frame_buf,
            )?;
        }
    }
}

fn apply_drawer_events(
    events: &[InputEvent],
    state: &mut DrawerState,
    visible_rows: usize,
    refilter: &mut dyn FnMut(&mut DrawerState) -> Result<(), String>,
) -> Result<Option<DrawerOutcome>, String> {
    for ev in events {
        let action = match ev {
            InputEvent::Key { code, mods } => state.handle_key(*code, *mods, visible_rows),
            InputEvent::Paste(text) => {
                for ch in text.chars() {
                    if !ch.is_control() {
                        state.query.push(ch);
                    }
                }
                DrawerAction::Refilter
            }
            _ => DrawerAction::Continue,
        };
        match action {
            DrawerAction::Continue => {}
            DrawerAction::Refilter => refilter(state)?,
            DrawerAction::Cancel => {
                return Ok(Some(DrawerOutcome {
                    selected: Vec::new(),
                    execute_now: false,
                    cancelled: true,
                    final_query: state.query.clone(),
                }));
            }
            DrawerAction::Accept {
                indices,
                execute_now,
            } => {
                let mut selected = Vec::with_capacity(indices.len());
                for idx in indices {
                    if let Some(item) = state.items.get(idx) {
                        selected.push(item.clone());
                    }
                }
                return Ok(Some(DrawerOutcome {
                    selected,
                    execute_now,
                    cancelled: false,
                    final_query: state.query.clone(),
                }));
            }
        }
    }
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
fn flush_drawer_frame(
    guard: &mut TtyGuard,
    mode: SurfaceMode,
    state: &DrawerState,
    cols: u16,
    rows: u16,
    opts: DrawerRenderOpts,
    prev_grid: &mut Option<CellGrid>,
    frame_buf: &mut Vec<u8>,
) -> Result<(), String> {
    let (grid, cursor) = render_drawer_grid(state, cols, rows, &opts.tokens);
    frame_buf.clear();
    diff_frames(
        prev_grid.as_ref(),
        &grid,
        mode,
        opts.tier,
        cursor,
        frame_buf,
    );
    guard
        .flush_frame(frame_buf)
        .map_err(|e| format!("tty flush failed: {e}"))?;
    *prev_grid = Some(grid);
    Ok(())
}
