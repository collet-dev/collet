//! Pure domain crate for `gauge` (RFC-0002, Milestone M1).
//!
//! Locked at `effects = []` and `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

pub mod net;
pub mod parse;
pub mod parse_sys;
pub mod types;

pub use net::{BoundPortRow, RawKernelSocket, SocketProto, SocketState, join_listening_sockets};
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
