//! Pure domain crate for `gauge` (RFC-0002, Milestone M1).
//!
//! Locked at `effects = []` and `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

pub mod attribute;
pub mod keymap;
pub mod nav;
pub mod net;
pub mod parse;
pub mod parse_sys;
pub mod rates;
pub mod schema;
pub mod schema_ports;
pub mod signal;
pub mod state;
mod state_keys;
mod state_project;
pub mod tree;
pub mod types;
pub mod view;
mod view_chrome;
mod view_core_band;
mod view_dossier;
mod view_dossier_bottom;
mod view_horizon;
mod view_horizon_compact;
mod view_horizon_cpu;
mod view_horizon_eq;
mod view_horizon_groves;
mod view_horizon_wide;
pub mod view_summary;
mod view_summary_grid;
mod view_table;
mod view_table_aux;

pub use attribute::{
    AttrProc, ContainerRuntime, GroupKey, GroupRollup, GroveHint, assign_group,
    attribute_attr_procs, attribute_snapshot, best_hint, classify_cgroup_fallback,
    container_scope_prefix, unescape_systemd_name,
};
pub use keymap::{GAUGE_KEYMAP, gauge_mode_for};
pub use nav::{CoreBandState, ListNav, TableLayout};
pub use net::{
    BoundPortRow, RawKernelSocket, SocketProto, SocketState, join_listening_sockets,
    parse_socket_inode_link,
};
pub use rates::{
    ProcTickEntry, ProcessRates, TriSegmentBps, byte_rate_per_sec, cpu_unit_bps, group_rates,
    irix_to_solaris_bps, proc_cpu_bps, process_rates, process_tick_rates_sorted, ratio_bps,
    tri_segment_bps,
};
pub use schema::{
    ComputedFrame, DiskIoWireV1, GaugeSnapshotV1, GaugeSummaryV1, GroupKindWireV1,
    GroupRollupWireV1, HostInfo, HostWireV1, InspectorDetail, KIND_SNAPSHOT_V1, KIND_SUMMARY_V1,
    MachineCpuWireV1, MemoryWireV1, MountUsage, MountUsageWireV1, ProcessMetricsWireV1,
    ProcessWireV1, PsiResourceWireV1, PsiWireV1, SnapshotTasks, SystemSnapshot, TaskStateWireV1,
    build_snapshot_envelope, build_summary_envelope,
};
pub use schema_ports::{
    BoundPortJsonlV1, BoundPortWireV1, GaugePortsV1, GaugeSignalV1, KIND_PORT_RECORD_V1,
    KIND_PORTS_V1, KIND_PROC_RECORD_V1, KIND_SIGNAL_V1, ProcessJsonlV1, SignalResultItemV1,
    SignalTargetWireV1, SocketProtoWireV1, build_ports_envelope, build_ports_jsonl_records,
    build_procs_jsonl_records, build_signal_envelope, format_ports_plain,
};
pub use signal::{
    SignalBarMode, SignalBarState, SignalDecision, SignalKind, SignalOutcome, SignalScope,
    validate_cgroup_kill, verify_signal_target,
};
pub use state::{
    GaugeEffect, GaugeEvent, GaugeReducer, GaugeState, GaugeTab, HISTORY_CAP, HistoryState,
    SortColumn, UiState, ViewConfig, VisibleRow, compute_frame,
};
pub use tree::{ForestEdge, TreeNode, TreeRow, build_forest, flatten_forest};
pub use types::{
    CgroupPath, CgroupStats, CoreCount, CoreTicks, DiskIoTotals, LoadAvg, MemInfo, ParseError,
    PositiveMicros, ProcStatSample, ProcessRecord, ProcessRef, PsiLine, PsiReading, PsiResource,
    SmapsRollup, StartTicks, TaskIo, TaskMemory, TaskStat, TaskState, TaskStatm, TaskStatus,
    TaskTiming, UnitBps, ValidPid, ZramStats,
};
pub use view::{
    GaugeFrameMeta, GaugeHankoSpan, GaugeTableRegion, GaugeView, render_alt_screen,
    render_alt_screen_with_meta,
};
pub use view_summary::{
    format_bps_1dp, format_bytes_compact, format_bytes_iec, format_summary, format_uptime,
    format_x100,
};
pub use view_summary_grid::render_summary_grid;

/// Crate version marker for workspace harness verification.
#[must_use]
pub const fn domain_name() -> &'static str {
    "collet-proc"
}
