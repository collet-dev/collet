//! Incremental non-blocking `stdin` stream feeder for `seam`
//! (RFC-0003 §2.6, Issue #11, Issue #38, Issue #45).

use std::io;
use std::os::fd::BorrowedFd;

use collet_diff::{
    DiffDocument, DocumentKind, FileDiff, HexDocument, JsonStreamDoc, PatchParser, PlainDocument,
    PlainStyleMode, SeamEvent, SeamReducer, SeamState, StreamKind, apply_intraline_to_hunk,
    parse_cargo_json, parse_collet_loc_jsonl, parse_rg_json, sniff_stream_kind,
};
use collet_term::has_man_overstrike;
use collet_tui::Reducer;
use rustix::fs::{OFlags, fcntl_setfl};
use rustix::io::{Errno, read};

pub use crate::stdin_init::init_stdin_stream;

/// Hard streaming `stdin` memory ceiling (`256 MiB`, RFC-0003 §4).
pub const MAX_STREAM_BYTES: usize = 256 * 1024 * 1024;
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
    pub(crate) fn new_diff(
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

    pub(crate) fn new_plain(
        tail: Vec<u8>,
        initial_bytes: usize,
        eof: bool,
        orig: Option<OFlags>,
    ) -> Self {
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

    pub(crate) fn new_styled(
        tail: Vec<u8>,
        initial_bytes: usize,
        eof: bool,
        orig: Option<OFlags>,
    ) -> Self {
        Self {
            kind: StreamKind::Styled,
            patch: PatchParser::new(),
            plain_buf: tail,
            bytes_read: initial_bytes,
            eof,
            truncated: false,
            label_sent: false,
            orig_flags: orig,
        }
    }

    pub(crate) fn new_unknown(orig: Option<OFlags>) -> Self {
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
            StreamKind::RgJson | StreamKind::CargoJson | StreamKind::ColletLoc => {
                self.apply_location_bytes(bytes, state)
            }
            StreamKind::PlainText
            | StreamKind::Styled
            | StreamKind::JsonStream
            | StreamKind::BinaryHex => self.apply_plain_bytes(bytes, state),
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

    fn apply_location_bytes(&mut self, bytes: &[u8], state: SeamState) -> (SeamState, bool) {
        let lines = split_stream_plain_lines(&mut self.plain_buf, bytes, self.eof);
        if lines.is_empty() {
            return (state, false);
        }
        let mut joined = Vec::new();
        for l in lines {
            joined.extend_from_slice(&l);
            joined.push(b'\n');
        }
        let parsed = match self.kind {
            StreamKind::RgJson => parse_rg_json("rg", &joined),
            StreamKind::CargoJson => parse_cargo_json("cargo", &joined),
            StreamKind::ColletLoc => parse_collet_loc_jsonl("locations", &joined),
            _ => None,
        };
        let Some(doc) = parsed else {
            return (state, false);
        };
        if doc.items.is_empty() {
            return (state, false);
        }
        let (s, _) = SeamReducer::reduce(state, SeamEvent::AppendLocations(doc.items));
        (s, true)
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
            kind @ (StreamKind::RgJson | StreamKind::CargoJson | StreamKind::ColletLoc) => {
                self.promote_location_stream(kind, buffered, state)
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
            StreamKind::Styled => self.promote_styled_lines(buffered, state),
            StreamKind::PlainText | StreamKind::Unknown => {
                self.promote_plain_lines(buffered, state)
            }
        }
    }

    fn promote_location_stream(
        &mut self,
        kind: StreamKind,
        buffered: &[u8],
        state: SeamState,
    ) -> (SeamState, bool) {
        self.kind = kind;
        let mut tail = Vec::new();
        let lines = split_stream_plain_lines(&mut tail, buffered, self.eof);
        self.plain_buf = tail;
        let mut joined = Vec::new();
        for l in lines {
            joined.extend_from_slice(&l);
            joined.push(b'\n');
        }
        let parsed = match kind {
            StreamKind::RgJson => parse_rg_json("rg", &joined),
            StreamKind::CargoJson => parse_cargo_json("cargo", &joined),
            StreamKind::ColletLoc => parse_collet_loc_jsonl("locations", &joined),
            _ => None,
        };
        if let Some(ldoc) = parsed {
            let (s, _) = SeamReducer::reduce(
                state,
                SeamEvent::ReplaceDoc(Box::new(DocumentKind::Locations(ldoc))),
            );
            return (s, true);
        }
        self.promote_plain_lines(buffered, state)
    }

    fn promote_styled_lines(&mut self, buffered: &[u8], state: SeamState) -> (SeamState, bool) {
        self.kind = StreamKind::Styled;
        let style_mode = if has_man_overstrike(buffered) {
            PlainStyleMode::Man
        } else {
            PlainStyleMode::Styled
        };
        let mut tail = Vec::new();
        let lines = split_stream_plain_lines(&mut tail, buffered, self.eof);
        self.plain_buf = tail;
        let title = if style_mode == PlainStyleMode::Man {
            "man"
        } else {
            "stdin"
        };
        let doc = DocumentKind::PlainText(PlainDocument::from_styled_lines(
            title, lines, true, style_mode,
        ));
        let (s, _) = SeamReducer::reduce(state, SeamEvent::ReplaceDoc(Box::new(doc)));
        (s, true)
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

pub(crate) fn enrich_intraline(files: &mut [FileDiff]) {
    for f in files {
        if let collet_diff::FilePayload::Text(ref mut txt) = f.payload {
            for h in &mut txt.hunks {
                apply_intraline_to_hunk(h);
            }
        }
    }
}

pub(crate) fn split_stream_plain_lines(buf: &mut Vec<u8>, chunk: &[u8], eof: bool) -> Vec<Vec<u8>> {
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
