//! Zero-thread synchronous `/dev/tty` interactive event loop and machine streaming drivers
//! for `gauge` (RFC-0002 §3, §5, §6.2).
//!
//! Combines `collet_tty::TtyGuard` (`#[tauten::must_finish]`) with explicit clock capabilities
//! (`rustix::time::clock_gettime`) and zero background threads (`deny_join_handle_drop = true`).

use std::io::{self, Write};

use collet_proc::{
    GaugeEffect, GaugeEvent, GaugeReducer, GaugeState, GaugeTab, SystemSnapshot, ViewConfig,
    build_snapshot_envelope, compute_frame, render_alt_screen_with_meta,
};
use collet_schema::to_jsonl_line;
use collet_term::{ColorTier, SemanticTokens};
use collet_tty::TtyGuard;
use collet_tui::{
    CellGrid, InputEvent, KeyDecoder, Reducer, ScreenSelection, SurfaceMode, ViewportGeom,
    diff_frames, extract_grid_selection, osc52_sequence,
};
use rustix::event::{Timespec, poll};
use rustix::time::{ClockId, clock_gettime};

use crate::pidfd::{PidfdPort, deliver_signal};
use crate::procfs::{ProcScanner, ScanOptions};

/// Explicit wall + monotonic clock capability minted at `#[tauten::startup]`.
#[derive(Clone, Copy, Debug)]
pub struct GaugeClock {
    _private: (),
}

impl GaugeClock {
    /// Mint clock capability (call only from `#[tauten::startup]`).
    #[must_use]
    pub const fn mint() -> Self {
        Self { _private: () }
    }

    /// Unix epoch timestamp in milliseconds (`CLOCK_REALTIME`).
    #[must_use]
    pub fn now_unix_ms(&self) -> u64 {
        let ts = clock_gettime(ClockId::Realtime);
        let secs = u64::try_from(ts.tv_sec).unwrap_or(0);
        let nsec = u64::try_from(ts.tv_nsec).unwrap_or(0);
        secs.saturating_mul(1000).saturating_add(nsec / 1_000_000)
    }

    /// Monotonic clock in microseconds (`CLOCK_MONOTONIC`).
    #[must_use]
    pub fn monotonic_us(&self) -> u64 {
        let ts = clock_gettime(ClockId::Monotonic);
        let secs = u64::try_from(ts.tv_sec).unwrap_or(0);
        let nsec = u64::try_from(ts.tv_nsec).unwrap_or(0);
        secs.saturating_mul(1_000_000).saturating_add(nsec / 1000)
    }
}

/// Sleep synchronously for `ms` milliseconds via `poll(0 fds, timeout)` (EINTR-safe).
pub fn sleep_ms(ms: u64) {
    if ms == 0 {
        return;
    }
    let ts = Timespec {
        tv_sec: i64::try_from(ms / 1000).unwrap_or(0),
        tv_nsec: i64::try_from((ms % 1000).saturating_mul(1_000_000)).unwrap_or(0),
    };
    let _ = poll(&mut [], Some(&ts));
}

/// Write bytes to `stdout`, returning `Ok(false)` cleanly on `BrokenPipe` (`EPIPE`).
pub fn write_stdout_epipe_safe(bytes: &[u8]) -> io::Result<bool> {
    let mut out = io::stdout().lock();
    match out.write_all(bytes).and_then(|()| out.flush()) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(false),
        Err(e) => Err(e),
    }
}

/// Perform a timed `/proc` scan recording exact `scan_duration_us`.
pub fn timed_scan(
    scanner: &mut ProcScanner,
    clock: GaugeClock,
    sample_window_us: u64,
    opts: ScanOptions,
) -> io::Result<SystemSnapshot> {
    let t0 = clock.monotonic_us();
    let now_ms = clock.now_unix_ms();
    let mut snap = scanner.scan(now_ms, sample_window_us, 0, opts)?;
    snap.scan_duration_us = clock.monotonic_us().saturating_sub(t0);
    Ok(snap)
}

/// Stream newline-delimited `gauge.snapshot.v1` JSON envelopes (`gauge --jsonl`).
pub fn run_jsonl(
    scanner: &mut ProcScanner,
    clock: GaugeClock,
    interval_ms: u64,
    count: Option<u64>,
    include_threads: bool,
) -> io::Result<()> {
    let opts = ScanOptions {
        include_io: true,
        include_threads,
        include_mounts: false,
        include_ports: false,
    };
    let mut prev: Option<SystemSnapshot> = None;
    let mut last_mono = clock.monotonic_us();
    let mut emitted: u64 = 0;

    loop {
        if let Some(limit) = count
            && emitted >= limit
        {
            break;
        }
        let now_mono = clock.monotonic_us();
        let dt_us = now_mono.saturating_sub(last_mono).max(1);
        let snap = timed_scan(scanner, clock, dt_us, opts)?;
        let computed = compute_frame(prev.as_ref(), &snap, scanner.user_hz());
        let env = build_snapshot_envelope(&snap, &computed, scanner.user_hz());
        let line = to_jsonl_line(&env)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        if !write_stdout_epipe_safe(line.as_bytes())? {
            break;
        }
        prev = Some(snap);
        last_mono = now_mono;
        emitted = emitted.saturating_add(1);
        if count.is_none_or(|limit| emitted < limit) {
            sleep_ms(interval_ms);
        }
    }
    Ok(())
}

struct InteractiveCtx<'a, P: PidfdPort> {
    scanner: &'a mut ProcScanner,
    clock: GaugeClock,
    pidfds: &'a P,
    tokens: SemanticTokens,
    color_tier: ColorTier,
}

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

    /// Paint and flush one frame. When the table moved, the reducer learns its new layout first,
    /// so the selected row is always on screen in the frame the user sees.
    fn flush(
        &mut self,
        mut state: GaugeState,
        geom: ViewportGeom,
        tokens: &SemanticTokens,
        color_tier: ColorTier,
        guard: &mut TtyGuard,
    ) -> io::Result<GaugeState> {
        let mut meta = render_alt_screen_with_meta(&state, geom, tokens, &mut self.next_grid);
        if let Some(layout) = meta.table_layout
            && state.ui.nav.layout != Some(layout)
        {
            (state, _) = GaugeReducer::reduce(state, GaugeEvent::TableLayout(layout));
            meta = render_alt_screen_with_meta(&state, geom, tokens, &mut self.next_grid);
        }
        self.wire_buf.clear();
        diff_frames(
            self.prev_grid.as_ref(),
            &self.next_grid,
            SurfaceMode::AltScreen,
            color_tier,
            meta.cursor,
            &mut self.wire_buf,
        );
        guard.flush_frame(&self.wire_buf)?;
        let mut swap_grid = self
            .prev_grid
            .take()
            .unwrap_or_else(|| CellGrid::new(geom.cols, geom.rows));
        core::mem::swap(&mut swap_grid, &mut self.next_grid);
        self.prev_grid = Some(swap_grid);
        Ok(state)
    }
}

/// Copy the dragged text as painted, returning the state carrying the toast.
fn copy_screen_selection(
    state: GaugeState,
    sel: ScreenSelection,
    screen: &mut Screen<'_>,
) -> io::Result<GaugeState> {
    let Some(ref grid) = screen.bufs.prev_grid else {
        return Ok(state);
    };
    let text = extract_grid_selection(grid, sel);
    if text.trim().is_empty() {
        return Ok(state);
    }
    screen.guard.flush_frame(osc52_sequence(&text).as_bytes())?;
    let copied = GaugeEvent::SelectionCopied {
        lines: text.lines().count(),
        chars: text.chars().count(),
    };
    Ok(GaugeReducer::reduce(state, copied).0)
}

/// Terminal side of the loop: where clipboard sequences go and what is currently painted.
struct Screen<'a> {
    guard: &'a mut TtyGuard,
    bufs: &'a FrameBufs,
}

/// Next scheduled sample and the last one taken (monotonic µs).
struct Cadence {
    next_deadline_us: u64,
    last_scan_us: u64,
}

fn apply_effects<P: PidfdPort>(
    mut state: GaugeState,
    effects: Vec<GaugeEffect>,
    ctx: &mut InteractiveCtx<'_, P>,
    screen: &mut Screen<'_>,
    cadence: &mut Cadence,
) -> io::Result<(GaugeState, bool)> {
    let mut quit = false;
    for effect in effects {
        match effect {
            GaugeEffect::Quit => quit = true,
            GaugeEffect::SetSampleIntervalMs(ms) => {
                cadence.next_deadline_us = ctx
                    .clock
                    .monotonic_us()
                    .saturating_add(ms.saturating_mul(1000));
            }
            GaugeEffect::YankOsc52(seq) => screen.guard.flush_frame(seq.as_bytes())?,
            GaugeEffect::CopyScreenSelection(sel) => {
                state = copy_screen_selection(state, sel, screen)?;
            }
            GaugeEffect::RequestRescan => {
                state = do_scan_step(state, ctx, &mut cadence.last_scan_us);
            }
            GaugeEffect::InspectProcess(target) => {
                if let Some(detail) = ctx.scanner.read_inspector_detail(target) {
                    let (s, _) = GaugeReducer::reduce(state, GaugeEvent::InspectorLoaded(detail));
                    state = s;
                }
            }
            GaugeEffect::SendSignal { scope, signal } => {
                let outcome = deliver_signal(ctx.pidfds, &scope, signal);
                let (s, follow) = GaugeReducer::reduce(state, GaugeEvent::SignalCompleted(outcome));
                state = s;
                if follow
                    .iter()
                    .any(|e| matches!(e, GaugeEffect::RequestRescan))
                {
                    cadence.next_deadline_us = ctx.clock.monotonic_us();
                }
            }
        }
    }
    Ok((state, quit))
}

fn do_scan_step<P: PidfdPort>(
    state: GaugeState,
    ctx: &mut InteractiveCtx<'_, P>,
    last_scan_us: &mut u64,
) -> GaugeState {
    let now = ctx.clock.monotonic_us();
    let dt_us = now.saturating_sub(*last_scan_us).max(1);
    let opts = ScanOptions {
        include_io: true,
        include_threads: state.view.show_threads,
        include_mounts: false,
        include_ports: state.view.tab == GaugeTab::Ports,
    };
    let Ok(snap) = timed_scan(ctx.scanner, ctx.clock, dt_us, opts) else {
        return state;
    };
    *last_scan_us = now;
    let (mut next_state, effects) =
        GaugeReducer::reduce(state, GaugeEvent::Snapshot(Box::new(snap)));
    for eff in effects {
        if let GaugeEffect::InspectProcess(target) = eff
            && let Some(detail) = ctx.scanner.read_inspector_detail(target)
        {
            let (s, _) = GaugeReducer::reduce(next_state, GaugeEvent::InspectorLoaded(detail));
            next_state = s;
        }
    }
    next_state
}

fn pump_tty_events<P: PidfdPort>(
    mut state: GaugeState,
    events: Vec<InputEvent>,
    ctx: &mut InteractiveCtx<'_, P>,
    screen: &mut Screen<'_>,
    cadence: &mut Cadence,
) -> io::Result<(GaugeState, bool)> {
    for ev in events {
        let (s, effects) = GaugeReducer::reduce(state, GaugeEvent::Input(ev));
        let (s2, quit) = apply_effects(s, effects, ctx, screen, cadence)?;
        state = s2;
        if quit {
            return Ok((state, true));
        }
    }
    Ok((state, false))
}

/// Run the interactive `AltScreen` observatory over `/dev/tty`.
///
/// Consumes `TtyGuard::finish()` on every exit path (`#[tauten::must_finish]`).
pub fn run_interactive<P: PidfdPort>(
    mut state: GaugeState,
    scanner: &mut ProcScanner,
    clock: GaugeClock,
    pidfds: &P,
    tokens: SemanticTokens,
    color_tier: ColorTier,
) -> io::Result<()> {
    let mut guard = TtyGuard::open_dev_tty(SurfaceMode::AltScreen)?;
    let mut ctx = InteractiveCtx {
        scanner,
        clock,
        pidfds,
        tokens,
        color_tier,
    };
    let loop_res = run_interactive_inner(&mut guard, &mut state, &mut ctx);
    let finish_res = guard.finish();
    loop_res.and(finish_res)
}

fn run_interactive_inner<P: PidfdPort>(
    guard: &mut TtyGuard,
    state_slot: &mut GaugeState,
    ctx: &mut InteractiveCtx<'_, P>,
) -> io::Result<()> {
    let mut state = core::mem::replace(
        state_slot,
        GaugeState::new(100, None, ViewConfig::default()),
    );
    let mut geom = guard.size()?;
    state.viewport_rows = geom.rows.max(1);

    let mut cadence = Cadence {
        next_deadline_us: 0,
        last_scan_us: ctx.clock.monotonic_us(),
    };
    state = do_scan_step(state, ctx, &mut cadence.last_scan_us);
    cadence.next_deadline_us = cadence.last_scan_us.saturating_add(250_000);

    let mut bufs = FrameBufs::new(geom);
    let mut decoder = KeyDecoder::new();
    let mut key_buf = [0u8; 128];
    let mut dirty = true;

    loop {
        if dirty {
            state = bufs.flush(state, geom, &ctx.tokens, ctx.color_tier, guard)?;
            dirty = false;
        }

        let wait_ms = cadence
            .next_deadline_us
            .saturating_sub(ctx.clock.monotonic_us())
            / 1000;
        // A drag holds sampling back, so an overdue sample must not turn this into a busy loop.
        let wait_ms = if state.ui.nav.drag.is_some() {
            50
        } else {
            wait_ms.min(50)
        };
        let timeout_ms = i32::try_from(wait_ms).unwrap_or(50);
        let ready = guard.poll(None, timeout_ms)?;

        if ready.resized {
            geom = guard.size()?;
            bufs.prev_grid = None;
            let (s, _) = GaugeReducer::reduce(
                state,
                GaugeEvent::Input(InputEvent::Resize {
                    cols: geom.cols,
                    rows: geom.rows,
                }),
            );
            state = s;
            dirty = true;
        }

        let events = if ready.tty_readable {
            let n = guard.read_bytes(&mut key_buf)?;
            decoder.feed(key_buf.get(..n).unwrap_or(&[]))
        } else {
            decoder.flush_pending().into_iter().collect()
        };
        if ready.tty_readable || !events.is_empty() {
            let mut screen = Screen { guard, bufs: &bufs };
            let (s, quit) = pump_tty_events(state, events, ctx, &mut screen, &mut cadence)?;
            state = s;
            dirty = true;
            if quit {
                break;
            }
        }

        let now = ctx.clock.monotonic_us();
        // Hold the table still while text is being dragged over.
        if now >= cadence.next_deadline_us && state.ui.nav.drag.is_none() {
            state = do_scan_step(state, ctx, &mut cadence.last_scan_us);
            let cadence_us = state.view.sample_interval_ms.saturating_mul(1000);
            cadence.next_deadline_us = now.saturating_add(cadence_us);
            dirty = true;
        }
    }

    *state_slot = state;
    Ok(())
}
