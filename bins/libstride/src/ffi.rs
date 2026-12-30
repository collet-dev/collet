//! Isolated clean-room MIT Bash 5.x C-ABI hooks (`libstride.so`, RFC-0004 §2.5, Issue #22 & #31).
//!
//! Exports strictly `{stride_struct, stride_builtin}` via `libstride.map`, enforces
//! `deny_extern_c_unwind = true`, and delegates all pure logic to `#![forbid(unsafe_code)]`
//! [`crate::session`].

#![allow(unsafe_code)]

use core::ffi::{c_char, c_int, c_void};
use core::ptr;
use std::sync::{Mutex, OnceLock};

use rustix::io::write;
use rustix::stdio::stdout;

use crate::bash_abi::{
    BUILTIN_ENABLED, BashBuiltin, BashSyms, EXECUTION_FAILURE, EXECUTION_SUCCESS, GetcFn, WordList,
    collect_bash_env, first_arg, read_layout_metrics, read_rl_line, resolve_bash_syms,
    stream_has_input, write_to_outstream,
};
use crate::session::StrideSession;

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
    let Ok(mut guard) = state_lock().lock() else {
        return EXECUTION_FAILURE;
    };
    if guard.session.attached {
        return EXECUTION_SUCCESS;
    }
    let Some((syms, ver)) = resolve_bash_syms() else {
        return EXECUTION_FAILURE;
    };
    let env = collect_bash_env(syms.get_string_value);
    guard.session.bash_version = ver;
    guard.session.on_prompt_start(&env);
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
    let Ok(mut guard) = state_lock().lock() else {
        return EXECUTION_FAILURE;
    };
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
    let Ok(guard) = state_lock().lock() else {
        return EXECUTION_FAILURE;
    };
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
        let Ok(mut guard) = state_lock().lock() else {
            return 0;
        };
        let env_and_orig = guard
            .syms
            .as_ref()
            .map(|s| (collect_bash_env(s.get_string_value), s.orig.startup));
        if let Some((env, orig_fn)) = env_and_orig {
            guard.session.on_prompt_start(&env);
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
    let (orig, outstream) = {
        let Ok(guard) = state_lock().lock() else {
            return;
        };
        match guard.syms.as_ref() {
            // SAFETY: Reading `rl_outstream` pointer from Bash Readline.
            Some(s) => (s.orig.redisplay, unsafe { *s.rl_outstream }),
            None => (None, ptr::null_mut()),
        }
    };
    if let Some(f) = orig {
        // SAFETY: Invoking Readline's own redisplay first preserves prompt & cursor math.
        unsafe { f() };
    }
    let overlay = {
        let Ok(mut guard) = state_lock().lock() else {
            return;
        };
        let Some((buf, pt, cols, prompt_col)) = guard.syms.as_ref().map(|s| {
            let (b, p) = read_rl_line(s);
            let (c, pc) = read_layout_metrics(s);
            (b, p, c, pc)
        }) else {
            return;
        };
        guard.session.set_layout_metrics(cols, prompt_col);
        let mut bytes = Vec::with_capacity(128);
        guard.session.render_overlay(&buf, pt, &mut bytes);
        bytes
    };
    write_to_outstream(outstream, &overlay);
}

unsafe extern "C" fn stride_getc_hook(stream: *mut c_void) -> c_int {
    let mut ch: c_int = -1;
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ch = stride_getc_inner(stream);
    }));
    ch
}

fn stride_getc_inner(stream: *mut c_void) -> c_int {
    let orig_getc = {
        let Ok(mut guard) = state_lock().lock() else {
            return -1;
        };
        if let Some(b) = guard.session.pop_replay_byte() {
            return c_int::from(b);
        }
        guard.syms.as_ref().and_then(|s| s.orig.getc)
    };
    let Some(f) = orig_getc else {
        return -1;
    };
    // SAFETY: Calling original Readline `rl_getc` outside our mutex so signals work cleanly.
    let ch = unsafe { f(stream) };
    if ch < 0 {
        return ch;
    }
    let byte = u8::try_from(ch).unwrap_or(0);
    if byte == 0x1b {
        return handle_escape_sequence(stream, f, ch);
    }
    if byte == b'\r' || byte == b'\n' {
        return handle_enter_byte(ch);
    }
    ch
}

fn handle_escape_sequence(stream: *mut c_void, orig_getc: GetcFn, raw_esc: c_int) -> c_int {
    let can_accept_ghost = {
        let Ok(guard) = state_lock().lock() else {
            return raw_esc;
        };
        guard.syms.as_ref().is_some_and(|s| {
            let (buf, pt) = read_rl_line(s);
            pt == buf.len() && guard.session.suggest_ghost(&buf).is_some()
        })
    };
    if !can_accept_ghost || !stream_has_input(stream, 15) {
        return raw_esc;
    }
    // SAFETY: `stream_has_input` confirmed a follow-up byte is ready on `stream`.
    let b2 = unsafe { orig_getc(stream) };
    if b2 < 0 {
        return raw_esc;
    }
    let u2 = u8::try_from(b2).unwrap_or(0);
    if u2 == b'f' {
        return accept_ghost_from_hook(false, &[u2], raw_esc);
    }
    if u2 == b'[' && stream_has_input(stream, 15) {
        // SAFETY: `stream_has_input` confirmed CSI final byte is ready on `stream`.
        let b3 = unsafe { orig_getc(stream) };
        if b3 >= 0 {
            let u3 = u8::try_from(b3).unwrap_or(0);
            if u3 == b'C' {
                return accept_ghost_from_hook(true, &[u2, u3], raw_esc);
            }
            if let Ok(mut guard) = state_lock().lock() {
                guard.session.push_replay_bytes(&[u2, u3]);
            }
            return raw_esc;
        }
    }
    if let Ok(mut guard) = state_lock().lock() {
        guard.session.push_replay_bytes(&[u2]);
    }
    raw_esc
}

fn accept_ghost_from_hook(full: bool, fallback_tail: &[u8], raw_esc: c_int) -> c_int {
    let Ok(mut guard) = state_lock().lock() else {
        return raw_esc;
    };
    let buf_opt = guard.syms.as_ref().map(|s| read_rl_line(s).0);
    if let Some(buf) = buf_opt {
        let accepted = if full {
            guard.session.queue_accept_ghost_full(&buf)
        } else {
            guard.session.queue_accept_ghost_word(&buf)
        };
        if accepted && let Some(first) = guard.session.pop_replay_byte() {
            return c_int::from(first);
        }
    }
    guard.session.push_replay_bytes(fallback_tail);
    raw_esc
}

fn handle_enter_byte(raw_ch: c_int) -> c_int {
    let (clear_bytes, outstream, replay_first) = {
        let Ok(mut guard) = state_lock().lock() else {
            return raw_ch;
        };
        let Some((buf, pt, cols, prompt_col, out)) = guard.syms.as_ref().map(|s| {
            let (b, p) = read_rl_line(s);
            let (c, pc) = read_layout_metrics(s);
            // SAFETY: Reading `rl_outstream` pointer from Bash Readline.
            let o = unsafe { *s.rl_outstream };
            (b, p, c, pc, o)
        }) else {
            return raw_ch;
        };
        if pt == buf.len()
            && let Some(indent_seq) = guard.session.check_enter_multiline(&buf)
        {
            guard.session.push_replay_bytes(indent_seq.as_bytes());
            let first = guard.session.pop_replay_byte().map(c_int::from);
            (Vec::new(), ptr::null_mut(), first)
        } else {
            guard.session.set_layout_metrics(cols, prompt_col);
            let mut bytes = Vec::with_capacity(64);
            guard.session.clear_overlay_on_submit(&buf, pt, &mut bytes);
            (bytes, out, None)
        }
    };
    write_to_outstream(outstream, &clear_bytes);
    replay_first.unwrap_or(raw_ch)
}
