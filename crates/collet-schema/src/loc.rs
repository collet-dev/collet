//! Canonical `collet.loc.v1` location wire record & formatting helpers
//! (RFC-0010 §3.2 & §6.1, Issue #46).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, `#[tauten::persisted]`-locked.

use serde::{Deserialize, Serialize};

/// Canonical schema identifier for `collet.loc.v1` JSONL records.
pub const COLLET_LOC_SCHEMA_V1: &str = "collet.loc.v1";

const fn default_loc_col() -> u32 {
    1
}

/// Severity or origin classification for a [`ColletLocV1`] record.
#[tauten::persisted]
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum LocSeverity {
    Error,
    Warning,
    Info,
    #[default]
    Match,
}

/// Canonical `collet.loc.v1` location record (`7` fields <= 12).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColletLocV1 {
    pub schema: String,
    pub path: String,
    pub line: u32,
    #[serde(default = "default_loc_col")]
    pub col: u32,
    #[serde(default)]
    pub severity: LocSeverity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default)]
    pub text: String,
}

impl ColletLocV1 {
    /// Construct a normalized `collet.loc.v1` record with 1-based line and column.
    #[must_use]
    pub fn new(
        path: impl Into<String>,
        line: u32,
        col: u32,
        severity: LocSeverity,
        code: Option<String>,
        text: impl Into<String>,
    ) -> Self {
        Self {
            schema: COLLET_LOC_SCHEMA_V1.to_string(),
            path: path.into(),
            line: line.max(1),
            col: col.max(1),
            severity,
            code,
            text: text.into(),
        }
    }
}

/// Format a [`ColletLocV1`] as human/clipboard `path:line:col` text.
#[must_use]
pub fn format_loc_text(loc: &ColletLocV1) -> String {
    format!("{}:{}:{}", loc.path, loc.line.max(1), loc.col.max(1))
}

/// Format a [`ColletLocV1`] as machine-safe NUL-delimited `path\0line\0col\0`.
#[must_use]
pub fn format_loc_nul(loc: &ColletLocV1) -> String {
    format!("{}\0{}\0{}\0", loc.path, loc.line.max(1), loc.col.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_text_and_nul_and_roundtrips_json() {
        let loc = ColletLocV1::new(
            "src/a:b.rs",
            42,
            7,
            LocSeverity::Error,
            Some("E0308".to_string()),
            "mismatched types",
        );
        assert_eq!(loc.schema, "collet.loc.v1");
        assert_eq!(format_loc_text(&loc), "src/a:b.rs:42:7");
        assert_eq!(format_loc_nul(&loc), "src/a:b.rs\x0042\x007\x00");

        let json = serde_json::to_string(&loc).expect("serialize");
        let back: ColletLocV1 = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, loc);
    }

    #[test]
    fn defaults_col_to_one_when_omitted() {
        let raw = r#"{"schema":"collet.loc.v1","path":"src/lib.rs","line":10,"text":"hi"}"#;
        let parsed: ColletLocV1 = serde_json::from_str(raw).expect("parse");
        assert_eq!(parsed.col, 1);
        assert_eq!(parsed.severity, LocSeverity::Match);
        assert_eq!(parsed.code, None);
    }
}
