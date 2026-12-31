//! Pure mouse drag selection (pane-aware copy-on-release) and keyboard visual line
//! selection (`v`/`V` + `y`) for `seam`.
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_schema::format_loc_text;
use collet_term::{ColorTier, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle};
use collet_tui::{CellGrid, CellWidth, DockLayout, ViewportGeom};

use crate::hex_render::hex_ruler_rows;
use crate::json_doc::JsonViewMode;
use crate::model::{FileDiff, FilePayload};
use crate::reducer::SeamState;
use crate::syntax_contrast::clamp_fg_for_bg;
use crate::virtual_index::{
    BlockKind, BlockSummary, DocumentKind, ViewMode, compute_split_geom, lineno_gutter_width,
};

const MAX_VISUAL_YANK_ROWS: u32 = 50_000;

/// Screen-space mouse drag selection clamped to the originating pane's content columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenSelection {
    pub anchor_col: u16,
    pub anchor_row: u16,
    pub focus_col: u16,
    pub focus_row: u16,
    pub pane_start_col: u16,
    pub pane_end_col: u16,
}

impl ScreenSelection {
    /// True when the drag spans more than a single cell.
    #[must_use]
    pub const fn has_span(self) -> bool {
        self.anchor_col != self.focus_col || self.anchor_row != self.focus_row
    }

    /// Ordered `(start_row, start_col, end_row, end_col)` endpoints.
    #[must_use]
    pub const fn ordered(self) -> (u16, u16, u16, u16) {
        if self.anchor_row < self.focus_row
            || (self.anchor_row == self.focus_row && self.anchor_col <= self.focus_col)
        {
            (
                self.anchor_row,
                self.anchor_col,
                self.focus_row,
                self.focus_col,
            )
        } else {
            (
                self.focus_row,
                self.focus_col,
                self.anchor_row,
                self.anchor_col,
            )
        }
    }

    /// Inclusive `(start_col, end_col)` highlighted on `row`, if `row` lies inside the selection.
    #[must_use]
    pub const fn row_cols(self, row: u16) -> Option<(u16, u16)> {
        if self.pane_end_col <= self.pane_start_col {
            return None;
        }
        let (sr, sc, er, ec) = self.ordered();
        if row < sr || row > er {
            return None;
        }
        let lo = self.pane_start_col;
        let hi = self.pane_end_col.saturating_sub(1);
        let c0 = if row == sr { clamp_u16(sc, lo, hi) } else { lo };
        let c1 = if row == er { clamp_u16(ec, lo, hi) } else { hi };
        if c0 <= c1 {
            Some((c0, c1))
        } else {
            Some((c1, c0))
        }
    }
}

/// Active mouse drag and/or keyboard visual line selection state (`2` fields <= 12).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SelectionState {
    pub mouse: Option<ScreenSelection>,
    pub visual: Option<(u32, u32)>,
}

impl SelectionState {
    /// Inclusive `(lo, hi)` virtual-row range when keyboard visual selection is active.
    #[must_use]
    pub const fn visual_range(self) -> Option<(u32, u32)> {
        match self.visual {
            Some((anchor, cursor)) if anchor <= cursor => Some((anchor, cursor)),
            Some((anchor, cursor)) => Some((cursor, anchor)),
            None => None,
        }
    }

    /// Clear both mouse drag and keyboard visual selection.
    pub fn clear(&mut self) {
        self.mouse = None;
        self.visual = None;
    }
}

const fn clamp_u16(val: u16, lo: u16, hi: u16) -> u16 {
    if val < lo {
        lo
    } else if val > hi {
        hi
    } else {
        val
    }
}

/// Resolve the content-column `[start, end)` bounds for a mouse drag originating at `(col, row)`.
///
/// Clicking inside a split-diff half, unified-diff code column, or plain-text body clamps
/// multi-line drags to that pane's code columns (automatically excluding line numbers and
/// sibling panes). Clicking in chrome or gutters falls back to the full viewport width.
#[must_use]
pub fn pane_bounds_for_click(state: &SeamState, col: u16, row: u16) -> (u16, u16) {
    let cols = state.nav.viewport_cols.max(1);
    let rows = state.nav.viewport_rows.max(1);
    if row < 2 || row >= rows.saturating_sub(1) {
        return (0, cols);
    }
    let dock_layout = state.sidebar_dock_for(cols);
    let primary = match dock_layout {
        DockLayout::Split { primary, dock, .. } => {
            if col >= dock.start && col < dock.end() {
                return (dock.start, dock.end());
            }
            primary
        }
        DockLayout::Collapsed { primary } => primary,
    };
    let ln_w = lineno_gutter_width(state.vidx.max_lineno);
    match &state.doc {
        DocumentKind::Diff(_) => diff_pane_bounds(state, primary.start, primary.len, ln_w, col),
        DocumentKind::PlainText(_) => {
            let code_start = primary.start.saturating_add(ln_w).saturating_add(2);
            if col >= code_start && code_start < primary.end() {
                (code_start, primary.end())
            } else {
                (primary.start, primary.end())
            }
        }
        DocumentKind::Hex(_) | DocumentKind::JsonStream(_) | DocumentKind::Locations(_) => {
            (primary.start, primary.end())
        }
    }
}

fn diff_pane_bounds(
    state: &SeamState,
    base_col: u16,
    pane_cols: u16,
    ln_w: u16,
    col: u16,
) -> (u16, u16) {
    let pane_end = base_col.saturating_add(pane_cols);
    if state.effective_mode() == ViewMode::Split
        && let Some(geom) = compute_split_geom(pane_cols, state.vidx.max_lineno)
    {
        let left_code_start = base_col.saturating_add(geom.left_gutter).saturating_add(3);
        let divider_col = base_col
            .saturating_add(geom.left_gutter)
            .saturating_add(1)
            .saturating_add(geom.left_code);
        let left_code_end = divider_col.saturating_sub(1);
        let right_start = divider_col.saturating_add(1);
        let right_code_start = right_start
            .saturating_add(geom.right_gutter)
            .saturating_add(3);
        if col >= left_code_start && col < left_code_end {
            return (left_code_start, left_code_end);
        }
        if col >= right_code_start && col < pane_end {
            return (right_code_start, pane_end);
        }
        if col < divider_col {
            return (base_col, divider_col);
        }
        return (right_start, pane_end);
    }
    let unified_code_start = base_col
        .saturating_add(ln_w.saturating_mul(2))
        .saturating_add(8);
    if col >= unified_code_start && unified_code_start < pane_end {
        (unified_code_start, pane_end)
    } else {
        (base_col, pane_end)
    }
}

/// Extract clean UTF-8 text covered by `sel` from the currently painted `grid`.
///
/// Skips `WideContinuation` placeholder cells, trims trailing ASCII spaces per line, and
/// joins lines with `'\n'`.
#[must_use]
pub fn extract_grid_selection(grid: &CellGrid, sel: ScreenSelection) -> String {
    let (sr, _, er, _) = sel.ordered();
    let max_row = er.min(grid.rows().saturating_sub(1));
    let mut lines = Vec::new();
    let mut row = sr;
    while row <= max_row {
        if let Some((c0, c1)) = sel.row_cols(row) {
            lines.push(extract_grid_row(grid, row, c0, c1));
        }
        let Some(next) = row.checked_add(1) else {
            break;
        };
        row = next;
    }
    lines.join("\n")
}

fn extract_grid_row(grid: &CellGrid, row: u16, c0: u16, c1: u16) -> String {
    let max_col = c1.min(grid.cols().saturating_sub(1));
    let mut buf = String::new();
    let mut col = c0;
    while col <= max_col {
        if let Some(cell) = grid.get(col, row)
            && cell.width != CellWidth::WideContinuation
        {
            buf.push_str(grid.cell_str(cell));
        }
        let Some(next) = col.checked_add(1) else {
            break;
        };
        col = next;
    }
    buf.trim_end_matches(' ').to_string()
}

/// Format a concise copy toast (`"copied 1 line (18 chars)"` / `"copied 4 lines (142 chars)"`).
#[must_use]
pub fn format_copied_toast(lines: usize, chars: usize) -> String {
    let unit = if lines == 1 { "line" } else { "lines" };
    format!("copied {lines} {unit} ({chars} chars)")
}

/// Extract clean, untruncated logical text for virtual rows `lo..=hi` (keyboard visual mode).
#[must_use]
pub fn extract_visual_lines(state: &SeamState, lo: u32, hi: u32) -> (String, usize) {
    let end = hi.min(lo.saturating_add(MAX_VISUAL_YANK_ROWS.saturating_sub(1)));
    let mode = state.effective_mode();
    let mut out = Vec::new();
    let mut row = lo;
    while row <= end {
        if let Some(line) = logical_row_text(state, mode, row) {
            out.push(line);
        }
        let Some(next) = row.checked_add(1) else {
            break;
        };
        row = next;
    }
    let count = out.len();
    (out.join("\n"), count)
}

fn logical_row_text(state: &SeamState, mode: ViewMode, v_row: u32) -> Option<String> {
    match &state.doc {
        DocumentKind::PlainText(p) => p
            .lines
            .get(v_row as usize)
            .map(|raw| String::from_utf8_lossy(raw).into_owned()),
        DocumentKind::Hex(h) => {
            if (v_row as usize) < h.row_count() {
                Some(h.format_visible_row_plain(v_row as usize))
            } else {
                None
            }
        }
        DocumentKind::JsonStream(j) => {
            if (v_row as usize) < j.visible_row_count() {
                Some(j.format_visible_row_plain(v_row as usize))
            } else {
                None
            }
        }
        DocumentKind::Locations(l) => l.get(v_row as usize).map(format_loc_text),
        DocumentKind::Diff(d) => {
            let (b_idx, inner) = state.vidx.lookup_row(mode, v_row)?;
            let blk = *state.vidx.blocks.get(b_idx)?;
            let file = d.files.get(blk.file_idx as usize)?;
            diff_block_row_text(file, blk, inner, mode)
        }
    }
}

fn diff_block_row_text(
    file: &FileDiff,
    blk: BlockSummary,
    inner: u32,
    mode: ViewMode,
) -> Option<String> {
    match blk.kind {
        BlockKind::FileHeader => Some(file.effective_path().to_string()),
        BlockKind::FileNotice => match &file.payload {
            FilePayload::Binary {
                old_bytes,
                new_bytes,
            } => Some(format!("binary file ({old_bytes:?} -> {new_bytes:?})")),
            FilePayload::TooLarge {
                old_bytes,
                new_bytes,
            } => Some(format!("oversized file ({old_bytes:?} -> {new_bytes:?})")),
            FilePayload::Text(_) | FilePayload::Empty => None,
        },
        BlockKind::HunkHeader { hunk_idx } => {
            let h = file.hunks().get(hunk_idx as usize)?;
            let ctx = h.header_context.as_deref().unwrap_or("");
            if ctx.is_empty() {
                Some(format!(
                    "@@ -{},{} +{},{} @@",
                    h.old_start, h.old_count, h.new_start, h.new_count
                ))
            } else {
                Some(format!(
                    "@@ -{},{} +{},{} @@ {ctx}",
                    h.old_start, h.old_count, h.new_start, h.new_count
                ))
            }
        }
        BlockKind::HunkContextRun {
            hunk_idx,
            line_start,
            ..
        } => {
            let h = file.hunks().get(hunk_idx as usize)?;
            let line = h.lines.get(line_start.saturating_add(inner) as usize)?;
            Some(String::from_utf8_lossy(&line.content).into_owned())
        }
        BlockKind::HunkChangeRun {
            hunk_idx,
            del_start,
            del_count,
            add_start,
            add_count,
        } => diff_change_row_text(
            file,
            hunk_idx,
            (del_start, del_count, add_start, add_count),
            inner,
            mode,
        ),
        BlockKind::CollapsedGap {
            new_start,
            expanded,
            ..
        } => {
            if !expanded {
                return None;
            }
            let FilePayload::Text(t) = &file.payload else {
                return None;
            };
            let idx = new_start.saturating_sub(1).saturating_add(inner) as usize;
            t.new_lines
                .get(idx)
                .map(|raw| String::from_utf8_lossy(raw).into_owned())
        }
        BlockKind::PlainLines { .. }
        | BlockKind::HexRows { .. }
        | BlockKind::JsonRows { .. }
        | BlockKind::LocationRows { .. } => None,
    }
}

fn diff_change_row_text(
    file: &FileDiff,
    hunk_idx: u32,
    run: (u32, u32, u32, u32),
    inner: u32,
    mode: ViewMode,
) -> Option<String> {
    let (del_start, del_count, add_start, add_count) = run;
    let h = file.hunks().get(hunk_idx as usize)?;
    if mode == ViewMode::Split {
        let right = if inner < add_count {
            h.lines.get(add_start.saturating_add(inner) as usize)
        } else {
            None
        };
        let left = if inner < del_count {
            h.lines.get(del_start.saturating_add(inner) as usize)
        } else {
            None
        };
        let line = right.or(left)?;
        return Some(String::from_utf8_lossy(&line.content).into_owned());
    }
    let idx = if inner < del_count {
        del_start.saturating_add(inner)
    } else {
        add_start.saturating_add(inner.saturating_sub(del_count))
    };
    let line = h.lines.get(idx as usize)?;
    Some(String::from_utf8_lossy(&line.content).into_owned())
}

/// Apply Carbon Canon selection tinting to `grid` for active keyboard visual and/or mouse drags.
pub(crate) fn paint_selection_overlay(
    state: &SeamState,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    tier: ColorTier,
    grid: &mut CellGrid,
) {
    let style = selection_cell_style(tokens, tier);
    if let Some((lo, hi)) = state.selection.visual_range() {
        paint_visual_line_highlight(state, geom, lo, hi, style, grid);
    }
    if let Some(sel) = state.selection.mouse
        && sel.has_span()
    {
        paint_mouse_drag_highlight(sel, geom, style, grid);
    }
}

fn selection_cell_style(tokens: &SemanticTokens, tier: ColorTier) -> SgrStyle {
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

fn paint_mouse_drag_highlight(
    sel: ScreenSelection,
    geom: ViewportGeom,
    style: SgrStyle,
    grid: &mut CellGrid,
) {
    let (sr, _, er, _) = sel.ordered();
    let max_row = er.min(geom.rows.saturating_sub(1));
    let mut row = sr;
    while row <= max_row {
        if let Some((c0, c1)) = sel.row_cols(row) {
            restyle_span(grid, row, c0, c1.min(geom.cols.saturating_sub(1)), style);
        }
        let Some(next) = row.checked_add(1) else {
            break;
        };
        row = next;
    }
}

fn paint_visual_line_highlight(
    state: &SeamState,
    geom: ViewportGeom,
    lo: u32,
    hi: u32,
    style: SgrStyle,
    grid: &mut CellGrid,
) {
    let cols = geom.cols.max(1);
    let rows = geom.rows.max(1);
    let body_rows = rows.saturating_sub(3);
    if body_rows == 0 {
        return;
    }
    let primary = match state.sidebar_dock_for(cols) {
        DockLayout::Split { primary, .. } | DockLayout::Collapsed { primary } => primary,
    };
    let (first_screen_row, visible_count, top_vrow) = visual_viewport_window(state, rows, cols);
    let end_col = primary.end().saturating_sub(1).min(cols.saturating_sub(1));
    for off in 0..visible_count {
        let v_row = top_vrow.saturating_add(u32::from(off));
        if v_row >= lo && v_row <= hi {
            let screen_row = first_screen_row.saturating_add(off);
            restyle_span(grid, screen_row, primary.start, end_col, style);
        }
    }
}

fn visual_viewport_window(state: &SeamState, rows: u16, cols: u16) -> (u16, u16, u32) {
    let body_rows = rows.saturating_sub(3);
    match &state.doc {
        DocumentKind::Hex(h) => {
            let ruler = hex_ruler_rows(rows);
            let count = state.body_rows() as u16;
            let total = u32::try_from(h.row_count()).unwrap_or(0);
            let max_top = total.saturating_sub(u32::from(count).max(1));
            (
                2u16.saturating_add(ruler),
                count,
                state.nav.scroll_top.min(max_top),
            )
        }
        DocumentKind::JsonStream(j) => {
            let total = u32::try_from(j.visible_row_count()).unwrap_or(0);
            let top = if j.view_mode == JsonViewMode::Table {
                0
            } else {
                let cursor = state.nav.scroll_top.min(total.saturating_sub(1));
                cursor
                    .saturating_sub(u32::from(body_rows) / 2)
                    .min(total.saturating_sub(u32::from(body_rows)))
            };
            (2, body_rows, top)
        }
        DocumentKind::Locations(l) => {
            let total = u32::try_from(l.len()).unwrap_or(0);
            let cursor = state.nav.scroll_top.min(total.saturating_sub(1));
            let top = cursor
                .saturating_sub(u32::from(body_rows) / 2)
                .min(total.saturating_sub(u32::from(body_rows)));
            (2, body_rows, top)
        }
        DocumentKind::Diff(_) | DocumentKind::PlainText(_) => {
            let mode = state.effective_mode_for(cols);
            let total = state.vidx.total_rows(mode);
            let max_top = total.saturating_sub(u32::from(body_rows).max(1));
            (2, body_rows, state.nav.scroll_top.min(max_top))
        }
    }
}

fn restyle_span(grid: &mut CellGrid, row: u16, c0: u16, c1: u16, style: SgrStyle) {
    let mut col = c0;
    while col <= c1 {
        grid.restyle(col, row, style);
        let Some(next) = col.checked_add(1) else {
            break;
        };
        col = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::parse_unified_patch;
    use crate::reducer::{SeamAction, SeamEvent, SeamReducer, SeamUiConfig};
    use crate::reducer_search::osc52_sequence;
    use crate::render::paint_seam_frame;
    use crate::virtual_index::{DiffDocument, PlainDocument};
    use collet_term::{PaletteId, SemanticTokens};
    use collet_tui::{InputEvent, KeyCode, Modifiers, MouseKind, Reducer};

    #[test]
    fn plain_mouse_drag_skips_line_numbers_and_copies_on_release() {
        let doc = DocumentKind::PlainText(PlainDocument::new(
            "demo.txt",
            vec![
                b"alpha line one".to_vec(),
                b"beta line two".to_vec(),
                b"gamma line three".to_vec(),
            ],
            false,
        ));
        let mut state = SeamState::new(doc, SeamUiConfig::default(), false);
        state.nav.viewport_cols = 80;
        state.nav.viewport_rows = 10;
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let mut grid = CellGrid::new(80, 10);
        let _ = paint_seam_frame(
            &state,
            ViewportGeom::new(80, 10),
            &tokens,
            ColorTier::TrueColor,
            &mut grid,
        );

        let code_col = lineno_gutter_width(state.vidx.max_lineno) + 2;
        let (s1, a1) = SeamReducer::reduce(
            state,
            SeamEvent::Input(InputEvent::Mouse {
                kind: MouseKind::LeftDown,
                col: code_col,
                row: 2,
                mods: Modifiers::NONE,
            }),
        );
        assert!(a1.is_empty());
        let (s2, a2) = SeamReducer::reduce(
            s1,
            SeamEvent::Input(InputEvent::Mouse {
                kind: MouseKind::LeftDrag,
                col: code_col + 8,
                row: 3,
                mods: Modifiers::NONE,
            }),
        );
        assert!(a2.is_empty());
        let (_, a3) = SeamReducer::reduce(
            s2,
            SeamEvent::Input(InputEvent::Mouse {
                kind: MouseKind::LeftUp,
                col: code_col + 8,
                row: 3,
                mods: Modifiers::NONE,
            }),
        );
        let sel = a3
            .into_iter()
            .find_map(|a| match a {
                SeamAction::CopyScreenSelection(sel) => Some(sel),
                _ => None,
            })
            .expect("LeftUp after drag must emit CopyScreenSelection");
        assert_eq!(
            extract_grid_selection(&grid, sel),
            "alpha line one\nbeta line"
        );
    }

    #[test]
    fn split_diff_right_pane_drag_never_bleeds_into_left_pane() {
        let patch = "\
diff --git a/src/lib.rs b/src/lib.rs
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1,2 +1,2 @@
-let old_alpha = 1;
-let old_beta = 2;
+let new_alpha = 10;
+let new_beta = 20;
";
        let files = parse_unified_patch(patch.as_bytes());
        let doc = DocumentKind::Diff(DiffDocument::new("test", files));
        let mut state = SeamState::new(
            doc,
            SeamUiConfig {
                initial_mode: ViewMode::Split,
                hide_sidebar: true,
                pick_hunk: false,
                locate: None,
            },
            false,
        );
        state.nav.viewport_cols = 100;
        state.nav.viewport_rows = 12;
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let mut grid = CellGrid::new(100, 12);
        let _ = paint_seam_frame(
            &state,
            ViewportGeom::new(100, 12),
            &tokens,
            ColorTier::TrueColor,
            &mut grid,
        );

        let sg = compute_split_geom(100, state.vidx.max_lineno).expect("split geom");
        let divider = sg.left_gutter + 1 + sg.left_code;
        let right_code_col = divider + 1 + sg.right_gutter + 3;
        let (p0, p1) = pane_bounds_for_click(&state, right_code_col, 4);
        assert_eq!(p0, right_code_col);
        assert_eq!(p1, 100);
        let sel = ScreenSelection {
            anchor_col: right_code_col,
            anchor_row: 4,
            focus_col: right_code_col + 18,
            focus_row: 5,
            pane_start_col: p0,
            pane_end_col: p1,
        };
        let extracted = extract_grid_selection(&grid, sel);
        assert!(
            extracted.contains("let new_alpha = 10;"),
            "got: {extracted}"
        );
        assert!(extracted.contains("let new_beta = 20;"), "got: {extracted}");
        assert!(!extracted.contains("old_alpha"), "bled left: {extracted}");
    }

    #[test]
    fn visual_line_select_yanks_full_range_and_esc_cancels() {
        let doc = DocumentKind::PlainText(PlainDocument::new(
            "notes.txt",
            vec![
                b"line zero".to_vec(),
                b"line one".to_vec(),
                b"line two".to_vec(),
                b"line three".to_vec(),
            ],
            false,
        ));
        let mut state = SeamState::new(doc, SeamUiConfig::default(), false);
        state.nav.viewport_cols = 80;
        state.nav.viewport_rows = 4;

        let (s, _) = SeamReducer::reduce(
            state,
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Char('v'),
                mods: Modifiers::NONE,
            }),
        );
        assert_eq!(s.selection.visual, Some((0, 0)));

        let (s, _) = SeamReducer::reduce(
            s,
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Char('j'),
                mods: Modifiers::NONE,
            }),
        );
        let (s, _) = SeamReducer::reduce(
            s,
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Char('j'),
                mods: Modifiers::NONE,
            }),
        );
        assert_eq!(s.selection.visual, Some((0, 2)));
        let (s, actions) = SeamReducer::reduce(
            s,
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Char('y'),
                mods: Modifiers::NONE,
            }),
        );
        assert_eq!(s.selection.visual, None);
        assert_eq!(
            actions,
            vec![SeamAction::YankOsc52(osc52_sequence(
                "line zero\nline one\nline two"
            ))]
        );
        assert_eq!(s.toast.as_deref(), Some("copied 3 lines (27 chars)"));

        // Enter visual mode again and cancel with Esc without quitting
        let (s, _) = SeamReducer::reduce(
            s,
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Char('V'),
                mods: Modifiers::NONE,
            }),
        );
        assert!(s.selection.visual.is_some());
        let (s, esc_actions) = SeamReducer::reduce(
            s,
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Escape,
                mods: Modifiers::NONE,
            }),
        );
        assert!(esc_actions.is_empty());
        assert_eq!(s.selection.visual, None);
    }

    #[test]
    fn grid_selection_skips_wide_continuation_cells() {
        let mut grid = CellGrid::new(20, 3);
        grid.put_str(0, 0, 20, "a漢b", SgrStyle::PLAIN);
        let sel = ScreenSelection {
            anchor_col: 0,
            anchor_row: 0,
            focus_col: 4,
            focus_row: 0,
            pane_start_col: 0,
            pane_end_col: 20,
        };
        assert_eq!(extract_grid_selection(&grid, sel), "a漢b");
    }
}
