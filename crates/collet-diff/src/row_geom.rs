//! Screen geometry of logical rows: viewport window, `char index -> screen cell`, and its
//! inverse for click-to-place (RFC-0014 §2, Issues #49 & #51).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_schema::format_loc_text;
use collet_term::{display_width_sanitized, grapheme_width, is_forbidden_control, sanitize};
use collet_tui::{DockLayout, ViewportGeom};
use unicode_segmentation::UnicodeSegmentation;

use crate::cursor::{DiffPane, Pos};
use crate::hex::HexDisplayRow;
use crate::hex_render::{hex_decode_dock_rows, hex_ruler_rows};
use crate::json_doc::{JsonStreamDoc, JsonViewMode, build_json_aligned_columns};
use crate::reducer::SeamState;
use crate::render_locations::compute_path_width;
use crate::row_text::{DiffRowKind, resolve_diff_row, row_text};
use crate::virtual_index::{DocumentKind, SplitGeom, compute_split_geom, lineno_gutter_width};

/// Rows pinned above the scrolling body of a JSON table (header + rule).
pub(crate) const JSON_TABLE_HEADER_ROWS: u32 = 2;

/// Visible slice of the document body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BodyWindow {
    /// First body row on screen.
    pub screen_top: u16,
    pub height: u16,
    /// First virtual row, already clamped to the document.
    pub top: u32,
    pub total: u32,
    /// Leading virtual rows that never scroll away.
    pub pinned: u32,
}

impl BodyWindow {
    /// Virtual row painted at body offset `off`.
    pub(crate) const fn row_at(self, off: u16) -> Option<u32> {
        let off = off as u32;
        let row = if off < self.pinned {
            off
        } else {
            self.top.saturating_add(off)
        };
        if row < self.total { Some(row) } else { None }
    }

    /// Screen row showing virtual row `row`, if visible.
    pub(crate) fn screen_row(self, row: u32) -> Option<u16> {
        let off = if row < self.pinned {
            row
        } else {
            row.checked_sub(self.top)?
        };
        if row >= self.total
            || off >= u32::from(self.height)
            || (row >= self.pinned && off < self.pinned)
        {
            return None;
        }
        self.screen_top.checked_add(u16::try_from(off).ok()?)
    }
}

/// Rows pinned at the top of the body for `doc`.
pub(crate) fn pinned_rows(doc: &DocumentKind) -> u32 {
    match doc {
        DocumentKind::JsonStream(j) if j.view_mode == JsonViewMode::Table && j.table.is_some() => {
            JSON_TABLE_HEADER_ROWS
        }
        _ => 0,
    }
}

/// Compute the visible body window of `state` painted at `geom`.
pub(crate) fn body_window(state: &SeamState, geom: ViewportGeom) -> BodyWindow {
    let rows = geom.rows.max(1);
    let base = rows.saturating_sub(3);
    let (ruler, dock) = if matches!(state.doc, DocumentKind::Hex(_)) {
        (hex_ruler_rows(rows), hex_decode_dock_rows(rows))
    } else {
        (0, 0)
    };
    let height = base.saturating_sub(ruler).saturating_sub(dock);
    let total = state.vidx.total_rows(state.effective_mode_for(geom.cols));
    BodyWindow {
        screen_top: 2u16.saturating_add(ruler),
        height,
        top: state
            .nav
            .scroll_top
            .min(total.saturating_sub(u32::from(height).max(1))),
        total,
        pinned: pinned_rows(&state.doc),
    }
}

/// Contiguous painted run of a logical row starting at char index `start`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RowSegment {
    pub start: u32,
    pub x: u16,
    pub width: u16,
    pub fit: SegmentFit,
}

/// How an overlong segment is clipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SegmentFit {
    /// Horizontally scrolled by `nav.h_scroll` (code panes).
    Scrolled,
    /// Tail replaced by an ellipsis.
    Head,
    /// Head replaced by an ellipsis (paths).
    Tail,
}

/// Primary (non-sidebar) `(start column, width)` at `cols`.
pub(crate) fn primary_span(state: &SeamState, cols: u16) -> (u16, u16) {
    match state.sidebar_dock_for(cols) {
        DockLayout::Split { primary, .. } | DockLayout::Collapsed { primary } => {
            (primary.start, primary.len)
        }
    }
}

/// `(code start, code width, row half start)` of one Split pane.
pub(crate) const fn split_code_span(base: u16, geom: SplitGeom, pane: DiffPane) -> (u16, u16, u16) {
    let (half, gutter, code) = match pane {
        DiffPane::Left => (base, geom.left_gutter, geom.left_code),
        DiffPane::Right => (
            base.saturating_add(geom.left_gutter)
                .saturating_add(geom.left_code)
                .saturating_add(2),
            geom.right_gutter,
            geom.right_code,
        ),
    };
    (
        half.saturating_add(gutter).saturating_add(3),
        code.saturating_sub(3),
        half,
    )
}

fn char_len(s: &str) -> u32 {
    u32::try_from(s.chars().count()).unwrap_or(u32::MAX)
}

fn diff_segments(state: &SeamState, cols: u16, row: u32) -> Vec<RowSegment> {
    let mode = state.effective_mode_for(cols);
    let (base, pane_cols) = primary_span(state, cols);
    let ln_w = lineno_gutter_width(state.vidx.max_lineno);
    let end = base.saturating_add(pane_cols);
    let code = |x: u16, width: u16| {
        vec![RowSegment {
            start: 0,
            x,
            width,
            fit: SegmentFit::Scrolled,
        }]
    };
    let until_end = |x: u16| end.saturating_sub(x);
    let banner = base.saturating_add(2);
    let Some(r) = resolve_diff_row(state, mode, state.cursor.active_pane, row) else {
        return Vec::new();
    };
    match r.kind {
        DiffRowKind::Code(c) => {
            if let Some(pane) = c.half
                && let Some(sg) = compute_split_geom(pane_cols, state.vidx.max_lineno)
            {
                let (x, width, _) = split_code_span(base, sg, pane);
                return code(x, width);
            }
            let x = base
                .saturating_add(ln_w.saturating_mul(2))
                .saturating_add(8);
            code(x, until_end(x))
        }
        DiffRowKind::GapLine { .. } => {
            let x = banner.saturating_add(ln_w);
            code(x, until_end(x))
        }
        DiffRowKind::HunkHeader(h) => {
            let range = format!(
                "@@ -{},{} +{},{} @@",
                h.old_start, h.old_count, h.new_start, h.new_count
            );
            let x = if state.ui.pick_hunk {
                banner.saturating_add(2)
            } else {
                banner
            };
            let range_len = u16::try_from(range.len()).unwrap_or(u16::MAX);
            let ctx_x = x.saturating_add(range_len).saturating_add(2);
            vec![
                RowSegment {
                    start: 0,
                    x,
                    width: range_len.min(until_end(x)),
                    fit: SegmentFit::Head,
                },
                RowSegment {
                    start: u32::from(range_len).saturating_add(1),
                    x: ctx_x,
                    width: until_end(ctx_x),
                    fit: SegmentFit::Head,
                },
            ]
        }
        DiffRowKind::FileHeader => vec![RowSegment {
            start: 0,
            x: banner,
            width: file_header_path_cols(r.file, pane_cols),
            fit: SegmentFit::Tail,
        }],
        DiffRowKind::Notice | DiffRowKind::Gap { .. } => vec![RowSegment {
            start: 0,
            x: banner,
            width: until_end(banner),
            fit: SegmentFit::Head,
        }],
    }
}

/// Columns available to the path in a file banner of `pane_cols`.
pub(crate) fn file_header_path_cols(file: &crate::model::FileDiff, pane_cols: u16) -> u16 {
    let digits = |n: u32| u16::try_from(n.to_string().len()).unwrap_or(0);
    let stats = digits(file.lines_added)
        .saturating_add(digits(file.lines_deleted))
        .saturating_add(4);
    let r_pad: u16 = if pane_cols >= 60 { 2 } else { 1 };
    pane_cols.saturating_sub(stats.saturating_add(r_pad).saturating_add(4))
}

fn hex_segments(state: &SeamState, cols: u16, row: u32) -> Vec<RowSegment> {
    let DocumentKind::Hex(ref h) = state.doc else {
        return Vec::new();
    };
    let head = |start: u32, x: u16, width: u16| RowSegment {
        start,
        x,
        width: width.min(cols.saturating_sub(x)),
        fit: SegmentFit::Head,
    };
    if !matches!(
        h.display_row(row as usize),
        Some(HexDisplayRow::Data { .. })
    ) {
        return vec![head(0, if cols >= 86 { 15 } else { 2 }, cols)];
    }
    // `00000000 │ xx*8  xx*8 │ ascii` versus the painted offset / hex / ASCII columns.
    let mut out = vec![head(0, 2, 9), head(9, 12, 2), head(11, 15, 50)];
    if cols > 68 {
        out.push(head(60, 65, 2));
        out.push(head(62, 68, 16));
    }
    out
}

fn json_segments(doc: &JsonStreamDoc, cols: u16, row: u32) -> Vec<RowSegment> {
    let head = |start: u32, x: u16, width: u16| RowSegment {
        start,
        x,
        width,
        fit: SegmentFit::Head,
    };
    let whole = vec![head(0, 2, cols.saturating_sub(2))];
    let Some(tbl) = doc.table.as_ref() else {
        return whole;
    };
    if doc.view_mode != JsonViewMode::Table || row == 1 {
        return whole;
    }
    let cells = if row == 0 {
        Some(&tbl.headers)
    } else {
        tbl.rows.get(row.saturating_sub(2) as usize)
    };
    let Some(cells) = cells else {
        return whole;
    };
    let (aligned, _) = build_json_aligned_columns(tbl, cols, 2);
    let mut start = 0u32;
    let mut out = Vec::with_capacity(cells.len());
    for (idx, cell) in cells.iter().enumerate() {
        if let (Some(span), Some(&align)) = (aligned.span(idx), aligned.aligns().get(idx)) {
            let w = u16::try_from(display_width_sanitized(cell)).unwrap_or(span.len);
            let place = collet_tui::place_aligned_cell(span, align, w.min(span.len));
            out.push(head(start, place.start, place.len));
        }
        // Cells are joined with " │ ".
        start = start
            .saturating_add(char_len(&sanitize(cell)))
            .saturating_add(3);
    }
    out
}

/// Painted segments of virtual row `row` at `cols`, ordered by `start` and by screen column.
pub(crate) fn row_segments(state: &SeamState, cols: u16, row: u32) -> Vec<RowSegment> {
    let (base, pane_cols) = primary_span(state, cols);
    match &state.doc {
        DocumentKind::Diff(_) => diff_segments(state, cols, row),
        DocumentKind::PlainText(_) => {
            let gutter = lineno_gutter_width(state.vidx.max_lineno).saturating_add(2);
            vec![RowSegment {
                start: 0,
                x: base.saturating_add(gutter),
                width: pane_cols.saturating_sub(gutter),
                fit: SegmentFit::Scrolled,
            }]
        }
        DocumentKind::Hex(_) => hex_segments(state, cols, row),
        DocumentKind::JsonStream(j) => json_segments(j, cols, row),
        DocumentKind::Locations(l) => {
            let Some(item) = l.get(row as usize) else {
                return Vec::new();
            };
            let path_w = compute_path_width(l, pane_cols.saturating_sub(8));
            let path_x = base.saturating_add(7);
            let msg_x = path_x.saturating_add(path_w).saturating_add(2);
            let loc_len = char_len(&sanitize(&format_loc_text(item)));
            vec![
                RowSegment {
                    start: 0,
                    x: path_x,
                    width: path_w,
                    fit: SegmentFit::Tail,
                },
                RowSegment {
                    start: loc_len.saturating_add(2),
                    x: msg_x,
                    width: cols.saturating_sub(msg_x),
                    fit: SegmentFit::Head,
                },
            ]
        }
    }
}

/// One grapheme's char index, offset from the segment origin, and cell width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SegCell {
    idx: u32,
    x: u32,
    w: u32,
}

/// Display cells of `text`, with zero-width and control graphemes folded onto the next column.
fn seg_cells(text: &str) -> Vec<SegCell> {
    let mut out = Vec::new();
    let (mut idx, mut x) = (0u32, 0u32);
    for g in text.graphemes(true) {
        let w = if g.chars().any(is_forbidden_control) {
            0
        } else {
            u32::try_from(grapheme_width(g)).unwrap_or(1)
        };
        out.push(SegCell { idx, x, w });
        idx = idx.saturating_add(char_len(g));
        x = x.saturating_add(w);
    }
    out
}

/// Segment cells plus the display offset currently at the segment's left edge.
fn laid_out(text: &str, seg: RowSegment, next: Option<u32>, h_scroll: u16) -> (Vec<SegCell>, i64) {
    let take = next.map_or(usize::MAX, |n| n.saturating_sub(seg.start) as usize);
    let part: String = text.chars().skip(seg.start as usize).take(take).collect();
    let cells = seg_cells(&part);
    let total = cells.last().map_or(0, |c| c.x.saturating_add(c.w));
    let origin = match seg.fit {
        SegmentFit::Head => 0,
        // The painter skips whole graphemes until at least `h_scroll` columns are hidden.
        SegmentFit::Scrolled => cells
            .iter()
            .find(|c| c.x >= u32::from(h_scroll))
            .map_or(i64::from(total), |c| i64::from(c.x)),
        SegmentFit::Tail => i64::from(total.saturating_sub(u32::from(seg.width))),
    };
    (cells, origin)
}

/// Screen cell range `(first column, last column)` painting the inclusive chars `lo..=hi`.
///
/// Off-screen ends clamp to the segment edge; `None` when nothing of the span is on screen.
pub(crate) fn cols_for_chars(
    state: &SeamState,
    geom: ViewportGeom,
    row: u32,
    lo: u32,
    hi: u32,
) -> Option<(u16, u16)> {
    let mode = state.effective_mode_for(geom.cols);
    let text = row_text(state, mode, state.cursor.active_pane, row).unwrap_or_default();
    let segs = row_segments(state, geom.cols, row);
    let mut found: Option<(u16, u16)> = None;
    for (i, seg) in segs.iter().enumerate() {
        let next = segs.get(i.saturating_add(1)).map(|s| s.start);
        if hi < seg.start || next.is_some_and(|n| lo >= n) || seg.width == 0 {
            continue;
        }
        let (cells, origin) = laid_out(&text, *seg, next, state.nav.h_scroll);
        let span = seg_span(&cells, origin, *seg, lo, hi);
        found = match (found, span) {
            (Some((a, b)), Some((c, d))) => Some((a.min(c), b.max(d))),
            (a, b) => a.or(b),
        };
    }
    found
}

fn seg_span(
    cells: &[SegCell],
    origin: i64,
    seg: RowSegment,
    lo: u32,
    hi: u32,
) -> Option<(u16, u16)> {
    let lo = lo.saturating_sub(seg.start);
    let hi = hi.saturating_sub(seg.start);
    // Index of the grapheme containing a char: the last one starting at or before it.
    let at = |idx: u32| {
        let i = cells.partition_point(|c| c.idx <= idx).saturating_sub(1);
        cells.get(i).copied()
    };
    let Some((first, last)) = at(lo).zip(at(hi)) else {
        return Some((seg.x, seg.x));
    };
    let x0 = i64::from(first.x).saturating_sub(origin);
    let x1 = i64::from(last.x)
        .saturating_add(i64::from(last.w.max(1)))
        .saturating_sub(1)
        .saturating_sub(origin);
    let max = i64::from(seg.width).saturating_sub(1);
    // Clipped cells and table separators have no cell of their own: use the segment's edge.
    if seg.fit == SegmentFit::Scrolled && (x1 < 0 || x0 > max) {
        return None;
    }
    let to_col = |x: i64| u16::try_from(x.clamp(0, max)).ok()?.checked_add(seg.x);
    Some((to_col(x0)?, to_col(x1)?))
}

/// Screen cell of document position `pos`, if visible.
pub(crate) fn screen_cell(state: &SeamState, geom: ViewportGeom, pos: Pos) -> Option<(u16, u16)> {
    let row = body_window(state, geom).screen_row(pos.row)?;
    let (x, _) = cols_for_chars(state, geom, pos.row, pos.col, pos.col)?;
    Some((x, row))
}

/// Char index painted at screen column `x` of virtual row `row` (nearest one past either end).
pub(crate) fn char_at_col(state: &SeamState, geom: ViewportGeom, row: u32, x: u16) -> u32 {
    let mode = state.effective_mode_for(geom.cols);
    let text = row_text(state, mode, state.cursor.active_pane, row).unwrap_or_default();
    let segs = row_segments(state, geom.cols, row);
    let i = segs.partition_point(|s| s.x <= x).saturating_sub(1);
    let Some(&seg) = segs.get(i) else {
        return 0;
    };
    let next = segs.get(i.saturating_add(1)).map(|s| s.start);
    let (cells, origin) = laid_out(&text, seg, next, state.nav.h_scroll);
    let want = i64::from(x.saturating_sub(seg.x)).saturating_add(origin);
    cells
        .iter()
        .rfind(|c| c.w > 0 && i64::from(c.x) <= want)
        .map_or(seg.start, |c| seg.start.saturating_add(c.idx))
}

/// Display extent of the cursor char on a horizontally scrolled row: `(offset, width, row width,
/// pane width)`, or `None` on rows that do not pan.
pub(crate) fn cursor_extent(state: &SeamState) -> Option<(u32, u32, u32, u32)> {
    let cols = state.nav.viewport_cols;
    let row = state.cursor.row;
    let segs = row_segments(state, cols, row);
    let seg = *segs.first().filter(|s| s.fit == SegmentFit::Scrolled)?;
    let text =
        row_text(state, state.effective_mode(), state.cursor.active_pane, row).unwrap_or_default();
    let cells = seg_cells(&text);
    let total = cells.last().map_or(0, |c| c.x.saturating_add(c.w));
    let i = cells
        .partition_point(|c| c.idx <= state.cursor.col)
        .saturating_sub(1);
    let (x, w) = cells.get(i).map_or((0, 1), |c| (c.x, c.w.max(1)));
    Some((x, w, total, u32::from(seg.width)))
}
