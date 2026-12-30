//! Isolated clean-room MIT Bash 5.x C-ABI shim (`libstride.so`, RFC-0004 §2.5, Issue #22).
//!
//! This is the ONLY file in the entire workspace permitted `unsafe` / `ffi` effects.
//! Exports strictly `{stride_struct, stride_builtin}` via `libstride.map`, enforces
//! `deny_extern_c_unwind = true`, and resolves all Bash 5.x Readline symbols dynamically
//! via `dlsym(RTLD_DEFAULT, ...)` with clean `EXECUTION_FAILURE` degradation on mismatch.

#![allow(unsafe_code)]

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;
use std::sync::{Mutex, OnceLock};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::write;
use rustix::stdio::stdout;

use crate::session::{BashPromptEnv, StrideSession};

/// Bash `EXECUTION_SUCCESS` return code.
pub const EXECUTION_SUCCESS: c_int = 0;

/// Bash `EXECUTION_FAILURE` return code.
pub const EXECUTION_FAILURE: c_int = 1;

/// Bash `BUILTIN_ENABLED` flag bit.
const BUILTIN_ENABLED: c_int = 0x01;

/// `RTLD_DEFAULT` on glibc Linux (`(void *)0`).
const RTLD_DEFAULT: *mut c_void = ptr::null_mut();

/// Clean-room layout matching Bash 5.x `WORD_DESC`.
#[repr(C)]
pub struct WordDesc {
    pub word: *mut c_char,
    pub flags: c_int,
}

/// Clean-room layout matching Bash 5.x `WORD_LIST`.
#[repr(C)]
pub struct WordList {
    pub next: *mut WordList,
    pub word: *mut WordDesc,
}

/// C callback signature expected by Bash 5.x loadable builtins.
pub type BuiltinFn = unsafe extern "C" fn(list: *mut WordList) -> c_int;

type VoidFn = unsafe extern "C" fn();
type HookFn = unsafe extern "C" fn() -> c_int;
type GetcFn = unsafe extern "C" fn(stream: *mut c_void) -> c_int;
type GetStringValueFn = unsafe extern "C" fn(name: *const c_char) -> *const c_char;

/// Clean-room layout matching Bash 5.x `struct builtin`.
#[repr(C)]
pub struct BashBuiltin {
    pub name: *const c_char,
    pub function: Option<BuiltinFn>,
    pub flags: c_int,
    pub long_doc: *const *const c_char,
    pub short_doc: *const c_char,
    pub handle: *const c_char,
}

#[link(name = "dl")]
unsafe extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

unsafe extern "C" {
    fn fileno(stream: *mut c_void) -> c_int;
    fn fflush(stream: *mut c_void) -> c_int;
}

/// Resolved Bash 5.x Readline symbol table (all validated non-null during `attach`).
struct BashSyms {
    get_string_value: GetStringValueFn,
    rl_line_buffer: *mut *mut c_char,
    rl_point: *mut c_int,
    rl_end: *mut c_int,
    rl_outstream: *mut *mut c_void,
    rl_getc_function: *mut Option<GetcFn>,
    rl_redisplay_function: *mut Option<VoidFn>,
    rl_startup_hook: *mut Option<HookFn>,
    orig_getc: Option<GetcFn>,
    orig_redisplay: Option<VoidFn>,
    orig_startup: Option<HookFn>,
}

// SAFETY: Bash is strictly single-threaded; pointers refer to process-global Bash symbols
// accessed only under `STATE` mutex on Bash's main thread.
unsafe impl Send for BashSyms {}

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

fn first_arg(list: *mut WordList) -> Option<String> {
    if list.is_null() {
        return None;
    }
    // SAFETY: Bash passes a valid `WORD_LIST*` node when non-null.
    let desc = unsafe { (*list).word };
    if desc.is_null() {
        return None;
    }
    // SAFETY: `desc` is non-null and points to a Bash `WORD_DESC`.
    let word_ptr = unsafe { (*desc).word };
    if word_ptr.is_null() {
        return None;
    }
    // SAFETY: Bash `WORD_DESC.word` is a NUL-terminated C string.
    let cstr = unsafe { CStr::from_ptr(word_ptr) };
    Some(cstr.to_string_lossy().into_owned())
}

fn resolve_sym(name: &'static [u8]) -> Option<*mut c_void> {
    // SAFETY: `name` is a static NUL-terminated symbol name; `RTLD_DEFAULT` searches the host Bash image.
    let ptr = unsafe { dlsym(RTLD_DEFAULT, name.as_ptr().cast::<c_char>()) };
    if ptr.is_null() { None } else { Some(ptr) }
}

fn read_bash_var(get_sv: GetStringValueFn, name: &'static [u8]) -> Option<String> {
    // SAFETY: `get_sv` is Bash's `get_string_value`; `name` is a static NUL-terminated C string.
    let ptr = unsafe { get_sv(name.as_ptr().cast::<c_char>()) };
    if ptr.is_null() {
        return None;
    }
    // SAFETY: Non-null return from Bash `get_string_value` is a NUL-terminated C string.
    let cstr = unsafe { CStr::from_ptr(ptr) };
    let val = cstr.to_string_lossy().into_owned();
    if val.is_empty() { None } else { Some(val) }
}

fn resolve_bash_syms() -> Option<(BashSyms, String)> {
    let get_sv_raw = resolve_sym(b"get_string_value\0")?;
    // SAFETY: `get_string_value` has C signature `const char *(*)(const char *)`.
    let get_string_value: GetStringValueFn = unsafe { core::mem::transmute(get_sv_raw) };
    let ver = read_bash_var(get_string_value, b"BASH_VERSION\0")?;
    if !StrideSession::verify_bash_version(&ver) {
        return None;
    }

    let rl_line_buffer = resolve_sym(b"rl_line_buffer\0")?.cast::<*mut c_char>();
    let rl_point = resolve_sym(b"rl_point\0")?.cast::<c_int>();
    let rl_end = resolve_sym(b"rl_end\0")?.cast::<c_int>();
    let rl_outstream = resolve_sym(b"rl_outstream\0")?.cast::<*mut c_void>();
    let rl_getc_function = resolve_sym(b"rl_getc_function\0")?.cast::<Option<GetcFn>>();
    let rl_redisplay_function = resolve_sym(b"rl_redisplay_function\0")?.cast::<Option<VoidFn>>();
    let rl_startup_hook = resolve_sym(b"rl_startup_hook\0")?.cast::<Option<HookFn>>();

    // SAFETY: Each pointer was resolved from Bash's Readline global symbol table.
    let (orig_getc, orig_redisplay, orig_startup) =
        unsafe { (*rl_getc_function, *rl_redisplay_function, *rl_startup_hook) };

    Some((
        BashSyms {
            get_string_value,
            rl_line_buffer,
            rl_point,
            rl_end,
            rl_outstream,
            rl_getc_function,
            rl_redisplay_function,
            rl_startup_hook,
            orig_getc,
            orig_redisplay,
            orig_startup,
        },
        ver,
    ))
}

fn collect_bash_env(get_sv: GetStringValueFn) -> BashPromptEnv {
    let home = read_bash_var(get_sv, b"HOME\0").unwrap_or_default();
    let index_path = read_bash_var(get_sv, b"STRIDE_INDEX\0")
        .or_else(|| {
            read_bash_var(get_sv, b"XDG_RUNTIME_DIR\0")
                .map(|d| format!("{d}/collet/stride-index.bin"))
        })
        .or_else(|| {
            read_bash_var(get_sv, b"XDG_CACHE_HOME\0")
                .map(|d| format!("{d}/collet/stride-index.bin"))
        })
        .unwrap_or_else(|| format!("{home}/.cache/collet/stride-index.bin"));

    BashPromptEnv {
        pwd: read_bash_var(get_sv, b"PWD\0").unwrap_or_default(),
        home,
        path: read_bash_var(get_sv, b"PATH\0").unwrap_or_default(),
        index_path,
        grove_id: read_bash_var(get_sv, b"CONTAINER_ID\0").unwrap_or_default(),
        no_color: read_bash_var(get_sv, b"NO_COLOR\0").is_some(),
        term: read_bash_var(get_sv, b"TERM\0"),
        colorterm: read_bash_var(get_sv, b"COLORTERM\0"),
        palette_hint: read_bash_var(get_sv, b"COLLET_PALETTE\0"),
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
            *syms.rl_startup_hook = syms.orig_startup;
            *syms.rl_redisplay_function = syms.orig_redisplay;
            *syms.rl_getc_function = syms.orig_getc;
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

fn read_rl_line(syms: &BashSyms) -> (String, usize) {
    // SAFETY: `rl_line_buffer`, `rl_end`, `rl_point` are valid Readline globals during hooks.
    unsafe {
        let ptr = *syms.rl_line_buffer;
        let end = (*syms.rl_end).max(0);
        let point = (*syms.rl_point).max(0);
        if ptr.is_null() || end == 0 {
            return (String::new(), 0);
        }
        let len = usize::try_from(end).unwrap_or(0);
        let pt = usize::try_from(point).unwrap_or(0).min(len);
        let slice = core::slice::from_raw_parts(ptr.cast::<u8>(), len);
        (String::from_utf8_lossy(slice).into_owned(), pt)
    }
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
            .map(|s| (collect_bash_env(s.get_string_value), s.orig_startup));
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
            Some(s) => (s.orig_redisplay, unsafe { *s.rl_outstream }),
            None => (None, ptr::null_mut()),
        }
    };
    if let Some(f) = orig {
        // SAFETY: Invoking Readline's own redisplay first preserves prompt & cursor math.
        unsafe { f() };
    }
    let overlay = {
        let Ok(guard) = state_lock().lock() else {
            return;
        };
        let Some(syms) = guard.syms.as_ref() else {
            return;
        };
        let (buf, pt) = read_rl_line(syms);
        let mut bytes = Vec::with_capacity(128);
        guard.session.render_overlay(&buf, pt, &mut bytes);
        bytes
    };
    if !overlay.is_empty() && !outstream.is_null() {
        // SAFETY: Flushing `rl_outstream` and writing ANSI overlay directly to its underlying fd.
        unsafe {
            let _ = fflush(outstream);
            let raw_fd = fileno(outstream);
            if raw_fd >= 0 {
                let fd = rustix::fd::BorrowedFd::borrow_raw(raw_fd);
                let _ = write(fd, &overlay);
            }
        }
    }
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
        guard.syms.as_ref().and_then(|s| s.orig_getc)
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

fn stream_has_input(stream: *mut c_void, timeout_ms: i64) -> bool {
    if stream.is_null() {
        return false;
    }
    // SAFETY: `stream` is Bash's valid `FILE*` `rl_instream`.
    let raw_fd = unsafe { fileno(stream) };
    if raw_fd < 0 {
        return false;
    }
    // SAFETY: `raw_fd` is valid for the duration of this synchronous `poll` call.
    let fd = unsafe { rustix::fd::BorrowedFd::borrow_raw(raw_fd) };
    let mut fds = [PollFd::from_borrowed_fd(fd, PollFlags::IN)];
    let ts = Timespec {
        tv_sec: 0,
        tv_nsec: timeout_ms.saturating_mul(1_000_000),
    };
    poll(&mut fds, Some(&ts)).is_ok()
        && fds
            .first()
            .is_some_and(|p| p.revents().contains(PollFlags::IN))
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
    let Ok(mut guard) = state_lock().lock() else {
        return raw_ch;
    };
    let Some((buf, pt)) = guard.syms.as_ref().map(read_rl_line) else {
        return raw_ch;
    };
    if pt == buf.len()
        && let Some(indent_seq) = guard.session.check_enter_multiline(&buf)
    {
        guard.session.push_replay_bytes(indent_seq.as_bytes());
        if let Some(first) = guard.session.pop_replay_byte() {
            return c_int::from(first);
        }
    }
    raw_ch
}
