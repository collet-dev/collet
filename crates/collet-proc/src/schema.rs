//! Schema-locked `#[tauten::persisted]` wire contracts (`TAU-P001`) for `gauge --json`,
//! `gauge --jsonl`, and `gauge --summary --json` (RFC-0002 §4).
//!
//! Zero IEEE-754 floats on the wire; all ratios use integer basis points (`_bps`) and
//! fixed-point scaled integers (`loadavg_x100`). Every struct obeys `max_struct_fields <= 12`.

use std::collections::BTreeMap;

use collet_schema::{JsonEnvelope, Millis, ToolName};
use serde::{Deserialize, Serialize};

use crate::attribute::{GroupKey, GroupRollup, GroveHint};
use crate::net::BoundPortRow;
use crate::rates::{ProcessRates, TriSegmentBps, group_rates};
use crate::types::{
    CgroupPath, CgroupStats, CoreCount, DiskIoTotals, LoadAvg, MemInfo, ProcStatSample,
    ProcessRecord, ProcessRef, PsiReading, PsiResource, SmapsRollup, TaskState, UnitBps, ZramStats,
};

/// Wire kind discriminator for full process + machine snapshots (`gauge --json` / `gauge --jsonl`).
pub const KIND_SNAPSHOT_V1: &str = "gauge.snapshot.v1";
/// Wire kind discriminator for compact one-shot summaries (`gauge --summary --json`).
pub const KIND_SUMMARY_V1: &str = "gauge.summary.v1";

/// Host identity and kernel metadata captured by `bins/gauge`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostInfo {
    pub hostname: String,
    pub kernel_release: String,
    pub arch: String,
    pub uptime_ms: u64,
    pub logical_cpus: u32,
    pub active_grove: Option<String>,
}

/// Local mounted filesystem usage from `statvfs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountUsage {
    pub mount_point: String,
    pub fs_type: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub used_bps: UnitBps,
}

/// Lazy single-PID detail read only when the Process Inspector drawer is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectorDetail {
    pub id: ProcessRef,
    pub smaps: Option<SmapsRollup>,
    pub open_fds: Option<u32>,
    pub cwd: Option<String>,
    pub cpuset_effective: Option<String>,
}

/// Complete immutable machine + process snapshot handed from `bins/gauge` to `collet-proc`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemSnapshot {
    pub captured_at_unix_ms: u64,
    pub sample_window_us: u64,
    pub scan_duration_us: u64,
    pub host: HostInfo,
    pub stat: ProcStatSample,
    pub loadavg: LoadAvg,
    pub mem: MemInfo,
    pub zram: Option<ZramStats>,
    pub disk_io: Option<DiskIoTotals>,
    pub psi: PsiReading,
    pub mounts: Vec<MountUsage>,
    pub tasks: SnapshotTasks,
}

/// Process list, grove hints, cgroup stats, and optional listening ports bundled inside [`SystemSnapshot`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnapshotTasks {
    pub processes: Vec<ProcessRecord>,
    pub grove_hints: Vec<GroveHint>,
    pub cgroup_stats: BTreeMap<CgroupPath, CgroupStats>,
    pub freq_mhz: Option<u32>,
    pub temp_mdeg_c: Option<i32>,
    pub ports: Vec<BoundPortRow>,
}

/// Derived differential rates and attributions computed purely from `(prev, curr)` snapshots.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComputedFrame {
    pub sample_window_ms: u64,
    pub cpu_total_bps: Option<UnitBps>,
    pub cpu_tri: Option<TriSegmentBps>,
    pub per_core_bps: Vec<Option<UnitBps>>,
    pub disk_read_bps_sec: Option<u64>,
    pub disk_write_bps_sec: Option<u64>,
    pub proc_rates: BTreeMap<ProcessRef, ProcessRates>,
    pub groups: Vec<GroupRollup>,
    pub group_rates_map: BTreeMap<GroupKey, ProcessRates>,
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GaugeSnapshotV1 {
    pub sample_window_ms: u64,
    pub host: HostWireV1,
    pub cpu: MachineCpuWireV1,
    pub memory: MemoryWireV1,
    pub disk_io: Option<DiskIoWireV1>,
    pub psi: Option<PsiWireV1>,
    pub groups: Vec<GroupRollupWireV1>,
    pub processes: Vec<ProcessWireV1>,
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GaugeSummaryV1 {
    pub sample_window_ms: u64,
    pub host: HostWireV1,
    pub cpu: MachineCpuWireV1,
    pub memory: MemoryWireV1,
    pub filesystems: Vec<MountUsageWireV1>,
    pub psi: Option<PsiWireV1>,
    pub groups: Vec<GroupRollupWireV1>,
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostWireV1 {
    pub hostname: String,
    pub kernel_release: String,
    pub arch: String,
    pub uptime_ms: u64,
    pub logical_cpus: u32,
    pub active_grove: Option<String>,
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineCpuWireV1 {
    pub total_bps: Option<u64>,
    pub user_bps: Option<u64>,
    pub sys_bps: Option<u64>,
    pub iowait_bps: Option<u64>,
    pub per_core_bps: Vec<Option<u64>>,
    pub freq_mhz: Option<u32>,
    pub temp_mdeg_c: Option<i32>,
    pub loadavg_x100: [u64; 3],
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryWireV1 {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub used_kib: u64,
    pub used_bps: u64,
    pub cache_bytes: u64,
    pub swap_total_bytes: Option<u64>,
    pub swap_used_bytes: Option<u64>,
    pub zram_stored_bytes: Option<u64>,
    pub zram_compressed_bytes: Option<u64>,
}

#[tauten::persisted]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskIoWireV1 {
    pub read_bytes_total: u64,
    pub write_bytes_total: u64,
    pub read_bytes_per_sec: Option<u64>,
    pub write_bytes_per_sec: Option<u64>,
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MountUsageWireV1 {
    pub mount_point: String,
    pub fs_type: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub used_bps: u64,
}

#[tauten::persisted]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PsiResourceWireV1 {
    pub some_avg10_bps: u64,
    pub some_avg60_bps: u64,
    pub full_avg10_bps: Option<u64>,
    pub some_total_ms: u64,
}

#[tauten::persisted]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PsiWireV1 {
    pub cpu: Option<PsiResourceWireV1>,
    pub memory: Option<PsiResourceWireV1>,
    pub io: Option<PsiResourceWireV1>,
}

#[tauten::persisted]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupKindWireV1 {
    Grove,
    Container,
    App,
    Unit,
    Host,
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupRollupWireV1 {
    pub kind: GroupKindWireV1,
    pub name: String,
    pub cgroup_path: String,
    pub process_count: u32,
    pub cpu_bps: Option<u64>,
    pub rss_bytes: u64,
    pub rss_kib: u64,
    pub io_read_bytes_per_sec: Option<u64>,
    pub io_write_bytes_per_sec: Option<u64>,
    pub cgroup_memory_current_bytes: Option<u64>,
    pub cgroup_memory_max_bytes: Option<u64>,
}

#[tauten::persisted]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStateWireV1 {
    Running,
    Sleeping,
    DiskSleep,
    Stopped,
    TracingStop,
    Zombie,
    Idle,
    Other,
}

#[tauten::persisted]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessMetricsWireV1 {
    pub cpu_bps: Option<u64>,
    pub cpu_time_ms: u64,
    pub rss_bytes: u64,
    pub rss_kib: u64,
    pub shared_bytes: u64,
    pub swap_bytes: Option<u64>,
    pub io_read_bytes_per_sec: Option<u64>,
    pub io_write_bytes_per_sec: Option<u64>,
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessWireV1 {
    pub pid: u32,
    pub start_ticks: u64,
    pub ppid: Option<u32>,
    pub pgid: u32,
    pub uid: u32,
    pub user: String,
    pub state: TaskStateWireV1,
    pub threads: u32,
    pub group_kind: GroupKindWireV1,
    pub group_name: String,
    pub metrics: ProcessMetricsWireV1,
    pub command: String,
}

pub(crate) fn project_host(h: &HostInfo) -> HostWireV1 {
    HostWireV1 {
        hostname: h.hostname.clone(),
        kernel_release: h.kernel_release.clone(),
        arch: h.arch.clone(),
        uptime_ms: h.uptime_ms,
        logical_cpus: CoreCount::clamped(h.logical_cpus).as_u32(),
        active_grove: h.active_grove.clone(),
    }
}

fn project_cpu(snap: &SystemSnapshot, computed: &ComputedFrame) -> MachineCpuWireV1 {
    MachineCpuWireV1 {
        total_bps: computed.cpu_total_bps.map(UnitBps::as_u64),
        user_bps: computed.cpu_tri.map(|t| t.user.as_u64()),
        sys_bps: computed.cpu_tri.map(|t| t.sys.as_u64()),
        iowait_bps: computed.cpu_tri.map(|t| t.iowait.as_u64()),
        per_core_bps: computed
            .per_core_bps
            .iter()
            .map(|c| c.map(UnitBps::as_u64))
            .collect(),
        freq_mhz: snap.tasks.freq_mhz,
        temp_mdeg_c: snap.tasks.temp_mdeg_c,
        loadavg_x100: [
            snap.loadavg.one_x100,
            snap.loadavg.five_x100,
            snap.loadavg.fifteen_x100,
        ],
    }
}

fn project_memory(snap: &SystemSnapshot) -> MemoryWireV1 {
    let used_bps = crate::rates::ratio_bps(snap.mem.used_bytes, snap.mem.total_bytes).as_u64();
    MemoryWireV1 {
        total_bytes: snap.mem.total_bytes,
        available_bytes: snap.mem.available_bytes,
        used_bytes: snap.mem.used_bytes,
        used_kib: snap.mem.used_bytes / 1024,
        used_bps,
        cache_bytes: snap.mem.cache_bytes,
        swap_total_bytes: snap.mem.swap_total_bytes,
        swap_used_bytes: snap.mem.swap_used_bytes,
        zram_stored_bytes: snap.zram.map(|z| z.orig_data_bytes),
        zram_compressed_bytes: snap.zram.map(|z| z.compr_data_bytes),
    }
}

fn project_psi_res(r: PsiResource) -> PsiResourceWireV1 {
    PsiResourceWireV1 {
        some_avg10_bps: r.some.avg10_bps.as_u64(),
        some_avg60_bps: r.some.avg60_bps.as_u64(),
        full_avg10_bps: r.full.map(|f| f.avg10_bps.as_u64()),
        some_total_ms: r.some.total_us / 1000,
    }
}

fn project_psi(psi: PsiReading) -> Option<PsiWireV1> {
    if psi.is_unsupported() {
        return None;
    }
    Some(PsiWireV1 {
        cpu: psi.cpu.map(project_psi_res),
        memory: psi.memory.map(project_psi_res),
        io: psi.io.map(project_psi_res),
    })
}

pub(crate) fn project_group_kind(key: &GroupKey) -> GroupKindWireV1 {
    match key {
        GroupKey::Grove(_) => GroupKindWireV1::Grove,
        GroupKey::Container { .. } => GroupKindWireV1::Container,
        GroupKey::App(_) => GroupKindWireV1::App,
        GroupKey::Unit(_) => GroupKindWireV1::Unit,
        GroupKey::Host => GroupKindWireV1::Host,
    }
}

pub(crate) fn project_task_state(state: TaskState) -> TaskStateWireV1 {
    match state {
        TaskState::Running => TaskStateWireV1::Running,
        TaskState::Sleeping => TaskStateWireV1::Sleeping,
        TaskState::DiskSleep => TaskStateWireV1::DiskSleep,
        TaskState::Stopped => TaskStateWireV1::Stopped,
        TaskState::TracingStop => TaskStateWireV1::TracingStop,
        TaskState::Zombie => TaskStateWireV1::Zombie,
        TaskState::Idle => TaskStateWireV1::Idle,
        TaskState::Other => TaskStateWireV1::Other,
    }
}

fn project_groups(snap: &SystemSnapshot, computed: &ComputedFrame) -> Vec<GroupRollupWireV1> {
    let mut out: Vec<GroupRollupWireV1> = computed
        .groups
        .iter()
        .map(|g| {
            let gr = computed
                .group_rates_map
                .get(&g.key)
                .copied()
                .unwrap_or_else(|| group_rates(&g.members, &computed.proc_rates));
            let cg = snap.tasks.cgroup_stats.get(&g.cgroup_path);
            GroupRollupWireV1 {
                kind: project_group_kind(&g.key),
                name: g.key.display_name(),
                cgroup_path: g.cgroup_path.as_str().to_string(),
                process_count: u32::try_from(g.members.len()).unwrap_or(u32::MAX),
                cpu_bps: gr.cpu_bps,
                rss_bytes: g.rss_sum,
                rss_kib: g.rss_sum / 1024,
                io_read_bytes_per_sec: gr.io_read_bytes_per_sec,
                io_write_bytes_per_sec: gr.io_write_bytes_per_sec,
                cgroup_memory_current_bytes: cg.and_then(|c| c.memory_current_bytes),
                cgroup_memory_max_bytes: cg.and_then(|c| c.memory_max_bytes),
            }
        })
        .collect();
    out.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| b.rss_bytes.cmp(&a.rss_bytes))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

fn project_processes(
    snap: &SystemSnapshot,
    computed: &ComputedFrame,
    user_hz: u64,
) -> Vec<ProcessWireV1> {
    let hz = user_hz.max(1);
    let mut out: Vec<ProcessWireV1> = snap
        .tasks
        .processes
        .iter()
        .map(|p| {
            let gk = crate::attribute::assign_group(&p.cgroup, &snap.tasks.grove_hints);
            let pr = computed.proc_rates.get(&p.id).copied().unwrap_or_default();
            let cpu_time_ms = ((p.timing.cpu_ticks as u128) * 1000u128 / (hz as u128)) as u64;
            ProcessWireV1 {
                pid: p.id.pid.as_u32(),
                start_ticks: p.id.start_ticks.as_u64(),
                ppid: p.ppid.map(|v| v.as_u32()),
                pgid: p.pgid,
                uid: p.uid,
                user: p.user.clone(),
                state: project_task_state(p.state),
                threads: p.timing.threads,
                group_kind: project_group_kind(&gk),
                group_name: gk.display_name(),
                metrics: ProcessMetricsWireV1 {
                    cpu_bps: pr.cpu_bps,
                    cpu_time_ms,
                    rss_bytes: p.mem.rss_bytes,
                    rss_kib: p.mem.rss_bytes / 1024,
                    shared_bytes: p.mem.shared_bytes,
                    swap_bytes: p.mem.swap_bytes,
                    io_read_bytes_per_sec: pr.io_read_bytes_per_sec,
                    io_write_bytes_per_sec: pr.io_write_bytes_per_sec,
                },
                command: p.command.clone(),
            }
        })
        .collect();
    out.sort_by(|a, b| {
        a.pid
            .cmp(&b.pid)
            .then_with(|| a.start_ticks.cmp(&b.start_ticks))
    });
    out
}

/// Build the canonical `gauge.snapshot.v1` JSON envelope from a snapshot and computed frame.
#[must_use]
pub fn build_snapshot_envelope(
    snap: &SystemSnapshot,
    computed: &ComputedFrame,
    user_hz: u64,
) -> JsonEnvelope<GaugeSnapshotV1> {
    let disk_io = snap.disk_io.map(|d| DiskIoWireV1 {
        read_bytes_total: d.read_bytes,
        write_bytes_total: d.write_bytes,
        read_bytes_per_sec: computed.disk_read_bps_sec,
        write_bytes_per_sec: computed.disk_write_bps_sec,
    });
    let payload = GaugeSnapshotV1 {
        sample_window_ms: computed.sample_window_ms,
        host: project_host(&snap.host),
        cpu: project_cpu(snap, computed),
        memory: project_memory(snap),
        disk_io,
        psi: project_psi(snap.psi),
        groups: project_groups(snap, computed),
        processes: project_processes(snap, computed, user_hz),
    };
    JsonEnvelope::v1(
        ToolName::Gauge,
        KIND_SNAPSHOT_V1,
        Millis::new(snap.captured_at_unix_ms),
        payload,
    )
}

/// Build the canonical `gauge.summary.v1` JSON envelope from a snapshot and computed frame.
#[must_use]
pub fn build_summary_envelope(
    snap: &SystemSnapshot,
    computed: &ComputedFrame,
) -> JsonEnvelope<GaugeSummaryV1> {
    let mut filesystems: Vec<MountUsageWireV1> = snap
        .mounts
        .iter()
        .map(|m| MountUsageWireV1 {
            mount_point: m.mount_point.clone(),
            fs_type: m.fs_type.clone(),
            total_bytes: m.total_bytes,
            used_bytes: m.used_bytes,
            available_bytes: m.available_bytes,
            used_bps: m.used_bps.as_u64(),
        })
        .collect();
    filesystems.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    let payload = GaugeSummaryV1 {
        sample_window_ms: computed.sample_window_ms,
        host: project_host(&snap.host),
        cpu: project_cpu(snap, computed),
        memory: project_memory(snap),
        filesystems,
        psi: project_psi(snap.psi),
        groups: project_groups(snap, computed),
    };
    JsonEnvelope::v1(
        ToolName::Gauge,
        KIND_SUMMARY_V1,
        Millis::new(snap.captured_at_unix_ms),
        payload,
    )
}
