//! Mouse wheel, click-to-place, and drag copy-on-release handlers for `SeamReducer`.
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_tui::{MouseKind, ScreenSelection, ViewportGeom};

use crate::cursor::{DiffPane, Pos};
use crate::cursor_nav::{place_cursor, wheel_by};
use crate::reducer::{FocusPane, SeamAction, SeamState};
use crate::row_geom::{body_window, char_at_col, primary_span, split_code_span};
use crate::selection::pane_bounds_for_click;
use crate::virtual_index::{ViewMode, compute_split_geom};

const WHEEL_ROWS: i32 = 3;

fn begin_drag(state: &SeamState, col: u16, row: u16) -> ScreenSelection {
    let (pane_start_col, pane_end_col) = pane_bounds_for_click(state, col, row);
    ScreenSelection {
        anchor_col: col,
        anchor_row: row,
        focus_col: col,
        focus_row: row,
        pane_start_col,
        pane_end_col,
    }
}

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
            wheel_by(state, -WHEEL_ROWS);
        }
        MouseKind::ScrollDown => {
            state.selection.mouse = None;
            wheel_by(state, WHEEL_ROWS);
        }
        MouseKind::LeftDown => {
            state.selection.visual = None;
            state.selection.mouse = Some(begin_drag(state, col, row));
            state.toast = None;
        }
        MouseKind::LeftDrag => {
            let mut sel = state
                .selection
                .mouse
                .unwrap_or_else(|| begin_drag(state, col, row));
            sel.focus_col = col;
            sel.focus_row = row;
            state.selection.mouse = Some(sel);
        }
        MouseKind::LeftUp => {
            if let Some(mut sel) = state.selection.mouse.take() {
                sel.focus_col = col;
                sel.focus_row = row;
                if sel.has_span() {
                    actions.push(SeamAction::CopyScreenSelection(sel));
                } else {
                    place_cursor_at_click(state, col, row);
                }
            }
        }
        MouseKind::RightDown => {}
    }
}

/// Place the cursor (and active split half) on the clicked cell.
fn place_cursor_at_click(state: &mut SeamState, col: u16, row: u16) {
    let geom = ViewportGeom {
        cols: state.nav.viewport_cols,
        rows: state.nav.viewport_rows,
    };
    let window = body_window(state, geom);
    let (base, pane_cols) = primary_span(state, geom.cols);
    let Some(off) = row.checked_sub(window.screen_top) else {
        return;
    };
    if off >= window.height || state.ui.show_help || col < base {
        return;
    }
    let Some(v_row) = window.row_at(off) else {
        return;
    };
    if state.effective_mode() == ViewMode::Split
        && let Some(split) = compute_split_geom(pane_cols, state.vidx.max_lineno)
    {
        let (_, _, right_start) = split_code_span(base, split, DiffPane::Right);
        state.cursor.active_pane = if col < right_start {
            DiffPane::Left
        } else {
            DiffPane::Right
        };
    }
    state.ui.focus_pane = FocusPane::Diff;
    let char_idx = char_at_col(state, geom, v_row, col);
    place_cursor(state, Pos::new(v_row, char_idx));
}
