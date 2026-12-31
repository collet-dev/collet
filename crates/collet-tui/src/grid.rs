//! Index-free 2D `CellGrid` double buffer preserving the wide-char continuation invariant
//! (RFC-0001 §3.3).

use collet_term::{SgrStyle, grapheme_width, sanitize};
use unicode_segmentation::UnicodeSegmentation;

use crate::cell::{Cell, CellWidth, InlineGrapheme};

/// Index-free 2D terminal cell buffer with inline grapheme storage and spill arena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellGrid {
    cols: u16,
    rows: u16,
    cells: Vec<Cell>,
    spill: Vec<String>,
}

fn cell_index(cols: u16, rows: u16, col: u16, row: u16) -> Option<usize> {
    if col >= cols || row >= rows {
        return None;
    }
    usize::from(row)
        .checked_mul(usize::from(cols))?
        .checked_add(usize::from(col))
}

fn set_blank_at(cells: &mut [Cell], cols: u16, rows: u16, col: u16, row: u16) {
    if let Some(idx) = cell_index(cols, rows, col, row)
        && let Some(slot) = cells.get_mut(idx)
    {
        *slot = Cell::blank(slot.style);
    }
}

fn clear_wide_pair_at(cells: &mut [Cell], cols: u16, rows: u16, col: u16, row: u16) {
    let Some(idx) = cell_index(cols, rows, col, row) else {
        return;
    };
    let width = match cells.get(idx) {
        Some(c) => c.width,
        None => return,
    };
    match width {
        CellWidth::Narrow => {}
        CellWidth::WideLead => {
            set_blank_at(cells, cols, rows, col, row);
            if let Some(next_col) = col.checked_add(1) {
                set_blank_at(cells, cols, rows, next_col, row);
            }
        }
        CellWidth::WideContinuation => {
            set_blank_at(cells, cols, rows, col, row);
            if let Some(prev_col) = col.checked_sub(1) {
                set_blank_at(cells, cols, rows, prev_col, row);
            }
        }
    }
}

impl CellGrid {
    /// Allocate a blank `cols x rows` cell grid.
    #[must_use]
    pub fn new(cols: u16, rows: u16) -> Self {
        let total = usize::from(cols).saturating_mul(usize::from(rows));
        Self {
            cols,
            rows,
            cells: vec![Cell::default(); total],
            spill: Vec::new(),
        }
    }

    /// Grid width in columns.
    #[must_use]
    pub const fn cols(&self) -> u16 {
        self.cols
    }

    /// Grid height in rows.
    #[must_use]
    pub const fn rows(&self) -> u16 {
        self.rows
    }

    /// Reset all cells to blank spaces with `style` and clear the spill arena.
    pub fn clear(&mut self, style: SgrStyle) {
        self.cells.fill(Cell::blank(style));
        self.spill.clear();
    }

    /// Resize the grid and reset all cells to blank spaces with `style`.
    pub fn resize(&mut self, cols: u16, rows: u16, style: SgrStyle) {
        self.cols = cols;
        self.rows = rows;
        let total = usize::from(cols).saturating_mul(usize::from(rows));
        self.cells.clear();
        self.cells.resize(total, Cell::blank(style));
        self.spill.clear();
    }

    /// Total read-only cell lookup; returns `None` if `(col, row)` is out of bounds.
    #[must_use]
    pub fn get(&self, col: u16, row: u16) -> Option<&Cell> {
        let idx = cell_index(self.cols, self.rows, col, row)?;
        self.cells.get(idx)
    }

    /// Resolve a cell's UTF-8 grapheme string (inline or from the spill arena).
    #[must_use]
    pub fn cell_str<'a>(&'a self, cell: &'a Cell) -> &'a str {
        match &cell.grapheme {
            InlineGrapheme::Inline { .. } => cell.grapheme.as_inline_str().unwrap_or(" "),
            InlineGrapheme::Spill(idx) => self
                .spill
                .get(*idx as usize)
                .map(String::as_str)
                .unwrap_or(" "),
        }
    }

    fn intern_grapheme(&mut self, g: &str) -> InlineGrapheme {
        if let Some(inline) = InlineGrapheme::try_inline(g) {
            return inline;
        }
        let idx = self.spill.len();
        if let Ok(idx32) = u32::try_from(idx) {
            self.spill.push(g.to_string());
            InlineGrapheme::Spill(idx32)
        } else {
            InlineGrapheme::SPACE
        }
    }

    /// Write a single sanitized grapheme at `(col, row)`.
    ///
    /// Out-of-bounds coordinates are total no-ops. Overwriting either half of an existing
    /// 2-column glyph clears both halves first, and a 2-column glyph at the rightmost column
    /// degrades to a styled blank space so no orphan `WideLead` can ever exist.
    pub fn set(&mut self, col: u16, row: u16, grapheme: &str, style: SgrStyle) {
        let Some(idx) = cell_index(self.cols, self.rows, col, row) else {
            return;
        };
        let clean = sanitize(grapheme);
        let w = grapheme_width(&clean);
        if w == 0 {
            return;
        }
        clear_wide_pair_at(&mut self.cells, self.cols, self.rows, col, row);
        if w >= 2 {
            let Some(next_col) = col.checked_add(1) else {
                if let Some(slot) = self.cells.get_mut(idx) {
                    *slot = Cell::blank(style);
                }
                return;
            };
            let Some(next_idx) = cell_index(self.cols, self.rows, next_col, row) else {
                if let Some(slot) = self.cells.get_mut(idx) {
                    *slot = Cell::blank(style);
                }
                return;
            };
            clear_wide_pair_at(&mut self.cells, self.cols, self.rows, next_col, row);
            let stored = self.intern_grapheme(&clean);
            if let Some(slot) = self.cells.get_mut(idx) {
                *slot = Cell {
                    grapheme: stored,
                    style,
                    width: CellWidth::WideLead,
                };
            }
            if let Some(slot) = self.cells.get_mut(next_idx) {
                *slot = Cell::continuation(style);
            }
        } else {
            let stored = self.intern_grapheme(&clean);
            if let Some(slot) = self.cells.get_mut(idx) {
                *slot = Cell {
                    grapheme: stored,
                    style,
                    width: CellWidth::Narrow,
                };
            }
        }
    }

    /// Sanitize `text` and write extended grapheme clusters starting at `(col, row)`,
    /// stopping at `max_cols` or the grid edge. Returns columns written.
    pub fn put_str(
        &mut self,
        col: u16,
        row: u16,
        max_cols: u16,
        text: &str,
        style: SgrStyle,
    ) -> u16 {
        if row >= self.rows || col >= self.cols || max_cols == 0 {
            return 0;
        }
        let clean = sanitize(text);
        let limit = col.saturating_add(max_cols).min(self.cols);
        let mut cur = col;
        for g in clean.graphemes(true) {
            let w = grapheme_width(g);
            if w == 0 {
                continue;
            }
            let w16 = u16::try_from(w).unwrap_or(2);
            if cur.saturating_add(w16) > limit {
                break;
            }
            self.set(cur, row, g, style);
            cur = cur.saturating_add(w16);
        }
        cur.saturating_sub(col)
    }

    /// Update only the [`SgrStyle`] of the cell at `(col, row)` (and its wide pair if wide),
    /// preserving the stored grapheme and wide-char continuation invariant.
    pub fn restyle(&mut self, col: u16, row: u16, style: SgrStyle) {
        let Some(idx) = cell_index(self.cols, self.rows, col, row) else {
            return;
        };
        let width = match self.cells.get(idx) {
            Some(c) => c.width,
            None => return,
        };
        if let Some(slot) = self.cells.get_mut(idx) {
            slot.style = style;
        }
        match width {
            CellWidth::Narrow => {}
            CellWidth::WideLead => {
                if let Some(next_col) = col.checked_add(1)
                    && let Some(next_idx) = cell_index(self.cols, self.rows, next_col, row)
                    && let Some(slot) = self.cells.get_mut(next_idx)
                {
                    slot.style = style;
                }
            }
            CellWidth::WideContinuation => {
                if let Some(prev_col) = col.checked_sub(1)
                    && let Some(prev_idx) = cell_index(self.cols, self.rows, prev_col, row)
                    && let Some(slot) = self.cells.get_mut(prev_idx)
                {
                    slot.style = style;
                }
            }
        }
    }

    /// Fill an entire row with blank spaces in `style`.
    pub fn fill_row(&mut self, row: u16, style: SgrStyle) {
        if row >= self.rows {
            return;
        }
        let blank = Cell::blank(style);
        let mut col: u16 = 0;
        while col < self.cols {
            if let Some(idx) = cell_index(self.cols, self.rows, col, row)
                && let Some(slot) = self.cells.get_mut(idx)
            {
                *slot = blank;
            }
            col += 1;
        }
    }

    /// Return the sequence of [`CellWidth`] roles for `row` (empty if out of bounds).
    #[must_use]
    pub fn row_widths(&self, row: u16) -> Vec<CellWidth> {
        if row >= self.rows {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(usize::from(self.cols));
        let mut col: u16 = 0;
        while col < self.cols {
            if let Some(cell) = self.get(col, row) {
                out.push(cell.width);
            }
            col += 1;
        }
        out
    }

    /// Verify the wide-character continuation invariant across every row in the grid.
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        let mut row: u16 = 0;
        while row < self.rows {
            if !self.is_row_well_formed(row) {
                return false;
            }
            row += 1;
        }
        true
    }

    fn is_row_well_formed(&self, row: u16) -> bool {
        let mut col: u16 = 0;
        while col < self.cols {
            let Some(cell) = self.get(col, row) else {
                return false;
            };
            match cell.width {
                CellWidth::Narrow => col += 1,
                CellWidth::WideLead => {
                    let next_ok = col
                        .checked_add(1)
                        .and_then(|nc| self.get(nc, row))
                        .is_some_and(|c| c.width == CellWidth::WideContinuation);
                    if !next_ok {
                        return false;
                    }
                    col += 2;
                }
                CellWidth::WideContinuation => return false,
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_glyph_half_overwrite_clears_both_halves() {
        let mut g = CellGrid::new(6, 1);
        g.set(1, 0, "漢", SgrStyle::PLAIN);
        assert_eq!(g.get(1, 0).unwrap().width, CellWidth::WideLead);
        assert_eq!(g.get(2, 0).unwrap().width, CellWidth::WideContinuation);
        assert!(g.is_well_formed());

        // Overwriting right half clears left half to space.
        g.set(2, 0, "x", SgrStyle::PLAIN);
        assert_eq!(g.get(1, 0).unwrap().width, CellWidth::Narrow);
        assert_eq!(g.cell_str(g.get(1, 0).unwrap()), " ");
        assert_eq!(g.cell_str(g.get(2, 0).unwrap()), "x");
        assert!(g.is_well_formed());

        // Wide glyph at rightmost edge degrades safely to space.
        g.set(5, 0, "字", SgrStyle::PLAIN);
        assert_eq!(g.get(5, 0).unwrap().width, CellWidth::Narrow);
        assert!(g.is_well_formed());
    }

    #[test]
    fn long_zwj_grapheme_spills_cleanly() {
        let mut g = CellGrid::new(6, 1);
        let family = "👩\u{200D}👩\u{200D}👧\u{200D}👦";
        assert!(family.len() > 12);
        g.set(0, 0, family, SgrStyle::PLAIN);
        assert_eq!(g.cell_str(g.get(0, 0).unwrap()), family);
        assert_eq!(g.get(0, 0).unwrap().width, CellWidth::WideLead);
        assert_eq!(g.get(1, 0).unwrap().width, CellWidth::WideContinuation);
        assert!(g.is_well_formed());
    }
}
