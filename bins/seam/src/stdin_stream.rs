//! Non-blocking `stdin` stream sniffer and incremental feeder for `seam`
//! (RFC-0003 §2.6, Issue #11, Issue #38).
//!
//! Uses `poll(2)` instead of busy-spinning, restores original `O_NONBLOCK` flags on exit,
//! defers classification cleanly when initial bytes are delayed, and preserves `git show`
//! commit summary headers.

use std::io;
use std::os::fd::BorrowedFd;

use collet_diff::{
    DiffDocument, DocumentKind, FileDiff, HexDocument, JsonStreamDoc, PatchParser, PlainDocument,
    SeamEvent, SeamReducer, SeamState, StreamKind, apply_intraline_to_hunk, sniff_stream_kind,
};
use collet_tui::Reducer;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::io::{Errno, read};

use crate::output::SeamClock;

/// Hard streaming `stdin` memory ceiling (`256 MiB`, RFC-0003 §4).
pub const MAX_STREAM_BYTES: usize = 256 * 1024 * 1024;
const INITIAL_SNIFF_BYTES: usize = 64 * 1024;
const INITIAL_SNIFF_MS: u64 = 100;
const ONE_SCREEN_SNIFF_MS: u64 = 180;
const PER_TURN_DRAIN_CAP: usize = 256 * 1024;
const LAZY_SNIFF_CAP: usize = 4 * 1024;

/// Incremental non-blocking `stdin` stream feeder.
pub struct StdinStreamer {
    kind: StreamKind,
    patch: PatchParser,
    plain_buf: Vec<u8>,
    bytes_read: usize,
    pub eof: bool,
    truncated: bool,
    label_sent: bool,
    orig_flags: Option<OFlags>,
}

impl StdinStreamer {
    fn new_diff(
        mut patch: PatchParser,
        initial_bytes: usize,
        eof: bool,
        orig: Option<OFlags>,
    ) -> Self {
        let _ = patch.drain_completed();
        let label_sent = patch.commit_summary().is_some();
        Self {
            kind: StreamKind::UnifiedDiff,
            patch,
            plain_buf: Vec::new(),
            bytes_read: initial_bytes,
            eof,
            truncated: false,
            label_sent,
            orig_flags: orig,
        }
    }

    fn new_plain(tail: Vec<u8>, initial_bytes: usize, eof: bool, orig: Option<OFlags>) -> Self {
        Self {
            kind: StreamKind::PlainText,
            patch: PatchParser::new(),
            plain_buf: tail,
            bytes_read: initial_bytes,
            eof,
            truncated: false,
            label_sent: false,
            orig_flags: orig,
        }
    }

    fn new_unknown(orig: Option<OFlags>) -> Self {
        Self {
            kind: StreamKind::Unknown,
            patch: PatchParser::new(),
            plain_buf: Vec::new(),
            bytes_read: 0,
            eof: false,
            truncated: false,
            label_sent: false,
            orig_flags: orig,
        }
    }

    /// Restore original `O_NONBLOCK` status flag on `stdin_fd` when leaving interactive mode.
    pub fn restore_flags(&self, stdin_fd: BorrowedFd<'_>) {
        if let Some(orig) = self.orig_flags {
            let _ = fcntl_setfl(stdin_fd, orig);
        }
    }

    /// Drain up to `PER_TURN_DRAIN_CAP` non-blocking bytes from `stdin_fd` into `state`.
    pub fn drain_chunk(&mut self, stdin_fd: BorrowedFd<'_>, state: SeamState) -> (SeamState, bool) {
        if self.eof {
            return (state, false);
        }
        let mut scratch = [0u8; 32 * 1024];
        let mut drained = 0usize;
        let mut new_bytes = Vec::new();
        while drained < PER_TURN_DRAIN_CAP {
            match read(stdin_fd, &mut scratch) {
                Ok(0) => {
                    self.eof = true;
                    break;
                }
                Ok(n) => {
                    let room = MAX_STREAM_BYTES.saturating_sub(self.bytes_read);
                    let take = n.min(room);
                    if let Some(sl) = scratch.get(..take) {
                        new_bytes.extend_from_slice(sl);
                    }
                    self.bytes_read = self.bytes_read.saturating_add(take);
                    drained = drained.saturating_add(take);
                    if self.bytes_read >= MAX_STREAM_BYTES {
                        self.truncated = true;
                        self.eof = true;
                        break;
                    }
                }
                Err(Errno::AGAIN) => break,
                Err(Errno::INTR) => continue,
                Err(_) => {
                    self.eof = true;
                    break;
                }
            }
        }
        self.apply_bytes(&new_bytes, state)
    }

    fn apply_bytes(&mut self, bytes: &[u8], state: SeamState) -> (SeamState, bool) {
        let (mut state, mut dirty) = match self.kind {
            StreamKind::Unknown => self.apply_unknown_bytes(bytes, state),
            StreamKind::UnifiedDiff => self.apply_diff_bytes(bytes, state),
            StreamKind::PlainText | StreamKind::JsonStream | StreamKind::BinaryHex => {
                self.apply_plain_bytes(bytes, state)
            }
        };
        if self.eof {
            let (s, _) = SeamReducer::reduce(
                state,
                SeamEvent::StreamFinished {
                    truncated: self.truncated,
                },
            );
            state = s;
            dirty = true;
        }
        (state, dirty)
    }

    fn apply_unknown_bytes(&mut self, bytes: &[u8], state: SeamState) -> (SeamState, bool) {
        if !bytes.is_empty() {
            self.plain_buf.extend_from_slice(bytes);
        }
        let ready = self.eof
            || self.plain_buf.len() >= LAZY_SNIFF_CAP
            || memchr::memchr(b'\n', &self.plain_buf).is_some();
        if ready && !self.plain_buf.is_empty() {
            let buffered = core::mem::take(&mut self.plain_buf);
            return self.promote_unknown_stream(&buffered, state);
        }
        (state, false)
    }

    fn apply_diff_bytes(&mut self, bytes: &[u8], mut state: SeamState) -> (SeamState, bool) {
        let mut dirty = false;
        if !bytes.is_empty() {
            self.patch.feed(bytes);
        }
        if !self.label_sent
            && let Some(label) = self.patch.commit_summary()
        {
            self.label_sent = true;
            let (s, _) = SeamReducer::reduce(state, SeamEvent::SetDiffLabel(label));
            state = s;
            dirty = true;
        }
        let mut completed = if self.eof {
            self.patch.finish()
        } else {
            self.patch.drain_completed()
        };
        enrich_intraline(&mut completed);
        if !completed.is_empty() {
            let (s, _) = SeamReducer::reduce(state, SeamEvent::AppendFiles(completed));
            state = s;
            dirty = true;
        }
        (state, dirty)
    }

    fn apply_plain_bytes(&mut self, bytes: &[u8], state: SeamState) -> (SeamState, bool) {
        let lines = split_stream_plain_lines(&mut self.plain_buf, bytes, self.eof);
        if lines.is_empty() {
            return (state, false);
        }
        let (s, _) = SeamReducer::reduce(state, SeamEvent::AppendPlainLines(lines));
        (s, true)
    }

    fn promote_unknown_stream(&mut self, buffered: &[u8], state: SeamState) -> (SeamState, bool) {
        match sniff_stream_kind(buffered) {
            StreamKind::UnifiedDiff => {
                self.kind = StreamKind::UnifiedDiff;
                self.patch.feed(buffered);
                let mut files = if self.eof {
                    self.patch.finish()
                } else {
                    self.patch.drain_completed()
                };
                enrich_intraline(&mut files);
                let label = self
                    .patch
                    .commit_summary()
                    .unwrap_or_else(|| "stdin (patch)".to_string());
                self.label_sent = self.patch.commit_summary().is_some();
                let doc = DocumentKind::Diff(DiffDocument::new(label, files));
                let (s, _) = SeamReducer::reduce(state, SeamEvent::ReplaceDoc(Box::new(doc)));
                (s, true)
            }
            StreamKind::BinaryHex => {
                self.kind = StreamKind::BinaryHex;
                let doc = DocumentKind::Hex(HexDocument::new("stdin (hex)", buffered.to_vec()));
                let (s, _) = SeamReducer::reduce(state, SeamEvent::ReplaceDoc(Box::new(doc)));
                (s, true)
            }
            StreamKind::JsonStream => {
                self.kind = StreamKind::JsonStream;
                if let Some(jdoc) = JsonStreamDoc::parse("stdin (json)", buffered) {
                    let (s, _) = SeamReducer::reduce(
                        state,
                        SeamEvent::ReplaceDoc(Box::new(DocumentKind::JsonStream(jdoc))),
                    );
                    return (s, true);
                }
                self.promote_plain_lines(buffered, state)
            }
            StreamKind::PlainText | StreamKind::Unknown => {
                self.promote_plain_lines(buffered, state)
            }
        }
    }

    fn promote_plain_lines(&mut self, buffered: &[u8], state: SeamState) -> (SeamState, bool) {
        self.kind = StreamKind::PlainText;
        let mut tail = Vec::new();
        let lines = split_stream_plain_lines(&mut tail, buffered, self.eof);
        self.plain_buf = tail;
        let doc = DocumentKind::PlainText(PlainDocument::new("stdin", lines, true));
        let (s, _) = SeamReducer::reduce(state, SeamEvent::ReplaceDoc(Box::new(doc)));
        (s, true)
    }
}

fn enrich_intraline(files: &mut [FileDiff]) {
    for f in files {
        if let collet_diff::FilePayload::Text(ref mut txt) = f.payload {
            for h in &mut txt.hunks {
                apply_intraline_to_hunk(h);
            }
        }
    }
}

fn split_stream_plain_lines(buf: &mut Vec<u8>, chunk: &[u8], eof: bool) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    let mut start = 0usize;
    for nl in memchr::memchr_iter(b'\n', chunk) {
        if let Some(piece) = chunk.get(start..nl) {
            buf.extend_from_slice(piece);
        }
        lines.push(core::mem::take(buf));
        start = nl.saturating_add(1);
    }
    if let Some(tail) = chunk.get(start..) {
        buf.extend_from_slice(tail);
    }
    if eof && !buf.is_empty() {
        lines.push(core::mem::take(buf));
    }
    lines
}

/// Set `stdin_fd` to `O_NONBLOCK`, poll for initial data (up to 64 KiB or deadline),
/// sniff UnifiedDiff vs BinaryHex vs JsonStream vs PlainText, and return initial
/// [`DocumentKind`] + [`StdinStreamer`].
pub fn init_stdin_stream(
    stdin_fd: BorrowedFd<'_>,
    clock: SeamClock,
    force_hex: bool,
    wait_for_one_screen: bool,
) -> io::Result<(DocumentKind, StdinStreamer)> {
    if force_hex {
        let all = read_all_stdin(stdin_fd)?;
        let len = all.len();
        let doc = DocumentKind::Hex(HexDocument::new("stdin (hex)", all));
        return Ok((doc, StdinStreamer::new_plain(Vec::new(), len, true, None)));
    }
    let (initial, eof, orig_flags) = read_initial_nonblock(stdin_fd, clock, wait_for_one_screen)?;
    Ok(classify_initial_stdin(stdin_fd, initial, eof, orig_flags))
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

fn classify_initial_stdin(
    stdin_fd: BorrowedFd<'_>,
    mut initial: Vec<u8>,
    eof: bool,
    orig_flags: OFlags,
) -> (DocumentKind, StdinStreamer) {
    if initial.is_empty() && !eof {
        let doc = DocumentKind::PlainText(PlainDocument::new("stdin", Vec::new(), true));
        return (doc, StdinStreamer::new_unknown(Some(orig_flags)));
    }
    match sniff_stream_kind(&initial) {
        StreamKind::UnifiedDiff | StreamKind::Unknown => {
            let mut parser = PatchParser::new();
            parser.feed(&initial);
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
        StreamKind::JsonStream => {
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
            let mut tail = Vec::new();
            let lines = split_stream_plain_lines(&mut tail, &initial, true);
            let doc = DocumentKind::PlainText(PlainDocument::new("stdin", lines, true));
            (
                doc,
                StdinStreamer::new_plain(tail, len, true, Some(orig_flags)),
            )
        }
        StreamKind::PlainText => {
            let mut tail = Vec::new();
            let lines = split_stream_plain_lines(&mut tail, &initial, eof);
            let doc = DocumentKind::PlainText(PlainDocument::new("stdin", lines, true));
            let streamer = StdinStreamer::new_plain(tail, initial.len(), eof, Some(orig_flags));
            (doc, streamer)
        }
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

/// Read all of `stdin_fd` synchronously (used for `git diff | seam --json` / `--jsonl`).
pub fn read_all_stdin(stdin_fd: BorrowedFd<'_>) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 32 * 1024];
    loop {
        match read(stdin_fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(MAX_STREAM_BYTES.saturating_sub(out.len()));
                if let Some(sl) = buf.get(..take) {
                    out.extend_from_slice(sl);
                }
                if out.len() >= MAX_STREAM_BYTES {
                    break;
                }
            }
            Err(Errno::INTR) => continue,
            Err(e) => return Err(io::Error::from(e)),
        }
    }
    Ok(out)
}
