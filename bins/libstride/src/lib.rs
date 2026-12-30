//! Clean-room MIT Bash 5.x loadable builtin ABI skeleton (`libstride.so`, RFC-0004).
//!
//! This is the only crate in the workspace permitted `unsafe`/`ffi` effects, strictly
//! confined to the thin C ABI descriptors exported via `libstride.map`.

#![deny(unsafe_code)]

use core::ffi::{c_char, c_int};
use core::ptr;

/// Bash `EXECUTION_SUCCESS` return code.
pub const EXECUTION_SUCCESS: c_int = 0;

/// Bash `EXECUTION_FAILURE` return code.
pub const EXECUTION_FAILURE: c_int = 1;

/// Bash `BUILTIN_ENABLED` flag bit.
const BUILTIN_ENABLED: c_int = 0x01;

/// Opaque Bash `WORD_LIST` forward declaration.
#[repr(C)]
pub struct WordList {
    _private: [u8; 0],
}

/// C callback signature expected by Bash 5.x loadable builtins.
pub type BuiltinFn = unsafe extern "C" fn(list: *mut WordList) -> c_int;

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

static BUILTIN_NAME: &[u8] = b"stride\0";
static SHORT_DOC: &[u8] = b"stride [attach|detach|status]\0";
static LONG_DOC_LINE: &[u8] = b"Collet Stride Bash 5.x zero-fork Readline companion.\0";

/// Sync wrapper for the static C string array terminated by NULL.
#[repr(transparent)]
struct DocTable([*const c_char; 2]);

// SAFETY: `DocTable` stores pointers to immutable `'static` NUL-terminated byte literals.
#[allow(unsafe_code)]
unsafe impl Sync for DocTable {}

static LONG_DOC: DocTable = DocTable([LONG_DOC_LINE.as_ptr().cast::<c_char>(), ptr::null()]);

/// Exported Bash builtin entrypoint (`stride`). Never unwinds across FFI.
///
/// # Safety
/// Called by Bash 5.x with either a null pointer or a valid `WORD_LIST*`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn stride_builtin(_list: *mut WordList) -> c_int {
    let _ = collet_index::domain_name;
    EXECUTION_SUCCESS
}

/// Exported Bash builtin descriptor inspected and updated by `enable -f libstride.so stride`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub static mut stride_struct: BashBuiltin = BashBuiltin {
    name: BUILTIN_NAME.as_ptr().cast::<c_char>(),
    function: Some(stride_builtin),
    flags: BUILTIN_ENABLED,
    long_doc: LONG_DOC.0.as_ptr(),
    short_doc: SHORT_DOC.as_ptr().cast::<c_char>(),
    handle: ptr::null(),
};
