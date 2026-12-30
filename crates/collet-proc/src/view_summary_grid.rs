//! `CellGrid` renderer for the `G3c` 6-line `gauge --summary` specimen (used by `.plate` goldens
//! and `FrameAuditor` multi-palette / multi-width audits).
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use core::fmt::Write as _;

use collet_term::{SemanticTokens, SgrStyle, display_width_sanitized};
use collet_tui::{CellGrid, FractionalBar, StackedBar, StackedSegment, ViewportGeom, cut};

use crate::rates::ratio_bps;
use crate::schema::{ComputedFrame, SystemSnapshot};
use crate::view_summary::{
    SUMMARY_BAR_WIDTH, format_bps_1dp, format_bytes_compact, format_bytes_iec, format_uptime,
    format_x100, format_zram_tail, mem_segment_bps, sorted_groves,
};

fn paint_summary_bars(
    snap: &SystemSnapshot,
    computed: &ComputedFrame,
    cols: u16,
    bar_w: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.ground;
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let ink_b = SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold();
    let ink_st = SgrStyle::fg(tokens.inks.ink).with_bg(bg);
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let track_st = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    let val_x: u16 = 9;
    let after_bar = val_x.saturating_add(bar_w).saturating_add(1);

    // Row 2: cpu
    grid.put_str(1, 2, 8, "cpu     ", lbl_st);
    let tri = computed.cpu_tri.unwrap_or_default();
    let cpu_segs = [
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
    StackedBar::new(bar_w, &cpu_segs, track_st).paint(grid, val_x, 2);
    let cpu_pct = format!(
        "{}% avg",
        format_bps_1dp(computed.cpu_total_bps.map_or(0, |b| b.as_u64()))
    );
    let cw = grid.put_str(
        after_bar,
        2,
        cols.saturating_sub(after_bar),
        &cpu_pct,
        ink_b,
    );
    let cpu_rest = format!(
        " (usr {}% · sys {}% · io {}%) · load {} {} {}",
        format_bps_1dp(tri.user.as_u64()),
        format_bps_1dp(tri.sys.as_u64()),
        format_bps_1dp(tri.iowait.as_u64()),
        format_x100(snap.loadavg.one_x100),
        format_x100(snap.loadavg.five_x100),
        format_x100(snap.loadavg.fifteen_x100),
    );
    let cx = after_bar.saturating_add(cw);
    grid.put_str(
        cx,
        2,
        cols.saturating_sub(cx),
        &cut::fit_back(usize::from(cols.saturating_sub(cx)), &cpu_rest),
        sec_st,
    );

    // Row 3: mem
    grid.put_str(1, 3, 8, "mem     ", lbl_st);
    let [g_bps, a_bps, c_bps] = mem_segment_bps(snap, computed);
    let mem_segs = [
        StackedSegment {
            bps: g_bps,
            style: SgrStyle::fg(tokens.accents.ok).with_bg(bg),
        },
        StackedSegment {
            bps: a_bps,
            style: SgrStyle::fg(tokens.accents.info).with_bg(bg),
        },
        StackedSegment {
            bps: c_bps,
            style: SgrStyle::fg(tokens.syntax.string).with_bg(bg),
        },
    ];
    StackedBar::new(bar_w, &mem_segs, track_st).paint(grid, val_x, 3);
    let mpct = ratio_bps(snap.mem.used_bytes, snap.mem.total_bytes).as_u64();
    let mem_main = format!(
        "{} / {} ({}%)",
        format_bytes_iec(snap.mem.used_bytes),
        format_bytes_iec(snap.mem.total_bytes),
        format_bps_1dp(mpct),
    );
    let mw = grid.put_str(
        after_bar,
        3,
        cols.saturating_sub(after_bar),
        &cut::fit_back(usize::from(cols.saturating_sub(after_bar)), &mem_main),
        ink_st,
    );
    let mut mem_tail = String::new();
    if let (Some(st), Some(su)) = (snap.mem.swap_total_bytes, snap.mem.swap_used_bytes) {
        let _ = write!(
            mem_tail,
            " · swap {} / {}",
            format_bytes_iec(su),
            format_bytes_iec(st)
        );
    }
    mem_tail.push_str(&format_zram_tail(snap));
    let mx = after_bar.saturating_add(mw);
    grid.put_str(
        mx,
        3,
        cols.saturating_sub(mx),
        &cut::fit_back(usize::from(cols.saturating_sub(mx)), &mem_tail),
        muted_st,
    );

    // Row 4: disk
    if let Some(first) = snap.mounts.first() {
        grid.put_str(1, 4, 8, "disk    ", lbl_st);
        FractionalBar::new(bar_w, first.used_bps.as_u64(), sec_st, track_st).paint(grid, val_x, 4);
        let dtxt = format!(
            "{}  {} / {} ({}%)",
            collet_term::sanitize(&first.mount_point),
            format_bytes_iec(first.used_bytes),
            format_bytes_iec(first.total_bytes),
            format_bps_1dp(first.used_bps.as_u64()),
        );
        grid.put_str(
            after_bar,
            4,
            cols.saturating_sub(after_bar),
            &cut::fit_back(usize::from(cols.saturating_sub(after_bar)), &dtxt),
            sec_st,
        );
    }
}

fn paint_summary_psi(
    snap: &SystemSnapshot,
    cols: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    if snap.psi.is_unsupported() {
        return;
    }
    let bg = tokens.planes.ground;
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    grid.put_str(1, 5, 8, "psi     ", lbl_st);
    let mut px: u16 = 9;
    let psi_items: [(&str, Option<u64>, bool); 3] = [
        (
            "cpu some ",
            snap.psi.cpu.map(|r| r.some.avg10_bps.as_u64()),
            true,
        ),
        (
            "· mem some ",
            snap.psi.memory.map(|r| r.some.avg10_bps.as_u64()),
            false,
        ),
        (
            "· io some ",
            snap.psi.io.map(|r| r.some.avg10_bps.as_u64()),
            false,
        ),
    ];
    for (lbl, val_opt, ok_tint) in psi_items {
        let Some(bps) = val_opt else {
            continue;
        };
        let lw = u16::try_from(display_width_sanitized(lbl)).unwrap_or(0);
        if px.saturating_add(lw).saturating_add(5) > cols {
            break;
        }
        px = px.saturating_add(grid.put_str(px, 5, lw, lbl, muted_st));
        let val_s = format!("{}% ", format_bps_1dp(bps));
        let vw = u16::try_from(display_width_sanitized(&val_s)).unwrap_or(0);
        let fg = if ok_tint {
            tokens.accents.ok
        } else {
            tokens.inks.secondary
        };
        px = px.saturating_add(grid.put_str(px, 5, vw, &val_s, SgrStyle::fg(fg).with_bg(bg)));
    }
}

fn paint_summary_groves(
    computed: &ComputedFrame,
    cols: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let groves = sorted_groves(computed);
    if groves.is_empty() {
        return;
    }
    let bg = tokens.planes.ground;
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    grid.put_str(1, 6, 8, "groves  ", lbl_st);
    let mut gx: u16 = 9;
    for (idx, g) in groves.into_iter().take(4).enumerate() {
        if idx > 0 && gx.saturating_add(3) < cols {
            gx = gx.saturating_add(grid.put_str(gx, 6, 3, " · ", muted_st));
        }
        let fg = if idx % 2 == 0 {
            tokens.accents.ok
        } else {
            tokens.accents.info
        };
        let name = format!("● {}", g.key.display_name());
        let nw = u16::try_from(display_width_sanitized(&name)).unwrap_or(0);
        if gx.saturating_add(nw) > cols {
            break;
        }
        gx = gx.saturating_add(grid.put_str(
            gx,
            6,
            nw,
            &name,
            SgrStyle::fg(fg).with_bg(bg).with_bold(),
        ));
        let noun = if g.members.len() == 1 {
            "proc"
        } else {
            "procs"
        };
        let info = format!(
            " ({} {noun} · {})",
            g.members.len(),
            format_bytes_compact(g.rss_sum)
        );
        let avail = cols.saturating_sub(gx);
        if avail < 6 {
            break;
        }
        gx = gx.saturating_add(grid.put_str(
            gx,
            6,
            avail,
            &cut::fit_back(usize::from(avail), &info),
            sec_st,
        ));
    }
}

/// Paint the `G3c` 6-line `--summary` specimen onto a [`CellGrid`] for `.plate` & `FrameAuditor`
/// verification across all palettes and viewport widths.
#[must_use]
pub fn render_summary_grid(
    snap: &SystemSnapshot,
    computed: &ComputedFrame,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
) -> CellGrid {
    let rows = geom.rows.max(8);
    let cols = geom.cols;
    let bg = tokens.planes.ground;
    let mut grid = CellGrid::new(cols, rows);
    grid.clear(SgrStyle::fg(tokens.inks.ink).with_bg(bg));

    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let ink_b = SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold();
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let val_x: u16 = 9;

    grid.put_str(1, 1, 8, "host    ", lbl_st);
    let host = collet_term::sanitize(&snap.host.hostname);
    let hw = grid.put_str(
        val_x,
        1,
        cols.saturating_sub(val_x),
        &cut::fit_back(usize::from(cols.saturating_sub(val_x)), &host),
        ink_b,
    );
    let hmeta = format!(
        " · Linux {} · {} · up {}",
        collet_term::sanitize(&snap.host.kernel_release),
        collet_term::sanitize(&snap.host.arch),
        format_uptime(snap.host.uptime_ms),
    );
    let hx = val_x.saturating_add(hw);
    grid.put_str(
        hx,
        1,
        cols.saturating_sub(hx),
        &cut::fit_back(usize::from(cols.saturating_sub(hx)), &hmeta),
        sec_st,
    );

    let bar_w = SUMMARY_BAR_WIDTH.min(cols.saturating_sub(14));
    paint_summary_bars(snap, computed, cols, bar_w, tokens, &mut grid);
    paint_summary_psi(snap, cols, tokens, &mut grid);
    paint_summary_groves(computed, cols, tokens, &mut grid);
    grid
}
