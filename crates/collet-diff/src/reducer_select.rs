//! Mouse drag selection & keyboard visual line-mode handlers for `SeamReducer`.
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_tui::MouseKind;

use crate::reducer::{SeamAction, SeamState};
use crate::reducer_search::osc52_sequence;
use crate::selection::{
    ScreenSelection, extract_visual_lines, format_copied_toast, pane_bounds_for_click,
};
use crate::virtual_index::{DocumentKind, clamp_viewport_scroll};

pub(crate) fn handle_mouse(
    state: &mut SeamState,
    kind: MouseKind,
    col: u16,
    row: u16,
    actions: &mut Vec<SeamAction>,
) {
    match kind {
        MouseKind::ScrollUp => {
            state.selection.mouse = None;
            state.scroll_by(-3);
        }
        MouseKind::ScrollDown => {
            state.selection.mouse = None;
            state.scroll_by(3);
        }
        MouseKind::LeftDown => {
            state.selection.visual = None;
            let (p0, p1) = pane_bounds_for_click(state, col, row);
            state.selection.mouse = Some(ScreenSelection {
                anchor_col: col,
                anchor_row: row,
                focus_col: col,
                focus_row: row,
                pane_start_col: p0,
                pane_end_col: p1,
            });
            state.toast = None;
        }
        MouseKind::LeftDrag => {
            if let Some(ref mut sel) = state.selection.mouse {
                sel.focus_col = col;
                sel.focus_row = row;
            } else {
                let (p0, p1) = pane_bounds_for_click(state, col, row);
                state.selection.mouse = Some(ScreenSelection {
                    anchor_col: col,
                    anchor_row: row,
                    focus_col: col,
                    focus_row: row,
                    pane_start_col: p0,
                    pane_end_col: p1,
                });
            }
        }
        MouseKind::LeftUp => {
            if let Some(mut sel) = state.selection.mouse.take() {
                sel.focus_col = col;
                sel.focus_row = row;
                if sel.has_span() {
                    actions.push(SeamAction::CopyScreenSelection(sel));
                }
            }
        }
        MouseKind::RightDown => {}
    }
}

pub(crate) fn move_visual_or_scroll(state: &mut SeamState, delta: i32) {
    let Some((anchor, cursor)) = state.selection.visual else {
        state.scroll_by(delta);
        return;
    };
    let mode = state.effective_mode();
    let total = state.vidx.total_rows(mode);
    if total == 0 {
        return;
    }
    let max_row = total.saturating_sub(1);
    let next = if delta >= 0 {
        cursor.saturating_add(delta as u32).min(max_row)
    } else {
        cursor.saturating_sub(delta.unsigned_abs())
    };
    state.selection.visual = Some((anchor, next));
    sync_scroll_to_visual_cursor(state, total, next);
}

pub(crate) fn jump_visual_or_scroll(state: &mut SeamState, target: u32) {
    if let Some((anchor, _)) = state.selection.visual {
        let total = state.vidx.total_rows(state.effective_mode());
        let clamped = target.min(total.saturating_sub(1));
        state.selection.visual = Some((anchor, clamped));
        sync_scroll_to_visual_cursor(state, total, clamped);
    } else {
        state.nav.scroll_top = target;
        state.clamp_scroll();
        state.sync_active_hunk_from_scroll();
    }
}

fn sync_scroll_to_visual_cursor(state: &mut SeamState, total: u32, cursor: u32) {
    if matches!(
        state.doc,
        DocumentKind::Locations(_) | DocumentKind::JsonStream(_)
    ) {
        state.nav.scroll_top = cursor;
        state.clamp_scroll();
    } else {
        let h = state.body_rows();
        state.nav.scroll_top = clamp_viewport_scroll(total, h, cursor, state.nav.scroll_top);
        state.sync_active_hunk_from_scroll();
    }
}

pub(crate) fn toggle_visual_select(state: &mut SeamState) {
    if state.selection.visual.is_some() {
        state.selection.visual = None;
    } else {
        state.selection.mouse = None;
        let row = state.nav.scroll_top;
        state.selection.visual = Some((row, row));
    }
    state.toast = None;
}

pub(crate) fn yank_visual_selection(state: &mut SeamState, actions: &mut Vec<SeamAction>) -> bool {
    let Some((lo, hi)) = state.selection.visual_range() else {
        return false;
    };
    let (text, lines) = extract_visual_lines(state, lo, hi);
    state.selection.visual = None;
    if !text.is_empty() {
        let chars = text.chars().count();
        actions.push(SeamAction::YankOsc52(osc52_sequence(&text)));
        state.toast = Some(format_copied_toast(lines, chars));
    }
    true
}
