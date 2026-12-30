//! Pure domain crate for `gauge` (RFC-0002, Milestone M1).
//!
//! Locked at `effects = []` and `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

/// Crate version marker for M0 workspace harness verification.
#[must_use]
pub const fn domain_name() -> &'static str {
    "collet-proc"
}
