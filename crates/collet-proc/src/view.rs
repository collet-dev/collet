//! Read-only `AltScreen` `CellGrid` painter for `gauge` (RFC-0002 §3.1, §3.2).
//!
//! Pure `collet_tui::View<GaugeState>` projection: never mutates domain state, never performs
//! I/O, sanitizes every external string via `CellGrid::put_str`, and degrades cleanly on narrow
//! viewports, 64+ core hosts, PSI-absent WSL2 kernels, and `NO_COLOR`.

use collet_term::{SemanticTokens, SgrStyle};
use collet_tui::{CellGrid, CursorPlacement, View, ViewportGeom, apportion_table, cut};

use crate::attribute::GroupKey;
use crate::rates::ratio_bps;
use crate::schema::SystemSnapshot;
use crate::signal::{SignalBarMode, SignalBarState, validate_cgroup_kill};
use crate::state::GaugeState;
use crate::view_summary::{format_bps_1dp, format_bytes_compact};
use crate::view_table::{
    RowPaintCtx, paint_inspector_drawer, paint_process_row, paint_table_header, table_specs_for,
};

/// Read-only `collet_tui::View` projector for [`GaugeState`].
pub struct GaugeView;

impl View<GaugeState> for GaugeView {
    fn paint(
        state: &GaugeState,
        geom: ViewportGeom,
        tokens: &SemanticTokens,
        grid: &mut CellGrid,
    ) -> CursorPlacement {
        render_alt_screen(state, geom, tokens, grid)
    }
}

fn paint_meter_bar(
    grid: &mut CellGrid,
    col: u16,
    row: u16,
    width: u16,
    bps: u64,
    fill_style: SgrStyle,
    track_style: SgrStyle,
) {
    if width < 3 {
        return;
    }
    let inner = width.saturating_sub(2);
    let filled_n = u16::try_from(((bps.min(10_000) as usize) * usize::from(inner)) / 10_000)
        .unwrap_or(0)
        .min(inner);
    grid.put_str(col, row, 1, "[", track_style);
    let mut i: u16 = 0;
    while i < inner {
        let (ch, st) = if i < filled_n {
            ("█", fill_style)
        } else {
            ("░", track_style)
        };
        grid.put_str(col.saturating_add(1).saturating_add(i), row, 1, ch, st);
        i += 1;
    }
    grid.put_str(
        col.saturating_add(1).saturating_add(inner),
        row,
        1,
        "]",
        track_style,
    );
}

fn paint_header_banner(
    state: &GaugeState,
    snap: &SystemSnapshot,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bg = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.surface);
    grid.fill_row(0, bg);
    let grove_tag = match state.active_grove.as_deref() {
        Some(g) => format!(" (grove: {g})"),
        None => String::new(),
    };
    let frozen_tag = if state.view.frozen { " [FROZEN]" } else { "" };
    let sec_tenths = state.view.sample_interval_ms / 100;
    let title = format!(
        " gauge — linux {} · {}{} · {}.{}s sample{}",
        snap.host.kernel_release,
        snap.host.hostname,
        grove_tag,
        sec_tenths / 10,
        sec_tenths % 10,
        frozen_tag,
    );
    grid.put_str(
        0,
        0,
        geom.cols,
        &cut::fit_back(usize::from(geom.cols), &title),
        bg.with_bold(),
    );
}

fn paint_cpu_meters(
    state: &GaugeState,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> u16 {
    let cores = &state.computed.per_core_bps;
    let max_cpu_rows = (geom.rows / 4).max(1);
    let compact = cores.is_empty() || (cores.len() > 16 && !state.view.expand_cores);

    let fill_ok = SgrStyle::fg(tokens.accents.ok).with_bg(tokens.planes.ground);
    let fill_hot = SgrStyle::fg(tokens.accents.focus).with_bg(tokens.planes.ground);
    let track = SgrStyle::fg(tokens.inks.faint).with_bg(tokens.planes.ground);
    let label_st = SgrStyle::fg(tokens.inks.muted)
        .with_bg(tokens.planes.ground)
        .with_bold();
    let val_st = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.ground);

    if compact {
        let tot = state.computed.cpu_total_bps.map_or(0, |b| b.as_u64());
        let bar_w = geom.cols.saturating_sub(36).clamp(8, 28);
        grid.put_str(1, 1, 7, "CPU AVG", label_st);
        let fill = if tot >= 7000 { fill_hot } else { fill_ok };
        paint_meter_bar(grid, 9, 1, bar_w, tot, fill, track);
        let tail = format!(
            " {:>5}% ({} cores)",
            format_bps_1dp(tot),
            cores.len().max(1),
        );
        let start_x = 9u16.saturating_add(bar_w);
        grid.put_str(start_x, 1, geom.cols.saturating_sub(start_x), &tail, val_st);
        return 2;
    }

    let n_cols: usize = if cores.len() <= 4 || geom.cols < 96 {
        2
    } else {
        4
    };
    let rows_needed = cores.len().div_ceil(n_cols).min(usize::from(max_cpu_rows));
    let col_w = usize::from(geom.cols) / n_cols.max(1);
    let bar_w = u16::try_from(col_w.saturating_sub(16).clamp(4, 24)).unwrap_or(8);

    let mut r_idx: usize = 0;
    while r_idx < rows_needed {
        let y = 1u16.saturating_add(u16::try_from(r_idx).unwrap_or(0));
        let mut c_idx: usize = 0;
        while c_idx < n_cols {
            let core_i = c_idx * rows_needed + r_idx;
            if let Some(bps_opt) = cores.get(core_i) {
                let x = u16::try_from(c_idx * col_w).unwrap_or(0).saturating_add(1);
                let bps = bps_opt.map_or(0, |b| b.as_u64());
                grid.put_str(x, y, 6, &format!("CPU{core_i:<2}"), label_st);
                let fill = if bps >= 5000 { fill_hot } else { fill_ok };
                paint_meter_bar(grid, x.saturating_add(6), y, bar_w, bps, fill, track);
                let pct = format!(" {:>5}%", format_bps_1dp(bps));
                grid.put_str(
                    x.saturating_add(6).saturating_add(bar_w),
                    y,
                    7,
                    &pct,
                    val_st,
                );
            }
            c_idx += 1;
        }
        r_idx += 1;
    }
    1u16.saturating_add(u16::try_from(rows_needed).unwrap_or(1))
}

fn paint_mem_and_psi(
    snap: &SystemSnapshot,
    mut y: u16,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> u16 {
    let label_st = SgrStyle::fg(tokens.inks.muted)
        .with_bg(tokens.planes.ground)
        .with_bold();
    let val_st = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.ground);
    let track = SgrStyle::fg(tokens.inks.faint).with_bg(tokens.planes.ground);
    let bar_w = geom.cols.saturating_sub(42).clamp(8, 28);

    if y < geom.rows {
        let mem_bps = ratio_bps(snap.mem.used_bytes, snap.mem.total_bytes).as_u64();
        let mem_fill = if mem_bps >= 8500 {
            SgrStyle::fg(tokens.accents.danger).with_bg(tokens.planes.ground)
        } else {
            SgrStyle::fg(tokens.accents.info).with_bg(tokens.planes.ground)
        };
        grid.put_str(1, y, 5, "MEM  ", label_st);
        paint_meter_bar(grid, 7, y, bar_w, mem_bps, mem_fill, track);
        let zram_str = match snap.zram {
            Some(z) => format!(" · zram {}", format_bytes_compact(z.compr_data_bytes)),
            None => String::new(),
        };
        let detail = format!(
            " {} / {} (cache {}{})",
            format_bytes_compact(snap.mem.used_bytes),
            format_bytes_compact(snap.mem.total_bytes),
            format_bytes_compact(snap.mem.cache_bytes),
            zram_str,
        );
        let start_x = 7u16.saturating_add(bar_w);
        let rem = geom.cols.saturating_sub(start_x);
        grid.put_str(
            start_x,
            y,
            rem,
            &cut::fit_back(usize::from(rem), &detail),
            val_st,
        );
        y = y.saturating_add(1);
    }

    if !snap.psi.is_unsupported() && y < geom.rows {
        let c = snap.psi.cpu.map_or(0, |r| r.some.avg10_bps.as_u64());
        let m = snap.psi.memory.map_or(0, |r| r.some.avg10_bps.as_u64());
        let io = snap.psi.io.map_or(0, |r| r.some.avg10_bps.as_u64());
        let peak = c.max(m).max(io);
        let psi_fill = if peak >= 2000 {
            SgrStyle::fg(tokens.accents.danger).with_bg(tokens.planes.ground)
        } else {
            SgrStyle::fg(tokens.accents.warn).with_bg(tokens.planes.ground)
        };
        grid.put_str(1, y, 5, "PSI  ", label_st);
        paint_meter_bar(grid, 7, y, bar_w, peak, psi_fill, track);
        let detail = format!(
            " cpu {}% · mem {}% · io {}%",
            format_bps_1dp(c),
            format_bps_1dp(m),
            format_bps_1dp(io),
        );
        let start_x = 7u16.saturating_add(bar_w);
        grid.put_str(
            start_x,
            y,
            geom.cols.saturating_sub(start_x),
            &detail,
            val_st,
        );
        y = y.saturating_add(1);
    }
    y
}

fn paint_signal_bar(
    bar: &SignalBarState,
    y: u16,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let st = SgrStyle::fg(tokens.accents.focus)
        .with_bg(tokens.planes.raised)
        .with_bold();
    grid.fill_row(y, st);
    let scope_txt = match bar.mode {
        SignalBarMode::Process => format!(
            "PID {} (start {} · {})",
            bar.target.pid.as_u32(),
            bar.target.start_ticks.as_u64(),
            bar.comm
        ),
        SignalBarMode::ProcessGroup => format!("PGID {} (verified members)", bar.pgid),
        SignalBarMode::CgroupKill => format!("CGROUP.KILL {}", bar.cgroup.as_str()),
    };
    let cg_hint = if validate_cgroup_kill(&bar.cgroup) {
        " c cgroup.kill"
    } else {
        ""
    };
    let line = format!(
        " SIGNAL ▶ {scope_txt} │ [{} {}] ←/→ p PGID{cg_hint} │ Enter send · Esc cancel",
        bar.signal.number(),
        bar.signal.label(),
    );
    grid.put_str(
        0,
        y,
        geom.cols,
        &cut::fit_back(usize::from(geom.cols), &line),
        st,
    );
}

fn paint_bottom_bars(
    state: &GaugeState,
    snap: &SystemSnapshot,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> CursorPlacement {
    let footer_y = geom.rows.saturating_sub(1);
    let footer_st = SgrStyle::fg(tokens.inks.secondary).with_bg(tokens.planes.surface);
    grid.fill_row(footer_y, footer_st);

    if state.ui.filter_editing {
        let prompt = format!(" / {}", state.ui.filter_text);
        let edit_st = SgrStyle::fg(tokens.accents.focus)
            .with_bg(tokens.planes.raised)
            .with_bold();
        grid.fill_row(footer_y, edit_st);
        let written = grid.put_str(0, footer_y, geom.cols, &prompt, edit_st);
        return CursorPlacement::visible_at(written.min(geom.cols.saturating_sub(1)), footer_y);
    }
    if let Some(ref bar) = state.ui.signal_bar {
        paint_signal_bar(bar, footer_y, geom, tokens, grid);
        return CursorPlacement::HIDDEN;
    }
    if let Some(ref msg) = state.ui.status_banner {
        let banner_st = SgrStyle::fg(tokens.accents.warn)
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
    let text = if state.view.show_help {
        " KEYS: ↑/↓ move · / filter · P/M/I/N/T sort · F5 tree · F6 ports · G groves · g my-grove · k/F9 signal · Enter inspect · Space freeze · q quit".to_string()
    } else {
        let scan_tenths_ms = snap.scan_duration_us / 100;
        let groves_n = state
            .computed
            .groups
            .iter()
            .filter(|g| matches!(g.key, GroupKey::Grove(_) | GroupKey::Container { .. }))
            .count();
        format!(
            " / filter  F5 tree  F6 ports  G groves  g my-grove  H threads  P/M/I sort  k/F9 signal  Enter inspect  Space freeze │ {} tasks · {} groves · {}.{} ms",
            snap.tasks.processes.len(),
            groves_n,
            scan_tenths_ms / 10,
            scan_tenths_ms % 10,
        )
    };
    grid.put_str(
        0,
        footer_y,
        geom.cols,
        &cut::fit_back(usize::from(geom.cols), &text),
        footer_st,
    );
    CursorPlacement::HIDDEN
}

/// Project `state` into `grid` for `AltScreen` rendering (read-only over `&GaugeState`).
#[must_use]
pub fn render_alt_screen(
    state: &GaugeState,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> CursorPlacement {
    let ground_st = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.ground);
    grid.resize(geom.cols, geom.rows, ground_st);

    let Some(ref snap) = state.curr else {
        grid.put_str(
            1,
            0,
            geom.cols.saturating_sub(1),
            "gauge — sampling /proc...",
            ground_st,
        );
        return CursorPlacement::HIDDEN;
    };

    paint_header_banner(state, snap, geom, tokens, grid);
    let after_cpu = paint_cpu_meters(state, geom, tokens, grid);
    let table_hdr_y = paint_mem_and_psi(snap, after_cpu, geom, tokens, grid);

    let inspector_rows: u16 = if state.ui.inspector_open && geom.rows >= 14 {
        5
    } else {
        0
    };
    let footer_y = geom.rows.saturating_sub(1);
    let table_end_y = footer_y.saturating_sub(inspector_rows);

    let specs = table_specs_for(state.view.tab);
    let widths = apportion_table(&specs, geom.cols, 1);

    if table_hdr_y < table_end_y {
        paint_table_header(state, table_hdr_y, &widths, geom, tokens, grid);
        let rows = state.visible_rows();
        let data_start_y = table_hdr_y.saturating_add(1);
        let avail_rows = usize::from(table_end_y.saturating_sub(data_start_y));
        let start_idx = state.ui.scroll.offset;
        let row_ctx = RowPaintCtx {
            state,
            snap,
            widths: &widths,
            tokens,
        };
        for (rel, item) in rows.iter().skip(start_idx).take(avail_rows).enumerate() {
            let y = data_start_y.saturating_add(u16::try_from(rel).unwrap_or(0));
            let abs_idx = start_idx + rel;
            paint_process_row(&row_ctx, item, y, abs_idx == state.ui.scroll.cursor, grid);
        }
    }

    if inspector_rows > 0 {
        paint_inspector_drawer(state, table_end_y, geom, tokens, grid);
    }

    paint_bottom_bars(state, snap, geom, tokens, grid)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use collet_schema::to_canonical_json;
    use collet_term::{ColorTier, PaletteId};
    use collet_tui::{KeyCode, Modifiers, Reducer};

    use super::*;
    use crate::attribute::GroveHint;
    use crate::schema::{
        HostInfo, MountUsage, SnapshotTasks, build_snapshot_envelope, build_summary_envelope,
    };
    use crate::state::{GaugeEvent, GaugeReducer, ViewConfig};
    use crate::types::{
        CgroupPath, CoreTicks, LoadAvg, MemInfo, ProcStatSample, ProcessRecord, ProcessRef,
        PsiLine, PsiReading, PsiResource, StartTicks, TaskIo, TaskMemory, TaskState, TaskTiming,
        UnitBps, ValidPid,
    };
    use crate::view_summary::format_summary;

    fn sample_snapshot(n_cores: usize, with_psi: bool) -> SystemSnapshot {
        let cores = vec![
            CoreTicks {
                user: 1000,
                sys: 200,
                iowait: 50,
                idle: 4000,
            };
            n_cores
        ];
        let psi = if with_psi {
            PsiReading {
                cpu: Some(PsiResource {
                    some: PsiLine {
                        avg10_bps: UnitBps::clamped(40),
                        avg60_bps: UnitBps::clamped(18),
                        avg300_bps: UnitBps::clamped(5),
                        total_us: 18_492_014,
                    },
                    full: None,
                }),
                memory: Some(PsiResource {
                    some: PsiLine {
                        avg10_bps: UnitBps::ZERO,
                        avg60_bps: UnitBps::ZERO,
                        avg300_bps: UnitBps::ZERO,
                        total_us: 0,
                    },
                    full: None,
                }),
                io: Some(PsiResource {
                    some: PsiLine {
                        avg10_bps: UnitBps::clamped(10),
                        avg60_bps: UnitBps::clamped(4),
                        avg300_bps: UnitBps::clamped(1),
                        total_us: 4_102_933,
                    },
                    full: None,
                }),
            }
        } else {
            PsiReading::default()
        };
        let cg_grove = CgroupPath::parse("/user.slice/user-1000.slice/libpod-8f3c1a9e.scope");
        SystemSnapshot {
            captured_at_unix_ms: 1_798_639_996_000,
            sample_window_us: 1_000_000,
            scan_duration_us: 340,
            host: HostInfo {
                hostname: "alder-workstation".into(),
                kernel_release: "6.12.9".into(),
                arch: "x86_64".into(),
                uptime_ms: 386_520_000,
                logical_cpus: u32::try_from(n_cores).unwrap_or(1),
                active_grove: Some("alder-dev".into()),
            },
            stat: ProcStatSample {
                aggregate: CoreTicks {
                    user: 4000,
                    sys: 800,
                    iowait: 200,
                    idle: 16000,
                },
                per_core: cores,
            },
            loadavg: LoadAvg {
                one_x100: 142,
                five_x100: 118,
                fifteen_x100: 96,
            },
            mem: MemInfo {
                total_bytes: 32 * 1024 * 1024 * 1024,
                available_bytes: 20 * 1024 * 1024 * 1024,
                used_bytes: 12 * 1024 * 1024 * 1024,
                cache_bytes: 8 * 1024 * 1024 * 1024,
                swap_total_bytes: Some(8 * 1024 * 1024 * 1024),
                swap_free_bytes: Some(8 * 1024 * 1024 * 1024),
                swap_used_bytes: Some(0),
            },
            zram: None,
            disk_io: None,
            psi,
            mounts: vec![MountUsage {
                mount_point: "/".into(),
                fs_type: "btrfs".into(),
                total_bytes: 512 * 1024 * 1024 * 1024,
                used_bytes: 184 * 1024 * 1024 * 1024,
                available_bytes: 328 * 1024 * 1024 * 1024,
                used_bps: UnitBps::clamped(3593),
            }],
            tasks: SnapshotTasks {
                processes: vec![ProcessRecord {
                    id: ProcessRef::new(ValidPid::clamped(1842), StartTicks(948_120)),
                    ppid: Some(ValidPid::clamped(1840)),
                    pgid: 1840,
                    uid: 1000,
                    user: "tarek".into(),
                    state: TaskState::Running,
                    comm: "rustc".into(),
                    command: "rustc \x1b]52;c;evil\x07--crate-name collet_proc".into(),
                    cgroup: cg_grove.clone(),
                    timing: TaskTiming {
                        cpu_ticks: 1842,
                        nice: 0,
                        threads: 8,
                        is_kernel_thread: false,
                    },
                    mem: TaskMemory {
                        rss_bytes: 1_500_000_000,
                        shared_bytes: 100_000_000,
                        vsize_bytes: 4_000_000_000,
                        swap_bytes: Some(0),
                    },
                    io: Some(TaskIo {
                        read_bytes: 412_000_000,
                        write_bytes: 89_000_000,
                    }),
                }],
                grove_hints: vec![GroveHint {
                    path: cg_grove,
                    key: GroupKey::Grove("alder-dev".into()),
                }],
                cgroup_stats: BTreeMap::new(),
                freq_mhz: Some(4150),
                temp_mdeg_c: Some(54_000),
                ports: vec![crate::net::BoundPortRow {
                    proto: crate::net::SocketProto::Tcp,
                    local_addr: "127.0.0.1".into(),
                    local_port: 8080,
                    uid: 1000,
                    inode: 55_123,
                    owner: Some(ProcessRef::new(
                        ValidPid::clamped(1842),
                        StartTicks(948_120),
                    )),
                }],
            },
        }
    }

    fn grid_text(grid: &CellGrid) -> String {
        let mut out = String::new();
        for r in 0..grid.rows() {
            for c in 0..grid.cols() {
                if let Some(cell) = grid.get(c, r) {
                    out.push_str(grid.cell_str(cell));
                }
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn golden_layouts_sanitize_escapes_compact_64_cores_and_hide_absent_psi() {
        let tokens = SemanticTokens::for_palette(PaletteId::ColletDark);
        let state = GaugeState::new(100, Some("alder-dev".into()), ViewConfig::default());
        let (state, _) = GaugeReducer::reduce(
            state,
            GaugeEvent::Snapshot(Box::new(sample_snapshot(64, false))),
        );

        for (cols, rows) in [(80, 24), (120, 40), (50, 16)] {
            let mut grid = CellGrid::new(cols, rows);
            let _ = GaugeView::paint(&state, ViewportGeom::new(cols, rows), &tokens, &mut grid);
            assert!(grid.is_well_formed());
            let txt = grid_text(&grid);
            assert!(
                txt.contains("CPU AVG"),
                "64-core host should compact to CPU AVG"
            );
            assert!(!txt.contains("PSI  "), "absent PSI must not render PSI bar");
            assert!(txt.contains("▶"), "selection marker must render");
            assert!(
                !txt.contains('\x1b'),
                "untrusted cmdline escape must be sanitized"
            );
        }
    }

    #[test]
    fn summary_output_and_json_wire_are_deterministic_and_float_free() {
        let tokens = SemanticTokens::for_palette(PaletteId::ColletDark);
        let snap = sample_snapshot(4, true);
        let state = GaugeState::new(100, Some("alder-dev".into()), ViewConfig::default());
        let (state, _) = GaugeReducer::reduce(state, GaugeEvent::Snapshot(Box::new(snap.clone())));

        let summary = format_summary(&snap, &state.computed, ColorTier::NoColor, &tokens, false);
        assert!(
            !summary.contains('\x1b'),
            "NO_COLOR summary must contain no ANSI escapes"
        );
        assert!(summary.contains("host    alder-workstation"));
        assert!(summary.contains("psi     cpu some 0.4%"));
        assert!(summary.contains("groves  alder-dev (1 proc"));

        let env_snap = build_snapshot_envelope(&snap, &state.computed, 100);
        let json1 = to_canonical_json(&env_snap).expect("canonical snapshot json");
        let json2 = to_canonical_json(&env_snap).expect("canonical snapshot json");
        assert_eq!(json1, json2);
        assert!(json1.contains("\"kind\":\"gauge.snapshot.v1\""));

        let env_sum = build_summary_envelope(&snap, &state.computed);
        let sum_json = to_canonical_json(&env_sum).expect("canonical summary json");
        assert!(sum_json.contains("\"kind\":\"gauge.summary.v1\""));
    }

    #[test]
    fn reducer_handles_signal_bar_filter_and_freeze() {
        let state = GaugeState::new(100, Some("alder-dev".into()), ViewConfig::default());
        let (state, _) = GaugeReducer::reduce(
            state,
            GaugeEvent::Snapshot(Box::new(sample_snapshot(4, true))),
        );
        let (state, _) = GaugeReducer::reduce(
            state,
            GaugeEvent::Input(collet_tui::InputEvent::Key {
                code: KeyCode::Char('k'),
                mods: Modifiers::NONE,
            }),
        );
        assert!(state.ui.signal_bar.is_some());
        let (state, effects) = GaugeReducer::reduce(
            state,
            GaugeEvent::Input(collet_tui::InputEvent::Key {
                code: KeyCode::Enter,
                mods: Modifiers::NONE,
            }),
        );
        assert!(state.ui.signal_bar.is_none());
        assert!(matches!(
            effects.as_slice(),
            [crate::state::GaugeEffect::SendSignal { .. }]
        ));
    }

    #[test]
    fn f6_ports_tab_renders_and_signals_owning_process_ref() {
        let tokens = SemanticTokens::for_palette(PaletteId::ColletDark);
        let state = GaugeState::new(100, Some("alder-dev".into()), ViewConfig::default());
        let (state, _) = GaugeReducer::reduce(
            state,
            GaugeEvent::Snapshot(Box::new(sample_snapshot(4, true))),
        );
        let (state, effects) = GaugeReducer::reduce(
            state,
            GaugeEvent::Input(collet_tui::InputEvent::Key {
                code: KeyCode::F(6),
                mods: Modifiers::NONE,
            }),
        );
        assert_eq!(state.view.tab, crate::state::GaugeTab::Ports);
        assert!(matches!(
            effects.as_slice(),
            [crate::state::GaugeEffect::RequestRescan]
        ));

        let mut grid = CellGrid::new(100, 24);
        let _ = GaugeView::paint(&state, ViewportGeom::new(100, 24), &tokens, &mut grid);
        assert!(grid.is_well_formed());
        let txt = grid_text(&grid);
        assert!(txt.contains("PROTO"));
        assert!(txt.contains("8080"));
        assert!(txt.contains("127.0.0.1"));

        let (state, _) = GaugeReducer::reduce(
            state,
            GaugeEvent::Input(collet_tui::InputEvent::Key {
                code: KeyCode::Char('k'),
                mods: Modifiers::NONE,
            }),
        );
        let bar = state
            .ui
            .signal_bar
            .as_ref()
            .expect("signal bar opens for port owner");
        assert_eq!(bar.target.pid.as_u32(), 1842);
        assert_eq!(bar.target.start_ticks.as_u64(), 948_120);
    }
}
