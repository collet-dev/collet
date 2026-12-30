//! Tier 1 pure presentation & layout kernel crate (RFC-0001 §3.3).
//!
//! Locked at `effects = []` and `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

pub mod cell;
pub mod diff;
pub mod grid;
pub mod keys;
pub mod layout;
pub mod reducer;
pub mod surface;

pub use cell::{Cell, CellWidth, INLINE_GRAPHEME_CAP, InlineGrapheme};
pub use diff::{SYNC_END, SYNC_START, diff_frames};
pub use grid::CellGrid;
pub use keys::{InputEvent, KeyCode, KeyDecoder, Modifiers, MouseKind};
pub use layout::{
    CutMode, CutPlan, ELLIPSIS,
    columns::{ColumnSpec, apportion_table},
    cut,
    viewport::{ScrollState, clamp_scroll},
};
pub use reducer::{Reducer, View};
pub use surface::{
    CursorPlacement, SurfaceMode, ViewportGeom, ViewportHeight, enter_surface_sequence,
    leave_surface_sequence,
};
