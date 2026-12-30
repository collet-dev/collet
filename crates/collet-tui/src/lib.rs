//! Tier 1 pure presentation & layout kernel crate (RFC-0001 §3.3).
//!
//! Locked at `effects = []` and `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

pub mod bars;
pub mod cell;
pub mod chrome;
pub mod diff;
pub mod dock;
pub mod grid;
pub mod keys;
pub mod layout;
pub mod overlay;
pub mod reducer;
pub mod surface;
pub mod table;

pub use bars::{
    BPS_SCALE, FractionalBar, Sparkline, StackedBar, StackedSegment, frac_glyph,
    fractional_bar_cells, spark_glyph, spark_level, stacked_bar_segments, total_eighths,
};
pub use cell::{Cell, CellWidth, INLINE_GRAPHEME_CAP, InlineGrapheme};
pub use chrome::{
    HankoStamp, KeptChord, KeyChord, KeyChordSpec, KeycapPlan, KeycapRail, RuledHeading,
    SelectionRail, chord_specs_from, fit_keycap_rail, fit_keycap_specs, rendered_rail_width,
};
pub use diff::{SYNC_END, SYNC_START, diff_frames};
pub use dock::{ColSpan, DockLayout, DockSide, paint_divider, resolve_split_dock};
pub use grid::CellGrid;
pub use keys::{InputEvent, KeyCode, KeyDecoder, Modifiers, MouseKind};
pub use layout::{
    CutMode, CutPlan, ELLIPSIS,
    columns::{ColumnSpec, apportion_table},
    cut,
    viewport::{ScrollState, clamp_scroll},
};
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
