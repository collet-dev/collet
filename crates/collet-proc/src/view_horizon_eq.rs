//! Native 1–128 core grouped equalizer helper (`<= 8` cores per-core percentages,
//! `> 8` cores 4×8 clustered equalizer with peak badge) shared by `view_horizon*`.
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, TermColor, display_width_sanitized};
use collet_tui::{CellGrid, spark_glyph, spark_level};

use crate::types::UnitBps;
use crate::view_horizon::put_right;

fn paint_8core_readouts(
    cores: &[Option<UnitBps>],
    eq_x: u16,
    right_edge: u16,
    row_y: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    for (idx, bps_opt) in cores.iter().enumerate() {
        let x = eq_x.saturating_add(u16::try_from(idx.saturating_mul(6)).unwrap_or(0));
        if x.saturating_add(4) > right_edge {
            break;
        }
        let bps = bps_opt.map_or(0, |b| b.as_u64());
        let fg = equalizer_fg(bps, tokens);
        let num_fg = if bps >= 8_000 {
            tokens.accents.focus
        } else {
            tokens.inks.secondary
        };
        grid.set(
            x,
            row_y,
            spark_glyph(spark_level(bps)),
            SgrStyle::fg(fg).with_bg(bg),
        );
        let pct_i = (bps / 100).min(99);
        grid.put_str(
            x.saturating_add(1),
            row_y,
            2,
            &format!("{pct_i:>2}"),
            SgrStyle::fg(num_fg).with_bg(bg),
        );
        grid.put_str(x.saturating_add(3), row_y, 1, "%", muted_st);
    }
}

/// Paint a 1–128 core equalizer on row `row_y` inside `[eq_x, right_edge)`.
pub(crate) fn paint_core_equalizer(
    cores: &[Option<UnitBps>],
    eq_x: u16,
    right_edge: u16,
    row_y: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let avail = right_edge.saturating_sub(eq_x);
    if avail == 0 || cores.is_empty() {
        return;
    }

    if cores.len() <= 8 && usize::from(avail) >= cores.len().saturating_mul(6).saturating_sub(1) {
        paint_8core_readouts(cores, eq_x, right_edge, row_y, tokens, grid);
        return;
    }

    let buckets = downsample_cores_32(cores);
    let (peak_idx, peak_bps) = find_peak_core(cores);
    let mut x = eq_x;
    for (idx, bps) in buckets.iter().copied().enumerate() {
        if idx > 0 && idx.is_multiple_of(8) {
            x = x.saturating_add(1);
        }
        if x >= right_edge {
            break;
        }
        let fg = equalizer_fg(bps, tokens);
        grid.set(
            x,
            row_y,
            spark_glyph(spark_level(bps)),
            SgrStyle::fg(fg).with_bg(bg),
        );
        x = x.saturating_add(1);
    }

    let peak_pct = (peak_bps / 100).min(99);
    let full_peak = format!("peak c{peak_idx:02} {peak_pct}%");
    let short_peak = format!("pk {peak_pct}%");
    let rem = right_edge.saturating_sub(x);
    let peak_fg = equalizer_fg(peak_bps, tokens);
    let peak_st = SgrStyle::fg(peak_fg).with_bg(bg);
    if usize::from(rem) >= display_width_sanitized(&full_peak).saturating_add(2) {
        put_right(grid, right_edge, row_y, &full_peak, peak_st);
    } else if usize::from(rem) >= display_width_sanitized(&short_peak).saturating_add(1) {
        put_right(grid, right_edge, row_y, &short_peak, peak_st);
    }
}

pub(crate) fn equalizer_fg(bps: u64, tokens: &SemanticTokens) -> TermColor {
    if bps >= 8_000 {
        tokens.accents.focus
    } else if bps >= 6_200 {
        tokens.accents.warn
    } else {
        tokens.accents.ok
    }
}

fn find_peak_core(cores: &[Option<UnitBps>]) -> (usize, u64) {
    let mut best_i = 0usize;
    let mut best_v = 0u64;
    for (i, c) in cores.iter().enumerate() {
        let v = c.map_or(0, |b| b.as_u64());
        if v > best_v {
            best_v = v;
            best_i = i;
        }
    }
    (best_i, best_v)
}

pub(crate) fn downsample_cores_32(cores: &[Option<UnitBps>]) -> Vec<u64> {
    let n = cores.len();
    if n <= 32 {
        return cores.iter().map(|c| c.map_or(0, |b| b.as_u64())).collect();
    }
    let mut out = Vec::with_capacity(32);
    for b in 0..32usize {
        let lo = b.saturating_mul(n) / 32;
        let hi = (b.saturating_add(1).saturating_mul(n) / 32).max(lo.saturating_add(1));
        let mut peak = 0u64;
        for c in cores.iter().skip(lo).take(hi.saturating_sub(lo)) {
            peak = peak.max(c.map_or(0, |v| v.as_u64()));
        }
        out.push(peak);
    }
    out
}
