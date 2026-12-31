//! Compact telemetry ribbon (`G2` docked / narrow viewports) on `planes.surface`
//! with symmetric divider gutters and breathing rows.
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle};
use collet_tui::{
    CellGrid, FractionalBar, Sparkline, StackedBar, StackedSegment, ViewportGeom, cut, spark_glyph,
    spark_level,
};

use crate::rates::ratio_bps;
use crate::schema::SystemSnapshot;
use crate::state::GaugeState;
use crate::view_horizon::{
    active_groves, format_zram_ratio, grove_rss_total, paint_hline, put_right,
};
use crate::view_horizon_eq::{downsample_cores_32, equalizer_fg};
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
    snap: &SystemSnapshot,
    c1: u16,
    cols: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let ink_b = SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold();
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let r_edge = c1.saturating_sub(2);
    let is_wide = cols >= WIDE_BROADSHEET_MIN_COLS;

    let cpu_tot = state.computed.cpu_total_bps.map_or(0, |b| b.as_u64());
    grid.put_str(2, 3, 3, "CPU", lbl_st);
    let pct_s = format!("{}%", format_bps_1dp(cpu_tot));
    let mut x = 7u16
        .saturating_add(grid.put_str(7, 3, 6, &pct_s, ink_b))
        .saturating_add(2);

    let buckets = downsample_cores_32(&state.computed.per_core_bps);
    let eq_limit: usize = if is_wide { 32 } else { 16 };
    let step = if buckets.len() > eq_limit {
        (buckets.len() / eq_limit).max(1)
    } else {
        1
    };
    let mut shown = 0usize;
    let mut idx = 0usize;
    while idx < buckets.len() && shown < eq_limit {
        if is_wide && shown > 0 && shown.is_multiple_of(8) {
            x = x.saturating_add(1);
        }
        if x >= r_edge {
            break;
        }
        let bps = buckets.get(idx).copied().unwrap_or(0);
        let fg = equalizer_fg(bps, tokens);
        grid.set(
            x,
            3,
            spark_glyph(spark_level(bps)),
            SgrStyle::fg(fg).with_bg(bg),
        );
        x = x.saturating_add(1);
        idx = idx.saturating_add(step);
        shown = shown.saturating_add(1);
    }
    if is_wide && r_edge.saturating_sub(x) >= 12 {
        let total = state
            .computed
            .per_core_bps
            .len()
            .max(usize::try_from(snap.host.logical_cpus).unwrap_or(1));
        let busy = state
            .computed
            .per_core_bps
            .iter()
            .filter(|c| c.is_some_and(|b| b.as_u64() >= 5_000))
            .count();
        put_right(grid, r_edge, 3, &format!("{busy}/{total} busy"), muted_st);
    }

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

fn paint_compact_narrow_mem_and_psi(
    state: &GaugeState,
    snap: &SystemSnapshot,
    mut x: u16,
    cols: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let surf_st = SgrStyle::fg(tokens.inks.ink).with_bg(bg);
    let border_surf = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);

    if x.saturating_add(16) <= cols {
        grid.set(x, 2, "│", border_surf);
        x = x.saturating_add(3);
        x = x.saturating_add(grid.put_str(x, 2, 3, "MEM", lbl_st));
        x = x.saturating_add(1);
        let bar_w: u16 = if cols >= 72 { 10 } else { 6 };
        if x.saturating_add(bar_w).saturating_add(10) <= cols {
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
            StackedBar::new(bar_w, &segs, border_surf).paint(grid, x, 2);
            x = x.saturating_add(bar_w).saturating_add(1);
        }
        let mem_txt = format!(
            "{}/{}",
            format_bytes_compact(snap.mem.used_bytes),
            format_bytes_compact(snap.mem.total_bytes)
        );
        x = x.saturating_add(grid.put_str(x, 2, cols.saturating_sub(x), &mem_txt, surf_st));
        x = x.saturating_add(2);
    }

    if !snap.psi.is_unsupported() && x.saturating_add(20) <= cols {
        grid.set(x, 2, "│", border_surf);
        x = x.saturating_add(3);
        x = x.saturating_add(grid.put_str(x, 2, 3, "PSI", lbl_st));
        let c = snap.psi.cpu.map_or(0, |r| r.some.avg10_bps.as_u64());
        let io = snap.psi.io.map_or(0, |r| r.some.avg10_bps.as_u64());
        let psi_s = format!(" {} · {}%", format_bps_1dp(c), format_bps_1dp(io));
        grid.put_str(x, 2, cols.saturating_sub(x), &psi_s, sec_st);
    }
}

fn paint_compact_narrow_row3(
    state: &GaugeState,
    snap: &SystemSnapshot,
    div_col: u16,
    cols: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let border_surf = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    grid.put_str(2, 3, 6, "GROVES", muted_st);
    let groves = active_groves(state);
    let mut gx: u16 = 10;
    let g_limit = div_col.saturating_sub(2);
    if groves.is_empty() {
        grid.put_str(gx, 3, g_limit.saturating_sub(gx), "host only", muted_st);
    } else {
        for (idx, g) in groves.iter().take(2).enumerate() {
            if gx.saturating_add(12) >= g_limit {
                break;
            }
            let fg = if idx == 0 {
                tokens.accents.ok
            } else {
                tokens.accents.info
            };
            let entry = format!(
                "● {} {}",
                g.key.display_name(),
                format_bytes_compact(g.rss_sum)
            );
            let avail = g_limit.saturating_sub(gx).min(24);
            gx = gx.saturating_add(grid.put_str(
                gx,
                3,
                avail,
                &cut::fit_back(usize::from(avail), &entry),
                SgrStyle::fg(fg).with_bg(bg),
            ));
            gx = gx.saturating_add(2);
        }
    }

    if div_col.saturating_add(18) <= cols {
        grid.set(div_col, 3, "│", border_surf);
        let io_txt = match (
            state.computed.disk_read_bps_sec,
            state.computed.disk_write_bps_sec,
            snap.mounts.first(),
        ) {
            (Some(r), Some(w), Some(m)) => format!(
                "IO R {}/s · W {}/s · {} {}%",
                format_bytes_compact(r),
                format_bytes_compact(w),
                collet_term::sanitize(&m.mount_point),
                m.used_bps.as_u64() / 100
            ),
            (Some(r), Some(w), None) => format!(
                "IO R {}/s · W {}/s",
                format_bytes_compact(r),
                format_bytes_compact(w)
            ),
            _ => format!("{} tasks", snap.tasks.processes.len()),
        };
        let ix = div_col.saturating_add(3);
        let avail = cols.saturating_sub(ix).saturating_sub(1);
        grid.put_str(
            ix,
            3,
            avail,
            &cut::fit_back(usize::from(avail), &io_txt),
            muted_st,
        );
    }
}

/// Paint the compact telemetry ribbon on `planes.surface` (`G2` docked or narrow viewports).
pub(crate) fn paint_compact_ribbon(
    state: &GaugeState,
    snap: &SystemSnapshot,
    geom: ViewportGeom,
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

        paint_aligned_col1(state, snap, c1, geom.cols, tokens, grid);
        paint_aligned_col2_and_col3(state, snap, c1, c2, geom.cols, tokens, grid);
        paint_hline(
            grid,
            0,
            geom.cols,
            6,
            SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.ground),
        );
        return 7;
    }

    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let ink_b = SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold();
    let two_rows = geom.rows >= 18;
    let surf_end: u16 = if two_rows { 4 } else { 3 };
    for r in 1..surf_end {
        grid.fill_row(r, surf_st);
    }
    paint_hline(grid, 0, geom.cols, 1, border_surf);

    let cpu_tot = state.computed.cpu_total_bps.map_or(0, |b| b.as_u64());
    grid.put_str(2, 2, 3, "CPU", lbl_st);
    let pct_s = format!("{}%", format_bps_1dp(cpu_tot));
    let mut x = 6u16
        .saturating_add(grid.put_str(6, 2, 6, &pct_s, ink_b))
        .saturating_add(1);

    let core_samples: Vec<u64> = state
        .computed
        .per_core_bps
        .iter()
        .map(|c| c.map_or(0, |b| b.as_u64()))
        .collect();
    let spark_w = u16::try_from(core_samples.len()).unwrap_or(8).min(8);
    if spark_w > 0 && x.saturating_add(spark_w).saturating_add(2) < geom.cols {
        Sparkline::new(
            &core_samples,
            SgrStyle::fg(tokens.accents.ok).with_bg(bg),
            SgrStyle::fg(tokens.accents.warn).with_bg(bg),
            SgrStyle::fg(tokens.accents.focus).with_bg(bg),
        )
        .paint(grid, x, 2, spark_w);
        x = x.saturating_add(spark_w).saturating_add(2);
    }

    let aligned_div = x;
    paint_compact_narrow_mem_and_psi(state, snap, aligned_div, geom.cols, tokens, grid);
    if two_rows {
        let row3_div = aligned_div.max(geom.cols / 2);
        paint_compact_narrow_row3(state, snap, row3_div, geom.cols, tokens, grid);
    }
    paint_hline(
        grid,
        0,
        geom.cols,
        surf_end,
        SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.ground),
    );
    surf_end.saturating_add(1)
}
