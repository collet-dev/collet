//! Shared screen-space mouse drag selection, grid text extraction, and OSC 52 clipboard framing
//! used by `seam` and `gauge` copy-on-release (RFC-0014 §6, Issue #53).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_term::SgrStyle;

use crate::cell::CellWidth;
use crate::grid::CellGrid;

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

const fn clamp_u16(val: u16, lo: u16, hi: u16) -> u16 {
    if val < lo {
        lo
    } else if val > hi {
        hi
    } else {
        val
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

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Pure safe RFC 4648 base64 encoder for OSC 52 clipboard payloads (zero external crates).
#[must_use]
pub fn encode_base64(input: &[u8]) -> String {
    let cap = input.len().div_ceil(3).saturating_mul(4);
    let mut out = String::with_capacity(cap);
    for chunk in input.chunks(3) {
        let b0 = chunk.first().copied().unwrap_or(0);
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        let i0 = ((n >> 18) & 0x3F) as usize;
        let i1 = ((n >> 12) & 0x3F) as usize;
        let i2 = ((n >> 6) & 0x3F) as usize;
        let i3 = (n & 0x3F) as usize;
        out.push(char::from(B64_TABLE.get(i0).copied().unwrap_or(b'A')));
        out.push(char::from(B64_TABLE.get(i1).copied().unwrap_or(b'A')));
        if chunk.len() > 1 {
            out.push(char::from(B64_TABLE.get(i2).copied().unwrap_or(b'A')));
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(char::from(B64_TABLE.get(i3).copied().unwrap_or(b'A')));
        } else {
            out.push('=');
        }
    }
    out
}

/// Format an OSC 52 terminal clipboard sequence (`\x1b]52;c;<base64>\x07`).
#[must_use]
pub fn osc52_sequence(payload: &str) -> String {
    let b64 = encode_base64(payload.as_bytes());
    format!("\x1b]52;c;{b64}\x07")
}

/// Restyle every cell covered by a mouse drag `sel`, preserving glyphs.
pub fn restyle_screen_selection(grid: &mut CellGrid, sel: ScreenSelection, style: SgrStyle) {
    let (sr, _, er, _) = sel.ordered();
    let max_row = er.min(grid.rows().saturating_sub(1));
    let mut row = sr;
    while row <= max_row {
        if let Some((c0, c1)) = sel.row_cols(row) {
            restyle_span(grid, row, c0, c1.min(grid.cols().saturating_sub(1)), style);
        }
        let Some(next) = row.checked_add(1) else {
            break;
        };
        row = next;
    }
}

/// Restyle the inclusive column span `c0..=c1` on `row`, preserving glyphs.
pub fn restyle_span(grid: &mut CellGrid, row: u16, c0: u16, c1: u16, style: SgrStyle) {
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
