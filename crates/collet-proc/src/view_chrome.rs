//! Masthead and bottom chrome painters for `gauge` (`HankoStamp`, view tabs, `KeycapRail`,
//! `SIGNAL` safe `pidfd` confirmation rail, and `FIND` filter bar).
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, display_width_sanitized};
use collet_tui::{CellGrid, CursorPlacement, HankoStamp, KeyChord, KeycapRail, ViewportGeom, cut};

use crate::attribute::GroupKey;
use crate::schema::SystemSnapshot;
use crate::signal::{SignalBarMode, SignalBarState, validate_cgroup_kill};
use crate::state::{GaugeState, GaugeTab};
use crate::view::{GaugeFrameMeta, GaugeHankoSpan};
use crate::view_horizon::put_right;
use crate::view_summary::{format_uptime, format_x100};

const fn chord(
    key: &'static str,
    label: &'static str,
    short_label: Option<&'static str>,
    rank: u8,
) -> KeyChord<'static> {
    KeyChord {
        key,
        label,
        short_label,
        rank,
    }
}

const FLAT_CHORDS: [KeyChord<'static>; 8] = [
    chord("/", "filter", Some("find"), 0),
    chord("F5", "tree", None, 1),
    chord("F6", "ports", None, 2),
    chord("G", "groves", Some("grv"), 1),
    chord("k", "signal", Some("sig"), 0),
    chord("↵", "dossier", Some("info"), 0),
    chord("␣", "freeze", Some("frz"), 2),
    chord("q", "quit", None, 0),
];

const DOSSIER_CHORDS: [KeyChord<'static>; 7] = [
    chord("↑/↓", "select", Some("nav"), 1),
    chord("↵", "toggle dossier", Some("close"), 0),
    chord("k", "pidfd signal", Some("sig"), 0),
    chord("c", "cgroup.kill", Some("cg"), 2),
    chord("F5", "flat", None, 1),
    chord("/", "filter", Some("find"), 2),
    chord("q", "quit", None, 0),
];

const GROVES_CHORDS: [KeyChord<'static>; 7] = [
    chord("↵", "expand/fold", Some("fold"), 0),
    chord("g", "my-grove", Some("mine"), 1),
    chord("c", "cgroup.kill", Some("cg"), 2),
    chord("F6", "ports", None, 2),
    chord("G", "flat", None, 0),
    chord("/", "filter", Some("find"), 1),
    chord("q", "quit", None, 0),
];

const PORTS_CHORDS: [KeyChord<'static>; 6] = [
    chord("k", "signal owner", Some("sig"), 0),
    chord("↵", "open dossier", Some("info"), 1),
    chord("g", "my-grove", Some("mine"), 2),
    chord("/", "filter port", Some("find"), 1),
    chord("F6", "back to procs", Some("procs"), 0),
    chord("q", "quit", None, 0),
];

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

fn paint_masthead_tabs(
    active_tab: GaugeTab,
    host_x: u16,
    right_bound: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> u16 {
    const TABS: [(GaugeTab, &str); 4] = [
        (GaugeTab::Flat, "Procs"),
        (GaugeTab::Tree, "Tree"),
        (GaugeTab::Groups, "Groves"),
        (GaugeTab::Ports, "Ports"),
    ];
    let mut tabs_total_w: u16 = 0;
    for (idx, (_, label)) in TABS.iter().enumerate() {
        if idx > 0 {
            tabs_total_w = tabs_total_w.saturating_add(1);
        }
        let w = u16::try_from(display_width_sanitized(label)).unwrap_or(0);
        tabs_total_w = tabs_total_w.saturating_add(w).saturating_add(2);
    }
    if right_bound < host_x.saturating_add(tabs_total_w).saturating_add(14) {
        return right_bound;
    }
    let mut tx = right_bound.saturating_sub(tabs_total_w);
    let new_bound = tx.saturating_sub(2);
    let bg = tokens.planes.surface;
    for (idx, (tab_id, label)) in TABS.iter().enumerate() {
        if idx > 0 {
            tx = tx.saturating_add(1);
        }
        let active = active_tab == *tab_id;
        let txt = format!(" {label} ");
        let st = if active {
            SgrStyle::fg(tokens.accents.focus)
                .with_bg(tokens.planes.raised)
                .with_bold()
        } else {
            SgrStyle::fg(tokens.inks.muted).with_bg(bg)
        };
        let w = u16::try_from(display_width_sanitized(&txt)).unwrap_or(0);
        tx = tx.saturating_add(grid.put_str(tx, 0, w, &txt, st));
    }
    new_bound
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
pub(crate) fn paint_masthead(
    state: &GaugeState,
    snap: &SystemSnapshot,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    hanko_spans: &mut Vec<GaugeHankoSpan>,
    grid: &mut CellGrid,
) {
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
    let mut right_bound = right_edge;
    if geom.cols >= 32 {
        put_right(grid, right_edge, 0, &pulse_txt, pulse_st);
        let gap: u16 = if geom.cols >= 100 { 3 } else { 2 };
        right_bound = right_edge.saturating_sub(pulse_w).saturating_sub(gap);
    }

    let host_x = stamp_w.saturating_add(2);
    right_bound = paint_masthead_tabs(state.view.tab, host_x, right_bound, tokens, grid);
    paint_masthead_host(snap, host_x, right_bound, tokens, grid);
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

fn footer_chords(tab: GaugeTab, dossier_open: bool) -> &'static [KeyChord<'static>] {
    if dossier_open {
        return &DOSSIER_CHORDS;
    }
    match tab {
        GaugeTab::Groups => &GROVES_CHORDS,
        GaugeTab::Ports => &PORTS_CHORDS,
        GaugeTab::Flat | GaugeTab::Tree => &FLAT_CHORDS,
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
        GaugeTab::Flat | GaugeTab::Tree => {
            let groves_n = state
                .computed
                .groups
                .iter()
                .filter(|g| matches!(g.key, GroupKey::Grove(_) | GroupKey::Container { .. }))
                .count();
            format!(
                "{} tasks · {groves_n} groves · {}.{} ms",
                snap.tasks.processes.len(),
                scan_tenths / 10,
                scan_tenths % 10
            )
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
        let prompt = format!(" / {}", state.ui.filter_text);
        let written = grid.put_str(
            sw,
            footer_y,
            geom.cols.saturating_sub(sw),
            &prompt,
            edit_st.with_bold(),
        );
        return CursorPlacement::visible_at(
            sw.saturating_add(written).min(geom.cols.saturating_sub(1)),
            footer_y,
        );
    }

    if let Some(ref bar) = state.ui.signal_bar {
        paint_signal_footer(bar, footer_y, geom, tokens, &mut meta.hanko_spans, grid);
        return CursorPlacement::HIDDEN;
    }

    if let Some(ref msg) = state.ui.status_banner {
        let banner_st = SgrStyle::fg(tokens.inks.ink)
            .with_bg(tokens.planes.raised)
            .with_bold();
        grid.fill_row(footer_y, banner_st);
        let line = format!(" {msg} (Esc to clear)");
        grid.put_str(
            0,
            footer_y,
            geom.cols,
            &cut::fit_back(usize::from(geom.cols), &line),
            banner_st,
        );
        return CursorPlacement::HIDDEN;
    }

    if state.view.show_help {
        let help_st = SgrStyle::fg(tokens.inks.secondary).with_bg(tokens.planes.surface);
        grid.fill_row(footer_y, help_st);
        let line = " KEYS: ↑/↓ move · / filter · P/M/I/N/T sort · F5 tree · F6 ports · G groves · g my-grove · k/F9 signal · Enter dossier · Space freeze · q quit";
        grid.put_str(
            0,
            footer_y,
            geom.cols,
            &cut::fit_back(usize::from(geom.cols), line),
            help_st,
        );
        return CursorPlacement::HIDDEN;
    }

    let right_txt = footer_right_telemetry(state, snap);
    let chords = footer_chords(state.view.tab, state.ui.inspector_open);
    KeycapRail {
        stamp: None,
        chords,
        right_text: Some(&right_txt),
    }
    .paint(grid, footer_y, tokens, tokens.planes.surface);
    meta.keycap_rows.push(footer_y);
    CursorPlacement::HIDDEN
}
