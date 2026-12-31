//! Clean-room MIT Bash 5.x loadable builtin (`libstride.so`, RFC-0004 §2.5, Issue #22).
//!
//! Strictly confines `unsafe` / `ffi` to [`ffi`]; all session state, Tier 1 prefix
//! autosuggestion, live highlighting, and 2D multiline completeness logic live in
//! `#![forbid(unsafe_code)]` [`session`] and pure `collet-index`.

#![deny(unsafe_code)]

mod bash_abi;
mod caches;
mod complete_fs;
pub mod complete_popup;
mod ffi;
mod path_cache;
pub mod render_2d;
pub mod session;

pub use bash_abi::{
    BashBuiltin, BuiltinFn, EXECUTION_FAILURE, EXECUTION_SUCCESS, WordDesc, WordList,
};
pub use ffi::{stride_builtin, stride_struct};
