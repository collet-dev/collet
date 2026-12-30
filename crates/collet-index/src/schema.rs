//! Persisted SQLite WAL ADTs and schema-locked integer-only `--json`/`--jsonl`
//! wire envelopes for `stride` (`TAU-P001`, RFC-0004 §4.3, Issue #17 & #25).

use collet_schema::{JsonEnvelope, Millis, ToolName};
use serde::{Deserialize, Serialize};

/// Wire kind for `stride history --json` / `stride search --json`.
pub const KIND_HISTORY_V1: &str = "stride.history.v1";
/// Wire kind for streaming `stride history --jsonl` rows.
pub const KIND_HISTORY_ITEM_V1: &str = "stride.history_item.v1";
/// Wire kind for `stride prompt --json`.
pub const KIND_PROMPT_V1: &str = "stride.prompt.v1";
/// Wire kind for `stride jump list --json` / `stride jump query --json`.
pub const KIND_JUMP_V1: &str = "stride.jump.v1";
/// Wire kind for `stride pick --json` (choice morphism `χ`, Issue #25).
pub const KIND_PICK_V1: &str = "stride.pick.v1";

/// Locality context recorded alongside a deduplicated history command.
#[tauten::persisted]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandLocality {
    pub last_cwd: String,
    pub last_repo_root: String,
    pub last_grove_id: String,
}

/// Persisted deduplicated row in SQLite table `history_commands` (11 fields <= 12).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedCommandRow {
    pub cmd_id: u64,
    pub cmd_hash_lo: u64,
    pub cmd_hash_hi: u64,
    pub cmd_text: String,
    pub has_redaction: bool,
    pub exec_count: u32,
    pub ok_count: u32,
    pub frecency_q16: u64,
    pub first_seen_unix_ms: u64,
    pub last_seen_unix_ms: u64,
    pub locality: CommandLocality,
}

/// Persisted execution audit event in SQLite table `history_events` (8 fields <= 12).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedHistoryEvent {
    pub event_id: u64,
    pub cmd_id: u64,
    pub started_unix_ms: u64,
    pub duration_ms: u64,
    pub exit_code: i32,
    pub cwd: String,
    pub session_id: u64,
    pub grove_id: String,
}

/// Persisted directory frecency row in SQLite table `directory_frecency` (4 fields <= 12).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedDirectoryRow {
    pub dir_path: String,
    pub frecency_q16: u64,
    pub visit_count: u32,
    pub last_seen_unix_ms: u64,
}

/// Header of the lock-free read-only binary prefix snapshot (`stride-index.bin`).
#[tauten::persisted]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexSnapshotHeader {
    pub magic: [u8; 8],
    pub format_version: u32,
    pub entry_count: u32,
    pub generated_at_unix_ms: u64,
}

/// History search scope serialized in `stride.history.v1`.
#[tauten::persisted]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HistoryScopeWire {
    #[default]
    Global,
    Cwd,
    Repo,
    Session,
}

impl HistoryScopeWire {
    /// Cycle through interactive `Ctrl-S` scopes.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Global => Self::Cwd,
            Self::Cwd => Self::Repo,
            Self::Repo => Self::Session,
            Self::Session => Self::Global,
        }
    }

    /// Short UI badge label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Global => "CWD+Global",
            Self::Cwd => "CWD Only",
            Self::Repo => "Repo Only",
            Self::Session => "Session",
        }
    }
}

/// Single command entry inside `stride.history.v1` / `stride.history_item.v1` (10 fields).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryItemWire {
    pub cmd_id: u64,
    pub cmd_text: String,
    pub has_redaction: bool,
    pub rank_score: u64,
    pub frecency_q16: u64,
    pub exec_count: u32,
    pub last_exit_code: i32,
    pub last_duration_ms: u64,
    pub last_seen_unix_ms: u64,
    pub last_cwd: String,
}

/// Top-level payload for `stride.history.v1` (`stride history --json`, 6 fields).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryQueryReport {
    pub query: String,
    pub scope: HistoryScopeWire,
    pub exit_zero_only: bool,
    pub total_matched: u32,
    pub elapsed_us: u64,
    pub items: Vec<HistoryItemWire>,
}

/// Git repository summary inside `stride.prompt.v1` (7 fields).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitPromptWire {
    pub repo_root: String,
    pub head_label: String,
    pub operation: Option<String>,
    pub status_bits: u8,
    pub ahead_count: u16,
    pub behind_count: u16,
    pub scan_capped: bool,
}

/// Environment & editor badges inside `stride.prompt.v1` (5 fields).
#[tauten::persisted]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptContextWire {
    pub gripsack_env: Option<String>,
    pub grove_id: Option<String>,
    pub container_runtime: Option<String>,
    pub ssh_host: Option<String>,
    pub vi_normal_mode: bool,
}

/// Top-level payload for `stride.prompt.v1` (`stride prompt --json`, 9 fields).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptTelemetryWire {
    pub cwd: String,
    pub cwd_writable: bool,
    pub last_exit_code: i32,
    pub last_duration_ms: u64,
    pub background_jobs: u16,
    pub visible_line1_cols: u16,
    pub probe_elapsed_us: u64,
    pub git: Option<GitPromptWire>,
    pub context: PromptContextWire,
}

/// Directory entry inside `stride.jump.v1` (5 fields).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JumpItemWire {
    pub dir_path: String,
    pub rank_score: u64,
    pub frecency_q16: u64,
    pub visit_count: u32,
    pub last_seen_unix_ms: u64,
}

/// Top-level payload for `stride.jump.v1` (`stride jump list/query --json`, 3 fields).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JumpQueryReport {
    pub query_terms: Vec<String>,
    pub total_matched: u32,
    pub items: Vec<JumpItemWire>,
}

/// Single chosen item inside `stride.pick.v1` (3 fields).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickItemWire {
    pub index: u32,
    pub score: u32,
    pub line: String,
}

/// Top-level payload for `stride.pick.v1` (`stride pick --json`, 5 fields).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickReportWire {
    pub query: String,
    pub multi: bool,
    pub total_input: u32,
    pub cancelled: bool,
    pub selected: Vec<PickItemWire>,
}

/// Build a canonical v1 JSON envelope for `stride.history.v1`.
#[must_use]
pub fn build_history_envelope(
    report: HistoryQueryReport,
    generated_at_unix_ms: u64,
) -> JsonEnvelope<HistoryQueryReport> {
    JsonEnvelope::v1(
        ToolName::Stride,
        KIND_HISTORY_V1,
        Millis::new(generated_at_unix_ms),
        report,
    )
}

/// Build a canonical v1 JSONL envelope for one `HistoryItemWire`.
#[must_use]
pub fn build_history_item_envelope(
    item: HistoryItemWire,
    generated_at_unix_ms: u64,
) -> JsonEnvelope<HistoryItemWire> {
    JsonEnvelope::v1(
        ToolName::Stride,
        KIND_HISTORY_ITEM_V1,
        Millis::new(generated_at_unix_ms),
        item,
    )
}

/// Build a canonical v1 JSON envelope for `stride.prompt.v1`.
#[must_use]
pub fn build_prompt_envelope(
    telemetry: PromptTelemetryWire,
    generated_at_unix_ms: u64,
) -> JsonEnvelope<PromptTelemetryWire> {
    JsonEnvelope::v1(
        ToolName::Stride,
        KIND_PROMPT_V1,
        Millis::new(generated_at_unix_ms),
        telemetry,
    )
}

/// Build a canonical v1 JSON envelope for `stride.jump.v1`.
#[must_use]
pub fn build_jump_envelope(
    report: JumpQueryReport,
    generated_at_unix_ms: u64,
) -> JsonEnvelope<JumpQueryReport> {
    JsonEnvelope::v1(
        ToolName::Stride,
        KIND_JUMP_V1,
        Millis::new(generated_at_unix_ms),
        report,
    )
}

/// Build a canonical v1 JSON envelope for `stride.pick.v1`.
#[must_use]
pub fn build_pick_envelope(
    report: PickReportWire,
    generated_at_unix_ms: u64,
) -> JsonEnvelope<PickReportWire> {
    JsonEnvelope::v1(
        ToolName::Stride,
        KIND_PICK_V1,
        Millis::new(generated_at_unix_ms),
        report,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use collet_schema::to_canonical_json;

    #[test]
    fn wire_envelopes_serialize_deterministically() {
        let rep = HistoryQueryReport {
            query: "cargo".to_string(),
            scope: HistoryScopeWire::Global,
            exit_zero_only: false,
            total_matched: 1,
            elapsed_us: 42,
            items: vec![HistoryItemWire {
                cmd_id: 1,
                cmd_text: "cargo test".to_string(),
                has_redaction: false,
                rank_score: 1000,
                frecency_q16: 65_536,
                exec_count: 3,
                last_exit_code: 0,
                last_duration_ms: 1200,
                last_seen_unix_ms: 1_700_000_000_000,
                last_cwd: "/workspace".to_string(),
            }],
        };
        let env = build_history_envelope(rep, 1_700_000_000_000);
        let a = to_canonical_json(&env).expect("serialize");
        let b = to_canonical_json(&env).expect("serialize again");
        assert_eq!(a, b);
        assert!(a.contains("\"kind\":\"stride.history.v1\""));
        assert!(a.contains("\"tool\":\"stride\""));
    }
}
