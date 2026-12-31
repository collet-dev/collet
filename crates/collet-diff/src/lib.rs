//! Pure domain crate for `seam` (RFC-0003, RFC-0006, Milestones M2 & M5).
//!
//! Locked at `effects = []` and `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

pub mod cursor;
mod cursor_nav;
mod cursor_render;
mod folding;
mod generated;
pub mod hex;
mod hex_decode_dock;
mod hex_render;
pub mod histogram;
pub mod hunks;
pub mod intern;
pub mod intraline;
pub mod json_doc;
mod json_render;
mod json_table;
pub mod keymap;
pub mod line_source;
pub mod locations;
mod locations_text;
pub mod model;
pub mod motions;
mod myers;
pub mod patch;
mod patch_ansi;
pub mod reducer;
mod reducer_keys;
mod reducer_motion;
pub mod reducer_search;
mod reducer_select;
pub mod render;
mod render_banners;
mod render_chrome;
mod render_footer;
pub mod render_inline;
pub mod render_inline_table;
mod render_locations;
mod render_panes;
mod render_sidebar;
mod render_styled;
mod row_geom;
mod row_text;
pub mod schema;
pub mod selection;
pub mod syntax;
pub mod syntax_contrast;
pub mod syntax_tables;
pub mod textobj;
pub mod virtual_index;
mod virtual_nav;

pub use cursor::{CharFindKind, CursorState, DiffPane, Pos};
pub use folding::{FileFolds, ReviewFolding};
pub use generated::is_generated_lockfile;
pub use hex::{
    HEX_BYTES_PER_ROW, HexByteDecode, HexDisplayRow, HexDocument, MIN_ZERO_FOLD_ROWS,
    ascii_preview_char, hex_byte_style, hex_offset_to_row_col, hex_row_col_to_offset,
    hex_row_count, hex_row_offset,
};
pub use histogram::{
    DiffScript, MAX_CHAIN_LEN, MAX_HIST_DEPTH, MYERS_D_CAP, apply_edit_script, diff_buffers,
    diff_ids,
};
pub use hunks::{coalesce_hunks, slide_ambiguous_clusters};
pub use intern::{
    BINARY_SNIFF_LEN, FileLines, LineInterner, MAX_DIFF_BYTES, MAX_DIFF_LINES, hash_bytes,
    is_binary_blob, normalize_line, reconstruct_bytes, split_lines,
};
pub use intraline::{
    LexToken, LexTokenKind, MAX_1TO1_RUN, MAX_ASYMMETRIC_DP_CELLS, MAX_INTRALINE_BYTES,
    MAX_INTRALINE_TOKENS, MAX_WORD_EDIT_DIST, MIN_SIMILARITY_BPS, apply_intraline_to_hunk,
    compute_intraline_pair, pair_modified_region, similarity_bps, tokenize_lexical,
    trim_prefix_suffix, trim_prefix_suffix_bytes,
};
pub use json_doc::{
    JsonNodeKind, JsonStreamDoc, JsonTable, JsonTreeNode, JsonViewMode, apportion_json_table,
    build_json_aligned_columns, format_iec_byte_hint, sniff_json_stream,
};
pub use keymap::{ACT_EDIT_LOC, MODE_LOCATIONS, SEAM_KEYMAP, seam_mode_for};
pub use locations::{
    LocationDoc, MAX_LOCATION_ITEMS, parse_cargo_json, parse_collet_loc_jsonl,
    parse_generic_loc_lines, parse_rg_json, sniff_cargo_json, sniff_collet_loc, sniff_rg_json,
};
pub use model::{
    ByteSpan, ContextRadius, DiffAlgorithm, DiffLine, EditOp, FileDiff, FileMeta, FilePayload,
    FileStatus, Hunk, LineId, LineOrigin, PaneCols, Region, SimilarityBps, TextDiffPayload,
    WhitespaceMode, git_hunk_start,
};
pub use patch::{PatchParser, StreamKind, parse_unified_patch, sniff_stream_kind};
pub use reducer::{
    FocusPane, LocateFormat, NavState, SeamAction, SeamEvent, SeamReducer, SeamState, SeamUiConfig,
    SearchState, StreamStatus, UiFlags,
};
pub use reducer_search::{format_hunk_as_patch, search_virtual_rows};
pub use render::{
    SeamFrameMeta, SeamHankoSpan, SeamTableRegion, paint_seam_frame, paint_seam_frame_with_meta,
};
pub use render_inline::{render_inline, render_inline_grid};
pub use render_inline_table::{
    paint_inline_table_section, render_inline_tables_grid, render_json_table_inline,
};
pub use render_sidebar::{
    SIDEBAR_DOCK_COLS, SIDEBAR_MIN_COLS, SIDEBAR_WIDE_DOCK_COLS, SIDEBAR_WIDE_MIN_COLS,
};
pub use row_text::{extract_visual_chars, extract_visual_lines};
pub use schema::{
    ByteSpanV1, DiffAlgorithmV1, DiffLineV1, DiffSourceV1, FileMetaV1, FileStatusV1, HunkV1,
    KIND_DIFF_V1, KIND_FILE_DIFF_V1, KIND_TOTALS_V1, LineOriginV1, SeamDiffV1, SeamFileDiffV1,
    SeamTotalsV1, build_diff_envelope, build_file_envelope, build_totals_envelope, compute_totals,
    project_file_diff,
};
pub use selection::{SelectionState, VisualKind, VisualSelection, pane_bounds_for_click};
pub use syntax::{
    CHECKPOINT_STRIDE, LexCheckpoints, LineLexState, SyntaxRole, SyntaxSpan, advance_line_state,
    highlight_line, initial_hunk_state,
};
pub use syntax_contrast::{
    MIN_WCAG_CONTRAST_X100, clamp_fg_for_bg, relative_luminance_millionths, role_style,
    wcag_contrast_x100,
};
pub use syntax_tables::{LANG_SPECS, LangId, LangSpec, detect_language};
pub use virtual_index::{
    BlockKind, BlockSummary, DiffDocument, DocumentKind, HunkEntry, MIN_SPLIT_COLS, PlainDocument,
    PlainStyleMode, SplitGeom, SplitRow, ViewMode, VirtualDocIndex, clamp_viewport_scroll,
    compute_split_geom, lineno_gutter_width, next_hunk_index, prev_hunk_index, split_pair_hunk,
};

/// Crate version marker for workspace harness verification.
#[must_use]
pub const fn domain_name() -> &'static str {
    "collet-diff"
}
