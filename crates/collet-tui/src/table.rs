//! Aligned table column layout with mandatory `>= 2`-cell gutters and shared numeric
//! right-edge placement mirroring `Collet.Draw` Law IV (RFC-0006 §4.5).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SgrStyle, display_width};

use crate::dock::ColSpan;
use crate::grid::CellGrid;
use crate::layout::columns::{ColumnSpec, apportion_table};
use crate::layout::cut;

/// Horizontal cell alignment within an [`AlignedColumns`] span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnAlign {
    Left,
    Right,
}

/// Column sizing spec paired with its header & data alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlignedColumnSpec {
    pub spec: ColumnSpec,
    pub align: ColumnAlign,
}

impl AlignedColumnSpec {
    /// Fixed-width left-aligned column.
    #[must_use]
    pub const fn fixed_left(width: u16) -> Self {
        Self {
            spec: ColumnSpec::fixed(width),
            align: ColumnAlign::Left,
        }
    }

    /// Fixed-width right-aligned numeric column.
    #[must_use]
    pub const fn fixed_right(width: u16) -> Self {
        Self {
            spec: ColumnSpec::fixed(width),
            align: ColumnAlign::Right,
        }
    }

    /// Flexible column with explicit alignment.
    #[must_use]
    pub const fn flex(min_width: u16, max_width: u16, weight: u16, align: ColumnAlign) -> Self {
        Self {
            spec: ColumnSpec::flex(min_width, max_width, weight),
            align,
        }
    }
}

/// Concrete `[start, start + len)` placement of a single clipped cell value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellPlacement {
    pub start: u16,
    pub len: u16,
}

/// Compute disjoint column spans starting at `left_pad` with `effective_gutter = max(raw_gutter, 2)`.
///
/// Mirrors `Collet.Draw.layoutAlignedColumns`.
#[must_use]
pub fn layout_aligned_columns(
    specs: &[ColumnSpec],
    cols: u16,
    left_pad: u16,
    raw_gutter: u16,
) -> Vec<ColSpan> {
    if specs.is_empty() {
        return Vec::new();
    }
    let gutter = raw_gutter.max(2);
    let inner_cols = cols.saturating_sub(left_pad);
    let widths = apportion_table(specs, inner_cols, gutter);
    let mut spans = Vec::with_capacity(widths.len());
    let mut x = left_pad;
    for w in widths {
        spans.push(ColSpan::new(x, w));
        x = x.saturating_add(w).saturating_add(gutter);
    }
    spans
}

/// Place a text item of display width `content_w` inside `span` using `align`.
///
/// Mirrors `Collet.Draw.placeAlignedCell`: for `ColumnAlign::Right`,
/// `placement.start + placement.len == span.start + span.len` for both headers and values.
#[must_use]
pub const fn place_aligned_cell(
    span: ColSpan,
    align: ColumnAlign,
    content_w: u16,
) -> CellPlacement {
    let w = if content_w > span.len {
        span.len
    } else {
        content_w
    };
    match align {
        ColumnAlign::Left => CellPlacement {
            start: span.start,
            len: w,
        },
        ColumnAlign::Right => CellPlacement {
            start: span.start.saturating_add(span.len.saturating_sub(w)),
            len: w,
        },
    }
}

/// Precomputed table column geometry enforcing identical header and cell right edges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlignedColumns {
    spans: Vec<ColSpan>,
    aligns: Vec<ColumnAlign>,
    gutter: u16,
}

impl AlignedColumns {
    /// Compute aligned column spans across `cols` starting at `left_pad` with `gutter >= 2`.
    #[must_use]
    pub fn new(specs: &[AlignedColumnSpec], cols: u16, left_pad: u16, raw_gutter: u16) -> Self {
        let raw_specs: Vec<ColumnSpec> = specs.iter().map(|s| s.spec).collect();
        let aligns: Vec<ColumnAlign> = specs.iter().map(|s| s.align).collect();
        let gutter = raw_gutter.max(2);
        let spans = layout_aligned_columns(&raw_specs, cols, left_pad, gutter);
        Self {
            spans,
            aligns,
            gutter,
        }
    }

    /// Resolved column spans.
    #[must_use]
    pub fn spans(&self) -> &[ColSpan] {
        &self.spans
    }

    /// Column alignments matching [`Self::spans`].
    #[must_use]
    pub fn aligns(&self) -> &[ColumnAlign] {
        &self.aligns
    }

    /// Effective gutter (`>= 2`).
    #[must_use]
    pub const fn gutter(&self) -> u16 {
        self.gutter
    }

    /// Lookup a column span by index without panicking.
    #[must_use]
    pub fn span(&self, col_idx: usize) -> Option<ColSpan> {
        self.spans.get(col_idx).copied()
    }

    /// Paint a single header or data cell using the column's declared alignment.
    pub fn paint_cell(
        &self,
        grid: &mut CellGrid,
        row: u16,
        col_idx: usize,
        text: &str,
        style: SgrStyle,
    ) {
        let (Some(&span), Some(&align)) = (self.spans.get(col_idx), self.aligns.get(col_idx))
        else {
            return;
        };
        if span.len == 0 {
            return;
        }
        let fitted = cut::fit_back(usize::from(span.len), text);
        let fitted_w = u16::try_from(display_width(&fitted)).unwrap_or(span.len);
        let place = place_aligned_cell(span, align, fitted_w);
        grid.put_str(place.start, row, place.len, &fitted, style);
    }

    /// Paint an entire row of `(text, style)` pairs into their corresponding aligned columns.
    pub fn paint_row(&self, grid: &mut CellGrid, row: u16, cells: &[(&str, SgrStyle)]) {
        for (idx, &(text, style)) in cells.iter().enumerate() {
            self.paint_cell(grid, row, idx, text, style);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_aligned_headers_and_values_share_identical_right_edge() {
        let specs = [
            AlignedColumnSpec::fixed_right(6),
            AlignedColumnSpec::fixed_left(8),
            AlignedColumnSpec::fixed_right(6),
            AlignedColumnSpec::flex(10, 0, 1, ColumnAlign::Left),
        ];
        let cols = AlignedColumns::new(&specs, 60, 2, 1);
        assert_eq!(cols.gutter(), 2);
        let mut grid = CellGrid::new(60, 2);
        cols.paint_row(
            &mut grid,
            0,
            &[
                ("PID", SgrStyle::PLAIN),
                ("USER", SgrStyle::PLAIN),
                ("CPU%", SgrStyle::PLAIN),
                ("COMMAND", SgrStyle::PLAIN),
            ],
        );
        cols.paint_row(
            &mut grid,
            1,
            &[
                ("14820", SgrStyle::PLAIN),
                ("tarek", SgrStyle::PLAIN),
                ("98.4", SgrStyle::PLAIN),
                ("cargo test", SgrStyle::PLAIN),
            ],
        );
        // PID span is 2..8 => rightmost char at col 7 for both "PID" and "14820"
        assert_eq!(grid.cell_str(grid.get(7, 0).unwrap()), "D");
        assert_eq!(grid.cell_str(grid.get(7, 1).unwrap()), "0");
        // 2-cell gutter at cols 8 and 9 must be spaces
        assert_eq!(grid.cell_str(grid.get(8, 0).unwrap()), " ");
        assert_eq!(grid.cell_str(grid.get(9, 0).unwrap()), " ");
    }
}
