//! Isolated clean-room MIT Bash 5.x C-ABI hooks (`libstride.so`, RFC-0004 §2.5,
//! RFC-0006 §3.3 & §4.6, Issues #22, #29 & #31).
//!
//! Exports strictly `{stride_struct, stride_builtin}` via `libstride.map`, enforces
//! `deny_extern_c_unwind = true`, and delegates all pure logic to `#![forbid(unsafe_code)]`
//! [`crate::session`] and [`crate::render_2d`].

#![allow(unsafe_code)]

use core::ffi::{c_char, c_int, c_void};
use core::ptr;
use std::sync::{Mutex, OnceLock};

use rustix::io::write;
use rustix::stdio::stdout;

use crate::bash_abi::{
    BUILTIN_ENABLED, BashBuiltin, BashSyms, EXECUTION_FAILURE, EXECUTION_SUCCESS, GetcFn, WordList,
    collect_bash_env, deliver_pending_signal, first_arg, query_lazy_compreply, read_layout_metrics,
    read_rl_line, resolve_bash_syms, shell_command_names, stream_has_input, sync_rl_buffer,
    write_to_outstream,
};
use crate::session::{SessionStep, StrideSession};

struct GlobalState {
    session: StrideSession,
    syms: Option<BashSyms>,
}

static STATE: OnceLock<Mutex<GlobalState>> = OnceLock::new();

fn state_lock() -> &'static Mutex<GlobalState> {
    STATE.get_or_init(|| {
        Mutex::new(GlobalState {
            session: StrideSession::new(),
            syms: None,
        })
    })
}

fn lock_state() -> std::sync::MutexGuard<'static, GlobalState> {
    state_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

static BUILTIN_NAME: &[u8] = b"stride\0";
static SHORT_DOC: &[u8] = b"stride [attach|detach|status]\0";
static LONG_DOC_LINE: &[u8] = b"Collet Stride Bash 5.x zero-fork Readline companion.\0";

#[repr(transparent)]
struct DocTable([*const c_char; 2]);

// SAFETY: `DocTable` stores pointers to immutable `'static` NUL-terminated byte literals.
unsafe impl Sync for DocTable {}

static LONG_DOC: DocTable = DocTable([LONG_DOC_LINE.as_ptr().cast::<c_char>(), ptr::null()]);

/// Exported Bash builtin descriptor inspected by `enable -f libstride.so stride`.
#[unsafe(no_mangle)]
pub static mut stride_struct: BashBuiltin = BashBuiltin {
    name: BUILTIN_NAME.as_ptr().cast::<c_char>(),
    function: Some(stride_builtin),
    flags: BUILTIN_ENABLED,
    long_doc: LONG_DOC.0.as_ptr(),
    short_doc: SHORT_DOC.as_ptr().cast::<c_char>(),
    handle: ptr::null(),
};

/// Exported Bash builtin entrypoint (`stride [attach|detach|status]`).
///
/// # Safety
/// Called by Bash 5.x with either a null pointer or a valid `WORD_LIST*`. Never unwinds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn stride_builtin(list: *mut WordList) -> c_int {
    let mut rc = EXECUTION_FAILURE;
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rc = stride_builtin_inner(list);
    }));
    rc
}

fn stride_builtin_inner(list: *mut WordList) -> c_int {
    let sub = first_arg(list);
    match sub.as_deref() {
        Some("attach") => do_attach(),
        Some("detach") => do_detach(),
        Some("status") | None => do_status(),
        _ => EXECUTION_FAILURE,
    }
}

fn do_attach() -> c_int {
    let mut guard = lock_state();
    if guard.session.attached {
        return EXECUTION_SUCCESS;
    }
    let Some((syms, ver)) = resolve_bash_syms() else {
        return EXECUTION_FAILURE;
    };
    let env = collect_bash_env(syms.get_string_value);
    guard.session.bash_version = ver;
    if let Some(names) = shell_command_names() {
        guard.session.path_cache.set_shell_names(names);
    }
    let _ = guard.session.on_prompt_start(&env);
    guard.session.attached = true;

    // SAFETY: Replacing Readline hook pointers on Bash's main thread after saving originals.
    unsafe {
        *syms.rl_startup_hook = Some(stride_startup_hook);
        *syms.rl_redisplay_function = Some(stride_redisplay_hook);
        *syms.rl_getc_function = Some(stride_getc_hook);
    }
    guard.syms = Some(syms);
    EXECUTION_SUCCESS
}

fn do_detach() -> c_int {
    let mut guard = lock_state();
    if let Some(syms) = guard.syms.take() {
        // SAFETY: Restoring original Bash Readline hook pointers saved during `attach`.
        unsafe {
            *syms.rl_startup_hook = syms.orig.startup;
            *syms.rl_redisplay_function = syms.orig.redisplay;
            *syms.rl_getc_function = syms.orig.getc;
        }
    }
    guard.session.attached = false;
    EXECUTION_SUCCESS
}

fn do_status() -> c_int {
    let guard = lock_state();
    let msg = if guard.session.attached {
        format!(
            "stride: attached (bash {}, index={} entries)\n",
            guard.session.bash_version,
            guard.session.index_entry_count()
        )
    } else {
        "stride: detached\n".to_string()
    };
    let _ = write(stdout(), msg.as_bytes());
    EXECUTION_SUCCESS
}

unsafe extern "C" fn stride_startup_hook() -> c_int {
    let mut rc: c_int = 0;
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rc = stride_startup_inner();
    }));
    rc
}

fn stride_startup_inner() -> c_int {
    let orig = {
        let mut guard = lock_state();
        let env_and_orig = guard
            .syms
            .as_ref()
            .map(|s| (collect_bash_env(s.get_string_value), s.orig.startup));
        if let Some((env, orig_fn)) = env_and_orig {
            if let Some(names) = shell_command_names() {
                guard.session.path_cache.set_shell_names(names);
            }
            if guard.session.on_prompt_start(&env) {
                let out = guard
                    .syms
                    .as_ref()
                    // SAFETY: Reading `rl_outstream` pointer from Bash Readline.
                    .map_or(ptr::null_mut(), |s| unsafe { *s.rl_outstream });
                // The cursor sits where the new prompt will be drawn; erase the stale rows.
                write_to_outstream(out, b"\x1b[J");
            }
            orig_fn
        } else {
            None
        }
    };
    if let Some(f) = orig {
        // SAFETY: Invoking the original Readline startup hook outside our lock.
        return unsafe { f() };
    }
    0
}

unsafe extern "C" fn stride_redisplay_hook() {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(stride_redisplay_inner));
}

fn stride_redisplay_inner() {
    let (call_orig, orig, outstream, bytes) = {
        let mut guard = lock_state();
        let Some((buf, cols, prompt_col, custom_prefix, orig_fn, out)) =
            guard.syms.as_ref().map(|s| {
                let (b, _) = read_rl_line(s);
                let (c, pc, cp) = read_layout_metrics(s);
                // SAFETY: Reading `rl_outstream` pointer from Bash Readline.
                let o = unsafe { *s.rl_outstream };
                (b, c, pc, cp, s.orig.redisplay, o)
            })
        else {
            return;
        };
        guard
            .session
            .set_layout_metrics(cols, prompt_col, custom_prefix);
        let (call_orig, bytes) = guard.session.plan_redisplay(&buf);
        (call_orig, orig_fn, out, bytes)
    };
    if call_orig && let Some(f) = orig {
        // SAFETY: Invoking Readline's own redisplay for initial PS1 rendering.
        unsafe { f() };
    }
    write_to_outstream(outstream, &bytes);
}

unsafe extern "C" fn stride_getc_hook(stream: *mut c_void) -> c_int {
    let mut ch: c_int = -1;
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ch = stride_getc_inner(stream);
    }));
    ch
}

fn stride_getc_inner(stream: *mut c_void) -> c_int {
    let (orig_getc, has_replace) = {
        let guard = lock_state();
        match guard.syms.as_ref() {
            Some(s) => (s.orig.getc, s.opt.rl_replace_line.is_some()),
            None => (None, false),
        }
    };
    let Some(read_byte) = orig_getc else {
        return -1;
    };
    if !has_replace {
        // SAFETY: Fallback when `rl_replace_line` is unavailable.
        return unsafe { read_byte(stream) };
    }

    loop {
        if let Some(rl_ch) = drain_pending_events() {
            return rl_ch;
        }
        // Slow `$PATH` mounts are read here, one directory per pass and only while no key
        // is waiting, so neither the prompt nor typing waits for `/mnt/c` (ADR-0005). A
        // signal caught meanwhile is delivered before the next blocking read.
        loop {
            deliver_pending_signal();
            if stream_has_input(stream, 0) || !lock_state().session.path_cache.scan_pending() {
                break;
            }
        }
        let Some(got_event) = read_next_decoded_event(stream, read_byte) else {
            return -1;
        };
        if !got_event {
            continue;
        }
    }
}

fn read_next_decoded_event(stream: *mut c_void, read_byte: GetcFn) -> Option<bool> {
    // SAFETY: Calling original Readline `rl_getc` outside our mutex so signals work cleanly.
    let first = unsafe { read_byte(stream) };
    if first < 0 {
        return None;
    }
    let b0 = u8::try_from(first).unwrap_or(0);
    let ready = lock_state().session.input.feed_byte(b0);
    if ready {
        return Some(true);
    }

    let mut steps: usize = 0;
    while steps < 65_536 {
        steps = steps.saturating_add(1);
        let timeout_ms = if b0 == 0x1b && steps == 1 { 20 } else { 50 };
        if !stream_has_input(stream, timeout_ms) {
            return Some(lock_state().session.input.flush_escape());
        }
        // SAFETY: `stream_has_input` confirmed a follow-up byte is ready on `stream`.
        let next = unsafe { read_byte(stream) };
        if next < 0 {
            return None;
        }
        let bn = u8::try_from(next).unwrap_or(0);
        if lock_state().session.input.feed_byte(bn) {
            return Some(true);
        }
    }
    Some(false)
}

fn drain_pending_events() -> Option<c_int> {
    loop {
        let step_and_out = {
            let mut guard = lock_state();
            let ev = guard.session.input.pop_event()?;
            if let Some((cols, prompt_col, custom_prefix)) =
                guard.syms.as_ref().map(read_layout_metrics)
            {
                guard
                    .session
                    .set_layout_metrics(cols, prompt_col, custom_prefix);
            }
            let mut step = guard.session.handle_input_event(ev);
            if let SessionStep::QueryCompreply {
                ref cmd,
                ref text,
                start,
                end,
            } = step
            {
                let extra = guard
                    .syms
                    .as_ref()
                    .map(|s| query_lazy_compreply(s, cmd, text, start, end))
                    .unwrap_or_default();
                step = guard.session.complete_with_compreply(&extra);
            }
            let out = guard
                .syms
                .as_ref()
                // SAFETY: Reading `rl_outstream` pointer from Bash Readline.
                .map_or(ptr::null_mut(), |s| unsafe { *s.rl_outstream });
            let buf_snap = guard.session.editor.buffer().to_string();
            let pt_snap = guard.session.editor.cursor().byte_pos;
            match &step {
                SessionStep::Redraw(_) | SessionStep::QueryCompreply { .. } => {
                    if let Some(s) = guard.syms.as_ref() {
                        sync_rl_buffer(s, &buf_snap, pt_snap);
                    }
                }
                SessionStep::Submit { cmd, .. } => {
                    if let Some(s) = guard.syms.as_ref() {
                        sync_rl_buffer(s, cmd, cmd.len());
                    }
                }
                SessionStep::PassToReadline { sync_buf: true, .. } => {
                    if let Some(s) = guard.syms.as_ref() {
                        sync_rl_buffer(s, &buf_snap, pt_snap);
                    }
                }
                SessionStep::PassToReadline {
                    sync_buf: false, ..
                } => {}
            }
            (step, out)
        };

        match step_and_out.0 {
            SessionStep::Redraw(bytes) => {
                write_to_outstream(step_and_out.1, &bytes);
            }
            SessionStep::QueryCompreply { .. } => {}
            SessionStep::Submit { bytes, .. } => {
                write_to_outstream(step_and_out.1, &bytes);
                return Some(c_int::from(b'\r'));
            }
            SessionStep::PassToReadline { bytes, rl_byte, .. } => {
                write_to_outstream(step_and_out.1, &bytes);
                return Some(c_int::from(rl_byte));
            }
        }
    }
}
