//! Core identity, absence-discipline, and Sovel-refined quantity types for `collet-proc`
//! (RFC-0002 §2.1, §7.1).

use serde::{Deserialize, Serialize};

/// Bounded basis points (`0..=10_000`, where `10_000 == 100.00%`).
#[tauten::refined(value <= 10_000, serde)]
#[tauten::persisted]
pub struct UnitBps(u64);

impl UnitBps {
    /// `0.00%` (`0` bps).
    pub const ZERO: Self = Self::lit::<0>();
    /// `100.00%` (`10_000` bps).
    pub const FULL: Self = Self::lit::<10_000>();

    /// Clamp any raw `u64` into `0..=10_000`.
    #[must_use]
    pub const fn clamped(raw: u64) -> Self {
        let bounded = if raw > 10_000 { 10_000 } else { raw };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::FULL,
        }
    }

    /// Return underlying basis points (`0..=10_000`).
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

/// Valid logical CPU core count (`1..=65_536`).
#[tauten::refined(value >= 1 && value <= 65_536, serde)]
#[tauten::persisted]
pub struct CoreCount(u32);

impl CoreCount {
    /// Single logical CPU core.
    pub const ONE: Self = Self::lit::<1>();
    /// Maximum supported logical CPU cores (`65_536`).
    pub const MAX: Self = Self::lit::<65_536>();

    /// Clamp any raw `u32` into `1..=65_536`.
    #[must_use]
    pub const fn clamped(raw: u32) -> Self {
        let bounded = if raw < 1 {
            1
        } else if raw > 65_536 {
            65_536
        } else {
            raw
        };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::ONE,
        }
    }

    /// Return underlying core count as `u32`.
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self.0
    }

    /// Return underlying core count as `u64`.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0 as u64
    }
}

/// Strictly positive elapsed sample duration in microseconds (`>= 1`).
#[tauten::refined(value >= 1, serde)]
#[tauten::persisted]
pub struct PositiveMicros(u64);

impl PositiveMicros {
    /// Minimum non-zero sample window (`1 µs`).
    pub const ONE: Self = Self::lit::<1>();

    /// Clamp any raw `u64` to at least `1 µs`.
    #[must_use]
    pub const fn clamped(raw: u64) -> Self {
        let bounded = if raw < 1 { 1 } else { raw };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::ONE,
        }
    }

    /// Return underlying microseconds (`>= 1`).
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

/// Valid Linux user/kernel task identifier (`1..=4_194_304`; PID 0 idle swapper excluded).
#[tauten::refined(value >= 1 && value <= 4_194_304, serde)]
#[tauten::persisted]
pub struct ValidPid(u32);

impl ValidPid {
    /// PID 1 (`init` / `systemd`).
    pub const INIT: Self = Self::lit::<1>();
    /// Maximum Linux `PID_MAX_LIMIT` (`4_194_304`).
    pub const MAX: Self = Self::lit::<4_194_304>();

    /// Clamp any raw `u32` into `1..=4_194_304`.
    #[must_use]
    pub const fn clamped(raw: u32) -> Self {
        let bounded = if raw < 1 {
            1
        } else if raw > 4_194_304 {
            4_194_304
        } else {
            raw
        };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::INIT,
        }
    }

    /// Return underlying PID as `u32`.
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self.0
    }
}

/// Monotonic kernel `CLOCK_BOOTTIME` clock ticks at task `fork()` (`/proc/<pid>/stat` field 22).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct StartTicks(pub u64);

impl StartTicks {
    /// Return raw start ticks.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

/// Globally unique lifetime process identity on a booted Linux kernel instance (PS2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProcessRef {
    pub pid: ValidPid,
    pub start_ticks: StartTicks,
}

impl ProcessRef {
    /// Construct a lifetime process reference.
    #[must_use]
    pub const fn new(pid: ValidPid, start_ticks: StartTicks) -> Self {
        Self { pid, start_ticks }
    }
}

/// Linux kernel task scheduling state (`/proc/<pid>/stat` field 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TaskState {
    Running,
    Sleeping,
    DiskSleep,
    Stopped,
    TracingStop,
    Zombie,
    Idle,
    Other,
}

impl TaskState {
    /// Decode single-letter `/proc/<pid>/stat` task state code.
    #[must_use]
    pub const fn from_proc_char(c: char) -> Self {
        match c {
            'R' => Self::Running,
            'S' => Self::Sleeping,
            'D' => Self::DiskSleep,
            'T' => Self::Stopped,
            't' => Self::TracingStop,
            'Z' => Self::Zombie,
            'I' => Self::Idle,
            _ => Self::Other,
        }
    }

    /// Return the conventional single-letter display code.
    #[must_use]
    pub const fn code(self) -> char {
        match self {
            Self::Running => 'R',
            Self::Sleeping => 'S',
            Self::DiskSleep => 'D',
            Self::Stopped => 'T',
            Self::TracingStop => 't',
            Self::Zombie => 'Z',
            Self::Idle => 'I',
            Self::Other => '?',
        }
    }
}

/// Normalized, validated unified cgroup v2 path (`/` or `/seg1/seg2/...`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CgroupPath {
    canonical: String,
    segments: Vec<String>,
}

impl CgroupPath {
    /// Construct the root cgroup `/`.
    #[must_use]
    pub fn root() -> Self {
        Self {
            canonical: "/".to_string(),
            segments: Vec::new(),
        }
    }

    /// Normalize a raw cgroup v2 path string (strips trailing `" (deleted)"`, collapses empty
    /// or traversal segments, sanitizes text).
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        let without_deleted = trimmed.strip_suffix(" (deleted)").unwrap_or(trimmed).trim();
        let mut segments = Vec::new();
        for part in without_deleted.split('/') {
            if part.is_empty() || part == "." || part == ".." {
                continue;
            }
            let clean = collet_term::sanitize(part);
            if !clean.is_empty() {
                segments.push(clean);
            }
        }
        Self::from_segments(segments)
    }

    /// Construct a normalized path directly from sanitized path segments.
    #[must_use]
    pub fn from_segments(segments: Vec<String>) -> Self {
        if segments.is_empty() {
            return Self::root();
        }
        let mut canonical = String::new();
        for seg in &segments {
            canonical.push('/');
            canonical.push_str(seg);
        }
        Self {
            canonical,
            segments,
        }
    }

    /// Whether this path is the cgroup root `/`.
    #[must_use]
    pub fn is_root(&self) -> bool {
        self.segments.is_empty()
    }

    /// Path segments below root.
    #[must_use]
    pub fn segments(&self) -> &[String] {
        &self.segments
    }

    /// Canonical `/`-prefixed string representation.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.canonical
    }

    /// Whether `prefix` is a segment-aligned prefix of `self`.
    #[must_use]
    pub fn starts_with_path(&self, prefix: &Self) -> bool {
        if prefix.segments.len() > self.segments.len() {
            return false;
        }
        self.segments
            .iter()
            .zip(prefix.segments.iter())
            .all(|(a, b)| a == b)
    }
}

/// Decomposed kernel CPU tick counters from `/proc/stat` (guest double-counting excluded).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CoreTicks {
    pub user: u64,
    pub sys: u64,
    pub iowait: u64,
    pub idle: u64,
}

impl CoreTicks {
    /// Active non-idle, non-iowait ticks (`user + sys`).
    #[must_use]
    pub const fn busy(self) -> u64 {
        self.user.saturating_add(self.sys)
    }

    /// Total kernel ticks (`user + sys + iowait + idle`).
    #[must_use]
    pub const fn total(self) -> u64 {
        self.busy()
            .saturating_add(self.iowait)
            .saturating_add(self.idle)
    }
}

/// Parsed aggregate + per-core counters from `/proc/stat`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcStatSample {
    pub aggregate: CoreTicks,
    pub per_core: Vec<CoreTicks>,
}

/// Parsed whole-machine memory snapshot from `/proc/meminfo`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemInfo {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub cache_bytes: u64,
    pub swap_total_bytes: Option<u64>,
    pub swap_free_bytes: Option<u64>,
    pub swap_used_bytes: Option<u64>,
}

/// Parsed `/sys/block/zram*/mm_stat` accounting totals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ZramStats {
    pub orig_data_bytes: u64,
    pub compr_data_bytes: u64,
}

/// Fixed-point 1/5/15-minute load averages multiplied by `100` (e.g. `1.42` -> `142`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoadAvg {
    pub one_x100: u64,
    pub five_x100: u64,
    pub fifteen_x100: u64,
}

/// Cumulative block or task I/O byte counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiskIoTotals {
    pub read_bytes: u64,
    pub write_bytes: u64,
}

/// Single `some` or `full` line from `/proc/pressure/{cpu,memory,io}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PsiLine {
    pub avg10_bps: UnitBps,
    pub avg60_bps: UnitBps,
    pub avg300_bps: UnitBps,
    pub total_us: u64,
}

/// Parsed `/proc/pressure/<resource>` file (`full` is optional on older kernels for `cpu`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PsiResource {
    pub some: PsiLine,
    pub full: Option<PsiLine>,
}

/// Whole-system PSI bundle; `None` per resource when `CONFIG_PSI=n` (e.g. stock WSL2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PsiReading {
    pub cpu: Option<PsiResource>,
    pub memory: Option<PsiResource>,
    pub io: Option<PsiResource>,
}

impl PsiReading {
    /// Whether no PSI resource is supported/available on this kernel.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        self.cpu.is_none() && self.memory.is_none() && self.io.is_none()
    }
}

/// Kernel cgroup v2 controller metrics read from `/sys/fs/cgroup/<path>/*`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CgroupStats {
    pub memory_current_bytes: Option<u64>,
    pub memory_max_bytes: Option<u64>,
    pub cpu_usage_usec: Option<u64>,
    pub pids_current: Option<u64>,
    pub io_read_bytes: Option<u64>,
    pub io_write_bytes: Option<u64>,
    pub cpuset_effective: Option<String>,
}

/// Parsed fields from `/proc/<pid>/stat`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskStat {
    pub pid: ValidPid,
    pub comm: String,
    pub state: TaskState,
    pub ppid: Option<ValidPid>,
    pub pgrp: u32,
    pub cpu_ticks: u64,
    pub nice: i32,
    pub num_threads: u32,
    pub start_ticks: StartTicks,
    pub vsize_bytes: u64,
    pub rss_pages: u64,
}

/// Parsed fields from `/proc/<pid>/statm`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskStatm {
    pub size_pages: u64,
    pub resident_pages: u64,
    pub shared_pages: u64,
}

/// Parsed fields from `/proc/<pid>/status`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskStatus {
    pub uid: Option<u32>,
    pub vm_rss_bytes: Option<u64>,
    pub vm_swap_bytes: Option<u64>,
    pub threads: Option<u32>,
}

/// Parsed `/proc/<pid>/io` read/write byte counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskIo {
    pub read_bytes: u64,
    pub write_bytes: u64,
}

/// Parsed lazy inspector memory breakdown from `/proc/<pid>/smaps_rollup`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SmapsRollup {
    pub pss_bytes: u64,
    pub private_clean_bytes: u64,
    pub private_dirty_bytes: u64,
    pub shared_clean_bytes: u64,
    pub shared_dirty_bytes: u64,
    pub referenced_bytes: u64,
}

/// Process scheduling & CPU counter sub-record (keeps `ProcessRecord <= 12` fields).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskTiming {
    pub cpu_ticks: u64,
    pub nice: i32,
    pub threads: u32,
    pub is_kernel_thread: bool,
}

/// Process memory accounting sub-record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskMemory {
    pub rss_bytes: u64,
    pub shared_bytes: u64,
    pub vsize_bytes: u64,
    pub swap_bytes: Option<u64>,
}

/// Normalized snapshot record for a single live task (`12` fields, within budget).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessRecord {
    pub id: ProcessRef,
    pub ppid: Option<ValidPid>,
    pub pgid: u32,
    pub uid: u32,
    pub user: String,
    pub state: TaskState,
    pub comm: String,
    pub command: String,
    pub cgroup: CgroupPath,
    pub timing: TaskTiming,
    pub mem: TaskMemory,
    pub io: Option<TaskIo>,
}

/// Total parser failure reason (zero panics on malformed `/proc` / `/sys` text).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    Empty,
    MalformedField,
    InvalidPid,
    MissingField,
    Overflow,
}
