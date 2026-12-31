//! Compact telemetry ribbon (`G2` docked / narrow viewports) on `planes.surface`
//! with symmetric divider gutters and breathing rows.
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, display_width_sanitized};
use collet_tui::{CellGrid, FractionalBar, StackedBar, StackedSegment, ViewportGeom, cut};

use crate::nav::CoreBandState;
use crate::rates::ratio_bps;
use crate::schema::SystemSnapshot;
use crate::state::GaugeState;
use crate::view_horizon::{
    active_groves, format_zram_ratio, grove_rss_total, paint_hline, put_right,
};
use crate::view_horizon_cpu::paint_busy_cores;
use crate::view_horizon_wide::WIDE_BROADSHEET_MIN_COLS;
use crate::view_summary::{format_bps_1dp, format_bytes_compact};

fn paint_aligned_col1_groves(
    state: &GaugeState,
    r_edge: u16,
    is_wide: bool,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    grid.put_str(2, 4, 6, "GROVES", muted_st);
    let groves = active_groves(state);
    if groves.is_empty() {
        grid.put_str(10, 4, r_edge.saturating_sub(10), "host only", muted_st);
        return;
    }
    let mut gx: u16 = 10;
    for (gidx, g) in groves.iter().take(2).enumerate() {
        if gx.saturating_add(12) >= r_edge {
            break;
        }
        let fg = if gidx == 0 {
            tokens.accents.ok
        } else {
            tokens.accents.info
        };
        gx = gx.saturating_add(grid.put_str(
            gx,
            4,
            r_edge.saturating_sub(gx).min(14),
            &cut::fit_back(14, &format!("● {}", g.key.display_name())),
            SgrStyle::fg(fg).with_bg(bg).with_bold(),
        ));
        let stat = if is_wide {
            format!(
                " {} ({}p)",
                format_bytes_compact(g.rss_sum),
                g.members.len()
            )
        } else {
            format!(" {}", format_bytes_compact(g.rss_sum))
        };
        gx = gx.saturating_add(grid.put_str(gx, 4, r_edge.saturating_sub(gx), &stat, muted_st));
        gx = gx.saturating_add(if is_wide { 3 } else { 2 });
    }
}

fn paint_aligned_col1(
    state: &GaugeState,
    c1: u16,
    cols: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let ink_b = SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold();
    let r_edge = c1.saturating_sub(2);
    let is_wide = cols >= WIDE_BROADSHEET_MIN_COLS;

    let cpu_tot = state.computed.cpu_total_bps.map_or(0, |b| b.as_u64());
    grid.put_str(2, 3, 3, "CPU", lbl_st);
    let pct_s = format!("{}%", format_bps_1dp(cpu_tot));
    let x = 7u16
        .saturating_add(grid.put_str(7, 3, 6, &pct_s, ink_b))
        .saturating_add(2);

    paint_busy_cores(&state.computed.per_core_bps, (x, r_edge), 3, tokens, grid);

    paint_aligned_col1_groves(state, r_edge, is_wide, tokens, grid);
}

fn paint_aligned_col2_and_col3(
    state: &GaugeState,
    snap: &SystemSnapshot,
    c1: u16,
    c2: u16,
    cols: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let surf_st = SgrStyle::fg(tokens.inks.ink).with_bg(bg);
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let border_surf = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    let is_wide = cols >= WIDE_BROADSHEET_MIN_COLS;

    let m_l = c1.saturating_add(3);
    let m_r = c2.saturating_sub(2);
    let bar_w: u16 = if is_wide { 22 } else { 12 };
    grid.put_str(m_l, 3, 3, "MEM", lbl_st);
    let g_rss = grove_rss_total(state).min(snap.mem.used_bytes);
    let apps = snap.mem.used_bytes.saturating_sub(g_rss);
    let segs = [
        StackedSegment {
            bps: ratio_bps(g_rss, snap.mem.total_bytes).as_u64(),
            style: SgrStyle::fg(tokens.accents.ok).with_bg(bg),
        },
        StackedSegment {
            bps: ratio_bps(apps, snap.mem.total_bytes).as_u64(),
            style: SgrStyle::fg(tokens.accents.info).with_bg(bg),
        },
        StackedSegment {
            bps: ratio_bps(snap.mem.cache_bytes, snap.mem.total_bytes).as_u64(),
            style: SgrStyle::fg(tokens.syntax.string).with_bg(bg),
        },
    ];
    StackedBar::new(bar_w, &segs, border_surf).paint(grid, m_l.saturating_add(5), 3);
    let mem_x = m_l.saturating_add(6).saturating_add(bar_w);
    let mem_txt = format!(
        "{} / {}",
        format_bytes_compact(snap.mem.used_bytes),
        format_bytes_compact(snap.mem.total_bytes)
    );
    grid.put_str(mem_x, 3, m_r.saturating_sub(mem_x), &mem_txt, surf_st);
    if is_wide {
        let mpct = ratio_bps(snap.mem.used_bytes, snap.mem.total_bytes).as_u64();
        put_right(
            grid,
            m_r,
            3,
            &format!("{}%", format_bps_1dp(mpct)),
            SgrStyle::fg(tokens.accents.info).with_bg(bg).with_bold(),
        );
    }

    grid.put_str(m_l, 4, 3, "SWP", muted_st);
    if let (Some(su), Some(st)) = (snap.mem.swap_used_bytes, snap.mem.swap_total_bytes) {
        let sbps = ratio_bps(su, st).as_u64();
        FractionalBar::new(
            bar_w,
            sbps,
            SgrStyle::fg(tokens.accents.warn).with_bg(bg),
            border_surf,
        )
        .paint(grid, m_l.saturating_add(5), 4);
        let swp = format!(
            "{} / {}",
            format_bytes_compact(su),
            format_bytes_compact(st)
        );
        grid.put_str(mem_x, 4, m_r.saturating_sub(mem_x), &swp, sec_st);
        if is_wide && let Some(zr) = format_zram_ratio(snap) {
            put_right(grid, m_r, 4, &zr, muted_st);
        }
    } else {
        grid.put_str(m_l.saturating_add(5), 4, 8, "none", muted_st);
    }

    let p_l = c2.saturating_add(3);
    let p_r = cols.saturating_sub(2);
    if !snap.psi.is_unsupported() {
        grid.put_str(p_l, 3, 3, "PSI", lbl_st);
        let c = snap.psi.cpu.map_or(0, |r| r.some.avg10_bps.as_u64());
        let m = snap.psi.memory.map_or(0, |r| r.some.avg10_bps.as_u64());
        let io = snap.psi.io.map_or(0, |r| r.some.avg10_bps.as_u64());
        let psi_s = if is_wide {
            format!(
                "cpu {}% · mem {}% · io {}%",
                format_bps_1dp(c),
                format_bps_1dp(m),
                format_bps_1dp(io)
            )
        } else {
            format!(
                "{} · {} · {}%",
                format_bps_1dp(c),
                format_bps_1dp(m),
                format_bps_1dp(io)
            )
        };
        grid.put_str(
            p_l.saturating_add(5),
            3,
            p_r.saturating_sub(p_l.saturating_add(5)),
            &psi_s,
            sec_st,
        );
    } else {
        grid.put_str(p_l, 3, 5, "TASKS", lbl_st);
        grid.put_str(
            p_l.saturating_add(6),
            3,
            p_r.saturating_sub(p_l.saturating_add(6)),
            &format!("{} active", snap.tasks.processes.len()),
            sec_st,
        );
    }

    grid.put_str(p_l, 4, 3, "I/O", muted_st);
    let io_txt = match (
        state.computed.disk_read_bps_sec,
        state.computed.disk_write_bps_sec,
    ) {
        (Some(r), Some(w)) => format!(
            "R {}/s · W {}/s",
            format_bytes_compact(r),
            format_bytes_compact(w)
        ),
        _ => format!("{} tasks", snap.tasks.processes.len()),
    };
    grid.put_str(
        p_l.saturating_add(5),
        4,
        p_r.saturating_sub(p_l.saturating_add(5)),
        &cut::fit_back(
            usize::from(p_r.saturating_sub(p_l.saturating_add(5))),
            &io_txt,
        ),
        sec_st,
    );
    if is_wide && let Some(m) = snap.mounts.first() {
        let m_txt = format!(
            "{} {}%",
            collet_term::sanitize(&m.mount_point),
            m.used_bps.as_u64() / 100
        );
        put_right(grid, p_r, 4, &m_txt, muted_st);
    }
}

/// Second narrow row: memory, pressure, and disk throughput, dropped from the right as space runs
/// out, with the key that opens the core band.
fn paint_narrow_memory_row(
    state: &GaugeState,
    snap: &SystemSnapshot,
    band: CoreBandState,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let ink = SgrStyle::fg(tokens.inks.ink).with_bg(bg);
    let label = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let mut right = grid.cols().saturating_sub(2);
    if band == CoreBandState::Hidden {
        put_right(grid, right, 3, "C cores", label);
        right = right.saturating_sub(9);
    }
    grid.put_str(2, 3, 3, "MEM", label.with_bold());
    let used = format!(
        "{}/{}",
        format_bytes_compact(snap.mem.used_bytes),
        format_bytes_compact(snap.mem.total_bytes)
    );
    let mut x = 6u16.saturating_add(grid.put_str(6, 3, 16, &used, ink));
    let mut extras = Vec::new();
    if !snap.psi.is_unsupported() {
        let avg = |r: Option<crate::types::PsiResource>| {
            format_bps_1dp(r.map_or(0, |r| r.some.avg10_bps.as_u64()))
        };
        extras.push(format!("PSI {} · {}%", avg(snap.psi.cpu), avg(snap.psi.io)));
    }
    if let (Some(r), Some(w)) = (
        state.computed.disk_read_bps_sec,
        state.computed.disk_write_bps_sec,
    ) {
        extras.push(format!(
            "IO R {} · W {}/s",
            format_bytes_compact(r),
            format_bytes_compact(w)
        ));
    }
    for text in extras {
        let w = u16::try_from(display_width_sanitized(&text)).unwrap_or(u16::MAX);
        if x.saturating_add(3).saturating_add(w) > right {
            break;
        }
        x = x.saturating_add(3);
        x = x.saturating_add(grid.put_str(x, 3, w, &text, label));
    }
}

/// Paint the compact telemetry ribbon on `planes.surface` (`G2` docked or narrow viewports).
/// Returns the row after it.
pub(crate) fn paint_compact_ribbon(
    state: &GaugeState,
    snap: &SystemSnapshot,
    geom: ViewportGeom,
    band: CoreBandState,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> u16 {
    let bg = tokens.planes.surface;
    let surf_st = SgrStyle::fg(tokens.inks.ink).with_bg(bg);
    let border_surf = SgrStyle::fg(tokens.inks.border).with_bg(bg);

    if geom.cols >= 100 && geom.rows >= 24 {
        for r in 1..=5 {
            grid.fill_row(r, surf_st);
        }
        paint_hline(grid, 0, geom.cols, 1, border_surf);
        let c1 = u16::try_from(usize::from(geom.cols).saturating_mul(37) / 100).unwrap_or(44);
        let c2 = u16::try_from(usize::from(geom.cols).saturating_mul(72) / 100).unwrap_or(86);
        grid.set(c1, 3, "│", border_surf);
        grid.set(c1, 4, "│", border_surf);
        grid.set(c2, 3, "│", border_surf);
        grid.set(c2, 4, "│", border_surf);

        paint_aligned_col1(state, c1, geom.cols, tokens, grid);
        paint_aligned_col2_and_col3(state, snap, c1, c2, geom.cols, tokens, grid);
        return if band == CoreBandState::Shown { 5 } else { 6 };
    }

    let label = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let ink_b = SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold();
    let two_rows = geom.rows >= 18;
    let end: u16 = if two_rows { 4 } else { 3 };
    for r in 1..end {
        grid.fill_row(r, surf_st);
    }
    paint_hline(grid, 0, geom.cols, 1, border_surf);
    grid.put_str(2, 2, 3, "CPU", label);
    let total = state.computed.cpu_total_bps.map_or(0, |b| b.as_u64());
    let pct = format!("{}%", format_bps_1dp(total));
    let x = 6u16
        .saturating_add(grid.put_str(6, 2, 6, &pct, ink_b))
        .saturating_add(2);
    let right = geom.cols.saturating_sub(2);
    paint_busy_cores(&state.computed.per_core_bps, (x, right), 2, tokens, grid);
    if two_rows {
        paint_narrow_memory_row(state, snap, band, tokens, grid);
    }
    end
}
