//! Compact 2-row telemetry ribbon (`G2` high-core / narrow viewports) and `G3a` Grove Observatory
//! budget horizon on `planes.surface`.
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, display_width_sanitized};
use collet_tui::{
    CellGrid, FractionalBar, Sparkline, StackedBar, StackedSegment, ViewportGeom, cut,
};

use crate::rates::ratio_bps;
use crate::schema::SystemSnapshot;
use crate::state::GaugeState;
use crate::view_horizon::{active_groves, grove_rss_total, paint_hline, put_right};
use crate::view_summary::{format_bps_1dp, format_bytes_compact, format_bytes_iec};

fn paint_compact_mem_and_psi(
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

    if x.saturating_add(18) <= cols {
        grid.set(x, 2, "│", border_surf);
        x = x.saturating_add(2);
        x = x.saturating_add(grid.put_str(x, 2, 3, "MEM", lbl_st));
        x = x.saturating_add(1);
        let bar_w: u16 = if cols >= 100 {
            16
        } else if cols >= 72 {
            10
        } else {
            6
        };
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

    if let (Some(su), Some(st)) = (snap.mem.swap_used_bytes, snap.mem.swap_total_bytes)
        && x.saturating_add(16) <= cols
    {
        grid.set(x, 2, "│", border_surf);
        x = x.saturating_add(2);
        x = x.saturating_add(grid.put_str(x, 2, 3, "SWP", lbl_st));
        let swp = format!(" {}/{}", format_bytes_compact(su), format_bytes_compact(st));
        x = x.saturating_add(grid.put_str(x, 2, cols.saturating_sub(x), &swp, sec_st));
        x = x.saturating_add(2);
    }

    if !snap.psi.is_unsupported() && x.saturating_add(20) <= cols {
        grid.set(x, 2, "│", border_surf);
        x = x.saturating_add(2);
        x = x.saturating_add(grid.put_str(x, 2, 3, "PSI", lbl_st));
        let c = snap.psi.cpu.map_or(0, |r| r.some.avg10_bps.as_u64());
        let m = snap.psi.memory.map_or(0, |r| r.some.avg10_bps.as_u64());
        let io = snap.psi.io.map_or(0, |r| r.some.avg10_bps.as_u64());
        let psi_s = format!(
            " {} · {} · {}%",
            format_bps_1dp(c),
            format_bps_1dp(m),
            format_bps_1dp(io)
        );
        grid.put_str(x, 2, cols.saturating_sub(x), &psi_s, sec_st);
    }
}

fn paint_compact_row3(
    state: &GaugeState,
    snap: &SystemSnapshot,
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
    if groves.is_empty() {
        gx = gx.saturating_add(grid.put_str(gx, 3, cols.saturating_sub(gx), "host only", muted_st));
    } else {
        for (idx, g) in groves.iter().take(2).enumerate() {
            if gx.saturating_add(14) >= cols {
                break;
            }
            let fg = if idx == 0 {
                tokens.accents.ok
            } else {
                tokens.accents.info
            };
            let entry = format!(
                "● {} {} ({}p)",
                g.key.display_name(),
                format_bytes_compact(g.rss_sum),
                g.members.len()
            );
            let avail = cols.saturating_sub(gx).min(28);
            gx = gx.saturating_add(grid.put_str(
                gx,
                3,
                avail,
                &cut::fit_back(usize::from(avail), &entry),
                SgrStyle::fg(fg).with_bg(bg),
            ));
            gx = gx.saturating_add(3);
        }
    }

    let io_col = gx.max(cols / 2);
    if io_col.saturating_add(20) <= cols {
        grid.set(io_col, 3, "│", border_surf);
        let io_txt = match (
            state.computed.disk_read_bps_sec,
            state.computed.disk_write_bps_sec,
            snap.mounts.first(),
        ) {
            (Some(r), Some(w), Some(m)) => format!(
                "IO  R {}/s · W {}/s · {} {}%",
                format_bytes_compact(r),
                format_bytes_compact(w),
                collet_term::sanitize(&m.mount_point),
                m.used_bps.as_u64() / 100
            ),
            (Some(r), Some(w), None) => format!(
                "IO  R {}/s · W {}/s",
                format_bytes_compact(r),
                format_bytes_compact(w)
            ),
            _ => format!("{} tasks", snap.tasks.processes.len()),
        };
        let avail = cols.saturating_sub(io_col.saturating_add(3));
        grid.put_str(
            io_col.saturating_add(2),
            3,
            avail,
            &cut::fit_back(usize::from(avail), &io_txt),
            muted_st,
        );
    }
}

/// Paint the compact 2-row high-core / narrow telemetry ribbon on `planes.surface` (`G2`).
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
    let mut x = 6u16.saturating_add(grid.put_str(6, 2, 6, &pct_s, ink_b));
    x = x.saturating_add(1);

    let core_samples: Vec<u64> = state
        .computed
        .per_core_bps
        .iter()
        .map(|c| c.map_or(0, |b| b.as_u64()))
        .collect();
    let spark_w = u16::try_from(core_samples.len())
        .unwrap_or(16)
        .min(if geom.cols >= 96 { 16 } else { 8 });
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

    paint_compact_mem_and_psi(state, snap, x, geom.cols, tokens, grid);
    if two_rows {
        paint_compact_row3(state, snap, geom.cols, tokens, grid);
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

/// Paint the `G3a` Grove Observatory 2-row rollup & per-grove budget horizon on `planes.surface`.
pub(crate) fn paint_groves_horizon(
    state: &GaugeState,
    snap: &SystemSnapshot,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> u16 {
    let bg = tokens.planes.surface;
    let surf_st = SgrStyle::fg(tokens.inks.ink).with_bg(bg);
    let border_surf = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);

    for r in 1..4 {
        grid.fill_row(r, surf_st);
    }
    paint_hline(grid, 0, geom.cols, 1, border_surf);

    let groves = active_groves(state);
    let total_procs: usize = groves.iter().map(|g| g.members.len()).sum();
    let total_rss: u64 = groves
        .iter()
        .fold(0u64, |acc, g| acc.saturating_add(g.rss_sum));
    let total_cpu: u64 = groves.iter().fold(0u64, |acc, g| {
        let c = state
            .computed
            .group_rates_map
            .get(&g.key)
            .and_then(|r| r.cpu_bps)
            .unwrap_or(0);
        acc.saturating_add(c)
    });

    grid.put_str(2, 2, 6, "GROVES", lbl_st);
    let x = 10u16.saturating_add(grid.put_str(
        10,
        2,
        12,
        &format!("{} active", groves.len()),
        SgrStyle::fg(tokens.accents.ok).with_bg(bg).with_bold(),
    ));
    let host_txt = format!(
        "host {} / {}",
        format_bytes_compact(snap.mem.used_bytes),
        format_bytes_compact(snap.mem.total_bytes)
    );
    let host_w = u16::try_from(display_width_sanitized(&host_txt)).unwrap_or(0);
    let summary = format!(
        " · {total_procs} procs · {}% CPU · {} RSS",
        format_bps_1dp(total_cpu),
        format_bytes_iec(total_rss)
    );
    let sum_avail = geom
        .cols
        .saturating_sub(x)
        .saturating_sub(if geom.cols >= 76 {
            host_w.saturating_add(4)
        } else {
            2
        });
    grid.put_str(
        x,
        2,
        sum_avail,
        &cut::fit_back(usize::from(sum_avail), &summary),
        sec_st,
    );
    if geom.cols >= 76 {
        put_right(grid, geom.cols.saturating_sub(2), 2, &host_txt, muted_st);
    }

    grid.put_str(2, 3, 6, "BUDGET", muted_st);
    if groves.is_empty() {
        grid.put_str(
            10,
            3,
            geom.cols.saturating_sub(12),
            "no active Podman groves or containers detected",
            muted_st,
        );
    } else {
        let mut bx: u16 = 10;
        let bar_w: u16 = if geom.cols >= 110 { 16 } else { 10 };
        for (idx, g) in groves.iter().take(2).enumerate() {
            let fg = if idx == 0 {
                tokens.accents.ok
            } else {
                tokens.accents.info
            };
            let denom = snap
                .tasks
                .cgroup_stats
                .get(&g.cgroup_path)
                .and_then(|s| s.memory_max_bytes)
                .unwrap_or(snap.mem.total_bytes)
                .max(1);
            let bps = ratio_bps(g.rss_sum, denom).as_u64();
            let name = format!("● {} ", g.key.display_name());
            let name_w = u16::try_from(display_width_sanitized(&name))
                .unwrap_or(0)
                .min(14);
            if bx.saturating_add(name_w).saturating_add(bar_w) >= geom.cols {
                break;
            }
            bx = bx.saturating_add(grid.put_str(
                bx,
                3,
                name_w,
                &cut::fit_back(usize::from(name_w), &name),
                SgrStyle::fg(fg).with_bg(bg),
            ));
            FractionalBar::new(bar_w, bps, SgrStyle::fg(fg).with_bg(bg), border_surf)
                .paint(grid, bx, 3);
            bx = bx.saturating_add(bar_w).saturating_add(1);
            let meta = format!(
                "{}/{}",
                format_bytes_compact(g.rss_sum),
                format_bytes_compact(denom)
            );
            let rem = geom.cols.saturating_sub(bx);
            bx = bx.saturating_add(grid.put_str(bx, 3, rem.min(14), &meta, muted_st));
            bx = bx.saturating_add(3);
        }
    }

    paint_hline(
        grid,
        0,
        geom.cols,
        4,
        SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.ground),
    );
    5
}
