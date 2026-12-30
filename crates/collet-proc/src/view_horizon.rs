//! Recessed `planes.surface` `G1` Broadsheet 2-folio telemetry horizon and shared horizon helpers.
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, display_width_sanitized};
use collet_tui::{
    CellGrid, FractionalBar, Sparkline, StackedBar, StackedSegment, ViewportGeom, cut, spark_glyph,
    spark_level,
};

use crate::attribute::{GroupKey, GroupRollup};
use crate::rates::ratio_bps;
use crate::schema::SystemSnapshot;
use crate::state::{GaugeState, GaugeTab};
use crate::view_horizon_compact::{paint_compact_ribbon, paint_groves_horizon};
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

fn format_temp_freq(snap: &SystemSnapshot) -> Option<String> {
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

fn format_zram_ratio(snap: &SystemSnapshot) -> Option<String> {
    let z = snap.zram?;
    if z.compr_data_bytes == 0 || z.orig_data_bytes == 0 {
        return None;
    }
    let tenths = ((z.orig_data_bytes as u128) * 10u128 / (z.compr_data_bytes as u128)) as u64;
    Some(format!("zram {}.{}:1", tenths / 10, tenths % 10))
}

fn paint_compute_cores_and_history(
    state: &GaugeState,
    right_edge: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let cores = &state.computed.per_core_bps;

    grid.put_str(2, 5, 5, "CORES", muted_st);
    for (idx, bps_opt) in cores.iter().take(8).enumerate() {
        let x = 9u16.saturating_add(u16::try_from(idx * 6).unwrap_or(0));
        if x.saturating_add(5) > right_edge {
            break;
        }
        let bps = bps_opt.map_or(0, |b| b.as_u64());
        let fg = if bps >= 8_000 {
            tokens.accents.focus
        } else if bps >= 6_500 {
            tokens.accents.warn
        } else {
            tokens.accents.ok
        };
        let num_fg = if bps >= 8_000 {
            tokens.accents.focus
        } else {
            tokens.inks.secondary
        };
        grid.set(
            x,
            5,
            spark_glyph(spark_level(bps)),
            SgrStyle::fg(fg).with_bg(bg),
        );
        let pct_i = (bps / 100).min(99);
        grid.put_str(
            x.saturating_add(1),
            5,
            2,
            &format!("{pct_i:>2}"),
            SgrStyle::fg(num_fg).with_bg(bg),
        );
        grid.put_str(x.saturating_add(3), 5, 1, "%", muted_st);
    }

    grid.put_str(2, 6, 5, "1-MIN", muted_st);
    let hist_cap = right_edge.saturating_sub(9);
    let cpu_tot = state.computed.cpu_total_bps.map_or(0, |b| b.as_u64());
    let samples: Vec<u64> = if state.history.cpu_bps.is_empty() {
        vec![cpu_tot]
    } else {
        state.history.cpu_bps.iter().copied().collect()
    };
    Sparkline::new(
        &samples,
        SgrStyle::fg(tokens.accents.ok).with_bg(bg),
        SgrStyle::fg(tokens.accents.warn).with_bg(bg),
        SgrStyle::fg(tokens.accents.focus).with_bg(bg),
    )
    .paint(grid, 9, 6, hist_cap);
}

fn paint_broadsheet_compute(
    state: &GaugeState,
    snap: &SystemSnapshot,
    mid: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let ink_b = SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold();
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let track_st = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    let right_edge = mid.saturating_sub(2);
    let bar_w = right_edge.saturating_sub(2);

    let cpu_tot = state.computed.cpu_total_bps.map_or(0, |b| b.as_u64());
    let cores = &state.computed.per_core_bps;
    let total_cores = cores
        .len()
        .max(usize::try_from(snap.host.logical_cpus).unwrap_or(1));
    let busy_cores = cores
        .iter()
        .filter(|c| c.is_some_and(|b| b.as_u64() >= 5_000))
        .count();

    grid.put_str(2, 2, 7, "COMPUTE", lbl_st);
    let pct = format!("{}%", format_bps_1dp(cpu_tot));
    let after_pct = 11u16.saturating_add(grid.put_str(11, 2, 8, &pct, ink_b));
    let verdict = match state.active_grove.as_deref() {
        Some(g) => format!("{g} · {busy_cores}/{total_cores} cores"),
        None => format!("{busy_cores}/{total_cores} cores busy"),
    };
    let tf = format_temp_freq(snap);
    let tf_w = tf.as_deref().map_or(0, |s| {
        u16::try_from(display_width_sanitized(s)).unwrap_or(0)
    });
    let verdict_avail = right_edge
        .saturating_sub(after_pct.saturating_add(2))
        .saturating_sub(if tf_w > 0 { tf_w.saturating_add(2) } else { 0 });
    if verdict_avail >= 6 {
        grid.put_str(
            after_pct.saturating_add(2),
            2,
            verdict_avail,
            &cut::fit_back(usize::from(verdict_avail), &verdict),
            sec_st,
        );
    }
    if let Some(tf_str) = tf {
        put_right(grid, right_edge, 2, &tf_str, muted_st);
    }

    let tri = state.computed.cpu_tri.unwrap_or_default();
    let segs = [
        StackedSegment {
            bps: tri.user.as_u64(),
            style: SgrStyle::fg(tokens.accents.ok).with_bg(bg),
        },
        StackedSegment {
            bps: tri.sys.as_u64(),
            style: SgrStyle::fg(tokens.accents.info).with_bg(bg),
        },
        StackedSegment {
            bps: tri.iowait.as_u64(),
            style: SgrStyle::fg(tokens.accents.warn).with_bg(bg),
        },
    ];
    StackedBar::new(bar_w, &segs, track_st).paint(grid, 2, 3);

    grid.put_str(2, 4, 1, "▪", SgrStyle::fg(tokens.accents.ok).with_bg(bg));
    grid.put_str(
        4,
        4,
        8,
        &format!("usr {}%", tri.user.as_u64() / 100),
        sec_st,
    );
    grid.put_str(13, 4, 1, "▪", SgrStyle::fg(tokens.accents.info).with_bg(bg));
    grid.put_str(
        15,
        4,
        7,
        &format!("sys {}%", tri.sys.as_u64() / 100),
        sec_st,
    );
    grid.put_str(23, 4, 1, "▪", SgrStyle::fg(tokens.accents.warn).with_bg(bg));
    grid.put_str(
        25,
        4,
        7,
        &format!("io {}%", tri.iowait.as_u64() / 100),
        sec_st,
    );
    if !snap.psi.is_unsupported() && right_edge >= 54 {
        let c = snap.psi.cpu.map_or(0, |r| r.some.avg10_bps.as_u64());
        let io = snap.psi.io.map_or(0, |r| r.some.avg10_bps.as_u64());
        let psi_s = format!(
            "PSI cpu {}% · io {}%",
            format_bps_1dp(c),
            format_bps_1dp(io)
        );
        put_right(grid, right_edge, 4, &psi_s, muted_st);
    }

    paint_compute_cores_and_history(state, right_edge, tokens, grid);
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

    grid.put_str(lx, 5, 6, "GROVES", muted_st);
    let groves = active_groves(state);
    if groves.is_empty() {
        grid.put_str(
            lx.saturating_add(8),
            5,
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
            gx = gx.saturating_add(grid.put_str(gx, 5, 2, "● ", SgrStyle::fg(accent).with_bg(bg)));
            let name = g.key.display_name();
            gx = gx.saturating_add(grid.put_str(
                gx,
                5,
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
                5,
                right_edge.saturating_sub(gx),
                &stat,
                muted_st,
            ));
            gx = gx.saturating_add(2);
        }
    }

    grid.put_str(lx, 6, 6, "DISK  ", muted_st);
    let disk_x = lx.saturating_add(8);
    if let Some(root) = snap.mounts.first() {
        FractionalBar::new(14, root.used_bps.as_u64(), sec_st, track_st).paint(grid, disk_x, 6);
        let mnt = format!(
            "{} {}/{}",
            collet_term::sanitize(&root.mount_point),
            format_bytes_compact(root.used_bytes),
            format_bytes_compact(root.total_bytes),
        );
        grid.put_str(
            disk_x.saturating_add(15),
            6,
            right_edge.saturating_sub(disk_x.saturating_add(15)),
            &mnt,
            muted_st,
        );
    } else {
        grid.put_str(disk_x, 6, 16, "live /proc I/O", muted_st);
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
        put_right(grid, right_edge, 6, &io_s, muted_st);
    }
}

fn paint_broadsheet_memory(
    state: &GaugeState,
    snap: &SystemSnapshot,
    mid: u16,
    cols: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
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
    grid.put_str(lx, 2, 6, "MEMORY", lbl_st);
    let used_tot = format!(
        "{} / {}",
        format_bytes_iec(snap.mem.used_bytes),
        format_bytes_iec(snap.mem.total_bytes)
    );
    let x_pct = lx
        .saturating_add(8)
        .saturating_add(grid.put_str(lx.saturating_add(8), 2, 20, &used_tot, ink_b))
        .saturating_add(1);
    let pct_fg = if mem_pct >= 8_500 {
        tokens.accents.danger
    } else {
        tokens.accents.info
    };
    grid.put_str(
        x_pct,
        2,
        6,
        &format!("{}%", format_bps_1dp(mem_pct)),
        SgrStyle::fg(pct_fg).with_bg(bg),
    );
    if let Some(zr) = format_zram_ratio(snap)
        && right_edge.saturating_sub(x_pct) >= 18
    {
        put_right(grid, right_edge, 2, &zr, muted_st);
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
    StackedBar::new(bar_w, &mem_segs, track_st).paint(grid, lx, 3);

    grid.put_str(lx, 4, 1, "▪", SgrStyle::fg(tokens.accents.ok).with_bg(bg));
    let mut cx = lx.saturating_add(2);
    cx = cx.saturating_add(grid.put_str(
        cx,
        4,
        13,
        &format!("groves {}", format_bytes_compact(g_rss)),
        sec_st,
    ));
    cx = cx.saturating_add(2);
    grid.put_str(cx, 4, 1, "▪", SgrStyle::fg(tokens.accents.info).with_bg(bg));
    cx = cx.saturating_add(2);
    cx = cx.saturating_add(grid.put_str(
        cx,
        4,
        11,
        &format!("apps {}", format_bytes_compact(apps_bytes)),
        sec_st,
    ));
    cx = cx.saturating_add(2);
    if cx.saturating_add(12) <= right_edge {
        grid.put_str(
            cx,
            4,
            1,
            "▪",
            SgrStyle::fg(tokens.syntax.string).with_bg(bg),
        );
        grid.put_str(
            cx.saturating_add(2),
            4,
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
            4,
            &format!("swp {}", format_bytes_compact(swp)),
            muted_st,
        );
    }

    paint_memory_groves_and_disk(state, snap, lx, right_edge, tokens, grid);
}

/// Paint the appropriate telemetry horizon for the active tab and viewport geometry.
#[must_use]
pub(crate) fn paint_horizon(
    state: &GaugeState,
    snap: &SystemSnapshot,
    geom: ViewportGeom,
    docked_dossier: bool,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> u16 {
    if state.view.tab == GaugeTab::Ports {
        paint_hline(
            grid,
            0,
            geom.cols,
            1,
            SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.ground),
        );
        return 2;
    }
    if state.view.tab == GaugeTab::Groups {
        return paint_groves_horizon(state, snap, geom, tokens, grid);
    }

    let n_cores = state
        .computed
        .per_core_bps
        .len()
        .max(usize::try_from(snap.host.logical_cpus).unwrap_or(1));
    let use_broadsheet = state.view.tab == GaugeTab::Flat
        && !docked_dossier
        && n_cores <= 8
        && geom.cols >= 100
        && geom.rows >= 26;

    if !use_broadsheet {
        return paint_compact_ribbon(state, snap, geom, tokens, grid);
    }

    let surf_st = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.surface);
    let border_surf = SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.surface);
    for r in 1..7 {
        grid.fill_row(r, surf_st);
    }
    paint_hline(grid, 0, geom.cols, 1, border_surf);
    let mid = geom.cols / 2;
    for r in 2..7 {
        grid.set(mid, r, "│", border_surf);
    }

    paint_broadsheet_compute(state, snap, mid, tokens, grid);
    paint_broadsheet_memory(state, snap, mid, geom.cols, tokens, grid);
    paint_hline(
        grid,
        0,
        geom.cols,
        7,
        SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.ground),
    );
    8
}
