//! Pure domain crate for `stride` (RFC-0004, Milestone M3).
//!
//! Locked at `effects = []` and `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

pub mod age;
pub mod bash_highlight;
pub mod bash_lex;
pub mod complete;
pub mod complete_card;
mod complete_rank;
pub mod complete_specs;
pub mod doctor;
pub mod drawer;
pub mod drawer_keymap;
mod drawer_render;
pub mod editor;
mod editor_ops;
mod editor_textobj;
mod editor_vi;
pub mod editor_view;
pub mod frecency;
pub mod fuzzy;
pub mod gitdir;
pub mod hash;
pub mod mounts;
pub mod pick_record;
pub mod prefix;
pub mod prompt;
pub mod prompt_grid;
mod prompt_path;
mod prompt_spans;
pub mod schema;
pub mod types;

pub use collet_term::redact;

pub use age::relative_age;
pub use bash_highlight::{HighlightRole, HighlightSpan, tokenize_for_highlight};
pub use bash_lex::{Completeness, IncompleteReason, check_completeness, compute_auto_indent};
pub use complete::{
    BASH_BUILTINS, CompletionContext, CompletionItem, CompletionKind, collect_spec_candidates,
    is_windows_exe, parse_completion_context, quote_shell_candidate, rank_completions,
    render_completion_grid,
};
pub use complete_card::{CompletionCardOpts, render_completion_card, render_tab_popup_plate};
pub use complete_specs::{
    BUILTIN_SPECS, StaticCommandSpec, StaticSpecEntry, UserCommandSpec, collet_completion_specs,
    has_builtin_spec, lookup_collet_completion_spec, lookup_static_spec, parse_user_spec_toml,
};
pub use doctor::{
    AdoptionClass, DoctorCheckV1, DoctorReportV1, DoctorStatus, DoctorSummaryV1, KIND_DOCTOR_V1,
    build_doctor_envelope, render_doctor_report, score_doctor_checks,
};
pub use drawer::{
    DrawerAction, DrawerCandidate, DrawerKind, DrawerState, drawer_list_rows, render_drawer_grid,
};
pub use drawer_keymap::{STRIDE_DRAWER_KEYMAP, drawer_mode_for};
pub use editor::{Cursor2D, EditorEffect, KeymapMode, LineEditor, ViOp, ViSubmode};
pub use editor_view::{
    EditorPlateMeta, ModeCaretSpec, format_vi_status_text, highlight_role_style, mode_caret_spec,
    parse_keymap_mode, render_editor_plate_grid, visual_selection_range,
};
pub use frecency::{
    CandidateRankKey, DECAY_LUT_16, F_MAX_Q16, HALF_LIFE_MS, LocalityCtx, ONE_Q16, RankInput,
    compare_candidates, decay_frecency, decay_q16, ilog2_q8, locality_bonus, lut_factor,
    rank_candidate_score, score_directory_jump, step_frecency,
};
pub use fuzzy::{
    B_CONSEC_MIN, B_EXACT_CASE, FuzzyMatch, P_EXT, P_OPEN, S_MATCH, boundary_bonus, eval_query,
    score_single, smart_case_byte_eq, subsequence_window,
};
pub use gitdir::{commondir_target, gitfile_target};
pub use hash::{blake3_128_bytes, blake3_128_pair};
pub use mounts::{
    V9FS_MAGIC, is_slow_fs_magic, parse_slow_mounts, path_on_slow_mount, slow_mount_admits,
};
pub use pick_record::{
    PickInputMode, PickRecord, build_pick_records, emit_selected_records, format_emitted_record,
    parse_col_list, parse_emit_cols, parse_show_fields, project_cols, project_record,
    resolve_json_field, select_projected, select_records, split_input_records,
};
pub use prefix::{
    IndexSnapshotView, PrefixEntry, PrefixEntryRef, SNAPSHOT_MAGIC, SNAPSHOT_MAX_ENTRIES,
    SNAPSHOT_VERSION, SnapshotIter, encode_snapshot, is_drvfs_command_name, suggest_command,
    suggest_from_entries,
};
pub use prompt::{
    GIT_STATUS_CONFLICTED, GIT_STATUS_DELETED, GIT_STATUS_MODIFIED, GIT_STATUS_STAGED,
    GIT_STATUS_UNTRACKED, OSC_133_PROMPT_END, OSC_133_PROMPT_START, PromptInputs, PromptLayout,
    PromptStyle, PromptStyleOpts, RenderedPrompt, STRIDE_MAX_MEASURE_COLS, fit_prompt,
    format_duration_ms, stride_measure_cols,
};
pub use prompt_grid::{PromptGridMeta, render_prompt_grid};
pub use redact::{
    PersistDecision, REDACTED_MARKER, RedactOutcome, decide_persist, is_ignorespace_or_empty,
    is_provider_secret_token, is_sensitive_key_name, redact_command,
};
pub use schema::{
    CommandLocality, GitPromptWire, HistoryItemWire, HistoryQueryReport, HistoryScopeWire,
    IndexSnapshotHeader, JumpItemWire, JumpQueryReport, KIND_HISTORY_ITEM_V1, KIND_HISTORY_V1,
    KIND_JUMP_V1, KIND_PICK_V1, KIND_PROMPT_V1, PersistedCommandRow, PersistedDirectoryRow,
    PersistedHistoryEvent, PickItemWire, PickReportWire, PromptContextWire, PromptTelemetryWire,
    build_history_envelope, build_history_item_envelope, build_jump_envelope, build_pick_envelope,
    build_prompt_envelope,
};
pub use types::{DecayLutFactorQ16, DecayShiftBits, NestingDepth, PromptBudgetCols, UndoCapacity};

/// Crate version marker for M0 workspace harness verification.
#[must_use]
pub const fn domain_name() -> &'static str {
    "collet-index"
}
