//! Tier 3 synchronous `/dev/tty` edge adapter crate (RFC-0001 §3.5).

#![forbid(unsafe_code)]

/// Crate marker for M0 workspace bootstrap.
#[must_use]
pub const fn adapter_name() -> &'static str {
    "collet-tty"
}
