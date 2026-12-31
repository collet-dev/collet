//! Interactive non-alt-screen `SurfaceMode::InlineDrawer` runner over `/dev/tty`
//! for `Ctrl-R` history, `zi` jump, and `stride pick` (RFC-0004 §2.2, Issues #20 & #25).

use collet_index::{
    DrawerAction, DrawerCandidate, DrawerKind, DrawerState, HistoryScopeWire, PickRecord,
    drawer_list_rows, eval_query, format_duration_ms, relative_age, render_drawer_grid,
};
use collet_term::{ColorTier, SemanticTokens};
use collet_tty::TtyGuard;
use collet_tui::{CellGrid, InputEvent, KeyDecoder, SurfaceMode, ViewportHeight, diff_frames};

use crate::git_probe::monotonic_us;
use crate::wal::{HistoryQueryParams, ScoredHistoryRow, StrideStore};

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
    /// `$HOME`, shown as `~` in the folder column.
    pub home: String,
}

/// Run the `SurfaceMode::InlineDrawer` for `Ctrl-R` history over `/dev/tty`.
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
    records: &[PickRecord],
    initial_query: &str,
    multi: bool,
    opts: DrawerRenderOpts,
) -> Result<DrawerOutcome, String> {
    let mut state = DrawerState::new(DrawerKind::Pick { multi }, initial_query);
    refilter_pick(records, &mut state);
    run_drawer_loop(&mut state, opts, &mut |st| {
        refilter_pick(records, st);
        Ok(())
    })
}

/// Pure fuzzy filter for `stride pick` (used interactively and in `--filter` mode).
pub fn refilter_pick(records: &[PickRecord], state: &mut DrawerState) {
    let t0 = monotonic_us();
    let mut ranked: Vec<DrawerCandidate> = Vec::new();
    for rec in records {
        let Some(m) = eval_query(state.query(), &rec.display) else {
            continue;
        };
        ranked.push(DrawerCandidate {
            id: u64::try_from(rec.index).unwrap_or(0),
            label: rec.display.clone(),
            score: m.score,
            positions: m
                .positions
                .into_iter()
                .filter_map(|p| u16::try_from(p).ok())
                .collect(),
            ..DrawerCandidate::default()
        });
    }
    ranked.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
    let elapsed_us = monotonic_us().saturating_sub(t0);
    state.set_items(ranked, records.len(), elapsed_us);
}

fn refilter_history(
    store: &StrideStore,
    ctx: &HistoryDrawerCtx,
    state: &mut DrawerState,
) -> Result<(), String> {
    let (report, rows) = store.query_history(&HistoryQueryParams {
        query: state.query(),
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
        .map(|r| history_candidate(ctx, r))
        .collect();
    let total = usize::try_from(report.total_matched).unwrap_or(candidates.len());
    state.set_items(candidates, total, report.elapsed_us);
    Ok(())
}

/// Lay one history row out for the drawer: a `✗` mark for a failure, duration and age in
/// one aligned column, the folder only when it is not this one, and run counts for the
/// detail row.
fn history_candidate(ctx: &HistoryDrawerCtx, r: ScoredHistoryRow) -> DrawerCandidate {
    let wire = r.wire;
    let age = relative_age(ctx.now_ms, wire.last_seen_unix_ms);
    let dur = if wire.last_duration_ms == 0 {
        String::new()
    } else {
        format_duration_ms(wire.last_duration_ms)
    };
    let failed_now = wire.last_exit_code != 0;
    let mut detail = if wire.exec_count == 1 {
        "ran once".to_string()
    } else {
        format!("ran {} times", wire.exec_count)
    };
    let failures = wire.exec_count.saturating_sub(r.ok_count);
    if failures > 0 && wire.exec_count > 1 {
        detail.push_str(&format!(" · {failures} failed"));
    }
    if failed_now {
        detail.push_str(&format!(" · last exit {}", wire.last_exit_code));
    }
    let place = if wire.last_cwd.is_empty() || wire.last_cwd == ctx.cwd {
        String::new()
    } else {
        match wire.last_cwd.strip_prefix(ctx.home.as_str()) {
            Some(rest) if !ctx.home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => {
                format!("~{rest}")
            }
            _ => wire.last_cwd,
        }
    };
    DrawerCandidate {
        id: wire.cmd_id,
        label: wire.cmd_text,
        meta: format!("{dur:>7}  {age}"),
        score: u32::try_from(wire.rank_score.min(u64::from(u32::MAX))).unwrap_or(0),
        positions: r.positions,
        flag: if failed_now {
            format!("✗ {}", wire.last_exit_code)
        } else {
            String::new()
        },
        place,
        detail,
    }
}

fn refilter_jump(
    store: &mut StrideStore,
    now_ms: u64,
    state: &mut DrawerState,
) -> Result<(), String> {
    let t0 = monotonic_us();
    let terms: Vec<String> = state
        .query()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let report = store.query_directories(&terms, now_ms, 200, false)?;
    let candidates: Vec<DrawerCandidate> = report
        .items
        .into_iter()
        .enumerate()
        .map(|(i, item)| {
            let age = relative_age(now_ms, item.last_seen_unix_ms);
            let positions = eval_query(state.query(), &item.dir_path).map_or_else(Vec::new, |m| {
                m.positions
                    .into_iter()
                    .filter_map(|p| u16::try_from(p).ok())
                    .collect()
            });
            DrawerCandidate {
                id: u64::try_from(i.saturating_add(1)).unwrap_or(0),
                label: item.dir_path,
                meta: format!("{:>4}x  {age}", item.visit_count),
                score: u32::try_from(item.rank_score.min(u64::from(u32::MAX))).unwrap_or(0),
                positions,
                ..DrawerCandidate::default()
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
    let mut drawer_rows = fit_drawer_rows(opts.height, geom.rows);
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
                    final_query: state.query().to_string(),
                });
            }
            let slice = read_buf.get(..n).unwrap_or(b"");
            let events = decoder.feed(slice);
            let vis = usize::from(drawer_list_rows(state.kind, drawer_rows)).max(1);
            if let Some(outcome) = apply_drawer_events(&events, state, vis, refilter)? {
                return Ok(outcome);
            }
            dirty = true;
        } else if let Some(esc) = decoder.flush_pending() {
            let vis = usize::from(drawer_list_rows(state.kind, drawer_rows)).max(1);
            if let Some(outcome) = apply_drawer_events(&[esc], state, vis, refilter)? {
                return Ok(outcome);
            }
            dirty = true;
        }
        if dirty {
            drawer_rows = fit_drawer_rows(opts.height, geom.rows);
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
        }
    }
}

/// Rows the drawer takes: the requested height, or the whole window when that is shorter.
fn fit_drawer_rows(wanted: u16, term_rows: u16) -> u16 {
    wanted.clamp(4, 24).min(term_rows.max(4))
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
            InputEvent::Paste(text) => state.paste(text),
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
                    final_query: state.query().to_string(),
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
                    final_query: state.query().to_string(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wal::RecordInput;
    use collet_term::PaletteId;
    use tempfile::TempDir;

    fn row_text(grid: &CellGrid, row: u16) -> String {
        (0..grid.cols())
            .filter_map(|col| grid.get(col, row))
            .map(|cell| grid.cell_str(cell))
            .collect()
    }

    #[test]
    fn history_drawer_marks_failures_and_shows_ten_rows_without_repeating_the_selection() {
        let td = TempDir::new().expect("tempdir");
        let mut store =
            StrideStore::open(&td.path().join("stride.sqlite"), None, 7).expect("open store");
        let now = 1_700_000_000_000u64;
        let mut record = |cmd: &str, exit_code: i32, cwd: &str, age_ms: u64| {
            store
                .record_command(&RecordInput {
                    raw_cmd: cmd,
                    exit_code,
                    duration_ms: 6_100,
                    cwd,
                    repo_root: "",
                    grove_id: "",
                    session_id: 1,
                    now_ms: now.saturating_sub(age_ms),
                    env_skip: false,
                    max_events: 1_000,
                })
                .expect("record");
        };
        for n in 0..12u64 {
            record(
                &format!("cargo build -p crate{n}"),
                0,
                "/home/u/here",
                3_600_000 * (n + 2),
            );
        }
        record("cargo test keymap", 0, "/home/u/other", 900_000);
        record("cargo test keymap", 0, "/home/u/other", 800_000);
        record("cargo test keymap", 101, "/home/u/other", 540_000);

        let ctx = HistoryDrawerCtx {
            initial_query: "cargo".to_string(),
            scope: HistoryScopeWire::Global,
            exit_zero_only: false,
            cwd: "/home/u/here".to_string(),
            repo_root: String::new(),
            grove_id: String::new(),
            session_id: None,
            now_ms: now,
            home: "/home/u".to_string(),
        };
        let mut state = DrawerState::new(DrawerKind::History, &ctx.initial_query);
        state.scope = ctx.scope;
        refilter_history(&store, &ctx, &mut state).expect("query");
        let failed = state
            .items
            .iter()
            .position(|c| c.label == "cargo test keymap")
            .expect("failed command listed");
        state.cursor = failed;
        state.scroll = 0;

        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let (grid, _) = render_drawer_grid(&state, 120, 14, &tokens);
        let rows: Vec<String> = (0..14).map(|r| row_text(&grid, r)).collect();
        let text = rows.join("\n");

        // Ten results: rows 1..=10, then the hairline, the detail row and the key rail.
        assert_eq!(drawer_list_rows(DrawerKind::History, 14), 10);
        let listed = rows.iter().filter(|r| r.contains("cargo build -p")).count();
        assert!(listed >= 9, "{text}");
        assert!(rows.get(11).is_some_and(|r| r.starts_with('─')), "{text}");

        // The failure reads without colour, and says where it ran when that is elsewhere.
        let failed_row = rows
            .iter()
            .find(|r| r.contains("✗ 101"))
            .unwrap_or_else(|| panic!("no failure mark in\n{text}"));
        assert!(failed_row.contains("cargo test keymap"), "{text}");
        assert!(failed_row.contains("6.1s  9 min ago"), "{text}");
        assert!(failed_row.contains("~/other"), "{text}");
        let ok_row = rows.iter().find(|r| r.contains("crate3")).expect("ok row");
        assert!(!ok_row.contains('✗') && !ok_row.contains("~/"), "{text}");

        // The row under the list adds facts instead of repeating the selected row.
        let detail = rows.get(12).expect("detail row");
        assert!(
            detail.contains("cargo test keymap  ran 3 times · 1 failed · last exit 101"),
            "{text}"
        );
        assert!(!text.contains("selected"), "{text}");
        assert!(!detail.contains("9 min ago"), "{text}");
        assert!(
            rows.get(13).is_some_and(|r| r.contains("hide failed")),
            "{text}"
        );
    }
}
