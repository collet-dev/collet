//! `G3a` Grove Observatory rollup & per-grove budget horizon on `planes.surface`
//! with top/bottom breathing rows and symmetric 2-folio budget bars.
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, TermColor, display_width_sanitized};
use collet_tui::{CellGrid, FractionalBar, ViewportGeom, cut};

use crate::attribute::GroupRollup;
use crate::rates::ratio_bps;
use crate::schema::SystemSnapshot;
use crate::state::GaugeState;
use crate::view_horizon::{active_groves, paint_hline, put_right};
use crate::view_summary::{format_bps_1dp, format_bytes_compact, format_bytes_iec};

fn paint_grove_budget_folio(
    snap: &SystemSnapshot,
    g: &GroupRollup,
    span: (u16, u16, u16),
    accent: TermColor,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let (col_l, col_r, row_y) = span;
    let bg = tokens.planes.surface;
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let border_surf = SgrStyle::fg(tokens.inks.border).with_bg(bg);

    let denom = snap
        .tasks
        .cgroup_stats
        .get(&g.cgroup_path)
        .and_then(|s| s.memory_max_bytes)
        .unwrap_or(snap.mem.total_bytes)
        .max(1);
    let bps = ratio_bps(g.rss_sum, denom).as_u64();

    let mut bx = col_l;
    bx = bx.saturating_add(grid.put_str(bx, row_y, 2, "● ", SgrStyle::fg(accent).with_bg(bg)));
    let name = g.key.display_name();
    bx = bx.saturating_add(grid.put_str(
        bx,
        row_y,
        12,
        &cut::fit_back(12, &name),
        SgrStyle::fg(accent).with_bg(bg).with_bold(),
    ));
    bx = bx.saturating_add(2);

    let right_meta = format!("{}% · {}p", bps / 100, g.members.len());
    let right_w = u16::try_from(display_width_sanitized(&right_meta)).unwrap_or(0);
    let mid_txt = format!(
        "{} / {}",
        format_bytes_compact(g.rss_sum),
        format_bytes_compact(denom)
    );
    let mid_w = u16::try_from(display_width_sanitized(&mid_txt)).unwrap_or(0);
    let bar_w = col_r
        .saturating_sub(bx)
        .saturating_sub(mid_w)
        .saturating_sub(right_w)
        .saturating_sub(5)
        .clamp(8, 34);

    if bx.saturating_add(bar_w) <= col_r {
        FractionalBar::new(bar_w, bps, SgrStyle::fg(accent).with_bg(bg), border_surf)
            .paint(grid, bx, row_y);
        bx = bx.saturating_add(bar_w).saturating_add(2);
    }
    let rem = col_r
        .saturating_sub(bx)
        .saturating_sub(right_w.saturating_add(2));
    if rem >= 6 {
        grid.put_str(
            bx,
            row_y,
            rem,
            &cut::fit_back(usize::from(rem), &mid_txt),
            sec_st,
        );
    }
    put_right(grid, col_r, row_y, &right_meta, muted_st);
}

/// Paint the `G3a` Grove Observatory rollup & per-grove budget horizon on `planes.surface`.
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

    let spacious = geom.cols >= 100 && geom.rows >= 24;
    let (sum_y, bud_y, end_surf) = if spacious {
        (3u16, 5u16, 7u16)
    } else {
        (2u16, 3u16, 4u16)
    };
    let pad_x: u16 = if spacious { 3 } else { 2 };

    for r in 1..end_surf {
        grid.fill_row(r, surf_st);
    }
    paint_hline(grid, 0, geom.cols, 1, border_surf);

    grid.put_str(pad_x, sum_y, 6, "GROVES", lbl_st);
    let x = pad_x.saturating_add(8).saturating_add(grid.put_str(
        pad_x.saturating_add(8),
        sum_y,
        12,
        &format!("{} active", groves.len()),
        SgrStyle::fg(tokens.accents.ok).with_bg(bg).with_bold(),
    ));
    let mem_pct = ratio_bps(snap.mem.used_bytes, snap.mem.total_bytes).as_u64();
    let host_txt = format!(
        "host {} / {} ({}%)",
        format_bytes_compact(snap.mem.used_bytes),
        format_bytes_compact(snap.mem.total_bytes),
        format_bps_1dp(mem_pct),
    );
    let host_w = u16::try_from(display_width_sanitized(&host_txt)).unwrap_or(0);
    let summary = format!(
        "  ·  {total_procs} procs  ·  {}% CPU  ·  {} RSS",
        format_bps_1dp(total_cpu),
        format_bytes_iec(total_rss)
    );
    let sum_avail = geom
        .cols
        .saturating_sub(x)
        .saturating_sub(if geom.cols >= 76 {
            host_w.saturating_add(pad_x).saturating_add(2)
        } else {
            pad_x
        });
    grid.put_str(
        x,
        sum_y,
        sum_avail,
        &cut::fit_back(usize::from(sum_avail), &summary),
        sec_st,
    );
    if geom.cols >= 76 {
        put_right(
            grid,
            geom.cols.saturating_sub(pad_x),
            sum_y,
            &host_txt,
            muted_st,
        );
    }

    if groves.is_empty() {
        grid.put_str(pad_x, bud_y, 6, "BUDGET", muted_st);
        grid.put_str(
            pad_x.saturating_add(8),
            bud_y,
            geom.cols.saturating_sub(pad_x.saturating_add(10)),
            "no active Podman groves or containers detected",
            muted_st,
        );
    } else if spacious {
        let mid = geom.cols / 2;
        if let Some(g0) = groves.first() {
            paint_grove_budget_folio(
                snap,
                g0,
                (pad_x, mid.saturating_sub(3), bud_y),
                tokens.accents.ok,
                tokens,
                grid,
            );
        }
        if let Some(g1) = groves.get(1) {
            grid.set(mid, bud_y, "│", border_surf);
            paint_grove_budget_folio(
                snap,
                g1,
                (
                    mid.saturating_add(4),
                    geom.cols.saturating_sub(pad_x),
                    bud_y,
                ),
                tokens.accents.info,
                tokens,
                grid,
            );
        }
    } else {
        grid.put_str(pad_x, bud_y, 6, "BUDGET", muted_st);
        if let Some(g0) = groves.first() {
            paint_grove_budget_folio(
                snap,
                g0,
                (
                    pad_x.saturating_add(8),
                    geom.cols.saturating_sub(pad_x),
                    bud_y,
                ),
                tokens.accents.ok,
                tokens,
                grid,
            );
        }
    }

    paint_hline(
        grid,
        0,
        geom.cols,
        end_surf,
        SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.ground),
    );
    end_surf.saturating_add(1)
}
