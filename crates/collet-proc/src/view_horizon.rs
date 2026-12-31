//! Recessed `planes.surface` `G1` Broadsheet 2-folio telemetry horizon (`100..=155` cols) and
//! shared horizon helpers (delegating `>= 156` cols to [`crate::view_horizon_wide`]).
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, display_width_sanitized};
use collet_tui::{CellGrid, FractionalBar, StackedBar, StackedSegment, ViewportGeom, cut};

use crate::attribute::{GroupKey, GroupRollup};
use crate::nav::CoreBandState;
use crate::rates::ratio_bps;
use crate::schema::SystemSnapshot;
use crate::state::{GaugeState, GaugeTab};
use crate::view_core_band::{CORE_BAND_ROWS, paint_core_band};
use crate::view_horizon_compact::paint_compact_ribbon;
use crate::view_horizon_cpu::{CpuFolio, CpuRows};
use crate::view_horizon_groves::paint_groves_horizon;
use crate::view_horizon_wide::{WIDE_BROADSHEET_MIN_COLS, paint_wide_folios, wide_dividers};
use crate::view_summary::{format_bps_1dp, format_bytes_compact, format_bytes_iec};

pub(crate) fn put_right(
    grid: &mut CellGrid,
    right_excl: u16,
    row: u16,
    text: &str,
    style: SgrStyle,
) {
    let w = u16::try_from(display_width_sanitized(text)).unwrap_or(0);
    if w == 0 || right_excl == 0 {
        return;
    }
    let clamped = w.min(right_excl);
    let x = right_excl.saturating_sub(clamped);
    grid.put_str(x, row, clamped, text, style);
}

pub(crate) fn paint_hline(
    grid: &mut CellGrid,
    start_col: u16,
    width: u16,
    row: u16,
    style: SgrStyle,
) {
    let end = start_col.saturating_add(width).min(grid.cols());
    let mut x = start_col;
    while x < end {
        grid.set(x, row, "─", style);
        x = x.saturating_add(1);
    }
}

pub(crate) fn active_groves(state: &GaugeState) -> Vec<&GroupRollup> {
    let mut list: Vec<&GroupRollup> = state
        .computed
        .groups
        .iter()
        .filter(|g| matches!(g.key, GroupKey::Grove(_) | GroupKey::Container { .. }))
        .collect();
    list.sort_by(|a, b| b.rss_sum.cmp(&a.rss_sum).then_with(|| a.key.cmp(&b.key)));
    list
}

pub(crate) fn grove_rss_total(state: &GaugeState) -> u64 {
    state
        .computed
        .groups
        .iter()
        .filter(|g| matches!(g.key, GroupKey::Grove(_) | GroupKey::Container { .. }))
        .fold(0u64, |acc, g| acc.saturating_add(g.rss_sum))
}

pub(crate) fn format_temp_freq(snap: &SystemSnapshot) -> Option<String> {
    match (snap.tasks.temp_mdeg_c, snap.tasks.freq_mhz) {
        (Some(t), Some(f)) => Some(format!(
            "{}°C · {}.{}GHz",
            t / 1000,
            f / 1000,
            (f % 1000) / 100
        )),
        (Some(t), None) => Some(format!("{}°C", t / 1000)),
        (None, Some(f)) => Some(format!("{}.{}GHz", f / 1000, (f % 1000) / 100)),
        (None, None) => None,
    }
}

pub(crate) fn format_zram_ratio(snap: &SystemSnapshot) -> Option<String> {
    let z = snap.zram?;
    if z.compr_data_bytes == 0 || z.orig_data_bytes == 0 {
        return None;
    }
    let tenths = ((z.orig_data_bytes as u128) * 10u128 / (z.compr_data_bytes as u128)) as u64;
    Some(format!("zram {}.{}:1", tenths / 10, tenths % 10))
}

fn paint_memory_groves_and_disk(
    state: &GaugeState,
    snap: &SystemSnapshot,
    lx: u16,
    right_edge: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let track_st = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    let bar_w = right_edge.saturating_sub(lx);

    grid.put_str(lx, 6, 6, "GROVES", muted_st);
    let groves = active_groves(state);
    if groves.is_empty() {
        grid.put_str(
            lx.saturating_add(8),
            6,
            bar_w.saturating_sub(8),
            "host only · no active groves",
            muted_st,
        );
    } else {
        let mut gx = lx.saturating_add(8);
        for (idx, g) in groves.iter().take(2).enumerate() {
            if gx.saturating_add(16) > right_edge {
                break;
            }
            let accent = if idx == 0 {
                tokens.accents.ok
            } else {
                tokens.accents.info
            };
            gx = gx.saturating_add(grid.put_str(gx, 6, 2, "● ", SgrStyle::fg(accent).with_bg(bg)));
            let name = g.key.display_name();
            gx = gx.saturating_add(grid.put_str(
                gx,
                6,
                12,
                &cut::fit_back(12, &name),
                SgrStyle::fg(accent).with_bg(bg).with_bold(),
            ));
            let stat = format!(
                " {}p · {}",
                g.members.len(),
                format_bytes_compact(g.rss_sum)
            );
            gx = gx.saturating_add(grid.put_str(
                gx,
                6,
                right_edge.saturating_sub(gx),
                &stat,
                muted_st,
            ));
            gx = gx.saturating_add(2);
        }
    }

    grid.put_str(lx, 7, 6, "DISK  ", muted_st);
    let disk_x = lx.saturating_add(8);
    if let Some(root) = snap.mounts.first() {
        FractionalBar::new(14, root.used_bps.as_u64(), sec_st, track_st).paint(grid, disk_x, 7);
        let mnt = format!(
            "{} {}/{}",
            collet_term::sanitize(&root.mount_point),
            format_bytes_compact(root.used_bytes),
            format_bytes_compact(root.total_bytes),
        );
        grid.put_str(
            disk_x.saturating_add(15),
            7,
            right_edge.saturating_sub(disk_x.saturating_add(15)),
            &mnt,
            muted_st,
        );
    } else {
        grid.put_str(disk_x, 7, 16, "live /proc I/O", muted_st);
    }
    if let (Some(r), Some(w)) = (
        state.computed.disk_read_bps_sec,
        state.computed.disk_write_bps_sec,
    ) && right_edge.saturating_sub(lx) >= 44
    {
        let io_s = format!(
            "R {} · W {}/s",
            format_bytes_compact(r),
            format_bytes_compact(w)
        );
        put_right(grid, right_edge, 7, &io_s, muted_st);
    }
}

fn paint_broadsheet_memory(
    state: &GaugeState,
    snap: &SystemSnapshot,
    span: (u16, u16),
    lower_rows: bool,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let (mid, cols) = span;
    let bg = tokens.planes.surface;
    let lx = mid.saturating_add(3);
    let right_edge = cols.saturating_sub(2);
    let bar_w = right_edge.saturating_sub(lx);
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let ink_b = SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold();
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let track_st = SgrStyle::fg(tokens.inks.border).with_bg(bg);

    let mem_pct = ratio_bps(snap.mem.used_bytes, snap.mem.total_bytes).as_u64();
    grid.put_str(lx, 3, 6, "MEMORY", lbl_st);
    let used_tot = format!(
        "{} / {}",
        format_bytes_iec(snap.mem.used_bytes),
        format_bytes_iec(snap.mem.total_bytes)
    );
    let mut mx = lx.saturating_add(8).saturating_add(grid.put_str(
        lx.saturating_add(8),
        3,
        20,
        &used_tot,
        ink_b,
    ));
    mx = mx.saturating_add(1);
    mx = mx.saturating_add(grid.put_str(mx, 3, 1, "·", track_st));
    mx = mx.saturating_add(1);
    let pct_fg = if mem_pct >= 8_500 {
        tokens.accents.danger
    } else {
        tokens.accents.info
    };
    let x_pct = mx.saturating_add(grid.put_str(
        mx,
        3,
        6,
        &format!("{}%", format_bps_1dp(mem_pct)),
        SgrStyle::fg(pct_fg).with_bg(bg).with_bold(),
    ));
    if let Some(zr) = format_zram_ratio(snap)
        && right_edge.saturating_sub(x_pct) >= 12
    {
        put_right(grid, right_edge, 3, &zr, muted_st);
    }

    let g_rss = grove_rss_total(state).min(snap.mem.used_bytes);
    let apps_bytes = snap.mem.used_bytes.saturating_sub(g_rss);
    let mem_segs = [
        StackedSegment {
            bps: ratio_bps(g_rss, snap.mem.total_bytes).as_u64(),
            style: SgrStyle::fg(tokens.accents.ok).with_bg(bg),
        },
        StackedSegment {
            bps: ratio_bps(apps_bytes, snap.mem.total_bytes).as_u64(),
            style: SgrStyle::fg(tokens.accents.info).with_bg(bg),
        },
        StackedSegment {
            bps: ratio_bps(snap.mem.cache_bytes, snap.mem.total_bytes).as_u64(),
            style: SgrStyle::fg(tokens.syntax.string).with_bg(bg),
        },
    ];
    StackedBar::new(bar_w, &mem_segs, track_st).paint(grid, lx, 4);

    grid.put_str(lx, 5, 1, "▪", SgrStyle::fg(tokens.accents.ok).with_bg(bg));
    let mut cx = lx.saturating_add(2);
    cx = cx.saturating_add(grid.put_str(
        cx,
        5,
        13,
        &format!("groves {}", format_bytes_compact(g_rss)),
        sec_st,
    ));
    cx = cx.saturating_add(2);
    grid.put_str(cx, 5, 1, "▪", SgrStyle::fg(tokens.accents.info).with_bg(bg));
    cx = cx.saturating_add(2);
    cx = cx.saturating_add(grid.put_str(
        cx,
        5,
        11,
        &format!("apps {}", format_bytes_compact(apps_bytes)),
        sec_st,
    ));
    cx = cx.saturating_add(2);
    if cx.saturating_add(12) <= right_edge {
        grid.put_str(
            cx,
            5,
            1,
            "▪",
            SgrStyle::fg(tokens.syntax.string).with_bg(bg),
        );
        grid.put_str(
            cx.saturating_add(2),
            5,
            12,
            &format!("cache {}", format_bytes_compact(snap.mem.cache_bytes)),
            sec_st,
        );
    }
    if let Some(swp) = snap.mem.swap_used_bytes
        && right_edge.saturating_sub(lx) >= 48
    {
        put_right(
            grid,
            right_edge,
            5,
            &format!("swp {}", format_bytes_compact(swp)),
            muted_st,
        );
    }

    if lower_rows {
        paint_memory_groves_and_disk(state, snap, lx, right_edge, tokens, grid);
    }
}

/// Rows below which an open band replaces the lower half of the Broadsheet.
const TALL_ROWS: u16 = 36;
/// Rows from which the band opens by itself.
const AUTO_BAND_ROWS: u16 = 30;

/// Horizon chosen for one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct HorizonPlan {
    broadsheet: bool,
    band: CoreBandState,
}

fn plan_horizon(state: &GaugeState, geom: ViewportGeom, docked: bool) -> HorizonPlan {
    let broadsheet = !docked && geom.cols >= 100 && geom.rows >= 26;
    let room = geom.cols >= 48 && geom.rows >= if geom.cols >= 100 { 24 } else { 20 };
    let auto = broadsheet && geom.rows >= AUTO_BAND_ROWS;
    let band = if !room || state.computed.per_core_bps.is_empty() {
        CoreBandState::Unavailable
    } else if state.view.core_band.unwrap_or(auto) {
        CoreBandState::Shown
    } else {
        CoreBandState::Hidden
    };
    HorizonPlan { broadsheet, band }
}

/// Paint the two- or three-folio card; returns the row after it.
fn paint_broadsheet(
    state: &GaugeState,
    snap: &SystemSnapshot,
    geom: ViewportGeom,
    band: bool,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> u16 {
    let surf_st = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.surface);
    let border_surf = SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.surface);
    let rows = match (band, geom.rows >= TALL_ROWS) {
        (false, _) => CpuRows::Meters,
        (true, false) => CpuRows::Legend,
        (true, true) => CpuRows::History,
    };
    let lower_rows = rows != CpuRows::Legend;
    let (last, end): (u16, u16) = if lower_rows { (7, 8) } else { (5, 6) };
    let fill_to = if band { end } else { end.saturating_add(1) };
    for r in 1..fill_to {
        grid.fill_row(r, surf_st);
    }
    paint_hline(grid, 0, geom.cols, 1, border_surf);
    let wide = geom.cols >= WIDE_BROADSHEET_MIN_COLS;
    let (divider, second) = if wide {
        wide_dividers(geom.cols)
    } else {
        (geom.cols / 2, None)
    };
    for r in 3..=last {
        for x in [Some(divider), second].into_iter().flatten() {
            grid.set(x, r, "│", border_surf);
        }
    }
    let span = if wide {
        (3, divider.saturating_sub(3))
    } else {
        (2, divider.saturating_sub(2))
    };
    CpuFolio {
        state,
        snap,
        span,
        rows,
        psi: !(wide && lower_rows),
        tokens,
    }
    .paint(grid);
    if let Some(second) = second {
        paint_wide_folios(state, snap, (divider, second), lower_rows, tokens, grid);
    } else {
        paint_broadsheet_memory(state, snap, (divider, geom.cols), lower_rows, tokens, grid);
    }
    fill_to
}

/// Paint the telemetry horizon for the active view and window. Returns the first free row and
/// whether the per-core band is on screen.
#[must_use]
pub(crate) fn paint_horizon(
    state: &GaugeState,
    snap: &SystemSnapshot,
    geom: ViewportGeom,
    docked_dossier: bool,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> (u16, CoreBandState) {
    let border_ground = SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.ground);
    if state.view.tab == GaugeTab::Ports {
        paint_hline(grid, 0, geom.cols, 1, border_ground);
        return (2, CoreBandState::Unavailable);
    }
    if state.view.tab == GaugeTab::Groups {
        let end = paint_groves_horizon(state, snap, geom, tokens, grid);
        return (end, CoreBandState::Unavailable);
    }

    let plan = plan_horizon(state, geom, docked_dossier);
    let band = plan.band == CoreBandState::Shown;
    let mut end = if plan.broadsheet {
        paint_broadsheet(state, snap, geom, band, tokens, grid)
    } else {
        paint_compact_ribbon(state, snap, geom, plan.band, tokens, grid)
    };
    if band {
        let surface = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.surface);
        for off in 0..CORE_BAND_ROWS {
            grid.fill_row(end.saturating_add(off), surface);
        }
        paint_core_band(grid, &state.computed.per_core_bps, end, tokens);
        end = end.saturating_add(CORE_BAND_ROWS);
    }
    paint_hline(grid, 0, geom.cols, end, border_ground);
    (end.saturating_add(1), plan.band)
}
