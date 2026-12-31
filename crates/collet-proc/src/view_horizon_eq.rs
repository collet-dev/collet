//! One-line per-core meters for the closed core band: a percentage per core up to eight cores,
//! groups of eight labelled with their first core above that.
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle};
use collet_tui::{CellGrid, spark_glyph, spark_level};

use crate::types::UnitBps;
use crate::view_core_band::{BUSY_BPS, core_fg, index_digits, load, pct2};

fn paint_8core_readouts(
    cores: &[Option<UnitBps>],
    eq_x: u16,
    row_y: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let mut x = eq_x;
    for core in cores {
        let bps = load(*core);
        let meter = SgrStyle::fg(core_fg(bps, tokens)).with_bg(bg);
        grid.set(x, row_y, spark_glyph(spark_level(bps)), meter);
        let num_st = if bps >= BUSY_BPS {
            SgrStyle::fg(tokens.accents.warn).with_bg(bg).with_bold()
        } else {
            SgrStyle::fg(tokens.inks.secondary).with_bg(bg)
        };
        let text = format!("{:>2}%", pct2(bps));
        grid.put_str(x.saturating_add(1), row_y, 3, &text, num_st);
        x = x.saturating_add(6);
    }
}

/// Paint every core's load on row `row_y` inside `[eq_x, right_edge)`.
///
/// Neighbours share a cell when there are more cores than room, so no core is ever left out.
pub(crate) fn paint_core_equalizer(
    cores: &[Option<UnitBps>],
    eq_x: u16,
    right_edge: u16,
    row_y: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let avail = usize::from(right_edge.saturating_sub(eq_x));
    if avail == 0 || cores.is_empty() {
        return;
    }
    if cores.len() <= 8 && avail >= cores.len().saturating_mul(6).saturating_sub(2) {
        paint_8core_readouts(cores, eq_x, row_y, tokens, grid);
        return;
    }
    let bg = tokens.planes.surface;
    let muted = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let digits = index_digits(cores.len());
    // Cells one group takes around its eight meters: a gap, plus `c00` when labelled.
    let label = digits.saturating_add(1);
    let fits = |per_cell: usize, overhead: usize| {
        let cells = cores.len().div_ceil(per_cell);
        let groups = cells.div_ceil(8);
        cells.saturating_add(groups.saturating_mul(overhead)) <= avail.saturating_add(1)
    };
    let mut per_cell = 1usize;
    while per_cell < cores.len() && !fits(per_cell, 1) {
        per_cell = per_cell.saturating_add(1);
    }
    let labelled = fits(per_cell, label.saturating_add(1));
    let mut x = eq_x;
    let mut first = 0usize;
    for group in cores.chunks(per_cell.saturating_mul(8)) {
        if labelled {
            let text = format!("c{first:0digits$}");
            let w = u16::try_from(label).unwrap_or(3);
            x = x.saturating_add(grid.put_str(x, row_y, w, &text, muted));
        }
        for shared in group.chunks(per_cell) {
            let bps = shared.iter().map(|c| load(*c)).max().unwrap_or(0);
            let st = SgrStyle::fg(core_fg(bps, tokens)).with_bg(bg);
            grid.set(x, row_y, spark_glyph(spark_level(bps)), st);
            x = x.saturating_add(1);
        }
        x = x.saturating_add(1);
        first = first.saturating_add(group.len());
    }
}
