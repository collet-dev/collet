//! Read-only `AltScreen` `CellGrid` orchestrator for `gauge` v0.2 (`G1` Broadsheet Instrument,
//! `G2` Split Atelier & Docked Process Dossier, `G3a` Grove Observatory, `G3b` `F6` Ports).
//!
//! Pure `collet_tui::View<GaugeState>` projection (`effects = []`, `#![forbid(unsafe_code)]`).

use core::ops::Range;

use collet_term::{SemanticTokens, SgrStyle};
use collet_tui::{
    CellGrid, ColSpan, ColumnAlign, CursorPlacement, DockLayout, DockSide, View, ViewportGeom,
    paint_help_card, paint_next_keys, resolve_split_dock, restyle_screen_selection,
};

use crate::keymap::{GAUGE_KEYMAP, gauge_mode_for};
use crate::nav::TableLayout;
use crate::state::{GaugeState, GaugeTab};
use crate::view_chrome::{paint_bottom_chrome, paint_masthead, paint_tab_underline};
use crate::view_dossier::{
    DOSSIER_DOCK_COLS, DOSSIER_MIN_COLS, DOSSIER_WIDE_DOCK_COLS, DossierCtx, paint_docked_dossier,
};
use crate::view_dossier_bottom::paint_bottom_dossier;
use crate::view_horizon::paint_horizon;
use crate::view_horizon_wide::WIDE_BROADSHEET_MIN_COLS;
use crate::view_table::{
    TablePaintCtx, build_table_columns, paint_table_header, paint_visible_row,
};
use crate::view_table_aux::paint_port_provenance;

/// Declared solid focus hanko span painted in a `gauge` frame (used by `FrameAuditor` `INV-ACCENT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GaugeHankoSpan {
    pub row: u16,
    pub start_col: u16,
    pub len: u16,
}

/// Declared aligned table region painted in a `gauge` frame (used by `FrameAuditor` `INV-ALIGN`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GaugeTableRegion {
    pub header_row: u16,
    pub data_rows: Range<u16>,
    pub spans: Vec<ColSpan>,
    pub aligns: Vec<ColumnAlign>,
    pub gutter: u16,
}

/// Structural layout metadata returned alongside a painted `gauge` frame (`6` fields).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GaugeFrameMeta {
    pub cursor: CursorPlacement,
    pub hanko_spans: Vec<GaugeHankoSpan>,
    pub keycap_rows: Vec<u16>,
    pub table_regions: Vec<GaugeTableRegion>,
    pub docked_dossier: bool,
    /// Table geometry to feed back as [`crate::state::GaugeEvent::TableLayout`].
    pub table_layout: Option<TableLayout>,
}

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

/// Project `state` into `grid` for `AltScreen` rendering, returning structural [`GaugeFrameMeta`]
/// for mechanical verification by `FrameAuditor`.
#[must_use]
pub fn render_alt_screen_with_meta(
    state: &GaugeState,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> GaugeFrameMeta {
    let ground_st = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.ground);
    grid.resize(geom.cols, geom.rows, ground_st);

    let mut meta = GaugeFrameMeta::default();
    let Some(ref snap) = state.curr else {
        grid.put_str(
            1,
            0,
            geom.cols.saturating_sub(1),
            "gauge — sampling /proc...",
            ground_st,
        );
        return meta;
    };

    let tabs = paint_masthead(state, snap, geom, tokens, &mut meta.hanko_spans, grid);

    let dock_cols = if geom.cols >= WIDE_BROADSHEET_MIN_COLS {
        DOSSIER_WIDE_DOCK_COLS
    } else {
        DOSSIER_DOCK_COLS
    };
    let dock_layout = if state.ui.inspector_open {
        resolve_split_dock(geom.cols, DOSSIER_MIN_COLS, dock_cols, DockSide::Right)
    } else {
        DockLayout::Collapsed {
            primary: ColSpan::new(0, geom.cols),
        }
    };
    let docked_dossier = matches!(dock_layout, DockLayout::Split { .. });
    meta.docked_dossier = docked_dossier;

    let (body_top, cores) = paint_horizon(state, snap, geom, docked_dossier, tokens, grid);
    paint_tab_underline(state.view.tab, &tabs, tokens, grid);
    let footer_y = geom.rows.saturating_sub(1);
    let bottom_dossier_rows: u16 = if state.ui.inspector_open && !docked_dossier && geom.rows >= 16
    {
        6
    } else {
        0
    };
    let body_bottom = footer_y.saturating_sub(bottom_dossier_rows);

    let primary = match dock_layout {
        DockLayout::Collapsed { primary } => primary,
        DockLayout::Split {
            primary,
            divider_col,
            dock,
        } => {
            paint_docked_dossier(
                &DossierCtx {
                    state,
                    snap,
                    dock,
                    top_y: body_top,
                    bottom_y: body_bottom,
                    tokens,
                },
                divider_col,
                &mut meta.hanko_spans,
                grid,
            );
            primary
        }
    };

    let (mode, table_cols) = build_table_columns(state.view.tab, primary, docked_dossier);
    let rows = state.visible_rows();
    let show_port_prov = state.view.tab == GaugeTab::Ports
        && !rows.is_empty()
        && body_bottom.saturating_sub(body_top) >= 5;
    let table_end_y = if show_port_prov {
        body_bottom.saturating_sub(2)
    } else {
        body_bottom
    };

    if body_top.saturating_add(1) < table_end_y {
        let tctx = TablePaintCtx {
            state,
            snap,
            primary,
            mode,
            cols: &table_cols,
            tokens,
        };
        paint_table_header(&tctx, body_top, grid);
        let data_start_y = body_top.saturating_add(2);
        let avail_rows = usize::from(table_end_y.saturating_sub(data_start_y));
        let start_idx = state.ui.scroll.offset;
        let mut painted_end = data_start_y;
        for (rel, item) in rows.iter().skip(start_idx).take(avail_rows).enumerate() {
            let y = data_start_y.saturating_add(u16::try_from(rel).unwrap_or(0));
            let abs_idx = start_idx.saturating_add(rel);
            paint_visible_row(&tctx, item, y, abs_idx == state.ui.scroll.cursor, grid);
            painted_end = y.saturating_add(1);
        }
        meta.table_layout = Some(TableLayout {
            top: data_start_y,
            rows: table_end_y.saturating_sub(data_start_y),
            pane: (primary.start, primary.end()),
            tabs,
            cores,
        });
        meta.table_regions.push(GaugeTableRegion {
            header_row: body_top,
            data_rows: data_start_y..painted_end,
            spans: table_cols.spans().to_vec(),
            aligns: table_cols.aligns().to_vec(),
            gutter: table_cols.gutter(),
        });
    }

    if show_port_prov {
        let prov_y = body_bottom
            .saturating_sub(2)
            .max(body_top.saturating_add(2));
        if prov_y < body_bottom {
            paint_port_provenance(state, snap, &rows, prov_y, primary, tokens, grid);
        }
    }

    if bottom_dossier_rows > 0 {
        paint_bottom_dossier(state, body_bottom, geom, tokens, grid);
    }

    paint_drag_selection(grid, state, tokens);

    meta.cursor = paint_bottom_chrome(state, snap, geom, tokens, &mut meta, grid);
    paint_pending_keys(state, tokens, &mut meta, grid);
    if state.view.show_help {
        let st = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.raised);
        paint_help_card(grid, "gauge — Key Canon", &GAUGE_KEYMAP.help_entries(), st);
        // The card covers part of the table, so its columns are no longer aligned on screen.
        meta.table_regions.clear();
    }
    meta
}

/// Project `state` into `grid` for `AltScreen` rendering (read-only over `&GaugeState`).
#[must_use]
pub fn render_alt_screen(
    state: &GaugeState,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> CursorPlacement {
    render_alt_screen_with_meta(state, geom, tokens, grid).cursor
}

/// Show what can follow a pending chord prefix.
fn paint_pending_keys(
    state: &GaugeState,
    tokens: &SemanticTokens,
    meta: &mut GaugeFrameMeta,
    grid: &mut CellGrid,
) {
    let Some(prefix) = state.ui.nav.prefix else {
        return;
    };
    let mode = gauge_mode_for(state.view.tab, state.ui.inspector_open);
    let items = GAUGE_KEYMAP.next_keys(mode, prefix);
    let Some(panel) = paint_next_keys(grid, prefix, &items, tokens) else {
        return;
    };
    let (start_col, len) = panel.stamp;
    meta.hanko_spans.push(GaugeHankoSpan {
        row: panel.top,
        start_col,
        len,
    });
    for region in &mut meta.table_regions {
        region.data_rows.end = region.data_rows.end.min(panel.top);
    }
}

/// Wash the text being dragged over. The underline keeps it visible under `NO_COLOR`.
fn paint_drag_selection(grid: &mut CellGrid, state: &GaugeState, tokens: &SemanticTokens) {
    let Some(sel) = state.ui.nav.drag.filter(|s| s.has_span()) else {
        return;
    };
    let mut st = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.selection);
    st.underline = true;
    restyle_screen_selection(grid, sel, st);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use collet_schema::to_canonical_json;
    use collet_term::{ColorTier, PaletteId};
    use collet_tui::{KeyCode, Modifiers, Reducer};

    use super::*;
    use crate::attribute::{GroupKey, GroveHint};
    use crate::schema::{
        HostInfo, MountUsage, SnapshotTasks, SystemSnapshot, build_snapshot_envelope,
        build_summary_envelope,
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
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let state = GaugeState::new(100, Some("alder-dev".into()), ViewConfig::default());
        let (state, _) = GaugeReducer::reduce(
            state,
            GaugeEvent::Snapshot(Box::new(sample_snapshot(64, false))),
        );

        for (cols, rows) in [(80, 24), (120, 40), (180, 38), (50, 16)] {
            let mut grid = CellGrid::new(cols, rows);
            let _ = GaugeView::paint(&state, ViewportGeom::new(cols, rows), &tokens, &mut grid);
            assert!(grid.is_well_formed());
            let txt = grid_text(&grid);
            assert!(txt.contains("GAUGE"), "hanko masthead must render");
            if cols >= 100 && rows >= 26 {
                assert!(
                    txt.contains("COMPUTE") && txt.contains("CORES"),
                    "64-core host at {cols}x{rows} should render Broadsheet with grouped equalizer"
                );
            } else {
                assert!(
                    txt.contains("CPU "),
                    "narrow {cols}x{rows} host should compact to CPU ribbon"
                );
            }
            assert!(!txt.contains("PSI"), "absent PSI must not render PSI");
            assert!(txt.contains("▌"), "selection rail must render");
            assert!(
                !txt.contains('\x1b'),
                "untrusted cmdline escape must be sanitized"
            );
        }
    }

    #[test]
    fn summary_output_and_json_wire_are_deterministic_and_float_free() {
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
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
        assert!(summary.contains("groves  ● alder-dev (1 proc"));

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
                code: KeyCode::Char('x'),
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

        // Space marks pinned process; Z freezes; Esc unwinds layers one by one
        let (state, _) = GaugeReducer::reduce(
            state,
            GaugeEvent::Input(collet_tui::InputEvent::Key {
                code: KeyCode::Char(' '),
                mods: Modifiers::NONE,
            }),
        );
        assert_eq!(state.marked.len(), 1);
        let (state, _) = GaugeReducer::reduce(
            state,
            GaugeEvent::Input(collet_tui::InputEvent::Key {
                code: KeyCode::Char('Z'),
                mods: Modifiers::NONE,
            }),
        );
        assert!(state.view.frozen);
        let (state, _) = GaugeReducer::reduce(
            state,
            GaugeEvent::Input(collet_tui::InputEvent::Key {
                code: KeyCode::Char('?'),
                mods: Modifiers::NONE,
            }),
        );
        assert!(state.view.show_help);
        let (state, _) = GaugeReducer::reduce(
            state,
            GaugeEvent::Input(collet_tui::InputEvent::Key {
                code: KeyCode::Escape,
                mods: Modifiers::NONE,
            }),
        );
        assert!(!state.view.show_help);
        assert_eq!(state.marked.len(), 1);
        let (state, _) = GaugeReducer::reduce(
            state,
            GaugeEvent::Input(collet_tui::InputEvent::Key {
                code: KeyCode::Escape,
                mods: Modifiers::NONE,
            }),
        );
        assert!(state.marked.is_empty());
    }

    #[test]
    fn f6_ports_tab_renders_and_signals_owning_process_ref() {
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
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
                code: KeyCode::Char('x'),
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
