//! Per-core CPU band: one tall column per core with its number, for `1..=1024` cores.
//!
//! Columns are as wide as the window allows. Three cells or more leave room for every core's
//! own percentage; below that, each group of eight names its busiest core. When there are more
//! cores than cells, neighbours share a column and the title says so.
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, TermColor, display_width_sanitized};
use collet_tui::{CellGrid, spark_glyph};

use crate::types::UnitBps;
use crate::view_horizon::{paint_hline, put_right};

/// Rows the band takes: title, three bar rows, values, core numbers.
pub(crate) const CORE_BAND_ROWS: u16 = 6;
/// A core at or above this load counts as busy.
pub(crate) const BUSY_BPS: u64 = 8_000;
const BAR_ROWS: u16 = 3;
const GROUP: usize = 8;
const GROUP_GAP: u16 = 2;
/// Bars start right of the `busy%` scale labels.
const BARS_X: u16 = 8;
const MAX_PITCH: u16 = 8;

/// Fill colour of a core meter. Copper is kept for "you are here".
pub(crate) const fn core_fg(bps: u64, tokens: &SemanticTokens) -> TermColor {
    if bps >= BUSY_BPS {
        tokens.accents.warn
    } else {
        tokens.accents.ok
    }
}

/// Whole percent, capped at `99` so it always fits two cells.
pub(crate) const fn pct2(bps: u64) -> u64 {
    let pct = bps / 100;
    if pct > 99 { 99 } else { pct }
}

pub(crate) fn busy_count(cores: &[Option<UnitBps>]) -> usize {
    cores.iter().filter(|c| load(**c) >= BUSY_BPS).count()
}

pub(crate) fn load(core: Option<UnitBps>) -> u64 {
    core.map_or(0, |b| b.as_u64())
}

/// Digits needed to number `cores` cores, at least two.
pub(crate) const fn index_digits(cores: usize) -> usize {
    match cores {
        0..=100 => 2,
        101..=1000 => 3,
        _ => 4,
    }
}

fn cells(text: &str) -> u16 {
    u16::try_from(display_width_sanitized(text)).unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BandLayout {
    /// Cores sharing one column.
    per_column: usize,
    /// Cells from one column to the next.
    pitch: u16,
    /// Every column has room for its own number.
    numbered: bool,
}

fn band_layout(cores: usize, avail: u16, digits: usize) -> Option<BandLayout> {
    let avail = usize::from(avail);
    let gaps = |columns: usize| {
        columns
            .div_ceil(GROUP)
            .saturating_sub(1)
            .saturating_mul(usize::from(GROUP_GAP))
    };
    if cores == 0 || avail < GROUP {
        return None;
    }
    let mut per_column = 1usize;
    while per_column < cores {
        let columns = cores.div_ceil(per_column);
        if columns.saturating_add(gaps(columns)) <= avail {
            break;
        }
        per_column = per_column.saturating_add(1);
    }
    let columns = cores.div_ceil(per_column);
    let room = avail.saturating_sub(gaps(columns)) / columns.max(1);
    let pitch = u16::try_from(room).unwrap_or(MAX_PITCH).clamp(1, MAX_PITCH);
    Some(BandLayout {
        per_column,
        pitch,
        numbered: per_column == 1 && usize::from(pitch) > digits,
    })
}

/// Eighths (`0..=8`) of the bar cell `level` rows above the baseline.
const fn bar_eighths(bps: u64, level: u16) -> u64 {
    let clamped = if bps > 10_000 { 10_000 } else { bps };
    let total = (clamped * (BAR_ROWS as u64) * 8 + 5_000) / 10_000;
    let above = total.saturating_sub((level as u64) * 8);
    if above > 8 { 8 } else { above }
}

struct BandPaint<'a> {
    tokens: &'a SemanticTokens,
    top: u16,
    layout: BandLayout,
    digits: usize,
}

impl BandPaint<'_> {
    fn style(&self, fg: TermColor) -> SgrStyle {
        SgrStyle::fg(fg).with_bg(self.tokens.planes.surface)
    }

    fn value_style(&self, bps: u64) -> SgrStyle {
        if bps >= BUSY_BPS {
            self.style(self.tokens.accents.warn).with_bold()
        } else {
            self.style(self.tokens.inks.secondary)
        }
    }

    fn bar_width(&self) -> u16 {
        self.layout.pitch.saturating_sub(1).max(1)
    }

    fn paint_bar(&self, grid: &mut CellGrid, x: u16, bps: u64) {
        for level in 0..BAR_ROWS {
            let row = self.top.saturating_add(BAR_ROWS).saturating_sub(level);
            let eighths = bar_eighths(bps, level);
            let (glyph, style) = match u8::try_from(eighths) {
                Ok(n) if n > 0 => (
                    spark_glyph(n.saturating_sub(1)),
                    self.style(core_fg(bps, self.tokens)),
                ),
                _ if level == 0 => ("▁", self.style(self.tokens.inks.border)),
                _ => continue,
            };
            for off in 0..self.bar_width() {
                grid.set(x.saturating_add(off), row, glyph, style);
            }
        }
    }

    fn paint_numbers(&self, grid: &mut CellGrid, x: u16, core: usize, bps: Option<UnitBps>) {
        let right = x.saturating_add(self.bar_width());
        let value = bps.map_or_else(|| "–".to_string(), |b| pct2(b.as_u64()).to_string());
        let row = self.top.saturating_add(BAR_ROWS).saturating_add(1);
        put_right(grid, right, row, &value, self.value_style(load(bps)));
        let digits = self.digits;
        put_right(
            grid,
            right,
            row.saturating_add(1),
            &format!("{core:0digits$}"),
            self.style(self.tokens.inks.muted),
        );
    }

    /// Name the busiest of `group` and the group's first core.
    fn paint_group_peak(
        &self,
        grid: &mut CellGrid,
        x: u16,
        first: usize,
        group: &[Option<UnitBps>],
    ) {
        let digits = self.digits;
        let row = self.top.saturating_add(BAR_ROWS).saturating_add(1);
        if let Some((off, bps)) = busiest(group).first().copied() {
            let core = first.saturating_add(off);
            let unit = if digits > 2 { "" } else { "%" };
            let text = format!("c{core:0digits$} {}{unit}", pct2(bps));
            grid.put_str(x, row, cells(&text), &text, self.value_style(bps));
        }
        let from = format!("c{first:0digits$}");
        let muted = self.style(self.tokens.inks.muted);
        grid.put_str(x, row.saturating_add(1), cells(&from), &from, muted);
    }

    fn paint_title(&self, grid: &mut CellGrid, cores: &[Option<UnitBps>]) {
        let cols = grid.cols();
        paint_hline(grid, 0, cols, self.top, self.style(self.tokens.inks.border));
        let ink = self.style(self.tokens.inks.ink).with_bold();
        grid.put_str(2, self.top, 7, " CORES ", ink);
        let mut text = format!("{} of {} at 80% or more ", busy_count(cores), cores.len());
        let shared = format!(
            "· each column is {} cores, the busiest shown ",
            self.layout.per_column
        );
        if self.layout.per_column > 1 && cells(&text).saturating_add(cells(&shared)) < cols / 2 + 24
        {
            text.push_str(&shared);
        }
        let secondary = self.style(self.tokens.inks.secondary);
        grid.put_str(9, self.top, cols.saturating_sub(22), &text, secondary);
        let muted = self.style(self.tokens.inks.muted);
        put_right(grid, cols.saturating_sub(2), self.top, " C hides ", muted);
    }

    fn paint_scale(&self, grid: &mut CellGrid) {
        let muted = self.style(self.tokens.inks.muted);
        let (value, index) = if self.layout.numbered {
            ("busy%", "core")
        } else {
            ("peak", "from")
        };
        let below = self.top.saturating_add(BAR_ROWS);
        put_right(grid, 7, self.top.saturating_add(1), "100", muted);
        put_right(grid, 7, below, "0", muted);
        grid.put_str(2, below.saturating_add(1), 5, value, muted);
        grid.put_str(2, below.saturating_add(2), 5, index, muted);
    }
}

/// `(index, bps)` of every core, busiest first; ties keep core order.
pub(crate) fn busiest(cores: &[Option<UnitBps>]) -> Vec<(usize, u64)> {
    let mut ranked: Vec<(usize, u64)> = cores.iter().map(|c| load(*c)).enumerate().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    ranked
}

/// Paint the band over `CORE_BAND_ROWS` rows from `top`. The rows must already be `surface`.
pub(crate) fn paint_core_band(
    grid: &mut CellGrid,
    cores: &[Option<UnitBps>],
    top: u16,
    tokens: &SemanticTokens,
) {
    let digits = index_digits(cores.len());
    let avail = grid.cols().saturating_sub(BARS_X).saturating_sub(2);
    let Some(layout) = band_layout(cores.len(), avail, digits) else {
        return;
    };
    let paint = BandPaint {
        tokens,
        top,
        layout,
        digits,
    };
    paint.paint_title(grid, cores);
    paint.paint_scale(grid);
    let mut x = BARS_X;
    let mut first = 0usize;
    for group in cores.chunks(layout.per_column.saturating_mul(GROUP)) {
        if !layout.numbered {
            paint.paint_group_peak(grid, x, first, group);
        }
        for (idx, shared) in group.chunks(layout.per_column).enumerate() {
            let peak = shared.iter().map(|c| load(*c)).max().unwrap_or(0);
            paint.paint_bar(grid, x, peak);
            if layout.numbered {
                let core = first.saturating_add(idx);
                paint.paint_numbers(grid, x, core, shared.first().copied().flatten());
            }
            x = x.saturating_add(layout.pitch);
        }
        x = x.saturating_add(GROUP_GAP);
        first = first.saturating_add(group.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_core_has_a_column_inside_the_window() {
        for cores in 1usize..=1024 {
            for avail in [38u16, 50, 70, 90, 110, 170] {
                let l = band_layout(cores, avail, index_digits(cores)).expect("layout");
                let columns = cores.div_ceil(l.per_column);
                let gaps = (columns.div_ceil(GROUP) - 1) * usize::from(GROUP_GAP);
                let used = columns * usize::from(l.pitch) + gaps;
                assert!(
                    used <= usize::from(avail),
                    "{cores} cores in {avail}: {l:?}"
                );
                assert!(!l.numbered || l.per_column == 1);
            }
        }
    }

    #[test]
    fn layouts_match_the_approved_mocks() {
        let layout = |cores, cols: u16| {
            let l = band_layout(cores, cols - 10, index_digits(cores)).expect("layout");
            (l.per_column, l.numbered)
        };
        assert_eq!(layout(32, 120), (1, true));
        assert_eq!(layout(32, 80), (1, false));
        assert_eq!(layout(64, 120), (1, false));
        assert_eq!(layout(128, 120), (2, false));
    }

    #[test]
    fn bar_height_is_monotone_and_spans_three_rows() {
        let height = |bps| (0..BAR_ROWS).map(|l| bar_eighths(bps, l)).sum::<u64>();
        assert_eq!((height(0), height(10_000), height(20_000)), (0, 24, 24));
        for bps in 0..10_000 {
            assert!(height(bps) <= height(bps + 1));
        }
    }
}
