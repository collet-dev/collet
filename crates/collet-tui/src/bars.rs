//! Pure integer sub-cell meters and sparklines (`FractionalBar`, `StackedBar`, `Sparkline`)
//! mirroring `Collet.Draw` Laws I–II (RFC-0006 §4.1–§4.2).
//!
//! Zero floating-point arithmetic, zero panics, zero slice indexing (`effects = []`).

use collet_term::{ColorTier, SgrStyle};

use crate::grid::CellGrid;

/// Basis-point denominator (`100.00% = 10_000` bps).
pub const BPS_SCALE: u64 = 10_000;

/// Compute total filled eighths (`0..=width * 8`) for `bps` (`0..=10_000`) over `width` cells.
///
/// Mirrors `Collet.Draw.totalEighths`.
#[must_use]
pub const fn total_eighths(width: u16, bps: u64) -> u64 {
    let clamped = if bps > BPS_SCALE { BPS_SCALE } else { bps };
    let w8 = (width as u64) * 8;
    (clamped * w8 + 5_000) / BPS_SCALE
}

/// Map a cell eighth count (`1..=8`) to its Unicode left-block glyph (`▏..█`).
#[must_use]
pub const fn frac_glyph(eighths: u8) -> &'static str {
    match eighths {
        1 => "▏",
        2 => "▎",
        3 => "▍",
        4 => "▌",
        5 => "▋",
        6 => "▊",
        7 => "▉",
        8 => "█",
        _ => "",
    }
}

/// Partition `bps` over `width` cells into per-cell fill counts in `0..=8`.
///
/// Mirrors `Collet.Draw.fractionalBar`:
/// - `result.len() == usize::from(width)`
/// - `sum(result) == total_eighths(width, bps)`
#[must_use]
pub fn fractional_bar_cells(width: u16, bps: u64) -> Vec<u8> {
    let tot = total_eighths(width, bps);
    let full = usize::try_from(tot / 8).unwrap_or(usize::from(width));
    let rem = (tot % 8) as u8;
    let w = usize::from(width);
    let mut cells = Vec::with_capacity(w);
    for idx in 0..w {
        if idx < full {
            cells.push(8);
        } else if idx == full && rem > 0 {
            cells.push(rem);
        } else {
            cells.push(0);
        }
    }
    cells
}

/// 8-level fractional left-block meter (`█▉▊▋▌▍▎▏`) over a quiet hairline track (`─` or `·`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FractionalBar {
    pub width: u16,
    pub bps: u64,
    pub fill_style: SgrStyle,
    pub track_style: SgrStyle,
    pub track_glyph: &'static str,
}

impl FractionalBar {
    /// Construct a fractional bar with default hairline track `"─"`.
    #[must_use]
    pub const fn new(width: u16, bps: u64, fill_style: SgrStyle, track_style: SgrStyle) -> Self {
        Self {
            width,
            bps,
            fill_style,
            track_style,
            track_glyph: "─",
        }
    }

    /// Override the idle track glyph (e.g. `"·"` for 4-cell inline table load bars).
    #[must_use]
    pub const fn with_track(mut self, glyph: &'static str) -> Self {
        self.track_glyph = glyph;
        self
    }

    /// Paint this fractional bar onto `grid` starting at `(col, row)`.
    pub fn paint(&self, grid: &mut CellGrid, col: u16, row: u16) {
        let cells = fractional_bar_cells(self.width, self.bps);
        for (idx, eighths) in cells.into_iter().enumerate() {
            let Ok(off) = u16::try_from(idx) else {
                break;
            };
            let target_col = col.saturating_add(off);
            if eighths > 0 {
                grid.set(target_col, row, frac_glyph(eighths), self.fill_style);
            } else {
                grid.set(target_col, row, self.track_glyph, self.track_style);
            }
        }
    }

    /// Render this fractional bar as an inline ANSI string (`--summary` / `--inline` tables).
    pub fn render_inline(&self, tier: ColorTier, out: &mut String) {
        let cells = fractional_bar_cells(self.width, self.bps);
        let mut active_fill: Option<bool> = None;
        let mut sgr_open = false;
        let mut sgr_buf = String::new();
        for eighths in cells {
            let is_fill = eighths > 0;
            if active_fill != Some(is_fill) {
                if sgr_open {
                    out.push_str("\x1b[0m");
                    sgr_open = false;
                }
                let style = if is_fill {
                    self.fill_style
                } else {
                    self.track_style
                };
                sgr_buf.clear();
                style.write_sgr(tier, &mut sgr_buf);
                if !sgr_buf.is_empty() {
                    out.push_str(&sgr_buf);
                    sgr_open = true;
                }
                active_fill = Some(is_fill);
            }
            if is_fill {
                out.push_str(frac_glyph(eighths));
            } else {
                out.push_str(self.track_glyph);
            }
        }
        if sgr_open {
            out.push_str("\x1b[0m");
        }
    }
}

/// Cumulative-edge stacked bar cell allocation matching `Collet.Draw.stackedBar`.
///
/// Returns `(segment_cell_widths, remaining_track_cells)` satisfying:
/// - `segment_cell_widths.len() == bps_segments.len()`
/// - `sum(segment_cell_widths) + remaining_track_cells == width`
/// - When `sum(bps_segments) >= 10_000`, `remaining_track_cells == 0`.
#[must_use]
pub fn stacked_bar_segments(width: u16, bps_segments: &[u64]) -> (Vec<u16>, u16) {
    let w64 = u64::from(width);
    let mut cum_bps: u64 = 0;
    let mut prev_edge: u64 = 0;
    let mut seg_widths = Vec::with_capacity(bps_segments.len());
    for &seg_bps in bps_segments {
        cum_bps = cum_bps.saturating_add(seg_bps).min(BPS_SCALE);
        let edge = (cum_bps * w64 + 5_000) / BPS_SCALE;
        let delta = edge.saturating_sub(prev_edge);
        seg_widths.push(u16::try_from(delta).unwrap_or(width));
        prev_edge = edge;
    }
    let track = width.saturating_sub(u16::try_from(prev_edge).unwrap_or(width));
    (seg_widths, track)
}

/// Single colored segment in a [`StackedBar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StackedSegment {
    pub bps: u64,
    pub style: SgrStyle,
}

/// Cumulative-edge proportional stacked bar (`█` segments + hairline idle track).
#[derive(Debug, Clone, Copy)]
pub struct StackedBar<'a> {
    pub width: u16,
    pub segments: &'a [StackedSegment],
    pub track_style: SgrStyle,
    pub track_glyph: &'static str,
}

impl<'a> StackedBar<'a> {
    /// Construct a stacked bar with default hairline track `"─"`.
    #[must_use]
    pub const fn new(width: u16, segments: &'a [StackedSegment], track_style: SgrStyle) -> Self {
        Self {
            width,
            segments,
            track_style,
            track_glyph: "─",
        }
    }

    /// Override the idle track glyph.
    #[must_use]
    pub const fn with_track(mut self, glyph: &'static str) -> Self {
        self.track_glyph = glyph;
        self
    }

    /// Paint this stacked bar onto `grid` starting at `(col, row)`.
    pub fn paint(&self, grid: &mut CellGrid, col: u16, row: u16) {
        let bps: Vec<u64> = self.segments.iter().map(|s| s.bps).collect();
        let (widths, track) = stacked_bar_segments(self.width, &bps);
        let mut cur = col;
        for (seg, seg_w) in self.segments.iter().zip(widths) {
            for _ in 0..seg_w {
                grid.set(cur, row, "█", seg.style);
                cur = cur.saturating_add(1);
            }
        }
        for _ in 0..track {
            grid.set(cur, row, self.track_glyph, self.track_style);
            cur = cur.saturating_add(1);
        }
    }

    /// Render this stacked bar as an inline ANSI string (`gauge --summary`).
    pub fn render_inline(&self, tier: ColorTier, out: &mut String) {
        let bps: Vec<u64> = self.segments.iter().map(|s| s.bps).collect();
        let (widths, track) = stacked_bar_segments(self.width, &bps);
        let mut sgr_buf = String::new();
        for (seg, seg_w) in self.segments.iter().zip(widths) {
            if seg_w == 0 {
                continue;
            }
            sgr_buf.clear();
            seg.style.write_sgr(tier, &mut sgr_buf);
            if !sgr_buf.is_empty() {
                out.push_str(&sgr_buf);
            }
            for _ in 0..seg_w {
                out.push('█');
            }
            if !sgr_buf.is_empty() {
                out.push_str("\x1b[0m");
            }
        }
        if track > 0 {
            sgr_buf.clear();
            self.track_style.write_sgr(tier, &mut sgr_buf);
            if !sgr_buf.is_empty() {
                out.push_str(&sgr_buf);
            }
            for _ in 0..track {
                out.push_str(self.track_glyph);
            }
            if !sgr_buf.is_empty() {
                out.push_str("\x1b[0m");
            }
        }
    }
}

/// Quantize a basis-point sample (`0..=10_000`) into an 8-level sparkline height (`0..=7`).
///
/// Mirrors `Collet.Draw.sparkLevel`.
#[must_use]
pub const fn spark_level(bps: u64) -> u8 {
    let clamped = if bps > BPS_SCALE { BPS_SCALE } else { bps };
    ((clamped * 7 + 5_000) / BPS_SCALE) as u8
}

/// Map a sparkline height (`0..=7`) to its lower vertical block glyph (`▁..█`).
#[must_use]
pub const fn spark_glyph(level: u8) -> &'static str {
    match level {
        0 => "▁",
        1 => "▂",
        2 => "▃",
        3 => "▄",
        4 => "▅",
        5 => "▆",
        6 => "▇",
        _ => "█",
    }
}

/// Threshold-tinted 8-level vertical block sparkline (`▁▂▃▄▅▆▇█`).
#[derive(Debug, Clone, Copy)]
pub struct Sparkline<'a> {
    pub samples_bps: &'a [u64],
    pub default_style: SgrStyle,
    pub warn_threshold_bps: u64,
    pub warn_style: SgrStyle,
    pub hot_threshold_bps: u64,
    pub hot_style: SgrStyle,
}

impl<'a> Sparkline<'a> {
    /// Construct a sparkline using RFC-0006 thresholds (`6_500` warn, `8_000` hot).
    #[must_use]
    pub const fn new(
        samples_bps: &'a [u64],
        default_style: SgrStyle,
        warn_style: SgrStyle,
        hot_style: SgrStyle,
    ) -> Self {
        Self {
            samples_bps,
            default_style,
            warn_threshold_bps: 6_500,
            warn_style,
            hot_threshold_bps: 8_000,
            hot_style,
        }
    }

    /// Paint up to `max_cols` rightmost samples starting at `(col, row)`.
    pub fn paint(&self, grid: &mut CellGrid, col: u16, row: u16, max_cols: u16) {
        let cap = usize::from(max_cols);
        let skip = self.samples_bps.len().saturating_sub(cap);
        let slice = self.samples_bps.get(skip..).unwrap_or(&[]);
        let mut cur = col;
        for &bps in slice {
            let style = if bps >= self.hot_threshold_bps {
                self.hot_style
            } else if bps >= self.warn_threshold_bps {
                self.warn_style
            } else {
                self.default_style
            };
            grid.set(cur, row, spark_glyph(spark_level(bps)), style);
            cur = cur.saturating_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_bar_endpoints_and_conservation() {
        assert_eq!(total_eighths(16, 0), 0);
        assert_eq!(total_eighths(16, 10_000), 128);
        assert_eq!(total_eighths(16, 99_999), 128);

        let half = fractional_bar_cells(10, 5_000);
        assert_eq!(half.len(), 10);
        assert_eq!(half.iter().map(|&e| u64::from(e)).sum::<u64>(), 40);

        let mut g = CellGrid::new(10, 1);
        FractionalBar::new(10, 5_000, SgrStyle::PLAIN, SgrStyle::PLAIN).paint(&mut g, 0, 0);
        assert_eq!(g.cell_str(g.get(0, 0).unwrap()), "█");
        assert_eq!(g.cell_str(g.get(4, 0).unwrap()), "█");
        assert_eq!(g.cell_str(g.get(5, 0).unwrap()), "─");
    }

    #[test]
    fn stacked_bar_zero_drift_at_100_percent() {
        let (ws, track) = stacked_bar_segments(20, &[3_333, 3_333, 3_334]);
        assert_eq!(ws.len(), 3);
        assert_eq!(ws.iter().copied().sum::<u16>() + track, 20);
        assert_eq!(track, 0);
    }

    #[test]
    fn spark_level_monotone_and_endpoints() {
        assert_eq!(spark_level(0), 0);
        assert_eq!(spark_level(10_000), 7);
        assert_eq!(spark_glyph(0), "▁");
        assert_eq!(spark_glyph(7), "█");
        let mut prev = 0;
        for bps in (0..=10_000).step_by(100) {
            let lv = spark_level(bps);
            assert!(lv >= prev && lv <= 7);
            prev = lv;
        }
    }
}
