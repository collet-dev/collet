//! Synchronous single-threaded `poll(2)` PTY forwarding loop (RFC-0013 §2.1, §3).
//!
//! Zero-emulation hot path: forwards `master -> stdout` using a 64 KiB stack buffer BEFORE
//! feeding the pure [`Osc133Segmenter`] side-tap. Any `tmpfs` ring error degrades silently
//! without interrupting terminal I/O.

use std::os::fd::BorrowedFd;

use collet_reel::{Osc133Segmenter, ReelRing, is_reel_query_command};
use rustix::event::{PollFd, PollFlags, poll};
use rustix::io::{Errno, read};
use rustix::termios::{tcgetwinsize, tcsetwinsize};

use crate::guards::drain_signal_pipe;
use crate::ring_fs::{RingStore, write_all_fd};

/// Open file descriptors borrowed for the synchronous relay loop (`6` fields <= 12).
pub struct RelayContext<'a> {
    pub stdin_fd: BorrowedFd<'a>,
    pub stdout_fd: BorrowedFd<'a>,
    pub master_fd: BorrowedFd<'a>,
    pub sigwinch_fd: BorrowedFd<'a>,
    pub sigterm_fd: BorrowedFd<'a>,
    pub tty_nr: u32,
}

struct PollEvents {
    master_rev: PollFlags,
    winch_rev: PollFlags,
    term_rev: PollFlags,
    stdin_rev: PollFlags,
}

fn poll_once(ctx: &RelayContext<'_>, stdin_eof: bool) -> Option<PollEvents> {
    let mut fds = Vec::with_capacity(4);
    fds.push(PollFd::from_borrowed_fd(ctx.master_fd, PollFlags::IN));
    fds.push(PollFd::from_borrowed_fd(ctx.sigwinch_fd, PollFlags::IN));
    fds.push(PollFd::from_borrowed_fd(ctx.sigterm_fd, PollFlags::IN));
    if !stdin_eof {
        fds.push(PollFd::from_borrowed_fd(ctx.stdin_fd, PollFlags::IN));
    }

    loop {
        match poll(&mut fds, None) {
            Ok(_) => break,
            Err(Errno::INTR) => continue,
            Err(_) => return None,
        }
    }

    Some(PollEvents {
        master_rev: fds.first().map_or(PollFlags::empty(), PollFd::revents),
        winch_rev: fds.get(1).map_or(PollFlags::empty(), PollFd::revents),
        term_rev: fds.get(2).map_or(PollFlags::empty(), PollFd::revents),
        stdin_rev: fds.get(3).map_or(PollFlags::empty(), PollFd::revents),
    })
}

fn sync_winsize_if_needed(ctx: &RelayContext<'_>, winch_rev: PollFlags) {
    if winch_rev.contains(PollFlags::IN) {
        drain_signal_pipe(ctx.sigwinch_fd);
        if let Ok(ws) = tcgetwinsize(ctx.stdin_fd) {
            let _ = tcsetwinsize(ctx.master_fd, ws);
        }
    }
}

fn handle_stdin_event(
    ctx: &RelayContext<'_>,
    stdin_rev: PollFlags,
    stdin_eof: &mut bool,
    buf: &mut [u8; 65_536],
) -> bool {
    if *stdin_eof {
        return true;
    }
    if stdin_rev.contains(PollFlags::IN) {
        match forward_stdin_chunk(ctx, buf) {
            StdinStep::Ok => true,
            StdinStep::Eof => {
                *stdin_eof = true;
                true
            }
            StdinStep::MasterClosed => false,
        }
    } else {
        if stdin_rev.intersects(PollFlags::HUP | PollFlags::ERR) {
            *stdin_eof = true;
        }
        true
    }
}

/// Run the zero-emulation PTY relay until the child closes the slave PTY or `SIGTERM`/`SIGHUP`
/// arrives.
pub fn run_relay_loop(
    ctx: &RelayContext<'_>,
    seg: &mut Osc133Segmenter,
    ring: &mut ReelRing,
    store: &RingStore,
    mut now_ms: impl FnMut() -> u64,
) {
    let mut buf = [0u8; 65_536];
    let mut stdin_eof = false;

    while let Some(ev) = poll_once(ctx, stdin_eof) {
        sync_winsize_if_needed(ctx, ev.winch_rev);

        if ev.master_rev.contains(PollFlags::IN)
            && !forward_master_chunk(ctx, &mut buf, seg, ring, store, &mut now_ms)
        {
            break;
        }
        if !handle_stdin_event(ctx, ev.stdin_rev, &mut stdin_eof, &mut buf) {
            break;
        }
        if ev.term_rev.contains(PollFlags::IN) {
            drain_signal_pipe(ctx.sigterm_fd);
            break;
        }
        if ev.master_rev.intersects(PollFlags::HUP | PollFlags::ERR)
            && !ev.master_rev.contains(PollFlags::IN)
        {
            break;
        }
    }
}

fn forward_master_chunk(
    ctx: &RelayContext<'_>,
    buf: &mut [u8; 65_536],
    seg: &mut Osc133Segmenter,
    ring: &mut ReelRing,
    store: &RingStore,
    now_ms: &mut impl FnMut() -> u64,
) -> bool {
    match read(ctx.master_fd, buf.as_mut_slice()) {
        Ok(0) | Err(Errno::IO) => false,
        Err(Errno::INTR | Errno::AGAIN) => true,
        Err(_) => false,
        Ok(n) => {
            let chunk = buf.get(..n).unwrap_or(&[]);
            if write_all_fd(ctx.stdout_fd, chunk).is_err() {
                return false;
            }
            if !ring.is_degraded() {
                let ts = now_ms();
                for span in seg.feed_bytes(chunk, ts) {
                    if is_reel_query_command(&span.cmd) {
                        continue;
                    }
                    if let Some((entry, evicted)) = ring.push_sealed_evicting(span, ctx.tty_nr) {
                        store.persist_sealed(ring, &entry, &evicted);
                    }
                }
            }
            true
        }
    }
}

enum StdinStep {
    Ok,
    Eof,
    MasterClosed,
}

fn forward_stdin_chunk(ctx: &RelayContext<'_>, buf: &mut [u8; 65_536]) -> StdinStep {
    match read(ctx.stdin_fd, buf.as_mut_slice()) {
        Ok(0) => StdinStep::Eof,
        Err(Errno::INTR | Errno::AGAIN) => StdinStep::Ok,
        Err(_) => StdinStep::Eof,
        Ok(n) => {
            let chunk = buf.get(..n).unwrap_or(&[]);
            if write_all_fd(ctx.master_fd, chunk).is_err() {
                StdinStep::MasterClosed
            } else {
                StdinStep::Ok
            }
        }
    }
}
