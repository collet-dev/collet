//! Active-row tint, visual selection highlight, and the read-only character cursor
//! (RFC-0014 §2.3, Issues #49 & #51). Painted last, over the finished document body.
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_term::{
    ColorTier, MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle,
};
use collet_tui::{CellGrid, CellWidth, ViewportGeom, restyle_screen_selection, restyle_span};

use crate::cursor::{DiffPane, Pos};
use crate::reducer::{FocusPane, SeamState};
use crate::render::{SeamFrameMeta, SeamHankoSpan};
use crate::row_geom::{
    BodyWindow, body_window, cols_for_chars, primary_span, screen_cell, split_code_span,
};
use crate::row_text::{DiffRowKind, resolve_diff_row};
use crate::selection::VisualKind;
use crate::syntax_contrast::clamp_fg_for_bg;
use crate::virtual_index::{ViewMode, compute_split_geom, lineno_gutter_width};

type Paint<'a> = (&'a SemanticTokens, ColorTier);

/// Paint selection, active row, and cursor cell, declaring the cursor in `meta`.
pub(crate) fn paint_cursor_layer(
    state: &SeamState,
    geom: ViewportGeom,
    paint: Paint<'_>,
    meta: &mut SeamFrameMeta,
    grid: &mut CellGrid,
) {
    let window = body_window(state, geom);
    if window.total == 0 || window.height == 0 {
        return;
    }
    let focused = state.ui.focus_pane == FocusPane::Diff;
    if focused {
        paint_active_row(state, geom, window, paint, grid);
    }
    paint_visual(state, geom, window, paint, grid);
    if let Some(sel) = state.selection.mouse
        && sel.has_span()
    {
        restyle_screen_selection(grid, sel, selection_style(paint));
    }
    if focused {
        paint_char_cursor(state, geom, paint, meta, grid);
    }
}

/// Inclusive columns of the active pane (its half in Split mode).
fn active_pane_cols(state: &SeamState, cols: u16) -> (u16, u16) {
    let (base, len) = primary_span(state, cols);
    let last = base.saturating_add(len).saturating_sub(1);
    if state.effective_mode_for(cols) == ViewMode::Split
        && let Some(sg) = compute_split_geom(len, state.vidx.max_lineno)
    {
        let (_, _, right) = split_code_span(base, sg, DiffPane::Right);
        return match state.cursor.active_pane {
            DiffPane::Left => (base, right.saturating_sub(2)),
            DiffPane::Right => (right, last),
        };
    }
    (base, last)
}

/// Column of the thin active-row bar inside the line-number gutter of a diff row.
fn gutter_edge(state: &SeamState, cols: u16) -> u16 {
    let (lo, _) = active_pane_cols(state, cols);
    if state.effective_mode_for(cols) == ViewMode::Split {
        lo.saturating_add(lineno_gutter_width(state.vidx.max_lineno))
    } else {
        lo.saturating_add(1)
    }
}

fn paint_active_row(
    state: &SeamState,
    geom: ViewportGeom,
    window: BodyWindow,
    (tokens, tier): Paint<'_>,
    grid: &mut CellGrid,
) {
    let Some(row) = window.screen_row(state.cursor.row) else {
        return;
    };
    let (lo, hi) = active_pane_cols(state, geom.cols);
    if tier != ColorTier::NoColor {
        for col in lo..=hi {
            tint_cell(grid, col, row, tokens);
        }
    }
    let mode = state.effective_mode_for(geom.cols);
    let changed = matches!(
        resolve_diff_row(state, mode, state.cursor.active_pane, state.cursor.row).map(|r| r.kind),
        Some(DiffRowKind::Code(_) | DiffRowKind::GapLine { .. })
    );
    if changed {
        let x = gutter_edge(state, geom.cols);
        if let Some(cell) = grid.get(x, row)
            && grid.cell_str(cell) == " "
        {
            let st = SgrStyle::fg(tokens.accents.focus).with_bg(cell.style.bg);
            grid.set(x, row, "▎", st);
        }
    }
}

/// Swap the ground plane for the cursorline plane, leaving add/delete washes untouched.
fn tint_cell(grid: &mut CellGrid, col: u16, row: u16, tokens: &SemanticTokens) {
    let Some(style) = grid.get(col, row).map(|c| c.style) else {
        return;
    };
    if style.bg != tokens.planes.ground {
        return;
    }
    let bg = tokens.planes.cursorline;
    let min = if style.fg == tokens.inks.muted {
        MIN_MUTED_CONTRAST_X100
    } else {
        MIN_WCAG_CONTRAST_X100
    };
    let fg = clamp_fg_for_bg(style.fg, bg, tokens, min);
    grid.restyle(col, row, SgrStyle { fg, bg, ..style });
}

fn selection_style((tokens, tier): Paint<'_>) -> SgrStyle {
    if tier == ColorTier::NoColor {
        return SgrStyle {
            reverse: true,
            ..SgrStyle::PLAIN
        };
    }
    let bg = tokens.planes.selection;
    let fg = clamp_fg_for_bg(tokens.inks.ink, bg, tokens, MIN_WCAG_CONTRAST_X100);
    SgrStyle::fg(fg).with_bg(bg)
}

/// Whether `row` holds only the sibling pane's text, which a multi-row copy skips.
fn is_filler(state: &SeamState, mode: ViewMode, row: u32) -> bool {
    matches!(
        resolve_diff_row(state, mode, state.cursor.active_pane, row).map(|r| r.kind),
        Some(DiffRowKind::Code(c)) if c.fell_back
    )
}

fn paint_visual(
    state: &SeamState,
    geom: ViewportGeom,
    window: BodyWindow,
    paint: Paint<'_>,
    grid: &mut CellGrid,
) {
    let Some((lo, hi, kind)) = state.visual_span() else {
        return;
    };
    let style = selection_style(paint);
    let mode = state.effective_mode_for(geom.cols);
    let pane = active_pane_cols(state, geom.cols);
    for off in 0..window.height {
        let Some(row) = window.row_at(off) else {
            break;
        };
        if row < lo.row || row > hi.row || (lo.row != hi.row && is_filler(state, mode, row)) {
            continue;
        }
        let span = match kind {
            VisualKind::Line => Some(pane),
            VisualKind::Char => {
                let first = if row == lo.row { lo.col } else { 0 };
                let last = if row == hi.row { hi.col } else { u32::MAX };
                cols_for_chars(state, geom, row, first, last)
            }
        };
        if let Some((c0, c1)) = span {
            let screen_row = window.screen_top.saturating_add(off);
            restyle_span(grid, screen_row, c0, c1, style);
        }
    }
}

fn cursor_style((tokens, tier): Paint<'_>, visual: bool) -> SgrStyle {
    if tier == ColorTier::NoColor {
        // Inside a reversed selection the cursor is the one cell that is not reversed.
        return SgrStyle {
            bold: true,
            underline: visual,
            reverse: !visual,
            ..SgrStyle::PLAIN
        };
    }
    let bg = if visual {
        tokens.modes.visual
    } else {
        tokens.accents.focus
    };
    let fg = clamp_fg_for_bg(tokens.modes.on_focus, bg, tokens, MIN_WCAG_CONTRAST_X100);
    SgrStyle::fg(fg).with_bg(bg)
}

fn paint_char_cursor(
    state: &SeamState,
    geom: ViewportGeom,
    paint: Paint<'_>,
    meta: &mut SeamFrameMeta,
    grid: &mut CellGrid,
) {
    let pos = Pos::new(state.cursor.row, state.cursor.col);
    let Some((col, row)) = screen_cell(state, geom, pos) else {
        return;
    };
    let Some(width) = grid.get(col, row).map(|c| c.width) else {
        return;
    };
    // A clipped wide glyph can leave the cursor on its second half.
    let start = if width == CellWidth::WideContinuation {
        col.saturating_sub(1)
    } else {
        col
    };
    let visual = state.selection.visual.is_some();
    grid.restyle(start, row, cursor_style(paint, visual));
    meta.hanko_spans.push(SeamHankoSpan {
        row,
        start_col: start,
        len: if width == CellWidth::Narrow { 1 } else { 2 },
    });
}
