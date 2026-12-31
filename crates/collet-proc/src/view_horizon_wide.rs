//! Wide-viewport (`>= 156` cols) 3-folio `G1` Broadsheet (`COMPUTE` │ `MEMORY & SWAP` │
//! `GROVES · DISK · PSI`) for `gauge` v0.2.1.
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle};
use collet_tui::{CellGrid, FractionalBar, StackedBar, StackedSegment, cut};

use crate::rates::ratio_bps;
use crate::schema::SystemSnapshot;
use crate::state::GaugeState;
use crate::view_horizon::{active_groves, format_zram_ratio, grove_rss_total, put_right};
use crate::view_summary::{format_bps_1dp, format_bytes_compact, format_bytes_iec};

/// Minimum viewport width for the 3-folio Broadsheet (`COMPUTE` │ `MEMORY` │ `GROVES · DISK · PSI`).
pub(crate) const WIDE_BROADSHEET_MIN_COLS: u16 = 156;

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
}

fn paint_wide_swap(
    snap: &SystemSnapshot,
    f2_l: u16,
    f2_r: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let track_st = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    let f2_w = f2_r.saturating_sub(f2_l);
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

fn paint_wide_folio_groves_disk(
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
}

fn paint_wide_io_psi(
    state: &GaugeState,
    snap: &SystemSnapshot,
    f3_l: u16,
    f3_r: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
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
        let io_txt = format!("{}%", format_bps_1dp(io));
        let io_w = u16::try_from(io_txt.len()).unwrap_or(u16::MAX);
        if px.saturating_add(8).saturating_add(io_w) <= f3_r {
            px = px.saturating_add(grid.put_str(px, 7, 8, "  ·  io ", muted_st));
            grid.put_str(px, 7, io_w, &io_txt, sec_st);
        }
    }
}

/// Divider columns of the three-folio card.
pub(crate) fn wide_dividers(cols: u16) -> (u16, Option<u16>) {
    let at = |pct: usize, min: u16| {
        u16::try_from(usize::from(cols).saturating_mul(pct) / 100)
            .unwrap_or(min)
            .max(min)
    };
    let d1 = at(37, 60);
    (d1, Some(at(72, d1.saturating_add(44))))
}

/// Paint `MEMORY` and `GROVES · DISK · PSI` with symmetric 3-cell gutters around both dividers.
/// `lower_rows` is off when an open core band takes rows 6 and 7.
pub(crate) fn paint_wide_folios(
    state: &GaugeState,
    snap: &SystemSnapshot,
    dividers: (u16, u16),
    lower_rows: bool,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let (d1, d2) = dividers;
    let f2 = (d1.saturating_add(4), d2.saturating_sub(3));
    let f3 = (d2.saturating_add(4), grid.cols().saturating_sub(3));
    paint_wide_folio_memory(state, snap, f2.0, f2.1, tokens, grid);
    paint_wide_folio_groves_disk(state, snap, f3.0, f3.1, tokens, grid);
    if lower_rows {
        paint_wide_swap(snap, f2.0, f2.1, tokens, grid);
        paint_wide_io_psi(state, snap, f3.0, f3.1, tokens, grid);
    }
}
