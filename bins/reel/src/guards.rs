//! Linear `#[tauten::must_finish]` RAII guards for `reel` (RFC-0013 §2.1, §4).
//!
//! - [`RawTermiosGuard`]: restores host `termios` and unregisters `SIGWINCH`/`SIGTERM`/`SIGHUP`
//!   self-pipes on every exit path.
//! - [`RingDirGuard`]: purges `blocks/*.raw`, `blocks`, `index.jsonl`, `stats.json`,
//!   `session.json`, and `reel-<tty_nr>` on exit.

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use rustix::io::read;
use rustix::pipe::{PipeFlags, pipe_with};
use rustix::termios::{OptionalActions, Termios, tcgetattr, tcsetattr};
use signal_hook::SigId;
use signal_hook::consts::signal::{SIGHUP, SIGTERM, SIGWINCH};
use signal_hook::low_level::pipe as sig_pipe;
use signal_hook::low_level::unregister;

use crate::ring_fs::purge_ring_dir;

struct RawTermiosInner {
    stdin_fd: OwnedFd,
    orig_termios: Termios,
    sigwinch_rd: OwnedFd,
    sigterm_rd: OwnedFd,
    sigwinch_id: SigId,
    sigterm_id: SigId,
    sighup_id: SigId,
    restored: bool,
}

impl RawTermiosInner {
    fn restore_now(&mut self) -> io::Result<()> {
        if self.restored {
            return Ok(());
        }
        self.restored = true;
        unregister(self.sigwinch_id);
        unregister(self.sigterm_id);
        unregister(self.sighup_id);
        tcsetattr(&self.stdin_fd, OptionalActions::Now, &self.orig_termios).map_err(io::Error::from)
    }
}

impl Drop for RawTermiosInner {
    fn drop(&mut self) {
        let _ = self.restore_now();
    }
}

/// Linearly checked raw-mode + signal self-pipe guard (`#[tauten::must_finish]`).
#[tauten::must_finish]
pub struct RawTermiosGuard {
    inner: Option<RawTermiosInner>,
}

impl RawTermiosGuard {
    /// Put `stdin_fd` into raw mode and register `SIGWINCH`, `SIGTERM`, and `SIGHUP` self-pipes.
    pub fn enter(stdin_fd: OwnedFd) -> io::Result<Self> {
        let orig_termios = tcgetattr(&stdin_fd).map_err(io::Error::from)?;
        let mut raw = orig_termios.clone();
        raw.make_raw();
        tcsetattr(&stdin_fd, OptionalActions::Now, &raw).map_err(io::Error::from)?;

        let (sigwinch_rd, sigwinch_wr) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)
            .map_err(|err| {
                let _ = tcsetattr(&stdin_fd, OptionalActions::Now, &orig_termios);
                io::Error::from(err)
            })?;
        let (sigterm_rd, sigterm_wr) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)
            .map_err(|err| {
                let _ = tcsetattr(&stdin_fd, OptionalActions::Now, &orig_termios);
                io::Error::from(err)
            })?;
        let sighup_wr = sigterm_wr.try_clone().inspect_err(|_| {
            let _ = tcsetattr(&stdin_fd, OptionalActions::Now, &orig_termios);
        })?;

        let sigwinch_id = sig_pipe::register(SIGWINCH, sigwinch_wr).inspect_err(|_| {
            let _ = tcsetattr(&stdin_fd, OptionalActions::Now, &orig_termios);
        })?;
        let sigterm_id = sig_pipe::register(SIGTERM, sigterm_wr).inspect_err(|_| {
            unregister(sigwinch_id);
            let _ = tcsetattr(&stdin_fd, OptionalActions::Now, &orig_termios);
        })?;
        let sighup_id = sig_pipe::register(SIGHUP, sighup_wr).inspect_err(|_| {
            unregister(sigterm_id);
            unregister(sigwinch_id);
            let _ = tcsetattr(&stdin_fd, OptionalActions::Now, &orig_termios);
        })?;

        Ok(Self {
            inner: Some(RawTermiosInner {
                stdin_fd,
                orig_termios,
                sigwinch_rd,
                sigterm_rd,
                sigwinch_id,
                sigterm_id,
                sighup_id,
                restored: false,
            }),
        })
    }

    /// Borrow the duplicated host `stdin` fd.
    #[must_use]
    pub fn stdin_fd(&self) -> Option<BorrowedFd<'_>> {
        self.inner.as_ref().map(|i| i.stdin_fd.as_fd())
    }

    /// Borrow the non-blocking `SIGWINCH` self-pipe read end.
    #[must_use]
    pub fn sigwinch_fd(&self) -> Option<BorrowedFd<'_>> {
        self.inner.as_ref().map(|i| i.sigwinch_rd.as_fd())
    }

    /// Borrow the non-blocking `SIGTERM`/`SIGHUP` self-pipe read end.
    #[must_use]
    pub fn sigterm_fd(&self) -> Option<BorrowedFd<'_>> {
        self.inner.as_ref().map(|i| i.sigterm_rd.as_fd())
    }

    /// Unregister signals and restore original host `termios`, consuming the guard.
    pub fn finish(mut self) -> io::Result<()> {
        let res = match self.inner.take() {
            Some(mut inner) => inner.restore_now(),
            None => Ok(()),
        };
        core::mem::forget(self);
        res
    }
}

struct RingDirInner {
    parent_fd: OwnedFd,
    dir_name: String,
    cleaned: bool,
}

impl RingDirInner {
    fn cleanup_now(&mut self) {
        if self.cleaned {
            return;
        }
        self.cleaned = true;
        purge_ring_dir(self.parent_fd.as_fd(), &self.dir_name);
    }
}

impl Drop for RingDirInner {
    fn drop(&mut self) {
        self.cleanup_now();
    }
}

/// Linearly checked volatile `tmpfs` ring directory cleanup guard (`#[tauten::must_finish]`).
#[tauten::must_finish]
pub struct RingDirGuard {
    inner: Option<RingDirInner>,
}

impl RingDirGuard {
    /// Arm cleanup for `<parent_fd>/<dir_name>` on exit.
    #[must_use]
    pub fn new(parent_fd: OwnedFd, dir_name: String) -> Self {
        Self {
            inner: Some(RingDirInner {
                parent_fd,
                dir_name,
                cleaned: false,
            }),
        }
    }

    /// Purge the volatile ring directory immediately, consuming the guard.
    pub fn finish(mut self) {
        if let Some(mut inner) = self.inner.take() {
            inner.cleanup_now();
        }
        core::mem::forget(self);
    }
}

/// Drain all pending notification bytes from a non-blocking signal self-pipe.
pub fn drain_signal_pipe(fd: BorrowedFd<'_>) {
    let mut scratch = [0u8; 64];
    loop {
        match read(fd, &mut scratch) {
            Ok(0) | Err(rustix::io::Errno::AGAIN) => break,
            Ok(_) | Err(rustix::io::Errno::INTR) => continue,
            Err(_) => break,
        }
    }
}
