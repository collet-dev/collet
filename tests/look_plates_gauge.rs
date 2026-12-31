//! Deterministic `gauge` v0.2 Sanzo Wada look-plate fixtures (`G1`, `G2`, `G3a`, `G3b`, `G3c`)
//! verified against checked-in `.plate` goldens and swept across all 7 palettes + `NoColor` × 7
//! widths by `FrameAuditor`.

use std::collections::{BTreeMap, VecDeque};

use collet_proc::{
    BoundPortRow, CgroupPath, CgroupStats, CoreTicks, DiskIoTotals, GaugeEffect, GaugeEvent,
    GaugeFrameMeta, GaugeReducer, GaugeState, GaugeTab, GroupKey, GroveHint, HostInfo,
    InspectorDetail, LoadAvg, MemInfo, MountUsage, ProcStatSample, ProcessRecord, ProcessRef,
    PsiLine, PsiReading, PsiResource, SmapsRollup, SnapshotTasks, SocketProto, StartTicks,
    SystemSnapshot, TaskIo, TaskMemory, TaskState, TaskTiming, UnitBps, ValidPid, ViewConfig,
    ZramStats, render_alt_screen_with_meta, render_summary_grid,
};
use collet_term::{ColorTier, PaletteId, SemanticTokens};
use collet_tests::auditor::{
    AlignedTableRegion, HankoSpan, PlateMeta, audit_plate_matrix, grids_text_differ,
};
use collet_tui::{
    CellGrid, InputEvent, KeyCode, Modifiers, MouseKind, Reducer, ViewportGeom, osc52_sequence,
};

use crate::assert_plate_golden;

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

struct ProcSeed<'a> {
    pid: u32,
    start: u64,
    ppid: Option<u32>,
    pgid: u32,
    user: &'a str,
    comm: &'a str,
    command: &'a str,
    cgroup: &'a CgroupPath,
    cpu_ticks: u64,
    rss_bytes: u64,
    io_r: u64,
    io_w: u64,
}

fn make_proc(s: ProcSeed<'_>) -> ProcessRecord {
    ProcessRecord {
        id: ProcessRef::new(ValidPid::clamped(s.pid), StartTicks(s.start)),
        ppid: s.ppid.map(ValidPid::clamped),
        pgid: s.pgid,
        uid: if s.user == "root" { 0 } else { 1000 },
        user: s.user.to_string(),
        state: if s.cpu_ticks > 100 {
            TaskState::Running
        } else {
            TaskState::Sleeping
        },
        comm: s.comm.to_string(),
        command: s.command.to_string(),
        cgroup: s.cgroup.clone(),
        timing: TaskTiming {
            cpu_ticks: s.cpu_ticks,
            nice: 0,
            threads: if s.comm == "rustc" { 8 } else { 2 },
            is_kernel_thread: false,
        },
        mem: TaskMemory {
            rss_bytes: s.rss_bytes,
            shared_bytes: (s.rss_bytes / 12).min(104 * MIB),
            vsize_bytes: s.rss_bytes.saturating_mul(2),
            swap_bytes: Some(0),
        },
        io: Some(TaskIo {
            read_bytes: s.io_r,
            write_bytes: s.io_w,
        }),
    }
}

fn core_ticks_from_pct(pct: u64, base: u64) -> CoreTicks {
    let busy = base * pct / 100;
    let user = busy * 83 / 100;
    let sys = busy.saturating_sub(user);
    let iowait = base * 2 / 100;
    let idle = base
        .saturating_sub(user)
        .saturating_sub(sys)
        .saturating_sub(iowait);
    CoreTicks {
        user,
        sys,
        iowait,
        idle,
    }
}

fn build_snapshot_pair(n_cores: usize) -> (SystemSnapshot, SystemSnapshot) {
    let cg_alder = CgroupPath::parse("/user.slice/user-1000.slice/libpod-8f3c1a9e.scope");
    let cg_cadence = CgroupPath::parse("/user.slice/user-1000.slice/libpod-2a19b04c.scope");
    let cg_user = CgroupPath::parse("/user.slice/user-1000.slice/session-2.scope");
    let cg_sys = CgroupPath::parse("/system.slice/caddy.service");
    let cg_init = CgroupPath::parse("/init.scope");

    let core_pcts: [u64; 16] = [
        54, 88, 46, 28, 76, 62, 84, 55, 22, 44, 38, 72, 18, 12, 31, 24,
    ];
    let prev_cores: Vec<CoreTicks> = (0..n_cores)
        .map(|_| CoreTicks {
            user: 10_000,
            sys: 2_000,
            iowait: 400,
            idle: 40_000,
        })
        .collect();
    let curr_cores: Vec<CoreTicks> = (0..n_cores)
        .map(|i| {
            let d = core_ticks_from_pct(core_pcts[i % core_pcts.len()], 1000);
            CoreTicks {
                user: 10_000 + d.user,
                sys: 2_000 + d.sys,
                iowait: 400 + d.iowait,
                idle: 40_000 + d.idle,
            }
        })
        .collect();

    let prev_agg = CoreTicks {
        user: 80_000,
        sys: 16_000,
        iowait: 3_200,
        idle: 320_000,
    };
    let curr_agg = CoreTicks {
        user: 80_000 + 512,
        sys: 16_000 + 89,
        iowait: 3_200 + 17,
        idle: 320_000 + 382,
    };

    let prev_procs = vec![
        make_proc(ProcSeed {
            pid: 1,
            start: 10,
            ppid: None,
            pgid: 1,
            user: "root",
            comm: "systemd",
            command: "/sbin/init splash",
            cgroup: &cg_init,
            cpu_ticks: 100,
            rss_bytes: 13 * MIB,
            io_r: 0,
            io_w: 0,
        }),
        make_proc(ProcSeed {
            pid: 618,
            start: 500,
            ppid: Some(1),
            pgid: 618,
            user: "root",
            comm: "podman",
            command: "podman system service --time=0",
            cgroup: &cg_sys,
            cpu_ticks: 200,
            rss_bytes: 22 * MIB,
            io_r: 0,
            io_w: 0,
        }),
        make_proc(ProcSeed {
            pid: 912,
            start: 800,
            ppid: Some(1),
            pgid: 912,
            user: "root",
            comm: "caddy",
            command: "caddy run --config /etc/caddy/Caddyfile",
            cgroup: &cg_sys,
            cpu_ticks: 300,
            rss_bytes: 48 * MIB,
            io_r: 1000,
            io_w: 500,
        }),
        make_proc(ProcSeed {
            pid: 1120,
            start: 1200,
            ppid: Some(1),
            pgid: 1120,
            user: "tarek",
            comm: "strop",
            command: "strop crates/collet-proc/src/view.rs",
            cgroup: &cg_user,
            cpu_ticks: 400,
            rss_bytes: 186 * MIB,
            io_r: 10_000,
            io_w: 4_000,
        }),
        make_proc(ProcSeed {
            pid: 1622,
            start: 4100,
            ppid: Some(1840),
            pgid: 1840,
            user: "tarek",
            comm: "rust-analyzer",
            command: "rust-analyzer --log-file /tmp/ra.log",
            cgroup: &cg_alder,
            cpu_ticks: 1000,
            rss_bytes: 1228 * MIB,
            io_r: 100_000,
            io_w: 20_000,
        }),
        make_proc(ProcSeed {
            pid: 1802,
            start: 4000,
            ppid: Some(618),
            pgid: 1802,
            user: "tarek",
            comm: "conmon",
            command: "conmon [grove:alder-dev]",
            cgroup: &cg_alder,
            cpu_ticks: 50,
            rss_bytes: 18 * MIB,
            io_r: 0,
            io_w: 0,
        }),
        make_proc(ProcSeed {
            pid: 1840,
            start: 4050,
            ppid: Some(1802),
            pgid: 1840,
            user: "tarek",
            comm: "cargo",
            command: "cargo test --workspace --all-targets",
            cgroup: &cg_alder,
            cpu_ticks: 800,
            rss_bytes: 312 * MIB,
            io_r: 1_000_000,
            io_w: 500_000,
        }),
        make_proc(ProcSeed {
            pid: 1842,
            start: 948_120,
            ppid: Some(1840),
            pgid: 1840,
            user: "tarek",
            comm: "rustc",
            command: "rustc --crate-name collet_proc --edition=2024 -C opt-level=2 src/lib.rs",
            cgroup: &cg_alder,
            cpu_ticks: 2000,
            rss_bytes: 1536 * MIB,
            io_r: 10_000_000,
            io_w: 4_000_000,
        }),
        make_proc(ProcSeed {
            pid: 1891,
            start: 948_250,
            ppid: Some(1840),
            pgid: 1840,
            user: "tarek",
            comm: "rustc",
            command: "rustc --crate-name collet_diff --edition=2024 -C debuginfo=2 src/lib.rs",
            cgroup: &cg_alder,
            cpu_ticks: 1500,
            rss_bytes: 1126 * MIB,
            io_r: 5_000_000,
            io_w: 2_000_000,
        }),
        make_proc(ProcSeed {
            pid: 2104,
            start: 701_440,
            ppid: Some(1802),
            pgid: 2104,
            user: "pg",
            comm: "postgres",
            command: "postgres -D /var/lib/postgresql/data -p 5432",
            cgroup: &cg_alder,
            cpu_ticks: 600,
            rss_bytes: 488 * MIB,
            io_r: 2_000_000,
            io_w: 1_000_000,
        }),
        make_proc(ProcSeed {
            pid: 2401,
            start: 5000,
            ppid: Some(618),
            pgid: 2401,
            user: "tarek",
            comm: "conmon",
            command: "conmon [grove:cadence]",
            cgroup: &cg_cadence,
            cpu_ticks: 40,
            rss_bytes: 16 * MIB,
            io_r: 0,
            io_w: 0,
        }),
        make_proc(ProcSeed {
            pid: 2418,
            start: 5100,
            ppid: Some(2401),
            pgid: 2401,
            user: "tarek",
            comm: "lake",
            command: "lake build Calculus.Laws --jobs 4",
            cgroup: &cg_cadence,
            cpu_ticks: 300,
            rss_bytes: 284 * MIB,
            io_r: 50_000,
            io_w: 10_000,
        }),
        make_proc(ProcSeed {
            pid: 2490,
            start: 5200,
            ppid: Some(2401),
            pgid: 2401,
            user: "tarek",
            comm: "cadence",
            command: "cadence serve --bind 127.0.0.1:3000",
            cgroup: &cg_cadence,
            cpu_ticks: 150,
            rss_bytes: 126 * MIB,
            io_r: 0,
            io_w: 0,
        }),
    ];

    let mut curr_procs = prev_procs.clone();
    // Delta CPU ticks (user_hz = 100, dt = 1s => 100 ticks == 100.0% CPU)
    let deltas: [(u32, u64, u64, u64); 11] = [
        (618, 0, 0, 0),
        (912, 1, 8_192, 4_096),
        (1120, 2, 49_152, 16_384),
        (1622, 15, 512_000, 128_000),
        (1840, 29, 3_000_000, 1_100_000),
        (1842, 148, 10_200_000, 4_000_000),
        (1891, 96, 6_000_000, 2_400_000),
        (2104, 6, 1_800_000, 1_000_000),
        (2418, 4, 100_000, 28_000),
        (2490, 2, 0, 0),
        (1802, 0, 0, 0),
    ];
    for p in &mut curr_procs {
        if let Some(&(_, dt, dr, dw)) = deltas
            .iter()
            .find(|&&(pid, _, _, _)| pid == p.id.pid.as_u32())
        {
            p.timing.cpu_ticks = p.timing.cpu_ticks.saturating_add(dt);
            if let Some(ref mut io) = p.io {
                io.read_bytes = io.read_bytes.saturating_add(dr);
                io.write_bytes = io.write_bytes.saturating_add(dw);
            }
        }
    }

    let mut cg_stats = BTreeMap::new();
    cg_stats.insert(
        cg_alder.clone(),
        CgroupStats {
            memory_current_bytes: Some(4_600 * MIB),
            memory_max_bytes: Some(8 * GIB),
            ..CgroupStats::default()
        },
    );
    cg_stats.insert(
        cg_cadence.clone(),
        CgroupStats {
            memory_current_bytes: Some(426 * MIB),
            memory_max_bytes: Some(4 * GIB),
            ..CgroupStats::default()
        },
    );

    let hints = vec![
        GroveHint {
            path: cg_alder.clone(),
            key: GroupKey::Grove("alder-dev".into()),
        },
        GroveHint {
            path: cg_cadence.clone(),
            key: GroupKey::Grove("cadence".into()),
        },
    ];

    let ports = vec![
        BoundPortRow {
            proto: SocketProto::Tcp,
            local_addr: "0.0.0.0".into(),
            local_port: 443,
            uid: 0,
            inode: 41_001,
            owner: Some(ProcessRef::new(ValidPid::clamped(912), StartTicks(800))),
        },
        BoundPortRow {
            proto: SocketProto::Tcp6,
            local_addr: "::".into(),
            local_port: 443,
            uid: 0,
            inode: 41_002,
            owner: Some(ProcessRef::new(ValidPid::clamped(912), StartTicks(800))),
        },
        BoundPortRow {
            proto: SocketProto::Tcp,
            local_addr: "127.0.0.1".into(),
            local_port: 3000,
            uid: 1000,
            inode: 61_200,
            owner: Some(ProcessRef::new(ValidPid::clamped(2490), StartTicks(5200))),
        },
        BoundPortRow {
            proto: SocketProto::Tcp,
            local_addr: "127.0.0.1".into(),
            local_port: 5432,
            uid: 1000,
            inode: 84_219,
            owner: Some(ProcessRef::new(
                ValidPid::clamped(2104),
                StartTicks(701_440),
            )),
        },
        BoundPortRow {
            proto: SocketProto::Udp,
            local_addr: "0.0.0.0".into(),
            local_port: 5353,
            uid: 0,
            inode: 91_004,
            owner: None,
        },
        BoundPortRow {
            proto: SocketProto::Tcp,
            local_addr: "127.0.0.1".into(),
            local_port: 8080,
            uid: 1000,
            inode: 95_120,
            owner: Some(ProcessRef::new(
                ValidPid::clamped(1842),
                StartTicks(948_120),
            )),
        },
        BoundPortRow {
            proto: SocketProto::Tcp6,
            local_addr: "::1".into(),
            local_port: 8080,
            uid: 1000,
            inode: 95_121,
            owner: Some(ProcessRef::new(
                ValidPid::clamped(1842),
                StartTicks(948_120),
            )),
        },
    ];

    let psi = PsiReading {
        cpu: Some(PsiResource {
            some: PsiLine {
                avg10_bps: UnitBps::clamped(40),
                avg60_bps: UnitBps::clamped(20),
                avg300_bps: UnitBps::clamped(10),
                total_us: 12_000_000,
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
                avg60_bps: UnitBps::clamped(5),
                avg300_bps: UnitBps::clamped(2),
                total_us: 3_200_000,
            },
            full: None,
        }),
    };

    let host = HostInfo {
        hostname: "alder-workstation".into(),
        kernel_release: "6.12.9".into(),
        arch: "x86_64".into(),
        uptime_ms: ((24 + 14) * 60 + 22) * 60_000,
        logical_cpus: u32::try_from(n_cores).unwrap_or(8),
        active_grove: Some("alder-dev".into()),
    };
    let mem = MemInfo {
        total_bytes: 32 * GIB,
        available_bytes: 17_600 * MIB,
        used_bytes: 15_155 * MIB,
        cache_bytes: 6_553 * MIB,
        swap_total_bytes: Some(8 * GIB),
        swap_free_bytes: Some(7_782 * MIB),
        swap_used_bytes: Some(410 * MIB),
    };
    let zram = Some(ZramStats {
        orig_data_bytes: 1_271 * MIB,
        compr_data_bytes: 410 * MIB,
    });
    let mounts = vec![
        MountUsage {
            mount_point: "/".into(),
            fs_type: "btrfs".into(),
            total_bytes: 512 * GIB,
            used_bytes: 184 * GIB,
            available_bytes: 328 * GIB,
            used_bps: UnitBps::clamped(3_600),
        },
        MountUsage {
            mount_point: "/home".into(),
            fs_type: "btrfs".into(),
            total_bytes: 1024 * GIB,
            used_bytes: 92 * GIB,
            available_bytes: 932 * GIB,
            used_bps: UnitBps::clamped(900),
        },
    ];

    let prev = SystemSnapshot {
        captured_at_unix_ms: 1_798_640_000_000,
        sample_window_us: 1_000_000,
        scan_duration_us: 310,
        host: host.clone(),
        stat: ProcStatSample {
            aggregate: prev_agg,
            per_core: prev_cores,
        },
        loadavg: LoadAvg {
            one_x100: 142,
            five_x100: 118,
            fifteen_x100: 96,
        },
        mem,
        zram,
        disk_io: Some(DiskIoTotals {
            read_bytes: 100 * MIB,
            write_bytes: 40 * MIB,
        }),
        psi,
        mounts: mounts.clone(),
        tasks: SnapshotTasks {
            processes: prev_procs,
            grove_hints: hints.clone(),
            cgroup_stats: cg_stats.clone(),
            freq_mhz: Some(4_200),
            temp_mdeg_c: Some(54_000),
            ports: ports.clone(),
        },
    };

    let curr = SystemSnapshot {
        captured_at_unix_ms: 1_798_640_001_000,
        sample_window_us: 1_000_000,
        scan_duration_us: 310,
        host,
        stat: ProcStatSample {
            aggregate: curr_agg,
            per_core: curr_cores,
        },
        loadavg: LoadAvg {
            one_x100: 142,
            five_x100: 118,
            fifteen_x100: 96,
        },
        mem,
        zram,
        disk_io: Some(DiskIoTotals {
            read_bytes: 118 * MIB,
            write_bytes: 46 * MIB,
        }),
        psi,
        mounts,
        tasks: SnapshotTasks {
            processes: curr_procs,
            grove_hints: hints,
            cgroup_stats: cg_stats,
            freq_mhz: Some(4_200),
            temp_mdeg_c: Some(54_000),
            ports,
        },
    };
    (prev, curr)
}

fn build_gauge_state(n_cores: usize) -> GaugeState {
    let (prev, curr) = build_snapshot_pair(n_cores);
    let state = GaugeState::new(100, Some("alder-dev".into()), ViewConfig::default());
    let (state, _) = GaugeReducer::reduce(state, GaugeEvent::Snapshot(Box::new(prev)));
    let (mut state, _) = GaugeReducer::reduce(state, GaugeEvent::Snapshot(Box::new(curr)));

    let hist_samples: [u64; 32] = [
        1800, 2400, 3100, 4200, 5600, 7100, 8200, 7900, 6800, 6200, 5500, 6400, 7800, 8900, 8400,
        7200, 6100, 6800, 7900, 8100, 7000, 5900, 5600, 6600, 7800, 7100, 6000, 6900, 7600, 6800,
        6400, 6180,
    ];
    state.history.cpu_bps = VecDeque::from(hist_samples);

    let target = ProcessRef::new(ValidPid::clamped(1842), StartTicks(948_120));
    let proc_hist: [u64; 24] = [
        1200, 2600, 4400, 6200, 9500, 12800, 14900, 13400, 11800, 13900, 15200, 14100, 11200, 9800,
        12900, 14800, 13200, 11500, 13800, 15000, 14900, 14600, 14400, 14800,
    ];
    state
        .history
        .proc_cpu_bps
        .insert(target, VecDeque::from(proc_hist));
    state.ui.pinned_process = None;
    state.ui.pinned_group = None;
    state.ui.scroll.cursor = 0;
    state.sync_selection();
    state
}

fn to_plate_meta(gm: GaugeFrameMeta) -> PlateMeta {
    PlateMeta {
        cursor: Some(gm.cursor),
        keycap_rows: gm.keycap_rows,
        hanko_spans: gm
            .hanko_spans
            .into_iter()
            .map(|h| HankoSpan {
                row: h.row,
                start_col: h.start_col,
                len: h.len,
            })
            .collect(),
        table_regions: gm
            .table_regions
            .into_iter()
            .map(|t| AlignedTableRegion {
                header_row: t.header_row,
                data_rows: t.data_rows,
                spans: t.spans,
                aligns: t.aligns,
                gutter: t.gutter,
            })
            .collect(),
    }
}

fn render_state(
    state: &GaugeState,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    _tier: ColorTier,
) -> (CellGrid, PlateMeta) {
    let mut grid = CellGrid::new(geom.cols, geom.rows);
    let gm = render_alt_screen_with_meta(state, geom, tokens, &mut grid);
    (grid, to_plate_meta(gm))
}

fn assert_matrix_clean(label: &str, state: &GaugeState, rows: u16) {
    let violations = audit_plate_matrix(rows, |geom, tokens, tier| {
        render_state(state, geom, tokens, tier)
    });
    assert!(
        violations.is_empty(),
        "FrameAuditor found {} violation(s) on {label}:\n{:#?}",
        violations.len(),
        violations.iter().take(6).collect::<Vec<_>>()
    );
}

#[test]
fn gauge_g1_broadsheet_signal_and_narrow_match_plates_and_pass_full_audit() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    let state = build_gauge_state(8);

    // G1 Broadsheet 120x31
    let (grid_g1, _) = render_state(
        &state,
        ViewportGeom::new(120, 31),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "gauge/g1_broadsheet.plate",
        "gauge/g1_broadsheet",
        &grid_g1,
        &tokens,
    );
    assert_matrix_clean("gauge/g1_broadsheet", &state, 31);

    // G1 Wide 32-core 3-folio Broadsheet 180x38
    let state_32 = build_gauge_state(32);
    let (grid_wide, _) = render_state(
        &state_32,
        ViewportGeom::new(180, 38),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "gauge/g1_wide_180x38_32core.plate",
        "gauge/g1_wide_180x38_32core",
        &grid_wide,
        &tokens,
    );
    assert_matrix_clean("gauge/g1_wide_180x38_32core", &state_32, 38);

    // 32 cores at 120x30: the band opens by itself and numbers every core.
    let geom = ViewportGeom::new(120, 30);
    let (grid_band, _) = render_state(&state_32, geom, &tokens, ColorTier::TrueColor);
    assert_plate_golden(
        "gauge/core_band_120x30_32core.plate",
        "gauge/core_band_120x30_32core",
        &grid_band,
        &tokens,
    );
    // Every core count, with the band forced open and closed.
    for cores in [1, 8, 16, 64, 128, 256] {
        for band in [true, false] {
            let mut st = build_gauge_state(cores);
            st.view.core_band = Some(band);
            assert_matrix_clean(&format!("gauge/cores {cores} {band}"), &st, 30);
        }
    }

    // G1 Narrow 80x24
    let (grid_narrow, _) = render_state(
        &state,
        ViewportGeom::new(80, 24),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "gauge/g1_narrow_80x24.plate",
        "gauge/g1_narrow_80x24",
        &grid_narrow,
        &tokens,
    );
    assert_matrix_clean("gauge/g1_narrow_80x24", &state, 24);

    // G1 Signal bar armed (`x`)
    let (sig_state, _) = GaugeReducer::reduce(
        state.clone(),
        GaugeEvent::Input(InputEvent::Key {
            code: KeyCode::Char('x'),
            mods: Modifiers::NONE,
        }),
    );
    let (grid_sig, _) = render_state(
        &sig_state,
        ViewportGeom::new(120, 31),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "gauge/g1_signal.plate",
        "gauge/g1_signal",
        &grid_sig,
        &tokens,
    );
    assert_matrix_clean("gauge/g1_signal", &sig_state, 31);

    // INV-NO-COLOR paired state differentiation: live vs signal bar vs frozen (`Z`)
    let (frozen_state, _) = GaugeReducer::reduce(
        state,
        GaugeEvent::Input(InputEvent::Key {
            code: KeyCode::Char('Z'),
            mods: Modifiers::NONE,
        }),
    );
    let (grid_frozen, _) = render_state(
        &frozen_state,
        ViewportGeom::new(120, 31),
        &tokens,
        ColorTier::NoColor,
    );
    assert!(grids_text_differ(&grid_g1, &grid_sig));
    assert!(grids_text_differ(&grid_g1, &grid_frozen));
}

#[test]
fn gauge_g2_tree_dossier_and_armed_signal_match_plates_and_pass_full_audit() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    let mut state = build_gauge_state(16);
    state.view.tab = GaugeTab::Tree;
    let target = ProcessRef::new(ValidPid::clamped(1842), StartTicks(948_120));
    state.ui.pinned_process = Some(target);
    state.ui.inspector_open = true;
    state.ui.inspector_detail = Some(InspectorDetail {
        id: target,
        smaps: Some(SmapsRollup {
            pss_bytes: 1454 * MIB,
            private_clean_bytes: 400 * MIB,
            private_dirty_bytes: 950 * MIB,
            shared_clean_bytes: 104 * MIB,
            shared_dirty_bytes: 0,
            referenced_bytes: 1400 * MIB,
        }),
        open_fds: Some(47),
        cwd: Some("/home/tarek/workspace/collet".into()),
        cpuset_effective: Some("0-15".into()),
    });
    state.sync_selection();

    let (grid_g2, meta_g2) = render_state(
        &state,
        ViewportGeom::new(120, 31),
        &tokens,
        ColorTier::TrueColor,
    );
    assert!(!meta_g2.table_regions.is_empty());
    assert_plate_golden(
        "gauge/g2_tree_dossier.plate",
        "gauge/g2_tree_dossier",
        &grid_g2,
        &tokens,
    );
    assert_matrix_clean("gauge/g2_tree_dossier", &state, 31);

    // Armed pidfd signal inside G2 Split Dossier (`x`)
    let (armed, _) = GaugeReducer::reduce(
        state,
        GaugeEvent::Input(InputEvent::Key {
            code: KeyCode::Char('x'),
            mods: Modifiers::NONE,
        }),
    );
    let (grid_armed, _) = render_state(
        &armed,
        ViewportGeom::new(120, 31),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "gauge/g2_signal_armed.plate",
        "gauge/g2_signal_armed",
        &grid_armed,
        &tokens,
    );
    assert_matrix_clean("gauge/g2_signal_armed", &armed, 31);
    assert!(grids_text_differ(&grid_g2, &grid_armed));
}

#[test]
fn gauge_g3_groves_ports_and_summary_match_plates_and_pass_full_audit() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);

    // G3a Groves (with alder-dev & cadence expanded)
    let mut g_state = build_gauge_state(8);
    g_state.view.tab = GaugeTab::Groups;
    g_state
        .ui
        .expanded_groups
        .insert(GroupKey::Grove("alder-dev".into()));
    g_state
        .ui
        .expanded_groups
        .insert(GroupKey::Grove("cadence".into()));
    g_state.ui.pinned_process = None;
    g_state.ui.pinned_group = None;
    g_state.ui.scroll.cursor = 0;
    g_state.sync_selection();

    let (grid_groves, _) = render_state(
        &g_state,
        ViewportGeom::new(120, 31),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "gauge/g3a_groves.plate",
        "gauge/g3a_groves",
        &grid_groves,
        &tokens,
    );
    assert_matrix_clean("gauge/g3a_groves", &g_state, 31);

    // INV-NO-COLOR paired state: expanded vs collapsed grove
    let mut collapsed = g_state.clone();
    collapsed.ui.expanded_groups.clear();
    collapsed.sync_selection();
    let (grid_collapsed, _) = render_state(
        &collapsed,
        ViewportGeom::new(120, 31),
        &tokens,
        ColorTier::NoColor,
    );
    assert!(grids_text_differ(&grid_groves, &grid_collapsed));

    // G3b F6 Listening Ports
    let mut p_state = build_gauge_state(8);
    p_state.view.tab = GaugeTab::Ports;
    p_state.ui.scroll.cursor = 3; // :5432 postgres
    p_state.sync_selection();

    let (grid_ports, _) = render_state(
        &p_state,
        ViewportGeom::new(120, 26),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "gauge/g3b_ports.plate",
        "gauge/g3b_ports",
        &grid_ports,
        &tokens,
    );
    assert_matrix_clean("gauge/g3b_ports", &p_state, 26);

    // G3c gauge --summary 6-line specimen
    let sum_state = build_gauge_state(8);
    let snap = sum_state.curr.as_ref().expect("curr snapshot");
    let grid_sum = render_summary_grid(
        snap,
        &sum_state.computed,
        ViewportGeom::new(106, 8),
        &tokens,
    );
    assert_plate_golden(
        "gauge/g3c_summary.plate",
        "gauge/g3c_summary",
        &grid_sum,
        &tokens,
    );
    let violations = audit_plate_matrix(8, |geom, tok, _tier| {
        let g = render_summary_grid(snap, &sum_state.computed, geom, tok);
        (g, PlateMeta::default())
    });
    assert!(
        violations.is_empty(),
        "FrameAuditor found {} violation(s) on gauge/g3c_summary:\n{:#?}",
        violations.len(),
        violations.iter().take(6).collect::<Vec<_>>()
    );
}

fn gauge_step(state: &mut GaugeState, ev: InputEvent) -> Vec<GaugeEffect> {
    let (mut next, effects) = GaugeReducer::reduce(state.clone(), GaugeEvent::Input(ev));
    // Mirror the edge loop: every painted frame reports its table geometry back.
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    let geom = ViewportGeom::new(120, next.viewport_rows);
    let mut grid = CellGrid::new(geom.cols, geom.rows);
    let meta = render_alt_screen_with_meta(&next, geom, &tokens, &mut grid);
    if let Some(layout) = meta.table_layout {
        (next, _) = GaugeReducer::reduce(next, GaugeEvent::TableLayout(layout));
    }
    *state = next;
    effects
}

fn gauge_keys(state: &mut GaugeState, keys: &str) -> Vec<GaugeEffect> {
    let mut last = Vec::new();
    for c in keys.chars() {
        let key = if c == '\u{1b}' {
            KeyCode::Escape
        } else {
            KeyCode::Char(c)
        };
        last = gauge_step(
            state,
            InputEvent::Key {
                code: key,
                mods: Modifiers::NONE,
            },
        );
    }
    last
}

/// RFC-0014 §6: counts, `gg`/`G`, `H`/`M`/`L`, `zz`, `y`/`Y`, and mouse selection in `gauge`.
#[test]
fn gauge_list_motions_yanks_and_mouse_selection() {
    let mut state = build_gauge_state(8);
    let template = state
        .curr
        .as_ref()
        .and_then(|c| c.tasks.processes.first())
        .cloned()
        .expect("template process");
    if let Some(ref mut curr) = state.curr {
        curr.tasks.processes = (0..80)
            .map(|i| ProcessRecord {
                id: ProcessRef::new(ValidPid::clamped(1000 + i), StartTicks(1)),
                ppid: None,
                command: format!("worker --index {i}"),
                ..template.clone()
            })
            .collect();
    }
    let resize = InputEvent::Resize {
        cols: 120,
        rows: 31,
    };
    gauge_step(&mut state, resize);
    let layout = state.ui.nav.layout.expect("painted layout");
    let height = usize::from(layout.rows);
    let at = |s: &GaugeState| (s.ui.scroll.cursor, s.ui.scroll.offset);

    gauge_keys(&mut state, "gg12j");
    assert_eq!(state.ui.scroll.cursor, 12);
    gauge_keys(&mut state, "G");
    // The last row is really on screen, below the tall broadsheet horizon.
    assert_eq!(at(&state), (79, 80 - height));
    gauge_keys(&mut state, "40G");
    assert_eq!(state.ui.scroll.cursor, 39);
    gauge_keys(&mut state, "zz");
    assert_eq!(state.ui.scroll.offset, 39 - height / 2);
    let top = state.ui.scroll.offset;
    gauge_keys(&mut state, "L");
    assert_eq!(at(&state), (top + height - 1, top));
    gauge_keys(&mut state, "2H");
    assert_eq!(at(&state), (top + 1, top));
    gauge_keys(&mut state, "M");
    assert_eq!(at(&state), (top + (height - 1) / 2, top));
    // Esc drops a pending count before anything else; sort chords replace `M`.
    gauge_keys(&mut state, "5\u{1b}j");
    assert_eq!(state.ui.scroll.cursor, top + (height - 1) / 2 + 1);

    let pid = state.ui.pinned_process.expect("pinned").pid.as_u32();
    let yanked = |text: &str| vec![GaugeEffect::YankOsc52(osc52_sequence(text))];
    assert_eq!(gauge_keys(&mut state, "y"), yanked(&pid.to_string()));
    let command = format!("worker --index {}", pid - 1000);
    assert_eq!(gauge_keys(&mut state, "Y"), yanked(&command));
    assert_eq!(state.ui.nav.toast, Some(format!("copied {command}")));

    let mouse = |kind, col, row| InputEvent::Mouse {
        kind,
        col,
        row,
        mods: Modifiers::NONE,
    };
    let offset = state.ui.scroll.offset;
    gauge_step(&mut state, mouse(MouseKind::LeftDown, 9, layout.top + 3));
    let clicked = gauge_step(&mut state, mouse(MouseKind::LeftUp, 9, layout.top + 3));
    assert!(clicked.is_empty());
    assert_eq!(at(&state), (offset + 3, offset));
    gauge_step(&mut state, mouse(MouseKind::LeftDown, 2, layout.top));
    gauge_step(&mut state, mouse(MouseKind::LeftDrag, 30, layout.top + 1));
    assert_matrix_clean("gauge/drag", &state, 31);
    let dropped = gauge_step(&mut state, mouse(MouseKind::LeftUp, 30, layout.top + 1));
    assert!(matches!(
        dropped.as_slice(),
        [GaugeEffect::CopyScreenSelection(sel)] if sel.has_span()
    ));
    assert!(state.ui.nav.drag.is_none());

    // The help card lists every bound key in full.
    gauge_keys(&mut state, "?");
    assert_matrix_clean("gauge/help", &state, 31);
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    let geom = ViewportGeom::new(120, 31);
    let (grid, _) = render_state(&state, geom, &tokens, ColorTier::TrueColor);
    let shown = (0..31u16)
        .flat_map(|r| (0..120u16).map(move |c| (c, r)))
        .filter_map(|(c, r)| grid.get(c, r).map(|cell| grid.cell_str(cell)))
        .collect::<String>();
    for (key, _) in collet_proc::GAUGE_KEYMAP.help_entries() {
        assert!(shown.contains(key), "help card must show {key}: {shown}");
    }
    gauge_keys(&mut state, "?");

    gauge_keys(&mut state, "F");
    let group = state.ui.pinned_group.clone().expect("group header");
    assert_eq!(gauge_keys(&mut state, "y"), yanked(&group.display_name()));
    let cgroup = gauge_keys(&mut state, "Y");
    assert!(matches!(cgroup.as_slice(), [GaugeEffect::YankOsc52(_)]));
}

fn grid_rows(state: &GaugeState, geom: ViewportGeom) -> Vec<String> {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    let (grid, _) = render_state(state, geom, &tokens, ColorTier::TrueColor);
    (0..geom.rows)
        .map(|r| {
            (0..geom.cols)
                .filter_map(|c| grid.get(c, r).map(|cell| grid.cell_str(cell)))
                .collect()
        })
        .collect()
}

fn plain_key(state: &mut GaugeState, code: KeyCode) -> Vec<GaugeEffect> {
    let mods = Modifiers::NONE;
    gauge_step(state, InputEvent::Key { code, mods })
}

/// RFC-0009 §4.4: view keys open, `Tab` steps, `Esc` returns to Procs last, and tabs click.
#[test]
fn gauge_views_open_by_key_tab_and_click_and_esc_returns_to_procs() {
    let mut state = build_gauge_state(32);
    let (cols, rows) = (120, 30);
    gauge_step(&mut state, InputEvent::Resize { cols, rows });

    let by_key = [
        (KeyCode::Char('t'), GaugeTab::Tree),
        (KeyCode::Char('o'), GaugeTab::Ports),
        (KeyCode::Char('F'), GaugeTab::Groups),
        (KeyCode::Char('p'), GaugeTab::Flat),
        (KeyCode::F(5), GaugeTab::Tree),
        (KeyCode::F(6), GaugeTab::Ports),
    ];
    for (key, tab) in by_key {
        plain_key(&mut state, key);
        assert_eq!(state.view.tab, tab, "{key:?} opens its view");
        plain_key(&mut state, key);
        assert_eq!(state.view.tab, tab, "{key:?} never closes its view");
    }

    // Esc closes the inner layers first, then leaves the view, then does nothing.
    plain_key(&mut state, KeyCode::Char('t'));
    plain_key(&mut state, KeyCode::Enter);
    assert!(state.ui.inspector_open);
    let geom = ViewportGeom::new(cols, rows);
    assert!(grid_rows(&state, geom)[29].contains("Esc  close dossier"));
    plain_key(&mut state, KeyCode::Escape);
    assert!(!state.ui.inspector_open && state.view.tab == GaugeTab::Tree);
    assert!(grid_rows(&state, geom)[29].contains("Esc  back to Procs"));
    for _ in 0..2 {
        assert!(plain_key(&mut state, KeyCode::Escape).is_empty());
        assert_eq!(state.view.tab, GaugeTab::Flat);
    }

    for step in 1..=4 {
        plain_key(&mut state, KeyCode::Tab);
        assert_eq!(state.view.tab, GaugeTab::ALL[step % 4]);
    }
    for step in (0..4).rev() {
        plain_key(&mut state, KeyCode::BackTab);
        assert_eq!(state.view.tab, GaugeTab::ALL[step]);
    }

    let layout = state.ui.nav.layout.expect("painted layout");
    for (tab, (start, end)) in GaugeTab::ALL.into_iter().zip(layout.tabs).rev() {
        for kind in [MouseKind::LeftDown, MouseKind::LeftUp] {
            let (col, row, mods) = ((start + end) / 2, 0, Modifiers::NONE);
            let ev = InputEvent::Mouse {
                kind,
                col,
                row,
                mods,
            };
            gauge_step(&mut state, ev);
        }
        assert_eq!(state.view.tab, tab);
    }
}

#[test]
fn gauge_tabs_stay_down_to_48_columns_and_name_their_keys() {
    let state = build_gauge_state(8);
    for cols in 48..=200 {
        let head = grid_rows(&state, ViewportGeom::new(cols, 30)).remove(0);
        for tab in ["p Procs", "t Tree", "F Groves", "o Ports"] {
            assert!(head.contains(tab), "{cols} columns: {head}");
        }
    }
    let head = grid_rows(&state, ViewportGeom::new(34, 20)).remove(0);
    assert!(head.contains("p Procs") && head.contains(" t "), "{head}");
}

#[test]
fn gauge_core_band_toggles_and_no_core_is_left_out() {
    let mut state = build_gauge_state(32);
    let (cols, rows) = (120, 30);
    gauge_step(&mut state, InputEvent::Resize { cols, rows });
    let text = |s: &GaugeState, c, r| grid_rows(s, ViewportGeom::new(c, r)).join("\n");
    assert!(text(&state, 120, 30).contains("C hides"));
    gauge_keys(&mut state, "C");
    assert!(text(&state, 120, 30).contains("C opens"));
    gauge_keys(&mut state, "C");
    assert!(text(&state, 120, 30).contains("C hides"));
    gauge_keys(&mut state, "oC");
    let toast = state
        .ui
        .nav
        .toast
        .clone()
        .expect("explains why nothing opened");
    assert!(toast.contains("Procs and Tree"), "{toast}");

    // One busy core must be named wherever it sits, in every layout.
    for busy in 0..32usize {
        let mut st = build_gauge_state(32);
        for (i, core) in st.computed.per_core_bps.iter_mut().enumerate() {
            *core = Some(UnitBps::clamped(if i == busy { 9_700 } else { 100 }));
        }
        for (cols, rows, band) in [
            (120, 30, None),
            (120, 28, None),
            (180, 40, None),
            (80, 24, None),
            (80, 24, Some(true)),
            (48, 16, None),
        ] {
            st.view.core_band = band;
            let shown = text(&st, cols, rows);
            let named = shown.contains(&format!("c{busy:02} 97%"));
            let numbered = shown.contains("busy%") && shown.contains(" 97 ");
            assert!(named || numbered, "core {busy} at {cols}x{rows}:\n{shown}");
        }
    }
}

#[test]
fn gauge_follows_the_top_row_until_a_row_is_chosen() {
    let (prev, curr) = build_snapshot_pair(4);
    let snap = |state, s: &SystemSnapshot| {
        GaugeReducer::reduce(state, GaugeEvent::Snapshot(Box::new(s.clone()))).0
    };
    let state = GaugeState::new(100, None, ViewConfig::default());
    let mut state = snap(state, &prev);
    let first = state.ui.pinned_process;
    state = snap(state, &curr);
    assert_eq!(state.ui.scroll.cursor, 0);
    assert_ne!(state.ui.pinned_process, first, "rates re-sorted the list");

    gauge_keys(&mut state, "j");
    let chosen = state.ui.pinned_process;
    state = snap(state, &prev);
    assert_eq!(state.ui.pinned_process, chosen);
}

#[test]
fn gauge_shows_what_can_follow_a_prefix_and_full_process_ids() {
    let mut state = build_gauge_state(8);
    if let Some(p) = state
        .curr
        .as_mut()
        .and_then(|c| c.tasks.processes.first_mut())
    {
        p.id = ProcessRef::new(ValidPid::clamped(4_194_303), StartTicks(1));
    }
    let (cols, rows) = (120, 40);
    gauge_step(&mut state, InputEvent::Resize { cols, rows });
    let geom = ViewportGeom::new(cols, rows);
    assert!(grid_rows(&state, geom).join("\n").contains("4194303"));

    gauge_keys(&mut state, "s");
    assert_matrix_clean("gauge/next-keys", &state, 30);
    let shown = grid_rows(&state, geom).join("\n");
    for label in [
        "by CPU",
        "by memory",
        "by disk I/O",
        "by CPU time",
        "Esc cancels",
    ] {
        assert!(shown.contains(label), "{label} missing:\n{shown}");
    }
    gauge_keys(&mut state, "\u{1b}");
    assert!(!grid_rows(&state, geom).join("\n").contains("Esc cancels"));
}
