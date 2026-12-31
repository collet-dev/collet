//! Wide-viewport (`>= 156` cols) 3-folio `G1` Broadsheet (`COMPUTE` │ `MEMORY & SWAP` │
//! `GROVES · DISK · PSI`) for `gauge` v0.2.1.
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, display_width_sanitized};
use collet_tui::{
    CellGrid, FractionalBar, Sparkline, StackedBar, StackedSegment, ViewportGeom, cut,
};

use crate::rates::ratio_bps;
use crate::schema::SystemSnapshot;
use crate::state::GaugeState;
use crate::view_horizon::{
    active_groves, format_temp_freq, format_zram_ratio, grove_rss_total, paint_hline, put_right,
};
use crate::view_horizon_eq::paint_core_equalizer;
use crate::view_summary::{format_bps_1dp, format_bytes_compact, format_bytes_iec};

/// Minimum viewport width for the 3-folio Broadsheet (`COMPUTE` │ `MEMORY` │ `GROVES · DISK · PSI`).
pub(crate) const WIDE_BROADSHEET_MIN_COLS: u16 = 156;

fn paint_wide_folio_compute(
    state: &GaugeState,
    snap: &SystemSnapshot,
    f1_l: u16,
    f1_r: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let ink_b = SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold();
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let track_st = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    let f1_w = f1_r.saturating_sub(f1_l);

    let cpu_tot = state.computed.cpu_total_bps.map_or(0, |b| b.as_u64());
    let cores = &state.computed.per_core_bps;
    let total_cores = cores
        .len()
        .max(usize::try_from(snap.host.logical_cpus).unwrap_or(1));
    let busy_cores = cores
        .iter()
        .filter(|c| c.is_some_and(|b| b.as_u64() >= 5_000))
        .count();

    grid.put_str(f1_l, 3, 7, "COMPUTE", lbl_st);
    let pct = format!("{}%", format_bps_1dp(cpu_tot));
    let after_pct = f1_l.saturating_add(9).saturating_add(grid.put_str(
        f1_l.saturating_add(9),
        3,
        8,
        &pct,
        ink_b,
    ));
    let verdict = match state.active_grove.as_deref() {
        Some(g) => format!("{g} · {busy_cores}/{total_cores} busy"),
        None => format!("{busy_cores}/{total_cores} cores busy"),
    };
    let tf = format_temp_freq(snap);
    let tf_w = tf.as_deref().map_or(0, |s| {
        u16::try_from(display_width_sanitized(s)).unwrap_or(0)
    });
    let verdict_avail = f1_r
        .saturating_sub(after_pct.saturating_add(2))
        .saturating_sub(if tf_w > 0 { tf_w.saturating_add(2) } else { 0 });
    if verdict_avail >= 6 {
        grid.put_str(
            after_pct.saturating_add(2),
            3,
            verdict_avail,
            &cut::fit_back(usize::from(verdict_avail), &verdict),
            sec_st,
        );
    }
    if let Some(tf_str) = tf {
        put_right(grid, f1_r, 3, &tf_str, muted_st);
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
    StackedBar::new(f1_w, &segs, track_st).paint(grid, f1_l, 4);

    let mut lx = f1_l;
    grid.put_str(lx, 5, 1, "▪", SgrStyle::fg(tokens.accents.ok).with_bg(bg));
    lx = lx.saturating_add(2);
    lx = lx.saturating_add(grid.put_str(
        lx,
        5,
        8,
        &format!("usr {}%", tri.user.as_u64() / 100),
        sec_st,
    ));
    lx = lx.saturating_add(3);
    grid.put_str(lx, 5, 1, "▪", SgrStyle::fg(tokens.accents.info).with_bg(bg));
    lx = lx.saturating_add(2);
    lx = lx.saturating_add(grid.put_str(
        lx,
        5,
        7,
        &format!("sys {}%", tri.sys.as_u64() / 100),
        sec_st,
    ));
    lx = lx.saturating_add(3);
    grid.put_str(lx, 5, 1, "▪", SgrStyle::fg(tokens.accents.warn).with_bg(bg));
    grid.put_str(
        lx.saturating_add(2),
        5,
        7,
        &format!("io {}%", tri.iowait.as_u64() / 100),
        sec_st,
    );
    put_right(grid, f1_r, 5, &format!("{total_cores} threads"), muted_st);

    grid.put_str(f1_l, 6, 5, "CORES", muted_st);
    paint_core_equalizer(cores, f1_l.saturating_add(7), f1_r, 6, tokens, grid);

    grid.put_str(f1_l, 7, 5, "1-MIN", muted_st);
    let hist_x = f1_l.saturating_add(7);
    let hist_cap = f1_r.saturating_sub(hist_x);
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
    .paint(grid, hist_x, 7, hist_cap);
}

fn paint_wide_folio_memory(
    state: &GaugeState,
    snap: &SystemSnapshot,
    f2_l: u16,
    f2_r: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let ink_b = SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold();
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let track_st = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    let f2_w = f2_r.saturating_sub(f2_l);

    let mem_pct = ratio_bps(snap.mem.used_bytes, snap.mem.total_bytes).as_u64();
    grid.put_str(f2_l, 3, 6, "MEMORY", lbl_st);
    let used_tot = format!(
        "{} / {}",
        format_bytes_iec(snap.mem.used_bytes),
        format_bytes_iec(snap.mem.total_bytes)
    );
    let mut mx = f2_l.saturating_add(8).saturating_add(grid.put_str(
        f2_l.saturating_add(8),
        3,
        20,
        &used_tot,
        ink_b,
    ));
    mx = mx.saturating_add(2);
    mx = mx.saturating_add(grid.put_str(mx, 3, 1, "·", track_st));
    mx = mx.saturating_add(2);
    let pct_fg = if mem_pct >= 8_500 {
        tokens.accents.danger
    } else {
        tokens.accents.info
    };
    let pct_s = format!("{}%", format_bps_1dp(mem_pct));
    mx = mx.saturating_add(grid.put_str(
        mx,
        3,
        6,
        &pct_s,
        SgrStyle::fg(pct_fg).with_bg(bg).with_bold(),
    ));
    if let Some(zr) = format_zram_ratio(snap)
        && f2_r.saturating_sub(mx) >= 12
    {
        put_right(grid, f2_r, 3, &zr, muted_st);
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
    StackedBar::new(f2_w, &mem_segs, track_st).paint(grid, f2_l, 4);

    let mut cx = f2_l;
    grid.put_str(cx, 5, 1, "▪", SgrStyle::fg(tokens.accents.ok).with_bg(bg));
    cx = cx.saturating_add(2);
    cx = cx.saturating_add(grid.put_str(
        cx,
        5,
        13,
        &format!("groves {}", format_bytes_compact(g_rss)),
        sec_st,
    ));
    cx = cx.saturating_add(3);
    grid.put_str(cx, 5, 1, "▪", SgrStyle::fg(tokens.accents.info).with_bg(bg));
    cx = cx.saturating_add(2);
    cx = cx.saturating_add(grid.put_str(
        cx,
        5,
        12,
        &format!("apps {}", format_bytes_compact(apps_bytes)),
        sec_st,
    ));
    cx = cx.saturating_add(3);
    if cx.saturating_add(12) <= f2_r {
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
            f2_r.saturating_sub(cx.saturating_add(2)),
            &format!("cache {}", format_bytes_compact(snap.mem.cache_bytes)),
            sec_st,
        );
    }

    grid.put_str(f2_l, 6, 4, "SWAP", muted_st);
    let swp_bar_w = f2_w.saturating_sub(30).clamp(10, 22);
    if let (Some(su), Some(st)) = (snap.mem.swap_used_bytes, snap.mem.swap_total_bytes) {
        let swp_bps = ratio_bps(su, st).as_u64();
        FractionalBar::new(
            swp_bar_w,
            swp_bps,
            SgrStyle::fg(tokens.accents.warn).with_bg(bg),
            track_st,
        )
        .paint(grid, f2_l.saturating_add(8), 6);
        let swp_txt = format!("{} / {}", format_bytes_iec(su), format_bytes_iec(st));
        let txt_x = f2_l
            .saturating_add(8)
            .saturating_add(swp_bar_w)
            .saturating_add(2);
        grid.put_str(txt_x, 6, f2_r.saturating_sub(txt_x), &swp_txt, sec_st);
        put_right(
            grid,
            f2_r,
            6,
            &format!("{}%", format_bps_1dp(swp_bps)),
            muted_st,
        );
    } else {
        grid.put_str(f2_l.saturating_add(8), 6, 12, "not configured", muted_st);
    }

    grid.put_str(f2_l, 7, 5, "AVAIL", muted_st);
    let avail_s = format!(
        "{} free + reclaimable",
        format_bytes_iec(snap.mem.available_bytes)
    );
    grid.put_str(
        f2_l.saturating_add(8),
        7,
        f2_r.saturating_sub(f2_l.saturating_add(8)),
        &cut::fit_back(
            usize::from(f2_r.saturating_sub(f2_l.saturating_add(8))),
            &avail_s,
        ),
        sec_st,
    );
}

fn paint_wide_folio_groves_disk_psi(
    state: &GaugeState,
    snap: &SystemSnapshot,
    f3_l: u16,
    f3_r: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let track_st = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    let f3_w = f3_r.saturating_sub(f3_l);

    let groves = active_groves(state);
    let total_procs: usize = groves.iter().map(|g| g.members.len()).sum();
    let total_rss = grove_rss_total(state);
    grid.put_str(f3_l, 3, 6, "GROVES", lbl_st);
    grid.put_str(
        f3_l.saturating_add(8),
        3,
        10,
        &format!("{} active", groves.len()),
        SgrStyle::fg(tokens.accents.ok).with_bg(bg).with_bold(),
    );
    put_right(
        grid,
        f3_r,
        3,
        &format!("{total_procs}p · {}", format_bytes_iec(total_rss)),
        muted_st,
    );

    if groves.is_empty() {
        grid.put_str(f3_l, 4, f3_w, "host only · no active groves", muted_st);
    } else {
        let mut gx = f3_l;
        for (idx, g) in groves.iter().take(2).enumerate() {
            if gx.saturating_add(14) > f3_r {
                break;
            }
            let accent = if idx == 0 {
                tokens.accents.ok
            } else {
                tokens.accents.info
            };
            gx = gx.saturating_add(grid.put_str(gx, 4, 2, "● ", SgrStyle::fg(accent).with_bg(bg)));
            let name = g.key.display_name();
            gx = gx.saturating_add(grid.put_str(
                gx,
                4,
                12,
                &cut::fit_back(12, &name),
                SgrStyle::fg(accent).with_bg(bg).with_bold(),
            ));
            let stat = format!(
                " {}p · {}",
                g.members.len(),
                format_bytes_compact(g.rss_sum)
            );
            gx = gx.saturating_add(grid.put_str(gx, 4, f3_r.saturating_sub(gx), &stat, muted_st));
            gx = gx.saturating_add(3);
        }
    }

    grid.put_str(f3_l, 5, 4, "DISK", muted_st);
    let d_bar_w = f3_w.saturating_sub(26).clamp(8, 16);
    if let Some(root) = snap.mounts.first() {
        let bx = f3_l.saturating_add(6);
        FractionalBar::new(d_bar_w, root.used_bps.as_u64(), sec_st, track_st).paint(grid, bx, 5);
        let mnt = format!(
            "{} {} / {}",
            collet_term::sanitize(&root.mount_point),
            format_bytes_compact(root.used_bytes),
            format_bytes_compact(root.total_bytes),
        );
        let tx = bx.saturating_add(d_bar_w).saturating_add(2);
        grid.put_str(tx, 5, f3_r.saturating_sub(tx), &mnt, sec_st);
        put_right(
            grid,
            f3_r,
            5,
            &format!("{}%", root.used_bps.as_u64() / 100),
            muted_st,
        );
    } else {
        grid.put_str(f3_l.saturating_add(6), 5, 16, "live /proc I/O", muted_st);
    }

    grid.put_str(f3_l, 6, 3, "I/O", muted_st);
    let io_txt = match (
        state.computed.disk_read_bps_sec,
        state.computed.disk_write_bps_sec,
    ) {
        (Some(r), Some(w)) => format!(
            "R {}/s  ·  W {}/s",
            format_bytes_compact(r),
            format_bytes_compact(w)
        ),
        _ => format!("{} tasks tracked", snap.tasks.processes.len()),
    };
    grid.put_str(
        f3_l.saturating_add(6),
        6,
        f3_r.saturating_sub(f3_l.saturating_add(6)),
        &io_txt,
        sec_st,
    );

    if !snap.psi.is_unsupported() {
        grid.put_str(f3_l, 7, 3, "PSI", muted_st);
        let c = snap.psi.cpu.map_or(0, |r| r.some.avg10_bps.as_u64());
        let m = snap.psi.memory.map_or(0, |r| r.some.avg10_bps.as_u64());
        let io = snap.psi.io.map_or(0, |r| r.some.avg10_bps.as_u64());
        let mut px = f3_l.saturating_add(6);
        px = px.saturating_add(grid.put_str(px, 7, 4, "cpu ", muted_st));
        px = px.saturating_add(grid.put_str(
            px,
            7,
            6,
            &format!("{}%", format_bps_1dp(c)),
            SgrStyle::fg(tokens.accents.ok).with_bg(bg),
        ));
        px = px.saturating_add(grid.put_str(px, 7, 9, "  ·  mem ", muted_st));
        px = px.saturating_add(grid.put_str(px, 7, 6, &format!("{}%", format_bps_1dp(m)), sec_st));
        px = px.saturating_add(grid.put_str(px, 7, 8, "  ·  io ", muted_st));
        grid.put_str(
            px,
            7,
            f3_r.saturating_sub(px),
            &format!("{}%", format_bps_1dp(io)),
            sec_st,
        );
    }
}

/// Paint the 3-folio wide Broadsheet (`>= 156` cols) with 1-row top & bottom `planes.surface`
/// breathing and strictly symmetric 3-space gutters around both `│` dividers.
#[must_use]
pub(crate) fn paint_broadsheet_wide(
    state: &GaugeState,
    snap: &SystemSnapshot,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> u16 {
    let surf_st = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.surface);
    let border_surf = SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.surface);
    for r in 1..=8 {
        grid.fill_row(r, surf_st);
    }
    paint_hline(grid, 0, geom.cols, 1, border_surf);

    let d1 = u16::try_from(usize::from(geom.cols).saturating_mul(37) / 100)
        .unwrap_or(67)
        .max(60);
    let d2 = u16::try_from(usize::from(geom.cols).saturating_mul(72) / 100)
        .unwrap_or(129)
        .max(d1.saturating_add(44));
    for r in 3..=7 {
        grid.set(d1, r, "│", border_surf);
        grid.set(d2, r, "│", border_surf);
    }

    paint_wide_folio_compute(state, snap, 3, d1.saturating_sub(3), tokens, grid);
    paint_wide_folio_memory(
        state,
        snap,
        d1.saturating_add(4),
        d2.saturating_sub(3),
        tokens,
        grid,
    );
    paint_wide_folio_groves_disk_psi(
        state,
        snap,
        d2.saturating_add(4),
        geom.cols.saturating_sub(3),
        tokens,
        grid,
    );

    paint_hline(
        grid,
        0,
        geom.cols,
        9,
        SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.ground),
    );
    10
}
