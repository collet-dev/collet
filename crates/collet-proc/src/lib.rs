//! Pure domain crate for `gauge` (RFC-0002, Milestone M1).
//!
//! Locked at `effects = []` and `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

pub mod attribute;
pub mod net;
pub mod parse;
pub mod parse_sys;
pub mod rates;
pub mod signal;
pub mod tree;
pub mod types;

pub use attribute::{
    AttrProc, ContainerRuntime, GroupKey, GroupRollup, GroveHint, assign_group,
    attribute_attr_procs, attribute_snapshot, best_hint, classify_cgroup_fallback,
    container_scope_prefix, unescape_systemd_name,
};
pub use net::{BoundPortRow, RawKernelSocket, SocketProto, SocketState, join_listening_sockets};
pub use rates::{
    ProcTickEntry, ProcessRates, TriSegmentBps, byte_rate_per_sec, cpu_unit_bps, group_rates,
    irix_to_solaris_bps, proc_cpu_bps, process_rates, process_tick_rates_sorted, ratio_bps,
    tri_segment_bps,
};
pub use signal::{
    SignalBarMode, SignalBarState, SignalDecision, SignalKind, SignalOutcome, SignalScope,
    validate_cgroup_kill, verify_signal_target,
};
pub use tree::{ForestEdge, TreeNode, TreeRow, build_forest, flatten_forest};
pub use types::{
    CgroupPath, CgroupStats, CoreCount, CoreTicks, DiskIoTotals, LoadAvg, MemInfo, ParseError,
    PositiveMicros, ProcStatSample, ProcessRecord, ProcessRef, PsiLine, PsiReading, PsiResource,
    SmapsRollup, StartTicks, TaskIo, TaskMemory, TaskStat, TaskState, TaskStatm, TaskStatus,
    TaskTiming, UnitBps, ValidPid, ZramStats,
};

/// Crate version marker for workspace harness verification.
#[must_use]
pub const fn domain_name() -> &'static str {
    "collet-proc"
}
