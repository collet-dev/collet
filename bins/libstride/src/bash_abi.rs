//! Clean-room MIT Bash 5.x C-ABI struct layouts, dynamic symbol resolution,
//! and low-level Readline I/O helpers (`libstride.so`).

#![allow(unsafe_code)]

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::ptr;
use core::sync::atomic::{AtomicU64, Ordering};
use std::ffi::CString;

use collet_index::parse_keymap_mode;
use collet_term::{display_width_sanitized, strip_readline_ignored};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::write;

use crate::session::{BashPromptEnv, StrideSession};

/// Bash `EXECUTION_SUCCESS` return code.
pub const EXECUTION_SUCCESS: c_int = 0;

/// Bash `EXECUTION_FAILURE` return code.
pub const EXECUTION_FAILURE: c_int = 1;

/// Bash `BUILTIN_ENABLED` flag bit.
pub const BUILTIN_ENABLED: c_int = 0x01;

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

pub(crate) type VoidFn = unsafe extern "C" fn();
pub(crate) type HookFn = unsafe extern "C" fn() -> c_int;
pub(crate) type GetcFn = unsafe extern "C" fn(stream: *mut c_void) -> c_int;
pub(crate) type GetStringValueFn = unsafe extern "C" fn(name: *const c_char) -> *const c_char;
pub(crate) type ScreenSizeFn = unsafe extern "C" fn(rows: *mut c_int, cols: *mut c_int);
pub(crate) type ReplaceLineFn = unsafe extern "C" fn(text: *const c_char, clear_undo: c_int);
pub(crate) type ProgCompleteFn = unsafe extern "C" fn(
    cmd: *const c_char,
    text: *const c_char,
    start: c_int,
    end: c_int,
    foundp: *mut c_int,
) -> *mut *mut c_char;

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
    fn free(ptr: *mut c_void);
    fn clock_gettime(clock: c_int, ts: *mut Timespec) -> c_int;
}

/// `CLOCK_REALTIME` and `CLOCK_MONOTONIC` on Linux.
const CLOCK_REALTIME: c_int = 0;
const CLOCK_MONOTONIC: c_int = 1;

/// Microseconds on the monotonic clock.
pub(crate) fn monotonic_us() -> u64 {
    clock_us(CLOCK_MONOTONIC)
}

/// Wall-clock time in Unix milliseconds.
pub(crate) fn realtime_ms() -> u64 {
    clock_us(CLOCK_REALTIME) / 1_000
}

/// Read `clock` in microseconds.
///
/// libc is called directly: rustix's `clock_gettime` links its vDSO parser and `std`'s
/// `Instant` its error formatting, each about 2 KiB of the 512 KiB budget.
fn clock_us(clock: c_int) -> u64 {
    let mut ts = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` is a valid, writable `struct timespec` (two 64-bit fields on the
    // 64-bit Linux targets this library builds for) for the duration of the call.
    let rc = unsafe { clock_gettime(clock, &raw mut ts) };
    if rc != 0 {
        return 0;
    }
    let secs = u64::try_from(ts.tv_sec).unwrap_or(0);
    let nsec = u64::try_from(ts.tv_nsec).unwrap_or(0);
    secs.saturating_mul(1_000_000).saturating_add(nsec / 1_000)
}

/// Saved original Bash Readline hook pointers restored on `detach`.
pub(crate) struct OrigHooks {
    pub getc: Option<GetcFn>,
    pub redisplay: Option<VoidFn>,
    pub startup: Option<HookFn>,
}

/// Optional Readline & programmable-completion symbols resolved opportunistically on Bash 5.x.
pub(crate) struct OptionalSyms {
    pub rl_prompt: Option<*mut *mut c_char>,
    pub rl_get_screen_size: Option<ScreenSizeFn>,
    pub rl_replace_line: Option<ReplaceLineFn>,
    pub prog_complete: Option<ProgCompleteFn>,
    pub prog_completion_enabled: Option<*const c_int>,
}

/// Resolved Bash 5.x Readline symbol table (`10` fields <= 12).
pub(crate) struct BashSyms {
    pub get_string_value: GetStringValueFn,
    pub rl_line_buffer: *mut *mut c_char,
    pub rl_point: *mut c_int,
    pub rl_end: *mut c_int,
    pub rl_outstream: *mut *mut c_void,
    pub rl_getc_function: *mut Option<GetcFn>,
    pub rl_redisplay_function: *mut Option<VoidFn>,
    pub rl_startup_hook: *mut Option<HookFn>,
    pub opt: OptionalSyms,
    pub orig: OrigHooks,
}

// SAFETY: Bash is strictly single-threaded; pointers refer to process-global Bash symbols
// accessed only under `STATE` mutex on Bash's main thread.
unsafe impl Send for BashSyms {}

pub(crate) fn first_arg(list: *mut WordList) -> Option<String> {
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

pub(crate) fn resolve_sym(name: &'static [u8]) -> Option<*mut c_void> {
    // SAFETY: `name` is a static NUL-terminated symbol name; `RTLD_DEFAULT` searches the host Bash image.
    let ptr = unsafe { dlsym(RTLD_DEFAULT, name.as_ptr().cast::<c_char>()) };
    if ptr.is_null() { None } else { Some(ptr) }
}

/// Let Readline act on a signal it caught while this library, not `rl_getc`, was running.
///
/// `rl_getc` runs the application's signal hook only after an interrupted `read()`. A
/// `Ctrl-C` that lands during the idle `$PATH` pass would otherwise be acknowledged but
/// leave Bash waiting for one more key before it shows a new prompt. This repeats what
/// `rl_getc` does on `EINTR`; for `SIGINT` Bash's hook jumps to its top level and does
/// not return, so the caller must hold no lock.
pub(crate) fn deliver_pending_signal() {
    let (Some(pending), Some(check), Some(hook)) = (
        resolve_sym(b"rl_pending_signal\0"),
        resolve_sym(b"rl_check_signals\0"),
        resolve_sym(b"rl_signal_event_hook\0"),
    ) else {
        return;
    };
    // SAFETY: Readline declares `int rl_pending_signal(void)`.
    let pending: HookFn = unsafe { core::mem::transmute(pending) };
    // SAFETY: Readline declares `void rl_check_signals(void)`.
    let check: VoidFn = unsafe { core::mem::transmute(check) };
    // SAFETY: Both are Readline entry points taking no arguments, called on Bash's thread.
    if unsafe { pending() } == 0 {
        return;
    }
    // SAFETY: As above; `rl_signal_event_hook` is a `rl_hook_func_t *` variable, read after
    // `rl_check_signals` because Bash installs its hook from the signal handler.
    unsafe {
        check();
        if let Some(run) = *hook.cast::<Option<HookFn>>() {
            run();
        }
    }
}

/// Clean-room layout matching Bash 5.x `BUCKET_CONTENTS` (`hashlib.h`).
#[repr(C)]
struct HashBucket {
    next: *const HashBucket,
    key: *const c_char,
    data: *const c_void,
    khash: c_uint,
    times_found: c_int,
}

/// Clean-room layout matching Bash 5.x `HASH_TABLE` (`hashlib.h`).
#[repr(C)]
struct HashTable {
    buckets: *const *const HashBucket,
    nbuckets: c_int,
    nentries: c_int,
}

/// Bash's tables of aliases and of functions, keyed by name.
const SHELL_TABLES: [&[u8]; 2] = [b"aliases\0", b"shell_functions\0"];

/// Fingerprint of the names in [`SHELL_TABLES`] when they were last copied.
static SHELL_NAMES_SEEN: AtomicU64 = AtomicU64::new(0);

/// Visit every entry of one of Bash's hash tables, in bucket order.
fn walk_shell_table(table: &'static [u8], visit: &mut dyn FnMut(&HashBucket)) {
    let Some(var) = resolve_sym(table) else {
        return;
    };
    // SAFETY: `aliases` and `shell_functions` are `HASH_TABLE *` globals of Bash, NULL until
    // the first alias or function exists. They are read on Bash's thread from a Readline
    // hook, when no command is running that could change them; nothing is written.
    unsafe {
        let table = *var.cast::<*const HashTable>();
        if table.is_null() || (*table).buckets.is_null() {
            return;
        }
        // A bucket count outside this range means the struct is not the one declared here.
        let slots = usize::try_from((*table).nbuckets).unwrap_or(0);
        if slots > 1 << 20 {
            return;
        }
        for slot in 0..slots {
            let mut item = *(*table).buckets.add(slot);
            while !item.is_null() {
                visit(&*item);
                item = (*item).next;
            }
        }
    }
}

/// Names of the aliases and of the functions this Bash holds, when they changed since the
/// last call; `None` otherwise.
///
/// Bash looks a command word up as an alias, then a function, then a builtin, then on
/// `$PATH`; without the first two an alias would be painted as an unknown command and
/// never proposed. The names are read from Bash's own tables in memory: no fork, no I/O.
/// A prompt pays one pass over the stored key hashes (measured: 40 µs for 500 names,
/// 0.25 ms for 3,500); the names are copied only when that fingerprint differs.
/// `all_aliases()` and `all_shell_functions()` are not used: they sort on every call,
/// which took 23–33 ms for 3,500 functions.
pub(crate) fn shell_command_names() -> Option<[Vec<String>; 2]> {
    let mut seen: u64 = 0;
    for table in SHELL_TABLES {
        walk_shell_table(table, &mut |item| {
            seen = (seen ^ u64::from(item.khash)).wrapping_mul(0x0100_0000_01b3);
        });
        // Keeps `alias x` and `x() { ...; }` apart.
        seen = seen.wrapping_mul(31).wrapping_add(7);
    }
    if SHELL_NAMES_SEEN.swap(seen, Ordering::Relaxed) == seen {
        return None;
    }
    Some(SHELL_TABLES.map(|table| {
        let mut names = Vec::new();
        walk_shell_table(table, &mut |item| {
            if !item.key.is_null() {
                // SAFETY: a bucket key is the NUL-terminated name Bash hashed.
                let name = unsafe { CStr::from_ptr(item.key) };
                names.push(name.to_string_lossy().into_owned());
            }
        });
        names
    }))
}

pub(crate) fn read_bash_var(get_sv: GetStringValueFn, name: &'static [u8]) -> Option<String> {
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

pub(crate) fn resolve_bash_syms() -> Option<(BashSyms, String)> {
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
    let rl_prompt = resolve_sym(b"rl_prompt\0").map(|p| p.cast::<*mut c_char>());
    let rl_get_screen_size = resolve_sym(b"rl_get_screen_size\0").map(|raw| {
        // SAFETY: `rl_get_screen_size` has C signature `void (*)(int *, int *)`.
        unsafe { core::mem::transmute::<*mut c_void, ScreenSizeFn>(raw) }
    });
    let rl_replace_line = resolve_sym(b"rl_replace_line\0").map(|raw| {
        // SAFETY: `rl_replace_line` has C signature `void (*)(const char *, int)`.
        unsafe { core::mem::transmute::<*mut c_void, ReplaceLineFn>(raw) }
    });
    let prog_complete = resolve_sym(b"programmable_completions\0").map(|raw| {
        // SAFETY: Bash 5.x `programmable_completions` has signature `char **(*)(const char*, const char*, int, int, int*)`.
        unsafe { core::mem::transmute::<*mut c_void, ProgCompleteFn>(raw) }
    });
    let prog_completion_enabled =
        resolve_sym(b"prog_completion_enabled\0").map(|p| p.cast::<c_int>().cast_const());
    let rl_getc_function = resolve_sym(b"rl_getc_function\0")?.cast::<Option<GetcFn>>();
    let rl_redisplay_function = resolve_sym(b"rl_redisplay_function\0")?.cast::<Option<VoidFn>>();
    let rl_startup_hook = resolve_sym(b"rl_startup_hook\0")?.cast::<Option<HookFn>>();

    // SAFETY: Each pointer was resolved from Bash's Readline global symbol table.
    let (getc, redisplay, startup) =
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
            opt: OptionalSyms {
                rl_prompt,
                rl_get_screen_size,
                rl_replace_line,
                prog_complete,
                prog_completion_enabled,
            },
            orig: OrigHooks {
                getc,
                redisplay,
                startup,
            },
        },
        ver,
    ))
}

pub(crate) fn collect_bash_env(get_sv: GetStringValueFn) -> BashPromptEnv {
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

    let cols = read_bash_var(get_sv, b"COLUMNS\0")
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(80)
        .max(1);

    let keymap = read_bash_var(get_sv, b"STRIDE_KEYMAP\0")
        .map_or(collet_index::KeymapMode::Vi, |v| parse_keymap_mode(&v));
    let specs_dir = read_bash_var(get_sv, b"XDG_CONFIG_HOME\0")
        .map(|d| format!("{d}/collet/specs"))
        .unwrap_or_else(|| format!("{home}/.config/collet/specs"));

    BashPromptEnv {
        pwd: read_bash_var(get_sv, b"PWD\0").unwrap_or_default(),
        home,
        path: read_bash_var(get_sv, b"PATH\0").unwrap_or_default(),
        index_path,
        specs_dir,
        grove_id: read_bash_var(get_sv, b"CONTAINER_ID\0").unwrap_or_default(),
        no_color: read_bash_var(get_sv, b"NO_COLOR\0").is_some(),
        term: read_bash_var(get_sv, b"TERM\0"),
        colorterm: read_bash_var(get_sv, b"COLORTERM\0"),
        palette_hint: read_bash_var(get_sv, b"COLLET_THEME\0")
            .or_else(|| read_bash_var(get_sv, b"COLLET_PALETTE\0")),
        cols,
        keymap,
    }
}

pub(crate) fn read_rl_line(syms: &BashSyms) -> (String, usize) {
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

pub(crate) fn read_layout_metrics(syms: &BashSyms) -> (u16, usize, Option<String>) {
    let cols = if let Some(get_sz) = syms.opt.rl_get_screen_size {
        let mut r: c_int = 0;
        let mut c: c_int = 0;
        // SAFETY: `rl_get_screen_size` writes terminal rows/cols into valid stack pointers.
        unsafe { get_sz(&mut r, &mut c) };
        u16::try_from(c.max(1)).unwrap_or(80)
    } else {
        read_bash_var(syms.get_string_value, b"COLUMNS\0")
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(80)
            .max(1)
    };
    let (prompt_col, custom_prefix) = syms
        .opt
        .rl_prompt
        .and_then(|pp| {
            // SAFETY: `rl_prompt` points to Readline's current NUL-terminated prompt string.
            let p = unsafe { *pp };
            if p.is_null() {
                None
            } else {
                // SAFETY: Non-null `rl_prompt` is a valid C string owned by Readline.
                let raw = unsafe { CStr::from_ptr(p) }.to_string_lossy();
                let last_line = raw.rsplit('\n').next().unwrap_or(&raw);
                let visible =
                    strip_readline_ignored(last_line).unwrap_or_else(|| last_line.to_string());
                let w = display_width_sanitized(&visible);
                let custom = if visible == "▸ " || visible == "◂ " {
                    None
                } else {
                    Some(visible)
                };
                Some((w, custom))
            }
        })
        .unwrap_or((2, None));
    (cols, prompt_col, custom_prefix)
}

pub(crate) fn sync_rl_buffer(syms: &BashSyms, text: &str, point: usize) {
    let Some(replace_fn) = syms.opt.rl_replace_line else {
        return;
    };
    let safe_text = if text.as_bytes().contains(&0) {
        text.replace('\0', " ")
    } else {
        text.to_string()
    };
    let Ok(cstr) = CString::new(safe_text) else {
        return;
    };
    // SAFETY: `rl_replace_line` copies `cstr` into Readline's buffer and updates `rl_end`.
    unsafe {
        replace_fn(cstr.as_ptr(), 0);
        let end = (*syms.rl_end).max(0);
        let pt = c_int::try_from(point).unwrap_or(end).min(end);
        *syms.rl_point = pt;
    }
}

pub(crate) fn query_lazy_compreply(
    syms: &BashSyms,
    cmd: &str,
    text: &str,
    start: usize,
    end: usize,
) -> Vec<String> {
    let Some(func) = syms.opt.prog_complete else {
        return Vec::new();
    };
    if let Some(enabled_ptr) = syms.opt.prog_completion_enabled {
        // SAFETY: `prog_completion_enabled` is a Bash global `int`.
        if unsafe { *enabled_ptr } == 0 {
            return Vec::new();
        }
    }
    let Ok(c_cmd) = CString::new(cmd) else {
        return Vec::new();
    };
    let Ok(c_text) = CString::new(text) else {
        return Vec::new();
    };
    let mut found: c_int = 0;
    let s = c_int::try_from(start).unwrap_or(0);
    let e = c_int::try_from(end).unwrap_or(s);
    // SAFETY: Calling Bash's `programmable_completions` on Bash's main thread with valid C strings.
    let list = unsafe { func(c_cmd.as_ptr(), c_text.as_ptr(), s, e, &mut found) };
    if list.is_null() || found == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    // SAFETY: `list` is a NULL-terminated `char **` allocated by Bash; we copy and free each entry.
    unsafe {
        let mut idx: usize = 0;
        while idx < 128 {
            let entry = *list.add(idx);
            if entry.is_null() {
                break;
            }
            out.push(CStr::from_ptr(entry).to_string_lossy().into_owned());
            free(entry.cast::<c_void>());
            idx = idx.saturating_add(1);
        }
        free(list.cast::<c_void>());
    }
    out
}

pub(crate) fn write_to_outstream(outstream: *mut c_void, bytes: &[u8]) {
    if bytes.is_empty() || outstream.is_null() {
        return;
    }
    // SAFETY: Flushing `rl_outstream` and writing ANSI delta directly to its underlying fd.
    unsafe {
        let _ = fflush(outstream);
        let raw_fd = fileno(outstream);
        if raw_fd >= 0 {
            let fd = rustix::fd::BorrowedFd::borrow_raw(raw_fd);
            let _ = write(fd, bytes);
        }
    }
}

pub(crate) fn stream_has_input(stream: *mut c_void, timeout_ms: i64) -> bool {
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
