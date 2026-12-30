//! Single-threaded synchronous `/dev/tty` + `SIGWINCH` + `O_NONBLOCK stdin` event loop
//! for `seam` (RFC-0003 §2.6, Issue #11).
//!
//! Zero background threads (`deny_join_handle_drop = true`), zero panics, zero indexing.

use std::io;
use std::os::fd::BorrowedFd;

use collet_diff::{
    DiffDocument, DocumentKind, FileDiff, HexDocument, JsonStreamDoc, PatchParser, PlainDocument,
    SeamAction, SeamEvent, SeamReducer, SeamState, SeamUiConfig, StreamKind, ViewMode,
    apply_intraline_to_hunk, paint_seam_frame, sniff_stream_kind,
};
use collet_term::{ColorTier, SemanticTokens};
use collet_tty::TtyGuard;
use collet_tui::{
    CellGrid, InputEvent, KeyDecoder, Reducer, SurfaceMode, ViewportGeom, diff_frames,
};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::io::{Errno, read};

use crate::output::{SeamClock, print_one_screen_plain, write_stdout_epipe_safe};

/// Hard streaming `stdin` memory ceiling (`256 MiB`, RFC-0003 §4).
pub const MAX_STREAM_BYTES: usize = 256 * 1024 * 1024;
const INITIAL_SNIFF_BYTES: usize = 64 * 1024;
const INITIAL_SNIFF_DEADLINE_US: u64 = 8_000;
const PER_TURN_DRAIN_CAP: usize = 256 * 1024;

struct FrameBufs {
    prev_grid: Option<CellGrid>,
    next_grid: CellGrid,
    wire_buf: Vec<u8>,
}

impl FrameBufs {
    fn new(geom: ViewportGeom) -> Self {
        Self {
            prev_grid: None,
            next_grid: CellGrid::new(geom.cols, geom.rows),
            wire_buf: Vec::with_capacity(16 * 1024),
        }
    }

    fn flush(
        &mut self,
        state: &SeamState,
        geom: ViewportGeom,
        tokens: &SemanticTokens,
        tier: ColorTier,
        guard: &mut TtyGuard,
    ) -> io::Result<()> {
        let cursor = paint_seam_frame(state, geom, tokens, tier, &mut self.next_grid);
        self.wire_buf.clear();
        diff_frames(
            self.prev_grid.as_ref(),
            &self.next_grid,
            SurfaceMode::AltScreen,
            tier,
            cursor,
            &mut self.wire_buf,
        );
        guard.flush_frame(&self.wire_buf)?;
        let mut swap_grid = self
            .prev_grid
            .take()
            .unwrap_or_else(|| CellGrid::new(geom.cols, geom.rows));
        core::mem::swap(&mut swap_grid, &mut self.next_grid);
        self.prev_grid = Some(swap_grid);
        Ok(())
    }
}

/// Incremental non-blocking `stdin` stream feeder.
pub struct StdinStreamer {
    kind: StreamKind,
    patch: PatchParser,
    plain_buf: Vec<u8>,
    bytes_read: usize,
    eof: bool,
    truncated: bool,
}

impl StdinStreamer {
    fn new_diff(mut patch: PatchParser, initial_bytes: usize, eof: bool) -> Self {
        let _ = patch.drain_completed();
        Self {
            kind: StreamKind::UnifiedDiff,
            patch,
            plain_buf: Vec::new(),
            bytes_read: initial_bytes,
            eof,
            truncated: false,
        }
    }

    fn new_plain(tail: Vec<u8>, initial_bytes: usize, eof: bool) -> Self {
        Self {
            kind: StreamKind::PlainText,
            patch: PatchParser::new(),
            plain_buf: tail,
            bytes_read: initial_bytes,
            eof,
            truncated: false,
        }
    }

    fn drain_chunk(&mut self, stdin_fd: BorrowedFd<'_>, state: SeamState) -> (SeamState, bool) {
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

    fn apply_bytes(&mut self, bytes: &[u8], mut state: SeamState) -> (SeamState, bool) {
        let mut dirty = false;
        match self.kind {
            StreamKind::UnifiedDiff | StreamKind::Unknown => {
                if !bytes.is_empty() {
                    self.patch.feed(bytes);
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
            }
            StreamKind::PlainText | StreamKind::JsonStream | StreamKind::BinaryHex => {
                let lines = split_stream_plain_lines(&mut self.plain_buf, bytes, self.eof);
                if !lines.is_empty() {
                    let (s, _) = SeamReducer::reduce(state, SeamEvent::AppendPlainLines(lines));
                    state = s;
                    dirty = true;
                }
            }
        }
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

/// Set `stdin_fd` to `O_NONBLOCK`, read initial chunk (up to 64 KiB or 8 ms deadline),
/// sniff UnifiedDiff vs BinaryHex vs JsonStream vs PlainText, and return initial [`DocumentKind`] + [`StdinStreamer`].
pub fn init_stdin_stream(
    stdin_fd: BorrowedFd<'_>,
    clock: SeamClock,
    force_hex: bool,
) -> io::Result<(DocumentKind, StdinStreamer)> {
    if force_hex {
        let all = read_all_stdin(stdin_fd)?;
        let len = all.len();
        let doc = DocumentKind::Hex(HexDocument::new("stdin (hex)", all));
        return Ok((doc, StdinStreamer::new_plain(Vec::new(), len, true)));
    }
    let (initial, eof) = read_initial_nonblock(stdin_fd, clock)?;
    Ok(classify_initial_stdin(stdin_fd, initial, eof))
}

fn read_initial_nonblock(
    stdin_fd: BorrowedFd<'_>,
    clock: SeamClock,
) -> io::Result<(Vec<u8>, bool)> {
    let flags = fcntl_getfl(stdin_fd).map_err(io::Error::from)?;
    fcntl_setfl(stdin_fd, flags | OFlags::NONBLOCK).map_err(io::Error::from)?;

    let deadline = clock
        .monotonic_us()
        .saturating_add(INITIAL_SNIFF_DEADLINE_US);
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
                if !initial.is_empty() || clock.monotonic_us() >= deadline {
                    break;
                }
            }
            Err(Errno::INTR) => continue,
            Err(e) => return Err(io::Error::from(e)),
        }
    }
    Ok((initial, eof))
}

fn classify_initial_stdin(
    stdin_fd: BorrowedFd<'_>,
    mut initial: Vec<u8>,
    eof: bool,
) -> (DocumentKind, StdinStreamer) {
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
            let doc = DocumentKind::Diff(DiffDocument::new("stdin (patch)", files));
            let streamer = StdinStreamer::new_diff(parser, initial.len(), eof);
            (doc, streamer)
        }
        StreamKind::BinaryHex => {
            if !eof {
                let rest = read_rest_nonblock(stdin_fd, initial.len());
                initial.extend_from_slice(&rest);
            }
            let len = initial.len();
            let doc = DocumentKind::Hex(HexDocument::new("stdin (hex)", initial));
            (doc, StdinStreamer::new_plain(Vec::new(), len, true))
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
                    StdinStreamer::new_plain(Vec::new(), len, true),
                );
            }
            let mut tail = Vec::new();
            let lines = split_stream_plain_lines(&mut tail, &initial, true);
            let doc = DocumentKind::PlainText(PlainDocument::new("stdin", lines, true));
            (doc, StdinStreamer::new_plain(tail, len, true))
        }
        StreamKind::PlainText => {
            let mut tail = Vec::new();
            let lines = split_stream_plain_lines(&mut tail, &initial, eof);
            let doc = DocumentKind::PlainText(PlainDocument::new("stdin", lines, true));
            let streamer = StdinStreamer::new_plain(tail, initial.len(), eof);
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

struct SessionCtx<'a> {
    tokens: &'a SemanticTokens,
    color_tier: ColorTier,
    try_one_screen: bool,
    picked_stdout: Option<String>,
    print_plain: bool,
}

/// Run the interactive single-loop `/dev/tty` session with optional streaming `stdin`.
///
/// Consumes `#[tauten::must_finish] TtyGuard::finish()` on every exit path.
pub fn run_interactive(
    doc: DocumentKind,
    ui_cfg: SeamUiConfig,
    tokens: SemanticTokens,
    color_tier: ColorTier,
    quit_if_one_screen: bool,
    mut stream: Option<(BorrowedFd<'_>, StdinStreamer)>,
) -> io::Result<()> {
    let is_streaming = stream.as_ref().is_some_and(|(_, st)| !st.eof);
    let mut state = SeamState::new(doc, ui_cfg, is_streaming);
    let mut ctx = SessionCtx {
        tokens: &tokens,
        color_tier,
        try_one_screen: quit_if_one_screen && !is_streaming,
        picked_stdout: None,
        print_plain: false,
    };

    let mut guard = TtyGuard::open_dev_tty(SurfaceMode::AltScreen)?;
    let session_res = run_interactive_session(&mut guard, &mut state, &mut stream, &mut ctx);
    let finish_res = guard.finish();
    session_res.and(finish_res)?;

    if ctx.print_plain {
        return print_one_screen_plain(&state.doc);
    }
    if let Some(patch) = ctx.picked_stdout {
        let _ = write_stdout_epipe_safe(patch.as_bytes())?;
    }
    Ok(())
}

fn run_interactive_session(
    guard: &mut TtyGuard,
    state: &mut SeamState,
    stream: &mut Option<(BorrowedFd<'_>, StdinStreamer)>,
    ctx: &mut SessionCtx<'_>,
) -> io::Result<()> {
    let geom = guard.size()?;
    state.nav.viewport_cols = geom.cols.max(1);
    state.nav.viewport_rows = geom.rows.max(1);
    if ctx.try_one_screen {
        let total = state.vidx.total_rows(state.effective_mode());
        if u32::from(geom.rows.saturating_sub(2)) >= total {
            ctx.print_plain = true;
            return Ok(());
        }
    }
    run_tty_loop(guard, state, stream, ctx)
}

fn run_tty_loop(
    guard: &mut TtyGuard,
    state_slot: &mut SeamState,
    stream: &mut Option<(BorrowedFd<'_>, StdinStreamer)>,
    ctx: &mut SessionCtx<'_>,
) -> io::Result<()> {
    let placeholder = SeamState::new(
        DocumentKind::PlainText(PlainDocument::new("", Vec::new(), true)),
        SeamUiConfig {
            initial_mode: ViewMode::Unified,
            hide_sidebar: true,
            pick_hunk: false,
            locate: false,
        },
        false,
    );
    let mut state = core::mem::replace(state_slot, placeholder);
    let mut geom = guard.size()?;
    let mut bufs = FrameBufs::new(geom);
    let mut decoder = KeyDecoder::new();
    let mut key_buf = [0u8; 128];
    let mut dirty = true;

    loop {
        if dirty {
            bufs.flush(&state, geom, ctx.tokens, ctx.color_tier, guard)?;
            dirty = false;
        }
        let extra_fd = stream
            .as_ref()
            .and_then(|(fd, st)| (!st.eof).then_some(*fd));
        let ready = guard.poll(extra_fd, 25)?;

        if ready.resized {
            geom = guard.size()?;
            bufs.prev_grid = None;
            let (s, _) = SeamReducer::reduce(
                state,
                SeamEvent::Input(InputEvent::Resize {
                    cols: geom.cols,
                    rows: geom.rows,
                }),
            );
            state = s;
            dirty = true;
        }

        if ready.extra_readable
            && let Some((fd, ref mut st)) = *stream
        {
            let (s, changed) = st.drain_chunk(fd, state);
            state = s;
            if changed {
                dirty = true;
            }
        }

        if ready.tty_readable {
            let n = guard.read_bytes(&mut key_buf)?;
            let evs = decoder.feed(key_buf.get(..n).unwrap_or(&[]));
            let (s, quit) = pump_events(state, evs, guard, &mut ctx.picked_stdout)?;
            state = s;
            dirty = true;
            if quit {
                break;
            }
        } else if let Some(esc) = decoder.flush_pending() {
            let (s, quit) = pump_events(state, vec![esc], guard, &mut ctx.picked_stdout)?;
            state = s;
            dirty = true;
            if quit {
                break;
            }
        }
    }

    *state_slot = state;
    Ok(())
}

fn pump_events(
    mut state: SeamState,
    events: Vec<InputEvent>,
    guard: &mut TtyGuard,
    picked_stdout: &mut Option<String>,
) -> io::Result<(SeamState, bool)> {
    for ev in events {
        let (next, actions) = SeamReducer::reduce(state, SeamEvent::Input(ev));
        state = next;
        for act in actions {
            match act {
                SeamAction::Quit => return Ok((state, true)),
                SeamAction::YankOsc52(seq) => {
                    let _ = guard.flush_frame(seq.as_bytes());
                }
                SeamAction::PickHunkStdout(patch) => {
                    *picked_stdout = Some(patch);
                }
                SeamAction::LocateStdout(loc) => {
                    *picked_stdout = Some(loc);
                }
            }
        }
    }
    Ok((state, false))
}
