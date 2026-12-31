//! Pure domain crate for `reel` — Above-Shell Zero-Emulation PTY Transcript Relay
//! (RFC-0013, Milestone M9, Issue #47).
//!
//! Locked at `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing,
//! and zero dependency on `collet-tui` or `collet-index`.

#![forbid(unsafe_code)]

pub mod loc;
pub mod own;
pub mod proc_stat;
pub mod query;
pub mod ring;
pub mod schema;
pub mod segmenter;

pub use loc::extract_locs;
pub use own::is_reel_query_command;
pub use proc_stat::{ProcStatIdentity, format_reel_key, parse_proc_stat_identity};
pub use query::{
    BlockSelector, OutputMode, format_block_output, format_block_table, parse_out_selector,
    resolve_blocks,
};
pub use ring::{
    MAX_BLOCK_BYTES, MAX_BLOCKS, MAX_TOTAL_BYTES, ReelBlockEntry, ReelRing, ReelRingLimits,
};
pub use schema::{
    BlockQueryNth, REEL_BLOCK_SCHEMA_V1, REEL_STATS_SCHEMA_V1, ReelBlockV1, ReelSessionV1,
    ReelStatsV1,
};
pub use segmenter::{
    ActiveBlock, MAX_ESC_LEN, Osc133Segmenter, SealedSpan, cap_head_tail, decode_base64_lossy,
};

/// Crate version marker for workspace harness verification.
#[must_use]
pub const fn domain_name() -> &'static str {
    "collet-reel"
}
