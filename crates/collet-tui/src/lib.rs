//! Tier 1 pure presentation & layout kernel crate (RFC-0001 §3.3).
//!
//! Locked at `effects = []` and `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

pub mod bars;
pub mod canon;
pub mod cell;
pub mod chrome;
pub mod clip;
pub mod diff;
pub mod dock;
pub mod field;
pub mod grid;
pub mod help;
pub mod keys;
pub mod layout;
pub mod motion;
mod next_keys;
pub mod overlay;
pub mod reducer;
pub mod surface;
pub mod table;

pub use bars::{
    BPS_SCALE, FractionalBar, Sparkline, StackedBar, StackedSegment, frac_glyph,
    fractional_bar_cells, spark_glyph, spark_level, stacked_bar_segments, total_eighths,
};
pub use canon::{
    BackOutcome, BindingEntry, CANON_ACTIVATE_RUN, CANON_DELETE_WORD, CANON_FOCUS_NEXT,
    CANON_FOCUS_PREV, CANON_FOLD, CANON_HALF_PAGE_DOWN, CANON_HALF_PAGE_UP, CANON_MARK_ALL,
    CANON_NEXT_CHANGE, CANON_NEXT_FILE, CANON_PAN_LEFT, CANON_PAN_RESET, CANON_PAN_RIGHT,
    CANON_PREV_CHANGE, CANON_PREV_FILE, CANON_VISUAL_SELECT, CANON_YANK_REF, CanonConflict,
    FooterHint, Intent, KeyMap, KeyPress, KeycapChord, MODE_ALL, Posture, Resolution, back_step,
    check_keymap, check_keymap_with_posture, derive_footer_chords, derive_help_entries,
    is_reserved_command_key, mode_bit, resolve_intent, resolve_step,
};
pub use cell::{Cell, CellWidth, INLINE_GRAPHEME_CAP, InlineGrapheme};
pub use chrome::{
    HankoStamp, KeptChord, KeyChord, KeyChordSpec, KeycapPlan, KeycapRail, RuledHeading,
    SelectionRail, chord_specs_from, fit_keycap_rail, fit_keycap_specs, rendered_rail_width,
};
pub use clip::{
    ScreenSelection, encode_base64, extract_grid_selection, format_copied_toast, osc52_sequence,
    restyle_screen_selection, restyle_span,
};
pub use diff::{SYNC_END, SYNC_START, diff_frames};
pub use dock::{ColSpan, DockLayout, DockSide, paint_divider, resolve_split_dock};
pub use field::{
    FieldKeyOutcome, LineField, MAX_FIELD_BYTES, handle_field_key, move_word_left, move_word_right,
};
pub use grid::CellGrid;
pub use help::paint_help_card;
pub use keys::{InputEvent, KeyCode, KeyDecoder, Modifiers, MouseKind};
pub use layout::{
    CutMode, CutPlan, ELLIPSIS,
    columns::{ColumnSpec, apportion_table},
    cut,
    viewport::{ScrollState, clamp_scroll},
};
pub use motion::{CountPrefix, MAX_COUNT, ScreenAnchor, align_scroll, screen_anchor_row};
pub use next_keys::{NextKeysPanel, paint_next_keys};
pub use overlay::{
    CursorShape, DECSCUSR_STEADY_BAR, DECSCUSR_STEADY_BLOCK, InlineOverlayState, OverlayRequest,
    OverlaySpan,
};
pub use reducer::{Reducer, View};
pub use surface::{
    CursorPlacement, SurfaceMode, ViewportGeom, ViewportHeight, enter_surface_sequence,
    leave_surface_sequence,
};
pub use table::{
    AlignedColumnSpec, AlignedColumns, CellPlacement, ColumnAlign, layout_aligned_columns,
    place_aligned_cell,
};
