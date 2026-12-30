//! Pure domain crate for `seam` (RFC-0003, Milestone M2).
//!
//! Locked at `effects = []` and `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

pub mod histogram;
pub mod hunks;
pub mod intern;
pub mod model;
mod myers;

pub use histogram::{
    DiffScript, MAX_CHAIN_LEN, MAX_HIST_DEPTH, MYERS_D_CAP, apply_edit_script, diff_buffers,
    diff_ids,
};
pub use hunks::{coalesce_hunks, slide_ambiguous_clusters};
pub use intern::{
    BINARY_SNIFF_LEN, FileLines, LineInterner, MAX_DIFF_BYTES, MAX_DIFF_LINES, hash_bytes,
    is_binary_blob, normalize_line, reconstruct_bytes, split_lines,
};
pub use model::{
    ByteSpan, ContextRadius, DiffAlgorithm, DiffLine, EditOp, FileDiff, FileMeta, FilePayload,
    FileStatus, Hunk, LineId, LineOrigin, Region, TextDiffPayload, WhitespaceMode, git_hunk_start,
};

/// Crate version marker for workspace harness verification.
#[must_use]
pub const fn domain_name() -> &'static str {
    "collet-diff"
}
