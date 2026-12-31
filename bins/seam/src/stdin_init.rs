//! Initial non-blocking `stdin` sniffing & document construction helpers for `seam`
//! (RFC-0003 §2.6, RFC-0010 §2.1, Issues #38 & #45).

use std::io;
use std::os::fd::BorrowedFd;

use collet_diff::{
    DiffDocument, DocumentKind, HexDocument, JsonStreamDoc, PatchParser, PlainDocument,
    PlainStyleMode, StreamKind, sniff_stream_kind,
};
use collet_term::has_man_overstrike;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::io::{Errno, read};

use crate::cli::LensChoice;
use crate::output::SeamClock;
use crate::stdin_stream::{
    MAX_STREAM_BYTES, StdinStreamer, enrich_intraline, read_all_stdin, split_stream_plain_lines,
};

const INITIAL_SNIFF_BYTES: usize = 64 * 1024;
const INITIAL_SNIFF_MS: u64 = 100;
const ONE_SCREEN_SNIFF_MS: u64 = 180;
const LAZY_SNIFF_CAP: usize = 4 * 1024;

/// Set `stdin_fd` to `O_NONBLOCK`, poll for initial data (up to 64 KiB or deadline),
/// sniff or apply `lens`, and return initial [`DocumentKind`] + [`StdinStreamer`].
pub fn init_stdin_stream(
    stdin_fd: BorrowedFd<'_>,
    clock: SeamClock,
    lens: LensChoice,
    wait_for_one_screen: bool,
) -> io::Result<(DocumentKind, StdinStreamer)> {
    if lens == LensChoice::Hex {
        let all = read_all_stdin(stdin_fd)?;
        let len = all.len();
        let doc = DocumentKind::Hex(HexDocument::new("stdin (hex)", all));
        return Ok((doc, StdinStreamer::new_plain(Vec::new(), len, true, None)));
    }
    let (initial, eof, orig_flags) = read_initial_nonblock(stdin_fd, clock, wait_for_one_screen)?;
    Ok(classify_initial_stdin(
        stdin_fd, initial, eof, orig_flags, lens,
    ))
}

fn poll_stdin_until(stdin_fd: BorrowedFd<'_>, rem_us: u64) -> io::Result<bool> {
    let ts = Timespec {
        tv_sec: i64::try_from(rem_us / 1_000_000).unwrap_or(0),
        tv_nsec: i64::try_from((rem_us % 1_000_000).saturating_mul(1_000)).unwrap_or(0),
    };
    let mut fds = [PollFd::from_borrowed_fd(stdin_fd, PollFlags::IN)];
    match poll(&mut fds, Some(&ts)) {
        Ok(0) => Ok(false),
        Ok(_) | Err(Errno::INTR) => Ok(true),
        Err(e) => Err(io::Error::from(e)),
    }
}

fn read_initial_nonblock(
    stdin_fd: BorrowedFd<'_>,
    clock: SeamClock,
    wait_for_one_screen: bool,
) -> io::Result<(Vec<u8>, bool, OFlags)> {
    let orig_flags = fcntl_getfl(stdin_fd).map_err(io::Error::from)?;
    fcntl_setfl(stdin_fd, orig_flags | OFlags::NONBLOCK).map_err(io::Error::from)?;

    let budget_ms = if wait_for_one_screen {
        ONE_SCREEN_SNIFF_MS
    } else {
        INITIAL_SNIFF_MS
    };
    let deadline_us = clock
        .monotonic_us()
        .saturating_add(budget_ms.saturating_mul(1_000));
    let mut initial = Vec::with_capacity(INITIAL_SNIFF_BYTES);
    let mut scratch = [0u8; 16 * 1024];
    let mut eof = false;

    while initial.len() < INITIAL_SNIFF_BYTES {
        match read(stdin_fd, &mut scratch) {
            Ok(0) => {
                eof = true;
                break;
            }
            Ok(n) => {
                if let Some(sl) = scratch.get(..n) {
                    initial.extend_from_slice(sl);
                }
            }
            Err(Errno::AGAIN) => {
                let now = clock.monotonic_us();
                if now >= deadline_us
                    || (!wait_for_one_screen
                        && !initial.is_empty()
                        && (initial.len() >= LAZY_SNIFF_CAP
                            || sniff_stream_kind(&initial) == StreamKind::UnifiedDiff))
                {
                    break;
                }
                match poll_stdin_until(stdin_fd, deadline_us.saturating_sub(now)) {
                    Ok(true) => continue,
                    Ok(false) => break,
                    Err(e) => {
                        let _ = fcntl_setfl(stdin_fd, orig_flags);
                        return Err(e);
                    }
                }
            }
            Err(Errno::INTR) => continue,
            Err(e) => {
                let _ = fcntl_setfl(stdin_fd, orig_flags);
                return Err(io::Error::from(e));
            }
        }
    }
    Ok((initial, eof, orig_flags))
}

fn build_styled_stdin(
    title: &str,
    initial: &[u8],
    eof: bool,
    orig_flags: OFlags,
    mode: PlainStyleMode,
) -> (DocumentKind, StdinStreamer) {
    let mut tail = Vec::new();
    let lines = split_stream_plain_lines(&mut tail, initial, eof);
    let doc = DocumentKind::PlainText(PlainDocument::from_styled_lines(title, lines, true, mode));
    let streamer = StdinStreamer::new_styled(tail, initial.len(), eof, Some(orig_flags));
    (doc, streamer)
}

fn build_plain_stdin(
    initial: &[u8],
    eof: bool,
    orig_flags: OFlags,
) -> (DocumentKind, StdinStreamer) {
    let mut tail = Vec::new();
    let lines = split_stream_plain_lines(&mut tail, initial, eof);
    let doc = DocumentKind::PlainText(PlainDocument::new("stdin", lines, true));
    (
        doc,
        StdinStreamer::new_plain(tail, initial.len(), eof, Some(orig_flags)),
    )
}

fn build_diff_stdin(
    initial: &[u8],
    eof: bool,
    orig_flags: OFlags,
) -> (DocumentKind, StdinStreamer) {
    let mut parser = PatchParser::new();
    parser.feed(initial);
    let mut files = if eof {
        parser.finish()
    } else {
        parser.drain_completed()
    };
    enrich_intraline(&mut files);
    let label = parser
        .commit_summary()
        .unwrap_or_else(|| "stdin (patch)".to_string());
    let doc = DocumentKind::Diff(DiffDocument::new(label, files));
    let streamer = StdinStreamer::new_diff(parser, initial.len(), eof, Some(orig_flags));
    (doc, streamer)
}

fn build_json_stdin(
    stdin_fd: BorrowedFd<'_>,
    mut initial: Vec<u8>,
    eof: bool,
    orig_flags: OFlags,
) -> (DocumentKind, StdinStreamer) {
    if !eof {
        let rest = read_rest_nonblock(stdin_fd, initial.len());
        initial.extend_from_slice(&rest);
    }
    let len = initial.len();
    if let Some(jdoc) = JsonStreamDoc::parse("stdin (json)", &initial) {
        return (
            DocumentKind::JsonStream(jdoc),
            StdinStreamer::new_plain(Vec::new(), len, true, Some(orig_flags)),
        );
    }
    build_plain_stdin(&initial, true, orig_flags)
}

fn resolve_initial_kind(initial: &[u8], lens: LensChoice) -> StreamKind {
    match lens {
        LensChoice::Diff => StreamKind::UnifiedDiff,
        LensChoice::Json => StreamKind::JsonStream,
        LensChoice::Hex => StreamKind::BinaryHex,
        LensChoice::Styled | LensChoice::Man => StreamKind::Styled,
        LensChoice::Plain => StreamKind::PlainText,
        LensChoice::Auto => sniff_stream_kind(initial),
    }
}

fn classify_initial_stdin(
    stdin_fd: BorrowedFd<'_>,
    mut initial: Vec<u8>,
    eof: bool,
    orig_flags: OFlags,
    lens: LensChoice,
) -> (DocumentKind, StdinStreamer) {
    if lens == LensChoice::Man {
        return build_styled_stdin("man", &initial, eof, orig_flags, PlainStyleMode::Man);
    }
    if initial.is_empty() && !eof && lens == LensChoice::Auto {
        let doc = DocumentKind::PlainText(PlainDocument::new("stdin", Vec::new(), true));
        return (doc, StdinStreamer::new_unknown(Some(orig_flags)));
    }
    match resolve_initial_kind(&initial, lens) {
        StreamKind::UnifiedDiff | StreamKind::Unknown => {
            build_diff_stdin(&initial, eof, orig_flags)
        }
        StreamKind::BinaryHex => {
            if !eof {
                let rest = read_rest_nonblock(stdin_fd, initial.len());
                initial.extend_from_slice(&rest);
            }
            let len = initial.len();
            let doc = DocumentKind::Hex(HexDocument::new("stdin (hex)", initial));
            (
                doc,
                StdinStreamer::new_plain(Vec::new(), len, true, Some(orig_flags)),
            )
        }
        StreamKind::JsonStream => build_json_stdin(stdin_fd, initial, eof, orig_flags),
        StreamKind::Styled => {
            let mode = if has_man_overstrike(&initial) {
                PlainStyleMode::Man
            } else {
                PlainStyleMode::Styled
            };
            let title = if mode == PlainStyleMode::Man {
                "man"
            } else {
                "stdin"
            };
            build_styled_stdin(title, &initial, eof, orig_flags, mode)
        }
        StreamKind::PlainText => build_plain_stdin(&initial, eof, orig_flags),
    }
}

fn read_rest_nonblock(stdin_fd: BorrowedFd<'_>, already: usize) -> Vec<u8> {
    if let Ok(flags) = fcntl_getfl(stdin_fd) {
        let _ = fcntl_setfl(stdin_fd, flags.difference(OFlags::NONBLOCK));
    }
    let mut out = Vec::new();
    let mut buf = [0u8; 32 * 1024];
    let mut total = already;
    loop {
        match read(stdin_fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(MAX_STREAM_BYTES.saturating_sub(total));
                if let Some(sl) = buf.get(..take) {
                    out.extend_from_slice(sl);
                }
                total = total.saturating_add(take);
                if total >= MAX_STREAM_BYTES {
                    break;
                }
            }
            Err(Errno::INTR) => continue,
            Err(_) => break,
        }
    }
    out
}
