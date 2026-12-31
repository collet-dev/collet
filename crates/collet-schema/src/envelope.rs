//! Versioned, `#[tauten::persisted]`-locked `--json` and `--jsonl` wire envelopes (RFC-0001 §3.2).

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::units::{Millis, SchemaVersion};

/// Standard CLI exit codes shared across all Collet instruments (RFC-0011 §2.6).
pub const EXIT_OK: i32 = 0;
/// Valid negative outcome: differences exist (`--exit-code`), 0 matches, or empty pick.
pub const EXIT_NEGATIVE: i32 = 1;
/// Command-line usage or flag parsing error.
pub const EXIT_USAGE: i32 = 2;
/// Runtime, I/O, git, revspec, or database failure.
pub const EXIT_FAILURE: i32 = 3;
/// Compatibility alias for [`EXIT_FAILURE`].
pub const EXIT_ERROR: i32 = EXIT_FAILURE;
/// Interactive cancel (`Esc` / `Ctrl-C`) or `SIGINT`.
pub const EXIT_SIGINT: i32 = 130;

/// Canonical Tier 1 Collet instrument identifier.
#[tauten::persisted]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolName {
    Gauge,
    Seam,
    Stride,
    Reel,
}

/// Canonical machine-readable response envelope emitted by `--json` and `--jsonl`.
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsonEnvelope<T> {
    pub schema_version: SchemaVersion,
    pub tool: ToolName,
    pub kind: Cow<'static, str>,
    pub generated_at_unix_ms: Millis,
    pub data: T,
}

impl<T> JsonEnvelope<T> {
    /// Construct a v1 envelope from explicit edge-supplied timestamp and payload.
    #[must_use]
    pub const fn v1(
        tool: ToolName,
        kind: &'static str,
        generated_at_unix_ms: Millis,
        data: T,
    ) -> Self {
        Self {
            schema_version: SchemaVersion::V1,
            tool,
            kind: Cow::Borrowed(kind),
            generated_at_unix_ms,
            data,
        }
    }
}

/// Structured machine-readable error payload.
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireError {
    pub code: String,
    pub message: String,
}

impl WireError {
    /// Construct a structured wire error with stable error code and diagnostic message.
    #[must_use]
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

/// Canonical error envelope emitted when `--json` / `--jsonl` fails cleanly.
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorEnvelope {
    pub schema_version: SchemaVersion,
    pub tool: ToolName,
    pub error: WireError,
}

impl ErrorEnvelope {
    /// Construct a v1 structured error envelope.
    #[must_use]
    pub fn v1(tool: ToolName, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            schema_version: SchemaVersion::V1,
            tool,
            error: WireError::new(code, message),
        }
    }
}
