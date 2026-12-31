//! Race-free 3-step `pidfd` and guarded Linux 5.14+ `cgroup.kill` signal driver
//! (RFC-0002 §2.7, DG3).
//!
//! Strictly `#![forbid(unsafe_code)]`, zero ambient `std::fs` calls (`TAU-S050`), and zero
//! raw-PID `kill(2)` fallback: if `pidfd_open`, `/proc/<pid>/stat` `start_ticks`, or
//! `/proc/self/fdinfo/<fd>` `Pid:` verification fails, delivery fails closed as
//! [`SignalOutcome::Gone`].

use std::os::fd::{AsFd, AsRawFd, OwnedFd};

use collet_proc::parse::{parse_fdinfo_pid, parse_task_stat};
use collet_proc::{
    CgroupPath, ProcessRef, SignalDecision, SignalKind, SignalOutcome, SignalScope, ValidPid,
    validate_cgroup_kill, verify_signal_target,
};
use rustix::fs::{Mode, OFlags, openat};
use rustix::io::{Errno, write};
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};

use crate::procfs_sys::read_text_at;

/// Port error returned by [`PidfdPort`] operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignalPortError {
    Gone,
    PermissionDenied,
    Unsupported,
    Io(String),
}

/// Abstract OS signaling port enabling deterministic scripted verification without real signals.
pub trait PidfdPort {
    type Handle;

    fn open_pidfd(&self, pid: ValidPid) -> Result<Self::Handle, SignalPortError>;
    fn read_live_stat(&self, pid: ValidPid) -> Result<String, SignalPortError>;
    fn read_fdinfo(&self, handle: &Self::Handle) -> Result<String, SignalPortError>;
    fn send_signal(&self, handle: &Self::Handle, sig: SignalKind) -> Result<(), SignalPortError>;
    fn write_cgroup_kill(&self, path: &CgroupPath) -> Result<(), SignalPortError>;
}

/// Production Linux `rustix` implementation of [`PidfdPort`] holding capability directory fds.
pub struct RustixPidfds {
    proc_dir: OwnedFd,
    cgroup_dir: Option<OwnedFd>,
}

impl RustixPidfds {
    /// Construct from startup-minted `/proc` and optional `/sys/fs/cgroup` directory handles.
    #[must_use]
    pub const fn from_caps(proc_dir: OwnedFd, cgroup_dir: Option<OwnedFd>) -> Self {
        Self {
            proc_dir,
            cgroup_dir,
        }
    }
}

fn map_errno(err: Errno) -> SignalPortError {
    if err == Errno::SRCH || err == Errno::NOENT {
        SignalPortError::Gone
    } else if err == Errno::PERM || err == Errno::ACCESS {
        SignalPortError::PermissionDenied
    } else if err == Errno::NOSYS || err == Errno::OPNOTSUPP {
        SignalPortError::Unsupported
    } else {
        SignalPortError::Io(err.to_string())
    }
}

fn map_io_err(e: std::io::Error) -> SignalPortError {
    match e.kind() {
        std::io::ErrorKind::NotFound => SignalPortError::Gone,
        std::io::ErrorKind::PermissionDenied => SignalPortError::PermissionDenied,
        _ if e.raw_os_error() == Some(3) => SignalPortError::Gone,
        _ => SignalPortError::Io(e.to_string()),
    }
}

fn to_rustix_signal(sig: SignalKind) -> Signal {
    match sig {
        SignalKind::Term => Signal::TERM,
        SignalKind::Kill => Signal::KILL,
        SignalKind::Int => Signal::INT,
        SignalKind::Hup => Signal::HUP,
        SignalKind::Stop => Signal::STOP,
        SignalKind::Cont => Signal::CONT,
        SignalKind::Usr1 => Signal::USR1,
        SignalKind::Usr2 => Signal::USR2,
    }
}

impl PidfdPort for RustixPidfds {
    type Handle = OwnedFd;

    fn open_pidfd(&self, pid: ValidPid) -> Result<Self::Handle, SignalPortError> {
        let raw = i32::try_from(pid.as_u32()).map_err(|_| SignalPortError::Gone)?;
        let rpid = Pid::from_raw(raw).ok_or(SignalPortError::Gone)?;
        pidfd_open(rpid, PidfdFlags::empty()).map_err(map_errno)
    }

    fn read_live_stat(&self, pid: ValidPid) -> Result<String, SignalPortError> {
        let rel = format!("{}/stat", pid.as_u32());
        let mut buf = Vec::with_capacity(1024);
        read_text_at(self.proc_dir.as_fd(), &rel, &mut buf, 4096)
            .map(ToString::to_string)
            .map_err(map_io_err)
    }

    fn read_fdinfo(&self, handle: &Self::Handle) -> Result<String, SignalPortError> {
        let rel = format!("self/fdinfo/{}", handle.as_raw_fd());
        let mut buf = Vec::with_capacity(512);
        read_text_at(self.proc_dir.as_fd(), &rel, &mut buf, 4096)
            .map(ToString::to_string)
            .map_err(map_io_err)
    }

    fn send_signal(&self, handle: &Self::Handle, sig: SignalKind) -> Result<(), SignalPortError> {
        pidfd_send_signal(handle, to_rustix_signal(sig)).map_err(map_errno)
    }

    fn write_cgroup_kill(&self, path: &CgroupPath) -> Result<(), SignalPortError> {
        let Some(ref cg_dir) = self.cgroup_dir else {
            return Err(SignalPortError::Unsupported);
        };
        let rel = format!("{}/cgroup.kill", path.segments().join("/"));
        let fd = openat(
            cg_dir,
            &rel,
            OFlags::WRONLY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|e| {
            if e == Errno::NOENT {
                SignalPortError::Unsupported
            } else {
                map_errno(e)
            }
        })?;
        write(&fd, b"1\n").map(|_| ()).map_err(map_errno)
    }
}

fn send_one_verified(
    port: &impl PidfdPort,
    target: ProcessRef,
    sig: SignalKind,
) -> Result<(), SignalPortError> {
    let handle = port.open_pidfd(target.pid)?;
    let stat_text = port.read_live_stat(target.pid)?;
    let live_ref = parse_task_stat(&stat_text)
        .ok()
        .map(|s| ProcessRef::new(s.pid, s.start_ticks));
    let fdinfo_text = port.read_fdinfo(&handle)?;
    let fd_ok = parse_fdinfo_pid(&fdinfo_text) == Some(target.pid);

    if verify_signal_target(target, live_ref, fd_ok) != SignalDecision::Deliver {
        return Err(SignalPortError::Gone);
    }
    port.send_signal(&handle, sig)
}

fn fanout_verified(
    port: &impl PidfdPort,
    members: &[ProcessRef],
    sig: SignalKind,
) -> SignalOutcome {
    let mut sent_count: u32 = 0;
    let mut gone_count: u32 = 0;
    let mut perm_denied = false;
    for &member in members {
        match send_one_verified(port, member, sig) {
            Ok(()) => sent_count = sent_count.saturating_add(1),
            Err(SignalPortError::Gone) => gone_count = gone_count.saturating_add(1),
            Err(SignalPortError::PermissionDenied) => perm_denied = true,
            Err(SignalPortError::Unsupported) => {
                return SignalOutcome::Failed("pidfd_open unsupported by kernel".into());
            }
            Err(SignalPortError::Io(msg)) => return SignalOutcome::Failed(msg),
        }
    }
    if sent_count > 0 {
        SignalOutcome::Sent {
            sent_count,
            gone_count,
        }
    } else if perm_denied {
        SignalOutcome::PermissionDenied
    } else {
        SignalOutcome::Gone
    }
}

/// Execute a confirmed [`SignalScope`] via 3-step `pidfd` verification or guarded `cgroup.kill`.
#[must_use]
pub fn deliver_signal(
    port: &impl PidfdPort,
    scope: &SignalScope,
    signal: SignalKind,
) -> SignalOutcome {
    match scope {
        SignalScope::Process(target) => match send_one_verified(port, *target, signal) {
            Ok(()) => SignalOutcome::Sent {
                sent_count: 1,
                gone_count: 0,
            },
            Err(SignalPortError::Gone) => SignalOutcome::Gone,
            Err(SignalPortError::PermissionDenied) => SignalOutcome::PermissionDenied,
            Err(SignalPortError::Unsupported) => {
                SignalOutcome::Failed("pidfd_open unsupported by kernel".into())
            }
            Err(SignalPortError::Io(msg)) => SignalOutcome::Failed(msg),
        },
        SignalScope::Marked(members) | SignalScope::ProcessGroup { members, .. } => {
            fanout_verified(port, members, signal)
        }
        SignalScope::CgroupKill {
            path,
            fallback_members,
        } => {
            if !validate_cgroup_kill(path) {
                return SignalOutcome::ProtectedCgroup;
            }
            match port.write_cgroup_kill(path) {
                Ok(()) => SignalOutcome::Sent {
                    sent_count: u32::try_from(fallback_members.len().max(1)).unwrap_or(1),
                    gone_count: 0,
                },
                Err(SignalPortError::Unsupported | SignalPortError::PermissionDenied) => {
                    fanout_verified(port, fallback_members, SignalKind::Kill)
                }
                Err(SignalPortError::Gone) => SignalOutcome::Gone,
                Err(SignalPortError::Io(msg)) => SignalOutcome::Failed(msg),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use collet_proc::StartTicks;

    use super::*;

    struct ScriptedPort {
        stat: String,
        fdinfo: String,
        cg_result: Result<(), SignalPortError>,
        sent: RefCell<Vec<(ValidPid, SignalKind)>>,
        cg_killed: RefCell<Vec<CgroupPath>>,
    }

    impl ScriptedPort {
        fn new(stat: &str, fdinfo: &str) -> Self {
            Self {
                stat: stat.into(),
                fdinfo: fdinfo.into(),
                cg_result: Ok(()),
                sent: RefCell::new(Vec::new()),
                cg_killed: RefCell::new(Vec::new()),
            }
        }
    }

    impl PidfdPort for ScriptedPort {
        type Handle = ValidPid;

        fn open_pidfd(&self, pid: ValidPid) -> Result<Self::Handle, SignalPortError> {
            Ok(pid)
        }
        fn read_live_stat(&self, _pid: ValidPid) -> Result<String, SignalPortError> {
            Ok(self.stat.clone())
        }
        fn read_fdinfo(&self, _handle: &Self::Handle) -> Result<String, SignalPortError> {
            Ok(self.fdinfo.clone())
        }
        fn send_signal(
            &self,
            handle: &Self::Handle,
            sig: SignalKind,
        ) -> Result<(), SignalPortError> {
            self.sent.borrow_mut().push((*handle, sig));
            Ok(())
        }
        fn write_cgroup_kill(&self, path: &CgroupPath) -> Result<(), SignalPortError> {
            self.cg_killed.borrow_mut().push(path.clone());
            self.cg_result.clone()
        }
    }

    fn stat_line(pid: u32, start_ticks: u64) -> String {
        format!("{pid} (rustc) R 1 1 1 0 -1 0 0 0 0 0 10 5 0 0 20 0 1 0 {start_ticks} 1000 100 0\n")
    }

    #[test]
    fn delivers_only_on_exact_pid_start_ticks_and_fdinfo_match() {
        let target = ProcessRef::new(ValidPid::clamped(1842), StartTicks(948_120));

        let ok_port = ScriptedPort::new(&stat_line(1842, 948_120), "pos:\t0\nPid:\t1842\n");
        let res = deliver_signal(&ok_port, &SignalScope::Process(target), SignalKind::Term);
        assert_eq!(
            res,
            SignalOutcome::Sent {
                sent_count: 1,
                gone_count: 0
            }
        );
        assert_eq!(ok_port.sent.borrow().len(), 1);

        let recycled_port = ScriptedPort::new(&stat_line(1842, 999_999), "pos:\t0\nPid:\t1842\n");
        assert_eq!(
            deliver_signal(
                &recycled_port,
                &SignalScope::Process(target),
                SignalKind::Kill
            ),
            SignalOutcome::Gone
        );
        assert!(recycled_port.sent.borrow().is_empty());

        let reaped_port = ScriptedPort::new(&stat_line(1842, 948_120), "pos:\t0\nPid:\t-1\n");
        assert_eq!(
            deliver_signal(
                &reaped_port,
                &SignalScope::Process(target),
                SignalKind::Kill
            ),
            SignalOutcome::Gone
        );
        assert!(reaped_port.sent.borrow().is_empty());

        let bad_stat = ScriptedPort::new("garbage", "Pid:\t1842\n");
        assert_eq!(
            deliver_signal(&bad_stat, &SignalScope::Process(target), SignalKind::Term),
            SignalOutcome::Gone
        );
        assert!(bad_stat.sent.borrow().is_empty());
    }

    #[test]
    fn cgroup_kill_blocks_protected_slices_and_falls_back_to_pidfd_when_unsupported() {
        let target = ProcessRef::new(ValidPid::clamped(1842), StartTicks(948_120));
        let mut port = ScriptedPort::new(&stat_line(1842, 948_120), "Pid:\t1842\n");
        for blocked in ["/", "/user.slice", "/system.slice", "/init.scope"] {
            let scope = SignalScope::CgroupKill {
                path: CgroupPath::parse(blocked),
                fallback_members: vec![target],
            };
            assert_eq!(
                deliver_signal(&port, &scope, SignalKind::Kill),
                SignalOutcome::ProtectedCgroup
            );
            assert!(port.cg_killed.borrow().is_empty());
            assert!(port.sent.borrow().is_empty());
        }

        port.cg_result = Err(SignalPortError::Unsupported);
        let allowed_scope = SignalScope::CgroupKill {
            path: CgroupPath::parse("/user.slice/user-1000.slice/libpod-8f3c1a9e.scope"),
            fallback_members: vec![target],
        };
        assert_eq!(
            deliver_signal(&port, &allowed_scope, SignalKind::Kill),
            SignalOutcome::Sent {
                sent_count: 1,
                gone_count: 0
            }
        );
        assert_eq!(
            port.sent.borrow().as_slice(),
            &[(target.pid, SignalKind::Kill)]
        );
    }
}
