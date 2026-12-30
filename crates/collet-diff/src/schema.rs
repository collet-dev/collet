//! Schema-locked `#[tauten::persisted]` wire contracts (`TAU-P001`) for `seam --json`,
//! `seam --json=full`, and `seam --jsonl` (RFC-0003 §3).
//!
//! Zero IEEE-754 floats on the wire; all ratios use integer basis points (`_bps`).
//! Every struct obeys `max_struct_fields <= 12`.

use collet_schema::{JsonEnvelope, Millis, ToolName};
use serde::{Deserialize, Serialize};

use crate::model::{
    ByteSpan, DiffAlgorithm, DiffLine, FileDiff, FilePayload, FileStatus, Hunk, LineOrigin,
};

/// Wire kind discriminator for full diff reports (`seam --json` / `seam --json=full`).
pub const KIND_DIFF_V1: &str = "seam.diff.v1";
/// Wire kind discriminator for per-file streaming records (`seam --jsonl`).
pub const KIND_FILE_DIFF_V1: &str = "seam.file_diff.v1";
/// Wire kind discriminator for trailing stream totals (`seam --jsonl`).
pub const KIND_TOTALS_V1: &str = "seam.totals.v1";

#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DiffSourceV1 {
    GitWorktree {
        head_oid: Option<String>,
    },
    GitStaged {
        head_oid: Option<String>,
    },
    GitRange {
        base_oid: String,
        head_oid: String,
        spec: String,
    },
    FilePair {
        old_path: String,
        new_path: String,
    },
    StdinPatch,
}

#[tauten::persisted]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffAlgorithmV1 {
    Histogram,
    MyersFallback,
}

#[tauten::persisted]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileStatusV1 {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
}

#[tauten::persisted]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineOriginV1 {
    Context,
    Addition,
    Deletion,
}

#[tauten::persisted]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByteSpanV1 {
    pub start_byte: u32,
    pub end_byte: u32,
}

#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLineV1 {
    pub origin: LineOriginV1,
    pub old_lineno: Option<u32>,
    pub new_lineno: Option<u32>,
    pub text: String,
    pub emphasis_byte_spans: Vec<ByteSpanV1>,
}

#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HunkV1 {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    pub header_context: Option<String>,
    pub lines_added: u32,
    pub lines_deleted: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<DiffLineV1>>,
}

#[tauten::persisted]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMetaV1 {
    pub old_mode_octal: Option<u32>,
    pub new_mode_octal: Option<u32>,
    pub similarity_bps: Option<u16>,
    pub old_size_bytes: Option<u64>,
    pub new_size_bytes: Option<u64>,
    pub old_eof_newline: bool,
    pub new_eof_newline: bool,
}

#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeamFileDiffV1 {
    pub status: FileStatusV1,
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub is_binary: bool,
    pub meta: FileMetaV1,
    pub lines_added: u32,
    pub lines_deleted: u32,
    pub hunks: Vec<HunkV1>,
}

#[tauten::persisted]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeamTotalsV1 {
    pub files_changed: u32,
    pub files_added: u32,
    pub files_deleted: u32,
    pub files_renamed: u32,
    pub files_binary: u32,
    pub hunks: u32,
    pub lines_added: u64,
    pub lines_deleted: u64,
}

#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeamDiffV1 {
    pub source: DiffSourceV1,
    pub algorithm: DiffAlgorithmV1,
    pub totals: SeamTotalsV1,
    pub files: Vec<SeamFileDiffV1>,
}

const fn map_algorithm(a: DiffAlgorithm) -> DiffAlgorithmV1 {
    match a {
        DiffAlgorithm::Histogram => DiffAlgorithmV1::Histogram,
        DiffAlgorithm::MyersFallback => DiffAlgorithmV1::MyersFallback,
    }
}

const fn map_status(s: FileStatus) -> FileStatusV1 {
    match s {
        FileStatus::Added => FileStatusV1::Added,
        FileStatus::Modified => FileStatusV1::Modified,
        FileStatus::Deleted => FileStatusV1::Deleted,
        FileStatus::Renamed => FileStatusV1::Renamed,
        FileStatus::Copied => FileStatusV1::Copied,
        FileStatus::TypeChanged => FileStatusV1::TypeChanged,
    }
}

const fn map_origin(o: LineOrigin) -> LineOriginV1 {
    match o {
        LineOrigin::Context => LineOriginV1::Context,
        LineOrigin::Addition => LineOriginV1::Addition,
        LineOrigin::Deletion => LineOriginV1::Deletion,
    }
}

fn map_span(s: ByteSpan) -> ByteSpanV1 {
    ByteSpanV1 {
        start_byte: s.start,
        end_byte: s.end,
    }
}

fn map_line(line: &DiffLine) -> DiffLineV1 {
    let raw = String::from_utf8_lossy(&line.content);
    DiffLineV1 {
        origin: map_origin(line.origin),
        old_lineno: line.old_lineno,
        new_lineno: line.new_lineno,
        text: collet_term::sanitize(&raw),
        emphasis_byte_spans: line.emphasis.iter().copied().map(map_span).collect(),
    }
}

fn map_hunk(h: &Hunk, include_lines: bool) -> HunkV1 {
    HunkV1 {
        old_start: h.old_start,
        old_count: h.old_count,
        new_start: h.new_start,
        new_count: h.new_count,
        header_context: h.header_context.as_deref().map(collet_term::sanitize),
        lines_added: h.lines_added,
        lines_deleted: h.lines_deleted,
        lines: if include_lines {
            Some(h.lines.iter().map(map_line).collect())
        } else {
            None
        },
    }
}

/// Project a single domain [`FileDiff`] into its wire [`SeamFileDiffV1`].
#[must_use]
pub fn project_file_diff(file: &FileDiff, include_lines: bool) -> SeamFileDiffV1 {
    let (old_eof_nl, new_eof_nl, hunks) = match &file.payload {
        FilePayload::Text(t) => (
            t.old_eof_newline,
            t.new_eof_newline,
            t.hunks.iter().map(|h| map_hunk(h, include_lines)).collect(),
        ),
        _ => (true, true, Vec::new()),
    };
    SeamFileDiffV1 {
        status: map_status(file.status),
        old_path: file.old_path.as_deref().map(collet_term::sanitize),
        new_path: file.new_path.as_deref().map(collet_term::sanitize),
        is_binary: file.is_binary(),
        meta: FileMetaV1 {
            old_mode_octal: file.meta.old_mode_octal,
            new_mode_octal: file.meta.new_mode_octal,
            similarity_bps: file.meta.similarity_bps,
            old_size_bytes: file.meta.old_size_bytes,
            new_size_bytes: file.meta.new_size_bytes,
            old_eof_newline: old_eof_nl,
            new_eof_newline: new_eof_nl,
        },
        lines_added: file.lines_added,
        lines_deleted: file.lines_deleted,
        hunks,
    }
}

/// Compute aggregate [`SeamTotalsV1`] across `files`.
#[must_use]
pub fn compute_totals(files: &[FileDiff]) -> SeamTotalsV1 {
    let mut t = SeamTotalsV1::default();
    for f in files {
        t.files_changed = t.files_changed.saturating_add(1);
        match f.status {
            FileStatus::Added => t.files_added = t.files_added.saturating_add(1),
            FileStatus::Deleted => t.files_deleted = t.files_deleted.saturating_add(1),
            FileStatus::Renamed => t.files_renamed = t.files_renamed.saturating_add(1),
            _ => {}
        }
        if f.is_binary() {
            t.files_binary = t.files_binary.saturating_add(1);
        }
        t.hunks = t
            .hunks
            .saturating_add(u32::try_from(f.hunks().len()).unwrap_or(u32::MAX));
        t.lines_added = t.lines_added.saturating_add(u64::from(f.lines_added));
        t.lines_deleted = t.lines_deleted.saturating_add(u64::from(f.lines_deleted));
    }
    t
}

/// Build the canonical `seam.diff.v1` JSON envelope (files sorted canonically by path).
#[must_use]
pub fn build_diff_envelope(
    source: DiffSourceV1,
    files: &[FileDiff],
    include_lines: bool,
    generated_at_unix_ms: u64,
) -> JsonEnvelope<SeamDiffV1> {
    let mut ordered: Vec<&FileDiff> = files.iter().collect();
    ordered.sort_by(|a, b| {
        a.effective_path()
            .as_bytes()
            .cmp(b.effective_path().as_bytes())
    });
    let algorithm = if ordered
        .iter()
        .any(|f| f.algorithm == DiffAlgorithm::MyersFallback)
    {
        DiffAlgorithmV1::MyersFallback
    } else {
        map_algorithm(DiffAlgorithm::Histogram)
    };
    let totals = compute_totals(files);
    let wire_files = ordered
        .into_iter()
        .map(|f| project_file_diff(f, include_lines))
        .collect();
    JsonEnvelope::v1(
        ToolName::Seam,
        KIND_DIFF_V1,
        Millis::new(generated_at_unix_ms),
        SeamDiffV1 {
            source,
            algorithm,
            totals,
            files: wire_files,
        },
    )
}

/// Build a single `seam.file_diff.v1` JSONL envelope.
#[must_use]
pub fn build_file_envelope(
    file: &FileDiff,
    include_lines: bool,
    generated_at_unix_ms: u64,
) -> JsonEnvelope<SeamFileDiffV1> {
    JsonEnvelope::v1(
        ToolName::Seam,
        KIND_FILE_DIFF_V1,
        Millis::new(generated_at_unix_ms),
        project_file_diff(file, include_lines),
    )
}

/// Build the trailing `seam.totals.v1` JSONL envelope.
#[must_use]
pub fn build_totals_envelope(
    totals: SeamTotalsV1,
    generated_at_unix_ms: u64,
) -> JsonEnvelope<SeamTotalsV1> {
    JsonEnvelope::v1(
        ToolName::Seam,
        KIND_TOTALS_V1,
        Millis::new(generated_at_unix_ms),
        totals,
    )
}
