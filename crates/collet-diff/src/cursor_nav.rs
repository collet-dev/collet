//! Cursor placement, viewport follow, and layout-preserving remaps for `SeamReducer`
//! (RFC-0014 §2.2, Issues #49 & #50). Every cursor write in `seam` goes through this module.
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_tui::{ScreenAnchor, align_scroll, screen_anchor_row};

use crate::cursor::{DiffPane, Pos, clamp_col};
use crate::folding::{cursor_fold, toggle_file_fold};
use crate::json_doc::JsonViewMode;
use crate::reducer::SeamState;
use crate::reducer_keys::refresh_search;
use crate::row_geom::{cursor_extent, pinned_rows};
use crate::row_text::cursor_row_len;
use crate::virtual_index::{
    BlockKind, DocumentKind, ViewMode, VirtualDocIndex, clamp_viewport_scroll,
};

fn to_row(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

pub(crate) const fn total_rows(state: &SeamState) -> u32 {
    state.vidx.total_rows(state.effective_mode())
}

pub(crate) fn clamp_scroll(state: &mut SeamState) {
    let max = total_rows(state).saturating_sub(state.body_rows());
    state.nav.scroll_top = state.nav.scroll_top.min(max);
}

/// Clamp the cursor onto the document. Mirrors `Collet.Motion.clampPos` (Law M-I).
fn clamp_cursor(state: &mut SeamState) {
    state.cursor.row = state.cursor.row.min(total_rows(state).saturating_sub(1));
    state.cursor.col = clamp_col(state.cursor.col, cursor_row_len(state));
}

fn follow_vertical(state: &mut SeamState) {
    clamp_scroll(state);
    let pinned = pinned_rows(&state.doc);
    let row = state.cursor.row;
    if row < pinned {
        return;
    }
    let total = total_rows(state).saturating_sub(pinned);
    let height = state.body_rows().saturating_sub(pinned).max(1);
    state.nav.scroll_top = clamp_viewport_scroll(
        total,
        height,
        row.saturating_sub(pinned),
        state.nav.scroll_top,
    );
}

fn follow_horizontal(state: &mut SeamState) {
    let Some((x, w, total, width)) = cursor_extent(state) else {
        return;
    };
    if width == 0 {
        return;
    }
    let h = u32::from(state.nav.h_scroll);
    let end = x.saturating_add(w);
    let next = if x < h {
        if end < width { 0 } else { x }
    } else {
        // The last cell shows `›` while the row continues past the pane.
        let cushion = u32::from(end < total && width > 1);
        h.max(end.saturating_add(cushion).saturating_sub(width))
            .min(x)
    };
    state.nav.h_scroll = u16::try_from(next).unwrap_or(u16::MAX);
}

/// File index owning the cursor row (diffs only).
pub(crate) fn cursor_file(state: &SeamState) -> Option<usize> {
    let mode = state.effective_mode();
    let (b_idx, _) = state.vidx.lookup_row(mode, state.cursor.row)?;
    state.vidx.blocks.get(b_idx).map(|b| b.file_idx as usize)
}

/// Hunk under the cursor, or the first hunk of the cursor's file above its first hunk.
///
/// `None` in files without hunks, so marks and yanks never hit a neighbouring file.
pub(crate) fn cursor_hunk(state: &SeamState) -> Option<usize> {
    let file = cursor_file(state)?;
    if cursor_fold(state).is_some() {
        return None;
    }
    let mode = state.effective_mode();
    let table = &state.vidx.hunk_table;
    let after = table.partition_point(|entry| {
        state
            .vidx
            .blocks
            .get(entry.block_idx as usize)
            .is_some_and(|b| b.cum_top(mode) <= state.cursor.row)
    });
    let in_file = |i: &usize| table.get(*i).is_some_and(|e| e.file_idx as usize == file);
    after
        .checked_sub(1)
        .filter(in_file)
        .or(Some(after).filter(in_file))
}

fn sync_active(state: &mut SeamState) {
    if !matches!(state.doc, DocumentKind::Diff(_)) {
        return;
    }
    if let Some(hunk) = cursor_hunk(state) {
        state.nav.active_hunk = hunk;
    }
    if let Some(file) = cursor_file(state) {
        state.nav.sidebar_cursor = file;
    }
}

/// Clamp the cursor, bring it into view, and refresh the active hunk and file.
pub(crate) fn settle(state: &mut SeamState) {
    clamp_cursor(state);
    follow_vertical(state);
    follow_horizontal(state);
    sync_active(state);
}

/// Move to `pos` and make its column sticky.
pub(crate) fn place_cursor(state: &mut SeamState, pos: Pos) {
    state.cursor.place(pos);
    settle(state);
}

/// Move to `row`, keeping the sticky column (Law M-II).
pub(crate) fn place_row(state: &mut SeamState, row: u32) {
    state.cursor.row = row.min(total_rows(state).saturating_sub(1));
    state.cursor.col = state.cursor.desired_col;
    settle(state);
}

const fn shifted(row: u32, delta: i32) -> u32 {
    if delta >= 0 {
        row.saturating_add(delta as u32)
    } else {
        row.saturating_sub(delta.unsigned_abs())
    }
}

/// Scroll the viewport and cursor together (`Ctrl-D`, `Ctrl-F`, `PgDn`, ...).
pub(crate) fn page_by(state: &mut SeamState, delta: i32) {
    state.nav.scroll_top = shifted(state.nav.scroll_top, delta);
    clamp_scroll(state);
    place_row(state, shifted(state.cursor.row, delta));
}

/// Scroll the viewport only, dragging the cursor along when it would leave the screen.
pub(crate) fn wheel_by(state: &mut SeamState, delta: i32) {
    state.nav.scroll_top = shifted(state.nav.scroll_top, delta);
    clamp_scroll(state);
    let first = state.nav.scroll_top.saturating_add(pinned_rows(&state.doc));
    let last = state
        .nav
        .scroll_top
        .saturating_add(state.body_rows())
        .saturating_sub(1)
        .max(first);
    place_row(state, state.cursor.row.clamp(first, last));
}

/// Row targeted by `H` / `M` / `L`.
pub(crate) fn anchor_row(state: &SeamState, anchor: ScreenAnchor, count: u32) -> u32 {
    let pinned = pinned_rows(&state.doc);
    let height = state.body_rows().saturating_sub(pinned).max(1);
    to_row(screen_anchor_row(
        anchor,
        state.nav.scroll_top.saturating_add(pinned) as usize,
        height as usize,
        total_rows(state) as usize,
        count,
    ))
}

/// Scroll so the cursor row sits at the top, middle, or bottom (`zt` / `zz` / `zb`).
pub(crate) fn align_cursor_row(state: &mut SeamState, anchor: ScreenAnchor) {
    let pinned = pinned_rows(&state.doc);
    let height = state.body_rows().saturating_sub(pinned).max(1);
    state.nav.scroll_top = to_row(align_scroll(
        anchor,
        total_rows(state).saturating_sub(pinned) as usize,
        height as usize,
        state.cursor.row.saturating_sub(pinned) as usize,
    ));
    settle(state);
}

/// Jump to `pos`, centring it when it was off screen.
pub(crate) fn reveal(state: &mut SeamState, pos: Pos) {
    let top = state.nav.scroll_top;
    let bottom = top.saturating_add(state.body_rows());
    let off_screen = pos.row < top || pos.row >= bottom;
    place_cursor(state, pos);
    if off_screen {
        align_cursor_row(state, ScreenAnchor::Middle);
    }
}

fn place_at_top(state: &mut SeamState, row: u32) {
    state.nav.scroll_top = row;
    clamp_scroll(state);
    place_cursor(state, Pos::new(row, 0));
}

pub(crate) fn jump_to_hunk(state: &mut SeamState, pos: usize) {
    if let Some(row) = state.vidx.hunk_top_row(state.effective_mode(), pos) {
        place_at_top(state, row);
    }
}

pub(crate) fn jump_to_file(state: &mut SeamState, file_idx: usize) {
    if let Some(row) = state.vidx.file_top_row(state.effective_mode(), file_idx) {
        place_at_top(state, row);
    }
}

pub(crate) fn step_file(state: &mut SeamState, forward: bool) {
    if let DocumentKind::Locations(ref loc) = state.doc {
        if let Some(row) = loc.step_file_row(state.cursor.row as usize, forward) {
            place_cursor(state, Pos::new(row, 0));
        }
        return;
    }
    let count = state.vidx.file_start_blocks.len();
    if count == 0 {
        return;
    }
    let cur = state.nav.sidebar_cursor;
    let step = |i: usize| {
        if forward {
            i.saturating_add(1) % count
        } else {
            i.checked_sub(1).unwrap_or(count.saturating_sub(1))
        }
    };
    let closed = |i: usize| match &state.doc {
        DocumentKind::Diff(d) => d.folds.closed.contains(&i),
        _ => false,
    };
    // Closed files are skipped, like any closed fold.
    let next = std::iter::successors(Some(step(cur)), |&i| Some(step(i)))
        .take(count)
        .find(|&i| !closed(i));
    if let Some(next) = next {
        jump_to_file(state, next);
    }
}

/// Mode-independent place of a row: its block, and its offset within one side of that block.
#[derive(Clone, Copy)]
struct RowAnchor {
    block: usize,
    inner: u32,
    pane: DiffPane,
}

fn anchor_of(state: &SeamState, mode: ViewMode, row: u32) -> Option<RowAnchor> {
    let (block, inner) = state.vidx.lookup_row(mode, row)?;
    let mut anchor = RowAnchor {
        block,
        inner,
        pane: state.cursor.active_pane,
    };
    if let Some(BlockKind::HunkChangeRun {
        del_count,
        add_count,
        ..
    }) = state.vidx.blocks.get(block).map(|b| b.kind)
    {
        match mode {
            ViewMode::Unified if inner < del_count => anchor.pane = DiffPane::Left,
            ViewMode::Unified => {
                anchor.pane = DiffPane::Right;
                anchor.inner = inner.saturating_sub(del_count);
            }
            ViewMode::Split if anchor.pane == DiffPane::Left && inner >= del_count => {
                anchor.pane = DiffPane::Right;
            }
            ViewMode::Split if anchor.pane == DiffPane::Right && inner >= add_count => {
                anchor.pane = DiffPane::Left;
            }
            ViewMode::Split => {}
        }
    }
    Some(anchor)
}

fn row_of(state: &SeamState, mode: ViewMode, anchor: RowAnchor) -> Option<u32> {
    let blk = state.vidx.blocks.get(anchor.block)?;
    let mut inner = anchor.inner;
    if mode == ViewMode::Unified
        && anchor.pane == DiffPane::Right
        && let BlockKind::HunkChangeRun { del_count, .. } = blk.kind
    {
        inner = inner.saturating_add(del_count);
    }
    let last = blk.rows(mode).saturating_sub(1);
    Some(blk.cum_top(mode).saturating_add(inner.min(last)))
}

/// Run `change` (view toggle, resize, fold, append) and keep the cursor and selection anchor on
/// the same document line, at the same screen height.
pub(crate) fn relayout(state: &mut SeamState, change: impl FnOnce(&mut SeamState)) {
    let mode = state.effective_mode();
    let cursor = anchor_of(state, mode, state.cursor.row);
    let visual = state
        .selection
        .visual
        .and_then(|v| anchor_of(state, mode, v.anchor.row));
    let offset = state.cursor.row.saturating_sub(state.nav.scroll_top);
    change(state);
    let next_mode = state.effective_mode();
    if let Some(at) = cursor
        && let Some(row) = row_of(state, next_mode, at)
    {
        state.cursor.row = row;
        if next_mode != mode {
            state.cursor.active_pane = at.pane;
        }
        state.nav.scroll_top = row.saturating_sub(offset);
    }
    if let Some(at) = visual
        && let Some(row) = row_of(state, next_mode, at)
        && let Some(ref mut v) = state.selection.visual
    {
        v.anchor.row = row;
    }
    if state.search.active {
        refresh_search(state);
    }
    settle(state);
}

/// Rebuild the virtual index after the document itself changed shape.
pub(crate) fn rebuild_index(state: &mut SeamState) {
    state.vidx = VirtualDocIndex::build(&state.doc);
}

fn toggle_nearest_gap(state: &mut SeamState) {
    let mode = state.effective_mode();
    let top = state.nav.scroll_top;
    let bottom = top.saturating_add(state.body_rows());
    let cursor = state.cursor.row;
    let nearest = state
        .vidx
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| matches!(b.kind, BlockKind::CollapsedGap { .. }))
        .filter_map(|(i, b)| {
            let first = b.cum_top(mode);
            let last = first.saturating_add(b.rows(mode)).saturating_sub(1);
            let near = cursor.clamp(first, last);
            (last >= top && first < bottom).then_some((near.abs_diff(cursor), i))
        })
        .min();
    if let Some((_, idx)) = nearest {
        relayout(state, |s| {
            s.vidx.toggle_fold(idx);
        });
    }
}

/// `za`: fold the JSON node, hex zero-runs, generated file, or the diff gap at (or nearest to)
/// the cursor.
pub(crate) fn toggle_fold(state: &mut SeamState) {
    let row = state.cursor.row as usize;
    match &mut state.doc {
        DocumentKind::JsonStream(j) => {
            if j.toggle_fold_at_row(row) {
                rebuild_index(state);
                settle(state);
            }
        }
        DocumentKind::Hex(h) => {
            let offset = h.selected_offset(row);
            if h.toggle_zero_fold() {
                // Rows are ordered by offset: land on the row covering the same byte.
                let rows: Vec<usize> = (0..h.visible_row_count()).collect();
                let after = rows.partition_point(|&r| h.selected_offset(r) <= offset);
                state.cursor.row = to_row(after.saturating_sub(1));
                rebuild_index(state);
                settle(state);
            }
        }
        _ => {
            if !toggle_file_fold(state) {
                toggle_nearest_gap(state);
            }
        }
    }
    if state.search.active {
        refresh_search(state);
    }
}

pub(crate) fn toggle_json_table(state: &mut SeamState) {
    let DocumentKind::JsonStream(ref mut j) = state.doc else {
        return;
    };
    if !j.toggle_view_mode() {
        return;
    }
    let row = if j.view_mode == JsonViewMode::Table {
        2
    } else {
        0
    };
    rebuild_index(state);
    state.selection.clear();
    state.nav.scroll_top = 0;
    place_cursor(state, Pos::new(row, 0));
    if state.search.active {
        refresh_search(state);
    }
}
