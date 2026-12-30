//! Core typed diff domain models and Sovel refinements for `collet-diff` (RFC-0003 §2.1, §5).

use serde::{Deserialize, Serialize};

/// Bounded hunk coalescing context radius in lines (`0..=10_000`).
#[tauten::refined(value <= 10_000, serde)]
#[tauten::persisted]
pub struct ContextRadius(u16);

impl ContextRadius {
    /// Zero surrounding context lines (`-U0`).
    pub const ZERO: Self = Self::lit::<0>();
    /// Default git unified diff context (`-U3`).
    pub const DEFAULT: Self = Self::lit::<3>();
    /// Maximum supported context radius (`10_000` lines).
    pub const MAX: Self = Self::lit::<10_000>();

    /// Clamp any raw `u16` into `0..=10_000`.
    #[must_use]
    pub const fn clamped(raw: u16) -> Self {
        let bounded = if raw > 10_000 { 10_000 } else { raw };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::MAX,
        }
    }

    /// Return underlying line count as `u16`.
    #[must_use]
    pub const fn as_u16(self) -> u16 {
        self.0
    }

    /// Return underlying line count as `usize`.
    #[must_use]
    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }
}

impl Default for ContextRadius {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Bounded similarity ratio in basis points (`0..=10_000`, where `10_000 == 100.00%`).
#[tauten::refined(value <= 10_000, serde)]
#[tauten::persisted]
pub struct SimilarityBps(u16);

impl SimilarityBps {
    /// `0.00%` (`0` bps).
    pub const ZERO: Self = Self::lit::<0>();
    /// Minimum intraline similarity gate (`30.00%` / `3000` bps).
    pub const MIN_INTRALINE: Self = Self::lit::<3_000>();
    /// `100.00%` (`10_000` bps).
    pub const FULL: Self = Self::lit::<10_000>();

    /// Clamp any raw `u16` into `0..=10_000`.
    #[must_use]
    pub const fn clamped(raw: u16) -> Self {
        let bounded = if raw > 10_000 { 10_000 } else { raw };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::FULL,
        }
    }

    /// Return underlying basis points (`0..=10_000`).
    #[must_use]
    pub const fn as_u16(self) -> u16 {
        self.0
    }
}

/// Non-degenerate terminal pane width in columns (`4..=4096`).
#[tauten::refined(value >= 4 && value <= 4096, serde)]
#[tauten::persisted]
pub struct PaneCols(u16);

impl PaneCols {
    /// Minimum valid pane column budget (`4` cols).
    pub const MIN: Self = Self::lit::<4>();
    /// Minimum pane width for Split diff projection (`80` cols).
    pub const MIN_SPLIT: Self = Self::lit::<80>();
    /// Maximum supported terminal width (`4096` cols).
    pub const MAX: Self = Self::lit::<4096>();

    /// Clamp any raw `u16` into `4..=4096`.
    #[must_use]
    pub const fn clamped(raw: u16) -> Self {
        let bounded = if raw < 4 {
            4
        } else if raw > 4096 {
            4096
        } else {
            raw
        };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::MIN,
        }
    }

    /// Return underlying column count as `u16`.
    #[must_use]
    pub const fn as_u16(self) -> u16 {
        self.0
    }
}

/// Whitespace normalization mode applied during line interning.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum WhitespaceMode {
    /// Byte-exact line comparison (preserves `\r` and all whitespace).
    #[default]
    Exact,
    /// Ignore a single trailing `\r` (`--ignore-cr`).
    IgnoreCr,
    /// Ignore trailing ASCII spaces, tabs, and `\r`.
    IgnoreTrailing,
    /// Ignore all ASCII spaces, tabs, and `\r` (`-w`).
    IgnoreAll,
}

/// Dense sequential interned line identifier (`0..U`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LineId(pub u32);

impl LineId {
    /// Return raw index as `usize`.
    #[must_use]
    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }
}

/// Typed origin of a diff line (never string-sniffed from leading `+`/`-`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineOrigin {
    Context,
    Addition,
    Deletion,
}

/// Half-open byte span `[start, end)` within a line's content bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ByteSpan {
    pub start: u32,
    pub end: u32,
}

impl ByteSpan {
    /// Construct a half-open byte span.
    #[must_use]
    pub const fn new(start: u32, end: u32) -> Self {
        Self { start, end }
    }

    /// Whether this span is empty (`start >= end`).
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.start >= self.end
    }
}

/// Single line inside a diff hunk with byte-exact content and explicit EOF newline bit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub origin: LineOrigin,
    pub old_lineno: Option<u32>,
    pub new_lineno: Option<u32>,
    pub content: Vec<u8>,
    pub eof_newline: bool,
    pub emphasis: Vec<ByteSpan>,
}

/// Run-length edit script operation over line index ranges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditOp {
    Keep {
        old_start: u32,
        new_start: u32,
        len: u32,
    },
    Delete {
        old_start: u32,
        len: u32,
    },
    Insert {
        new_start: u32,
        len: u32,
    },
}

/// Contiguous modified region `[old_start..old_start+old_len)` vs `[new_start..new_start+new_len)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Region {
    pub old_start: u32,
    pub old_len: u32,
    pub new_start: u32,
    pub new_len: u32,
}

/// Unified diff hunk with 1-based git coordinates (`0` when side count is `0`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    pub header_context: Option<String>,
    pub lines_added: u32,
    pub lines_deleted: u32,
    pub lines: Vec<DiffLine>,
}

/// File-level change status.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileStatus {
    Added,
    #[default]
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
}

/// Line diff algorithm that produced a file's edit script.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum DiffAlgorithm {
    #[default]
    Histogram,
    MyersFallback,
}

/// Auxiliary file-level metadata (keeps [`FileDiff`] within `max_struct_fields = 12`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FileMeta {
    pub old_mode_octal: Option<u32>,
    pub new_mode_octal: Option<u32>,
    pub similarity_bps: Option<u16>,
    pub old_size_bytes: Option<u64>,
    pub new_size_bytes: Option<u64>,
    pub external_filter_skipped: bool,
}

/// Decoded text diff payload carrying hunks plus optional full-file lines for gap expansion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextDiffPayload {
    pub hunks: Vec<Hunk>,
    pub old_lines: Vec<Vec<u8>>,
    pub new_lines: Vec<Vec<u8>>,
    pub old_eof_newline: bool,
    pub new_eof_newline: bool,
}

/// Payload variant for a single changed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilePayload {
    Text(TextDiffPayload),
    Binary {
        old_bytes: Option<u64>,
        new_bytes: Option<u64>,
    },
    TooLarge {
        old_bytes: Option<u64>,
        new_bytes: Option<u64>,
    },
    Empty,
}

/// Complete diff representation for a single file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    pub status: FileStatus,
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub meta: FileMeta,
    pub algorithm: DiffAlgorithm,
    pub lines_added: u32,
    pub lines_deleted: u32,
    pub payload: FilePayload,
}

impl FileDiff {
    /// Canonical path used for sorting and display (`new_path` falling back to `old_path`).
    #[must_use]
    pub fn effective_path(&self) -> &str {
        self.new_path
            .as_deref()
            .or(self.old_path.as_deref())
            .unwrap_or("")
    }

    /// Whether this file was detected as binary.
    #[must_use]
    pub const fn is_binary(&self) -> bool {
        matches!(self.payload, FilePayload::Binary { .. })
    }

    /// Borrow hunks when this file carries a text payload.
    #[must_use]
    pub fn hunks(&self) -> &[Hunk] {
        match &self.payload {
            FilePayload::Text(t) => &t.hunks,
            _ => &[],
        }
    }
}

/// Compute git's 1-based hunk start coordinate from a 0-based start index and line count.
///
/// Follows standard git convention: when `count == 0`, returns `zero_based_start`
/// (`0` at start of file, `k` immediately after line `k`); otherwise `zero_based_start + 1`.
#[must_use]
pub const fn git_hunk_start(zero_based_start: u32, count: u32) -> u32 {
    if count == 0 {
        zero_based_start
    } else {
        zero_based_start.saturating_add(1)
    }
}
