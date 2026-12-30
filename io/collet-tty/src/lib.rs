//! Tier 3 synchronous `/dev/tty` edge adapter (RFC-0001 §3.5).
//!
//! Opens `/dev/tty` explicitly (`O_RDWR | O_CLOEXEC`) so piped `stdin` and captured `stdout`
//! never collide with interactive TUI rendering or key reading. Enforces linear cleanup
//! via `#[tauten::must_finish]` on [`TtyGuard`], polls `/dev/tty` + a `SIGWINCH` self-pipe
//! with zero background threads, and flushes each diffed frame in a single `write(2)` loop.

#![forbid(unsafe_code)]

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use collet_tui::{SurfaceMode, ViewportGeom, enter_surface_sequence, leave_surface_sequence};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{Mode, OFlags, open};
use rustix::io::{Errno, read, write};
use rustix::pipe::{PipeFlags, pipe_with};
use rustix::termios::{OptionalActions, Termios, tcgetattr, tcgetwinsize, tcsetattr};
use signal_hook::SigId;
use signal_hook::consts::signal::SIGWINCH;
use signal_hook::low_level::pipe as sig_pipe;
use signal_hook::low_level::unregister;

/// Readiness result returned by [`TtyGuard::poll`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TtyPoll {
    /// `/dev/tty` has bytes ready to read.
    pub tty_readable: bool,
    /// One or more `SIGWINCH` resize signals arrived.
    pub resized: bool,
    /// Optional caller-supplied `extra_fd` (e.g., non-blocking piped `stdin`) is readable.
    pub extra_readable: bool,
}

fn write_all_fd(fd: BorrowedFd<'_>, mut bytes: &[u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        match write(fd, bytes) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "short zero write to tty",
                ));
            }
            Ok(n) => {
                bytes = bytes.get(n..).unwrap_or(&[]);
            }
            Err(Errno::INTR) => continue,
            Err(err) => return Err(io::Error::from(err)),
        }
    }
    Ok(())
}

fn drain_pipe(fd: BorrowedFd<'_>) {
    let mut scratch = [0u8; 64];
    loop {
        match read(fd, &mut scratch) {
            Ok(0) | Err(Errno::AGAIN) => break,
            Ok(_) | Err(Errno::INTR) => continue,
            Err(_) => break,
        }
    }
}

struct TtyInner {
    tty: OwnedFd,
    orig_termios: Termios,
    mode: SurfaceMode,
    sigwinch_read: OwnedFd,
    sig_id: SigId,
    restored: bool,
}

impl TtyInner {
    fn restore_now(&mut self) -> io::Result<()> {
        if self.restored {
            return Ok(());
        }
        self.restored = true;
        unregister(self.sig_id);
        let mut teardown = Vec::with_capacity(64);
        leave_surface_sequence(self.mode, &mut teardown);
        let write_res = write_all_fd(self.tty.as_fd(), &teardown);
        let termios_res =
            tcsetattr(&self.tty, OptionalActions::Now, &self.orig_termios).map_err(io::Error::from);
        write_res.and(termios_res)
    }
}

impl Drop for TtyInner {
    fn drop(&mut self) {
        let _ = self.restore_now();
    }
}

/// Linearly checked RAII terminal session guard (`#[tauten::must_finish]`).
///
/// Every exit path must call [`TtyGuard::finish`] to leave the active [`SurfaceMode`],
/// show the cursor, and restore original `termios` flags.
#[tauten::must_finish]
pub struct TtyGuard {
    inner: Option<TtyInner>,
}

impl TtyGuard {
    /// Open `/dev/tty` explicitly (`O_RDWR | O_CLOEXEC`), enter raw mode, and initialize `mode`.
    ///
    /// Leaves process `stdin` and `stdout` untouched so piped input and captured output work
    /// cleanly alongside interactive TUI sessions.
    pub fn open_dev_tty(mode: SurfaceMode) -> io::Result<Self> {
        let fd = open("/dev/tty", OFlags::RDWR | OFlags::CLOEXEC, Mode::empty())
            .map_err(io::Error::from)?;
        Self::from_fd(fd, mode)
    }

    /// Initialize a raw-mode TUI session over an already-opened TTY file descriptor.
    pub fn from_fd(tty: OwnedFd, mode: SurfaceMode) -> io::Result<Self> {
        let orig_termios = tcgetattr(&tty).map_err(io::Error::from)?;
        let mut raw = orig_termios.clone();
        raw.make_raw();
        tcsetattr(&tty, OptionalActions::Now, &raw).map_err(io::Error::from)?;

        let (sig_read, sig_write) =
            pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK).map_err(|err| {
                let _ = tcsetattr(&tty, OptionalActions::Now, &orig_termios);
                io::Error::from(err)
            })?;
        let sig_id = sig_pipe::register(SIGWINCH, sig_write).inspect_err(|_| {
            let _ = tcsetattr(&tty, OptionalActions::Now, &orig_termios);
        })?;

        let mut enter_seq = Vec::with_capacity(64);
        enter_surface_sequence(mode, &mut enter_seq);
        if let Err(err) = write_all_fd(tty.as_fd(), &enter_seq) {
            unregister(sig_id);
            let _ = tcsetattr(&tty, OptionalActions::Now, &orig_termios);
            return Err(err);
        }

        Ok(Self {
            inner: Some(TtyInner {
                tty,
                orig_termios,
                mode,
                sigwinch_read: sig_read,
                sig_id,
                restored: false,
            }),
        })
    }

    fn inner_ref(&self) -> io::Result<&TtyInner> {
        self.inner
            .as_ref()
            .ok_or_else(|| io::Error::other("tty guard already finished"))
    }

    /// Query the current terminal dimensions via `TIOCGWINSZ`.
    pub fn size(&self) -> io::Result<ViewportGeom> {
        let inner = self.inner_ref()?;
        let ws = tcgetwinsize(&inner.tty).map_err(io::Error::from)?;
        Ok(ViewportGeom::new(ws.ws_col.max(1), ws.ws_row.max(1)))
    }

    /// Flush a complete diffed frame buffer to `/dev/tty` in a single `write_all` loop.
    pub fn flush_frame(&mut self, frame: &[u8]) -> io::Result<()> {
        let inner = self.inner_ref()?;
        write_all_fd(inner.tty.as_fd(), frame)
    }

    /// Synchronously poll `/dev/tty`, the `SIGWINCH` self-pipe, and an optional extra fd.
    ///
    /// Uses zero background threads (`deny_join_handle_drop = true`). Pass `timeout_ms < 0`
    /// to wait indefinitely.
    pub fn poll(
        &mut self,
        extra_fd: Option<BorrowedFd<'_>>,
        timeout_ms: i32,
    ) -> io::Result<TtyPoll> {
        let inner = self.inner_ref()?;
        let timeout = if timeout_ms < 0 {
            None
        } else {
            let ms = u64::try_from(timeout_ms).unwrap_or(0);
            Some(Timespec {
                tv_sec: i64::try_from(ms / 1000).unwrap_or(0),
                tv_nsec: i64::try_from((ms % 1000) * 1_000_000).unwrap_or(0),
            })
        };
        let mut fds = Vec::with_capacity(3);
        fds.push(PollFd::new(&inner.tty, PollFlags::IN));
        fds.push(PollFd::new(&inner.sigwinch_read, PollFlags::IN));
        if let Some(extra) = extra_fd {
            fds.push(PollFd::from_borrowed_fd(extra, PollFlags::IN));
        }

        loop {
            match poll(&mut fds, timeout.as_ref()) {
                Ok(_) => break,
                Err(Errno::INTR) => continue,
                Err(err) => return Err(io::Error::from(err)),
            }
        }

        let tty_readable = fds
            .first()
            .is_some_and(|p| p.revents().intersects(PollFlags::IN | PollFlags::HUP));
        let resized = fds
            .get(1)
            .is_some_and(|p| p.revents().contains(PollFlags::IN));
        if resized {
            drain_pipe(inner.sigwinch_read.as_fd());
        }
        let extra_readable = fds
            .get(2)
            .is_some_and(|p| p.revents().intersects(PollFlags::IN | PollFlags::HUP));

        Ok(TtyPoll {
            tty_readable,
            resized,
            extra_readable,
        })
    }

    /// Read available raw keystroke bytes from `/dev/tty` into `buf`.
    pub fn read_bytes(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let inner = self.inner_ref()?;
        loop {
            match read(&inner.tty, &mut *buf) {
                Ok(n) => return Ok(n),
                Err(Errno::INTR) => continue,
                Err(err) => return Err(io::Error::from(err)),
            }
        }
    }

    /// Restore surface mode, cursor visibility, and original `termios`, consuming the guard.
    pub fn finish(mut self) -> io::Result<()> {
        let res = match self.inner.take() {
            Some(mut inner) => inner.restore_now(),
            None => Ok(()),
        };
        core::mem::forget(self);
        res
    }
}
