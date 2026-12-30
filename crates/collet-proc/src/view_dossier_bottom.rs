//! Narrow-viewport (`< 104` cols) collapsed bottom Process Dossier drawer on `planes.surface`.
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle};
use collet_tui::{CellGrid, RuledHeading, ViewportGeom, cut};

use crate::state::GaugeState;
use crate::view_horizon::paint_hline;
use crate::view_summary::format_bytes_iec;

/// Paint the collapsed narrow-viewport (`< 104` cols) `planes.surface` bottom dossier drawer.
pub(crate) fn paint_bottom_dossier(
    state: &GaugeState,
    y_start: u16,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let surf_st = SgrStyle::fg(tokens.inks.ink).with_bg(bg);
    let muted_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let footer_y = geom.rows.saturating_sub(1);

    paint_hline(
        grid,
        0,
        geom.cols,
        y_start,
        SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.ground),
    );
    let body_y = y_start.saturating_add(1);
    for r in body_y..footer_y {
        grid.fill_row(r, surf_st);
    }

    let Some(id) = state.ui.pinned_process else {
        return;
    };
    let Some(rec) = state.find_process(id) else {
        return;
    };
    let heading = format!("DOSSIER · {}", rec.comm);
    let meta = format!(
        "PID {} · start {}",
        rec.id.pid.as_u32(),
        rec.id.start_ticks.as_u64()
    );
    if body_y < footer_y {
        RuledHeading {
            label: &heading,
            meta: Some(&meta),
            bg,
        }
        .paint(grid, 1, body_y, geom.cols.saturating_sub(2), tokens);
    }

    let detail = state.ui.inspector_detail.as_ref().filter(|d| d.id == id);
    let pss = detail
        .and_then(|d| d.smaps)
        .map_or_else(|| "—".to_string(), |s| format_bytes_iec(s.pss_bytes));
    let fds = detail
        .and_then(|d| d.open_fds)
        .map_or_else(|| "—".to_string(), |n| n.to_string());

    let lines = [
        (
            "identity",
            format!(
                "ppid {} · pgid {} · {} ({}) · {} · {} thr · {} fds",
                rec.ppid
                    .map_or_else(|| "0".into(), |p| p.as_u32().to_string()),
                rec.pgid,
                rec.user,
                rec.uid,
                rec.state.code(),
                rec.timing.threads,
                fds,
            ),
        ),
        ("cgroup  ", rec.cgroup.as_str().to_string()),
        (
            "memory  ",
            format!(
                "pss {pss} · rss {} · shr {} · swp {}",
                format_bytes_iec(rec.mem.rss_bytes),
                format_bytes_iec(rec.mem.shared_bytes),
                rec.mem
                    .swap_bytes
                    .map_or_else(|| "—".into(), format_bytes_iec),
            ),
        ),
        ("cmdline ", rec.command.clone()),
    ];
    for (idx, (lbl, val)) in lines.into_iter().enumerate() {
        let y = body_y
            .saturating_add(1)
            .saturating_add(u16::try_from(idx).unwrap_or(0));
        if y >= footer_y {
            break;
        }
        grid.put_str(2, y, 8, lbl, muted_st);
        let avail = geom.cols.saturating_sub(12);
        grid.put_str(
            11,
            y,
            avail,
            &cut::fit_back(usize::from(avail), &val),
            sec_st,
        );
    }
}
