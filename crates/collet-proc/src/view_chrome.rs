//! Masthead and bottom chrome painters for `gauge` (`HankoStamp`, view tabs, `KeycapRail`,
//! `SIGNAL` safe `pidfd` confirmation rail, and `FIND` filter bar).
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, display_width_sanitized};
use collet_tui::{CellGrid, CursorPlacement, HankoStamp, KeycapRail, ViewportGeom, cut};

use crate::attribute::GroupKey;
use crate::keymap::{GAUGE_KEYMAP, gauge_mode_for};
use crate::nav::pending_text;
use crate::schema::SystemSnapshot;
use crate::signal::{SignalBarMode, SignalBarState, validate_cgroup_kill};
use crate::state::{GaugeState, GaugeTab};
use crate::view::{GaugeFrameMeta, GaugeHankoSpan};
use crate::view_horizon::put_right;
use crate::view_summary::{format_uptime, format_x100};

fn format_compact_uptime(uptime_ms: u64) -> String {
    let total_mins = uptime_ms / 60_000;
    let days = total_mins / (24 * 60);
    let hours = (total_mins / 60) % 24;
    if days > 0 {
        format!("{days}d {hours}h")
    } else {
        format_uptime(uptime_ms)
    }
}

/// Key and name of each view, in [`GaugeTab::ALL`] order.
const TAB_LABELS: [(&str, &str); 4] = [
    ("p", "Procs"),
    ("t", "Tree"),
    ("F", "Groves"),
    ("o", "Ports"),
];

/// Tab columns ending at `right`, or `None` when they do not fit right of `left`.
/// `full` spells out every name; otherwise only the open tab keeps its name.
fn tab_spans(active: GaugeTab, left: u16, right: u16, full: bool) -> Option<[(u16, u16); 4]> {
    let mut end = right;
    let mut spans = [(0u16, 0u16); 4];
    for (idx, slot) in spans.iter_mut().enumerate().rev() {
        let named = full || GaugeTab::ALL.get(idx) == Some(&active);
        let name = TAB_LABELS.get(idx).map_or("", |(_, name)| *name);
        let name_w = u16::try_from(name.len()).unwrap_or(0).saturating_add(1);
        let w = if named { name_w.saturating_add(3) } else { 3 };
        let start = end.checked_sub(w).filter(|&s| s >= left)?;
        *slot = (start, end);
        end = start.saturating_sub(1);
    }
    Some(spans)
}

fn paint_masthead_tabs(
    active_tab: GaugeTab,
    spans: &[(u16, u16); 4],
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let labels = GaugeTab::ALL.into_iter().zip(TAB_LABELS);
    for ((tab, (key, name)), &(start, end)) in labels.zip(spans) {
        let active = active_tab == tab;
        let (key_st, name_st) = if active {
            let st = SgrStyle::fg(tokens.accents.focus)
                .with_bg(tokens.planes.raised)
                .with_bold();
            (st, st)
        } else {
            (
                SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold(),
                SgrStyle::fg(tokens.inks.muted).with_bg(bg),
            )
        };
        let w = end.saturating_sub(start);
        let named = w > 3;
        grid.put_str(start, 0, 3, &format!(" {key} "), key_st);
        if named {
            let text = format!("{name} ");
            grid.put_str(
                start.saturating_add(3),
                0,
                w.saturating_sub(3),
                &text,
                name_st,
            );
        }
    }
}

/// Underline the open tab on the rule below the masthead, so it shows without colour.
pub(crate) fn paint_tab_underline(
    active_tab: GaugeTab,
    spans: &[(u16, u16); 4],
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let open = GaugeTab::ALL.into_iter().zip(spans);
    for (_, &(start, end)) in open.filter(|(tab, _)| *tab == active_tab) {
        for col in start..end {
            if let Some(bg) = grid.get(col, 1).map(|cell| cell.style.bg) {
                let st = SgrStyle::fg(tokens.accents.focus).with_bg(bg);
                grid.set(col, 1, "━", st);
            }
        }
    }
}

fn paint_masthead_host(
    snap: &SystemSnapshot,
    host_x: u16,
    right_bound: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = tokens.planes.surface;
    let host_avail = right_bound.saturating_sub(host_x);
    if host_avail < 4 {
        return;
    }
    let host = collet_term::sanitize(&snap.host.hostname);
    let hw = grid.put_str(
        host_x,
        0,
        host_avail,
        &cut::fit_back(usize::from(host_avail), &host),
        SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold(),
    );
    let mx = host_x.saturating_add(hw).saturating_add(2);
    let meta_avail = right_bound.saturating_sub(mx);
    if meta_avail == 0 {
        return;
    }
    let up = format_compact_uptime(snap.host.uptime_ms);
    let wide_meta = format!(
        "·  up {up}  ·  load {} {} {}  ·  {}c",
        format_x100(snap.loadavg.one_x100),
        format_x100(snap.loadavg.five_x100),
        format_x100(snap.loadavg.fifteen_x100),
        snap.host.logical_cpus,
    );
    let full_meta = format!(
        "· up {up} · load {} {} {}",
        format_x100(snap.loadavg.one_x100),
        format_x100(snap.loadavg.five_x100),
        format_x100(snap.loadavg.fifteen_x100),
    );
    let short_meta = format!("· up {up}");
    let chosen = if display_width_sanitized(&wide_meta) <= usize::from(meta_avail) {
        Some(wide_meta)
    } else if display_width_sanitized(&full_meta) <= usize::from(meta_avail) {
        Some(full_meta)
    } else if display_width_sanitized(&short_meta) <= usize::from(meta_avail) {
        Some(short_meta)
    } else {
        None
    };
    if let Some(m) = chosen {
        let mw = u16::try_from(display_width_sanitized(&m)).unwrap_or(0);
        grid.put_str(
            mx,
            0,
            mw.min(meta_avail),
            &m,
            SgrStyle::fg(tokens.inks.muted).with_bg(bg),
        );
    }
}

/// Paint Row `0` masthead (` GAUGE ` hanko stamp, host/uptime/load, tab pills, live/frozen badge).
/// Returns the columns of each tab.
pub(crate) fn paint_masthead(
    state: &GaugeState,
    snap: &SystemSnapshot,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    hanko_spans: &mut Vec<GaugeHankoSpan>,
    grid: &mut CellGrid,
) -> [(u16, u16); 4] {
    let bg = tokens.planes.surface;
    grid.fill_row(0, SgrStyle::fg(tokens.inks.ink).with_bg(bg));

    let stamp = HankoStamp::focus("GAUGE", tokens);
    let stamp_w = stamp.paint(grid, 0, 0);
    hanko_spans.push(GaugeHankoSpan {
        row: 0,
        start_col: 0,
        len: stamp_w,
    });

    let (pulse_txt, pulse_st) = if state.view.frozen {
        (
            "[FROZEN]".to_string(),
            SgrStyle::fg(tokens.accents.warn).with_bg(bg).with_bold(),
        )
    } else {
        let tenths = state.view.sample_interval_ms / 100;
        (
            format!("● {}.{}s", tenths / 10, tenths % 10),
            SgrStyle::fg(tokens.accents.ok).with_bg(bg),
        )
    };
    let pulse_w = u16::try_from(display_width_sanitized(&pulse_txt)).unwrap_or(8);
    let right_edge = if geom.cols >= 100 {
        geom.cols.saturating_sub(2)
    } else {
        geom.cols.saturating_sub(1)
    };
    let gap: u16 = if geom.cols >= 100 { 3 } else { 1 };
    let beside_pulse = right_edge.saturating_sub(pulse_w).saturating_sub(gap);
    // The host name gives way first, then the refresh time, then the names of closed tabs.
    let fit = |right, full| tab_spans(state.view.tab, stamp_w, right, full).map(|s| (s, right));
    let fitted = fit(beside_pulse, true)
        .or_else(|| fit(right_edge, true))
        .or_else(|| fit(beside_pulse, false))
        .or_else(|| fit(right_edge, false));
    let (spans, tabs_right) = fitted.unwrap_or(([(0, 0); 4], beside_pulse));
    if tabs_right == beside_pulse {
        put_right(grid, right_edge, 0, &pulse_txt, pulse_st);
    }
    let mut right_bound = beside_pulse;
    if fitted.is_some() {
        paint_masthead_tabs(state.view.tab, &spans, tokens, grid);
        right_bound = spans.first().map_or(0, |s| s.0).saturating_sub(2);
    }
    let host_x = stamp_w.saturating_add(2);
    paint_masthead_host(snap, host_x, right_bound, tokens, grid);
    spans
}

fn paint_signal_footer(
    bar: &SignalBarState,
    y: u16,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    hanko_spans: &mut Vec<GaugeHankoSpan>,
    grid: &mut CellGrid,
) {
    let raised = tokens.planes.raised;
    let base_st = SgrStyle::fg(tokens.inks.ink).with_bg(raised);
    let sec_st = SgrStyle::fg(tokens.inks.secondary).with_bg(raised);
    let chip_st = SgrStyle::fg(tokens.accents.focus)
        .with_bg(tokens.planes.surface)
        .with_bold();
    grid.fill_row(y, base_st);

    let stamp = HankoStamp::focus("SIGNAL", tokens);
    let sw = stamp.paint(grid, 0, y);
    hanko_spans.push(GaugeHankoSpan {
        row: y,
        start_col: 0,
        len: sw,
    });

    let right_hint = "↵ send · Esc cancel";
    let right_w = u16::try_from(display_width_sanitized(right_hint)).unwrap_or(0);
    let right_edge = geom.cols.saturating_sub(1);
    let max_x = if geom.cols >= 56 {
        put_right(grid, right_edge, y, right_hint, sec_st);
        right_edge.saturating_sub(right_w).saturating_sub(2)
    } else {
        right_edge
    };

    let mut x = sw.saturating_add(2);
    let scope_txt = match bar.mode {
        SignalBarMode::Process if !bar.marked_targets.is_empty() => {
            format!("MARKED {} tasks", bar.marked_targets.len())
        }
        SignalBarMode::Process => format!("PID {} · {}", bar.target.pid.as_u32(), bar.comm),
        SignalBarMode::ProcessGroup => format!("PGID {}", bar.pgid),
        SignalBarMode::CgroupKill => format!("CGROUP.KILL {}", bar.cgroup.as_str()),
    };
    let scope_avail = max_x.saturating_sub(x).min(24);
    if scope_avail >= 6 {
        x = x.saturating_add(grid.put_str(
            x,
            y,
            scope_avail,
            &cut::fit_back(usize::from(scope_avail), &scope_txt),
            base_st.with_bold(),
        ));
        x = x.saturating_add(1);
    }

    let start_txt = format!("(pidfd start {})", bar.target.start_ticks.as_u64());
    let start_w = u16::try_from(display_width_sanitized(&start_txt)).unwrap_or(0);
    if x.saturating_add(start_w).saturating_add(14) <= max_x {
        x = x.saturating_add(grid.put_str(x, y, start_w, &start_txt, sec_st));
        x = x.saturating_add(2);
    }

    let sig_chip = format!(" {} {} ", bar.signal.number(), bar.signal.label());
    let sig_w = u16::try_from(display_width_sanitized(&sig_chip)).unwrap_or(0);
    if x.saturating_add(sig_w) <= max_x {
        x = x.saturating_add(grid.put_str(x, y, sig_w, &sig_chip, chip_st));
        x = x.saturating_add(2);
    }

    let mut opts: Vec<(&str, &str)> = vec![("←/→", "sig"), ("p", "pgid")];
    if validate_cgroup_kill(&bar.cgroup) {
        opts.push(("c", "cgroup.kill"));
    }
    for (k, lbl) in opts {
        let chip = format!(" {k} ");
        let cw = u16::try_from(display_width_sanitized(&chip)).unwrap_or(0);
        let lw = u16::try_from(display_width_sanitized(lbl)).unwrap_or(0);
        if x.saturating_add(cw).saturating_add(1).saturating_add(lw) > max_x {
            break;
        }
        x = x.saturating_add(grid.put_str(x, y, cw, &chip, chip_st));
        x = x.saturating_add(grid.put_str(x, y, lw.saturating_add(1), &format!(" {lbl}"), sec_st));
        x = x.saturating_add(2);
    }
}

fn footer_right_telemetry(state: &GaugeState, snap: &SystemSnapshot) -> String {
    let scan_tenths = snap.scan_duration_us / 100;
    if state.ui.inspector_open
        && let Some(pid) = state.ui.pinned_process
    {
        return format!(
            "pinned PID {} · {}.{} ms",
            pid.pid.as_u32(),
            scan_tenths / 10,
            scan_tenths % 10
        );
    }
    match state.view.tab {
        GaugeTab::Ports => {
            let total = snap.tasks.ports.len();
            let wild = snap
                .tasks
                .ports
                .iter()
                .filter(|p| matches!(p.local_addr.as_str(), "0.0.0.0" | "::" | "*"))
                .count();
            format!("{total} sockets · {wild} wildcard")
        }
        GaugeTab::Groups => format!(
            "{} groups · {} tasks · {}.{} ms",
            state.computed.groups.len(),
            snap.tasks.processes.len(),
            scan_tenths / 10,
            scan_tenths % 10
        ),
        GaugeTab::Tree => format!("{} tasks", snap.tasks.processes.len()),
        GaugeTab::Flat => {
            let groves_n = state
                .computed
                .groups
                .iter()
                .filter(|g| matches!(g.key, GroupKey::Grove(_) | GroupKey::Container { .. }))
                .count();
            format!("{} tasks · {groves_n} groves", snap.tasks.processes.len())
        }
    }
}

/// Paint bottom chrome row (`KeycapRail`, armed `SIGNAL` bar, `/` `FIND` bar, status, or help).
pub(crate) fn paint_bottom_chrome(
    state: &GaugeState,
    snap: &SystemSnapshot,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    meta: &mut GaugeFrameMeta,
    grid: &mut CellGrid,
) -> CursorPlacement {
    let footer_y = geom.rows.saturating_sub(1);
    if state.ui.filter_editing {
        let edit_st = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.raised);
        grid.fill_row(footer_y, edit_st);
        let stamp = HankoStamp::focus("FIND", tokens);
        let sw = stamp.paint(grid, 0, footer_y);
        meta.hanko_spans.push(GaugeHankoSpan {
            row: footer_y,
            start_col: 0,
            len: sw,
        });
        let prompt = format!(" / {}", state.ui.filter_field.text());
        let _ = grid.put_str(
            sw,
            footer_y,
            geom.cols.saturating_sub(sw),
            &prompt,
            edit_st.with_bold(),
        );
        let cur_offset = u16::try_from(state.ui.filter_field.visual_col()).unwrap_or(0);
        return CursorPlacement::visible_at(
            sw.saturating_add(3)
                .saturating_add(cur_offset)
                .min(geom.cols.saturating_sub(1)),
            footer_y,
        );
    }

    if let Some(ref bar) = state.ui.signal_bar {
        paint_signal_footer(bar, footer_y, geom, tokens, &mut meta.hanko_spans, grid);
        return CursorPlacement::HIDDEN;
    }

    let toast = state.ui.nav.toast.as_ref().map(|t| format!(" {t}"));
    let banner = state
        .ui
        .status_banner
        .as_ref()
        .map(|msg| format!(" {msg} (Esc to clear)"));
    if let Some(line) = toast.or(banner) {
        let banner_st = SgrStyle::fg(tokens.inks.ink)
            .with_bg(tokens.planes.raised)
            .with_bold();
        grid.fill_row(footer_y, banner_st);
        grid.put_str(
            0,
            footer_y,
            geom.cols,
            &cut::fit_back(usize::from(geom.cols), &line),
            banner_st,
        );
        return CursorPlacement::HIDDEN;
    }

    let mut right_txt = footer_right_telemetry(state, snap);
    if let Some(keys) = pending_text(&state.ui.nav) {
        right_txt = format!("{keys} · {right_txt}");
    }
    let mode = gauge_mode_for(state.view.tab, state.ui.inspector_open);
    let chords = GAUGE_KEYMAP.footer_chords(mode);
    KeycapRail {
        stamp: None,
        chords: &chords,
        right_text: Some(&right_txt),
    }
    .paint(grid, footer_y, tokens, tokens.planes.surface);
    meta.keycap_rows.push(footer_y);
    CursorPlacement::HIDDEN
}
