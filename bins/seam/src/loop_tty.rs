//! Single-threaded synchronous `/dev/tty` + `SIGWINCH` + `O_NONBLOCK stdin` event loop
//! for `seam` (RFC-0003 §2.6, Issue #11, Issue #38).
//!
//! Zero background threads (`deny_join_handle_drop = true`), zero panics, zero indexing.

use std::io;
use std::os::fd::BorrowedFd;

use collet_diff::{
    DocumentKind, PlainDocument, SeamAction, SeamEvent, SeamReducer, SeamState, SeamUiConfig,
    ViewMode, paint_seam_frame,
};
use collet_term::{ColorTier, SemanticTokens};
use collet_tty::TtyGuard;
use collet_tui::{
    CellGrid, InputEvent, KeyDecoder, Reducer, ScreenSelection, SurfaceMode, ViewportGeom,
    diff_frames, extract_grid_selection, osc52_sequence,
};
use rustix::fs::{Mode, OFlags, open};
use rustix::termios::tcgetwinsize;

use crate::output::{emit_one_screen, write_stdout_epipe_safe};
use crate::stdin_stream::StdinStreamer;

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

struct SessionCtx<'a> {
    tokens: &'a SemanticTokens,
    color_tier: ColorTier,
    picked_stdout: Option<String>,
}

fn probe_tty_geom() -> Option<ViewportGeom> {
    let tty = open("/dev/tty", OFlags::RDWR | OFlags::CLOEXEC, Mode::empty()).ok()?;
    let ws = tcgetwinsize(&tty).ok()?;
    Some(ViewportGeom::new(ws.ws_col.max(1), ws.ws_row.max(1)))
}

/// Run the interactive single-loop `/dev/tty` session with optional streaming `stdin`.
///
/// Consumes `#[tauten::must_finish] TtyGuard::finish()` on every exit path, and skips
/// opening AltScreen altogether when `-F` (`quit_if_one_screen`) fits on one viewport.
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

    if quit_if_one_screen
        && !is_streaming
        && let Some(geom) = probe_tty_geom()
    {
        state.nav.viewport_cols = geom.cols;
        state.nav.viewport_rows = geom.rows;
        let total = state.vidx.total_rows(state.effective_mode());
        if u32::from(geom.rows.saturating_sub(2)) >= total {
            if let Some((fd, ref st)) = stream {
                st.restore_flags(fd);
            }
            return emit_one_screen(&state.doc, geom.cols, &tokens, color_tier);
        }
    }

    let mut ctx = SessionCtx {
        tokens: &tokens,
        color_tier,
        picked_stdout: None,
    };

    let mut guard = TtyGuard::open_dev_tty(SurfaceMode::AltScreen)?;
    let session_res = run_interactive_session(&mut guard, &mut state, &mut stream, &mut ctx);
    let finish_res = guard.finish();
    if let Some((fd, ref st)) = stream {
        st.restore_flags(fd);
    }
    session_res.and(finish_res)?;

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
    // After the `-F` check above, which measures the whole diff.
    state.start_review();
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
            locate: None,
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
            let (s, quit) = pump_events(
                state,
                evs,
                guard,
                bufs.prev_grid.as_ref(),
                &mut ctx.picked_stdout,
            )?;
            state = s;
            dirty = true;
            if quit {
                break;
            }
        } else if let Some(esc) = decoder.flush_pending() {
            let (s, quit) = pump_events(
                state,
                vec![esc],
                guard,
                bufs.prev_grid.as_ref(),
                &mut ctx.picked_stdout,
            )?;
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
    prev_grid: Option<&CellGrid>,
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
                SeamAction::CopyScreenSelection(sel) => {
                    state = copy_screen_selection(state, prev_grid, sel, guard);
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

fn copy_screen_selection(
    state: SeamState,
    prev_grid: Option<&CellGrid>,
    sel: ScreenSelection,
    guard: &mut TtyGuard,
) -> SeamState {
    let Some(grid) = prev_grid else {
        return state;
    };
    let text = extract_grid_selection(grid, sel);
    if text.is_empty() {
        return state;
    }
    let seq = osc52_sequence(&text);
    let _ = guard.flush_frame(seq.as_bytes());
    let lines = text.split('\n').count();
    let chars = text.chars().count();
    let (updated, _) = SeamReducer::reduce(state, SeamEvent::SelectionCopied { lines, chars });
    updated
}
