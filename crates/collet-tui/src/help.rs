//! Centered `?` help card derived from a surface's live key table (RFC-0009 §6.3).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use core::fmt::Write as _;

use collet_term::SgrStyle;

use crate::grid::CellGrid;
use crate::layout::cut;

/// Cells per `key label` column.
const COLUMN_COLS: usize = 23;

/// Paint `title` and `entries` as a card centered on `grid`: three columns, or two when narrow.
pub fn paint_help_card(
    grid: &mut CellGrid,
    title: &str,
    entries: &[(&'static str, &'static str)],
    style: SgrStyle,
) {
    let (cols, rows) = (grid.cols(), grid.rows());
    let columns: usize = if cols >= 72 { 3 } else { 2 };
    let mut lines: Vec<String> = vec![format!(" {title} (Esc / ? / F1 to close) ")];
    for row in entries.chunks(columns) {
        let mut line = String::from(" ");
        for (key, label) in row {
            let _ = write!(line, "{key:<9} {label:<12} ");
        }
        lines.push(line);
    }
    let card_w = u16::try_from(columns.saturating_mul(COLUMN_COLS).saturating_add(1)).unwrap_or(47);
    let max_lines = usize::from(rows.saturating_sub(2)).max(1);
    let shown = lines.get(..lines.len().min(max_lines)).unwrap_or(&[]);
    let card_h = u16::try_from(shown.len()).unwrap_or(1);
    let x0 = cols.saturating_sub(card_w) / 2;
    let y0 = rows.saturating_sub(card_h) / 2;
    let w = card_w.min(cols.saturating_sub(x0));
    for (i, text) in shown.iter().enumerate() {
        let r = y0.saturating_add(u16::try_from(i).unwrap_or(0));
        for off in 0..w {
            grid.set(x0.saturating_add(off), r, " ", style);
        }
        grid.put_str(x0, r, w, &cut::fit_back(usize::from(w), text), style);
    }
}
