//! Pure race-free signal verification, protected-cgroup guard, and inline signal bar state
//! (RFC-0002 §2.7, Law Group II).
//!
//! Mirrors `lean/Collet/Proc.lean` and is differentially verified against
//! `collet-calc proc signal-check`.

use crate::types::{CgroupPath, ProcessRef};

/// Supported POSIX signals offered in `gauge`'s inline confirmation bar (`k` / `F9`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SignalKind {
    Term,
    Kill,
    Int,
    Hup,
    Stop,
    Cont,
    Usr1,
    Usr2,
}

impl SignalKind {
    /// Canonical ordered list of signals displayed in the inline confirmation bar.
    pub const ALL: [Self; 8] = [
        Self::Term,
        Self::Kill,
        Self::Int,
        Self::Hup,
        Self::Stop,
        Self::Cont,
        Self::Usr1,
        Self::Usr2,
    ];

    /// Standard Linux x86_64 POSIX signal number.
    #[must_use]
    pub const fn number(self) -> i32 {
        match self {
            Self::Hup => 1,
            Self::Int => 2,
            Self::Kill => 9,
            Self::Usr1 => 10,
            Self::Usr2 => 12,
            Self::Term => 15,
            Self::Cont => 18,
            Self::Stop => 19,
        }
    }

    /// Short uppercase display name (`TERM`, `KILL`, ...).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Term => "TERM",
            Self::Kill => "KILL",
            Self::Int => "INT",
            Self::Hup => "HUP",
            Self::Stop => "STOP",
            Self::Cont => "CONT",
            Self::Usr1 => "USR1",
            Self::Usr2 => "USR2",
        }
    }

    /// Parse a signal name or number (e.g., `"TERM"`, `"SIGTERM"`, `"15"`, `"KILL"`, `"9"`).
    #[must_use]
    pub fn from_name(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let upper = trimmed.to_ascii_uppercase();
        let stripped = upper.strip_prefix("SIG").unwrap_or(&upper);
        match stripped {
            "TERM" | "15" => Some(Self::Term),
            "KILL" | "9" => Some(Self::Kill),
            "INT" | "2" => Some(Self::Int),
            "HUP" | "1" => Some(Self::Hup),
            "STOP" | "19" => Some(Self::Stop),
            "CONT" | "18" => Some(Self::Cont),
            "USR1" | "10" => Some(Self::Usr1),
            "USR2" | "12" => Some(Self::Usr2),
            _ => None,
        }
    }

    /// Next signal in the confirmation bar cycle.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Term => Self::Kill,
            Self::Kill => Self::Int,
            Self::Int => Self::Hup,
            Self::Hup => Self::Stop,
            Self::Stop => Self::Cont,
            Self::Cont => Self::Usr1,
            Self::Usr1 => Self::Usr2,
            Self::Usr2 => Self::Term,
        }
    }

    /// Previous signal in the confirmation bar cycle.
    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Term => Self::Usr2,
            Self::Kill => Self::Term,
            Self::Int => Self::Kill,
            Self::Hup => Self::Int,
            Self::Stop => Self::Hup,
            Self::Cont => Self::Stop,
            Self::Usr1 => Self::Cont,
            Self::Usr2 => Self::Usr1,
        }
    }
}

/// Target granularity for a confirmed signal dispatch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignalScope {
    /// Single pinned lifetime task identity (`pidfd_open` + 3-step verification).
    Process(ProcessRef),
    /// Explicitly marked set of verified lifetime task identities (`Space` + `x`/`F9`).
    Marked(Vec<ProcessRef>),
    /// Verified per-member `pidfd` fan-out across all live snapshot members of `pgid`.
    ProcessGroup { pgid: u32, members: Vec<ProcessRef> },
    /// Atomic Linux 5.14+ `cgroup.kill` (`SIGKILL` only, gated by [`validate_cgroup_kill`]),
    /// with per-member `pidfd` `SIGKILL` fallback on older/undelegated kernels.
    CgroupKill {
        path: CgroupPath,
        fallback_members: Vec<ProcessRef>,
    },
}

/// Pure verdict returned by [`verify_signal_target`] (mirrors `Collet.Proc.SignalDecision`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalDecision {
    Deliver,
    Gone,
}

/// Outcome returned from the `bins/gauge` edge signal driver back into `GaugeState`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignalOutcome {
    Sent { sent_count: u32, gone_count: u32 },
    Gone,
    PermissionDenied,
    ProtectedCgroup,
    Failed(String),
}

/// Pure 3-step `(Pid, StartTicks, fdinfo)` signal verification predicate.
///
/// Delivery is permitted **if and only if** `live == Some(target)` and `fd_ok == true`.
#[must_use]
pub fn verify_signal_target(
    target: ProcessRef,
    live: Option<ProcessRef>,
    fd_ok: bool,
) -> SignalDecision {
    match live {
        Some(cur) if cur == target && fd_ok => SignalDecision::Deliver,
        _ => SignalDecision::Gone,
    }
}

fn is_container_scope_leaf(seg: &str) -> bool {
    seg.starts_with("libpod-") || seg.starts_with("docker-") || seg.starts_with("grove-")
}

fn is_protected_leaf(seg: &str) -> bool {
    seg.ends_with(".slice") || seg.starts_with("user@") || seg == "init.scope"
}

/// Pure safety guard governing Linux 5.14+ `/sys/fs/cgroup/<path>/cgroup.kill`.
///
/// Statically blocks `/`, `/init.scope`, `/system.slice`, `/user.slice`, `user-<uid>.slice`,
/// and `user@<uid>.service` so a misclick can never wipe the host or login session.
#[must_use]
pub fn validate_cgroup_kill(path: &CgroupPath) -> bool {
    let segs = path.segments();
    let Some(leaf) = segs.last() else {
        return false;
    };
    if segs.len() < 2 {
        return false;
    }
    if segs.len() == 2 {
        return is_container_scope_leaf(leaf);
    }
    !is_protected_leaf(leaf)
}

/// Pure state for the inline `x` / `F9` signal confirmation bar (`7` fields <= 12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalBarState {
    pub target: ProcessRef,
    pub comm: String,
    pub pgid: u32,
    pub cgroup: CgroupPath,
    pub signal: SignalKind,
    pub mode: SignalBarMode,
    pub marked_targets: Vec<ProcessRef>,
}

/// Target scope selector inside the inline signal confirmation bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalBarMode {
    Process,
    ProcessGroup,
    CgroupKill,
}

impl SignalBarState {
    /// Open a confirmation bar defaulting to polite `SIGTERM` on the single pinned `ProcessRef`.
    #[must_use]
    pub fn open(target: ProcessRef, comm: String, pgid: u32, cgroup: CgroupPath) -> Self {
        Self {
            target,
            comm,
            pgid,
            cgroup,
            signal: SignalKind::Term,
            mode: SignalBarMode::Process,
            marked_targets: Vec::new(),
        }
    }

    /// Open a confirmation bar targeting a non-empty marked set of `ProcessRef`s.
    #[must_use]
    pub fn open_marked(
        target: ProcessRef,
        comm: String,
        pgid: u32,
        cgroup: CgroupPath,
        marked_targets: Vec<ProcessRef>,
    ) -> Self {
        Self {
            target,
            comm,
            pgid,
            cgroup,
            signal: SignalKind::Term,
            mode: SignalBarMode::Process,
            marked_targets,
        }
    }

    /// Toggle between single-process and PGID mode.
    pub fn toggle_pgid(&mut self) {
        self.mode = match self.mode {
            SignalBarMode::ProcessGroup => SignalBarMode::Process,
            SignalBarMode::Process | SignalBarMode::CgroupKill => SignalBarMode::ProcessGroup,
        };
    }

    /// Toggle `cgroup.kill` mode (only enabled when [`validate_cgroup_kill`] approves `cgroup`).
    pub fn toggle_cgroup_kill(&mut self) {
        if !validate_cgroup_kill(&self.cgroup) {
            return;
        }
        self.mode = match self.mode {
            SignalBarMode::CgroupKill => SignalBarMode::Process,
            SignalBarMode::Process | SignalBarMode::ProcessGroup => {
                self.signal = SignalKind::Kill;
                SignalBarMode::CgroupKill
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{StartTicks, ValidPid};

    #[test]
    fn verify_signal_rejects_recycled_pid_and_reaped_fdinfo() {
        let target = ProcessRef::new(ValidPid::clamped(1842), StartTicks(948_120));
        let recycled = ProcessRef::new(ValidPid::clamped(1842), StartTicks(948_999));
        assert_eq!(
            verify_signal_target(target, Some(target), true),
            SignalDecision::Deliver
        );
        assert_eq!(
            verify_signal_target(target, Some(recycled), true),
            SignalDecision::Gone
        );
        assert_eq!(
            verify_signal_target(target, Some(target), false),
            SignalDecision::Gone
        );
        assert_eq!(
            verify_signal_target(target, None, true),
            SignalDecision::Gone
        );
    }

    #[test]
    fn validate_cgroup_kill_blocks_protected_slices_and_allows_container_scopes() {
        for blocked in [
            "/",
            "/init.scope",
            "/system.slice",
            "/user.slice",
            "/user.slice/user-1000.slice",
            "/user.slice/user-1000.slice/user@1000.service",
            "/user.slice/user-1000.slice/user@1000.service/app.slice",
        ] {
            assert!(
                !validate_cgroup_kill(&CgroupPath::parse(blocked)),
                "must block {blocked}"
            );
        }
        for allowed in [
            "/user.slice/libpod-8f3c1a9e.scope",
            "/user.slice/user-1000.slice/user@1000.service/user.slice/libpod-8f3c1a9e.scope",
            "/system.slice/docker-abcdef12.scope",
            "/user.slice/user-1000.slice/user@1000.service/app.slice/app-foo.scope",
        ] {
            assert!(
                validate_cgroup_kill(&CgroupPath::parse(allowed)),
                "must allow {allowed}"
            );
        }
    }
}
