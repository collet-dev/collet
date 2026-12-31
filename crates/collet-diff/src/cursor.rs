//! Pure 2D read-only cursor model shared by all five `DocumentKind`s (RFC-0014 §2, Issue #49).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_tui::{CountPrefix, KeyPress};

use crate::reducer::SeamState;

/// Active side of a Split diff (default `Right`, the post-change code).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DiffPane {
    Left,
    #[default]
    Right,
}

impl DiffPane {
    /// Sibling pane (`Ctrl-W w`).
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// Inline character-find flavour (`f` / `F` / `t` / `T`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharFindKind {
    ForwardTo,
    BackwardTo,
    ForwardTill,
    BackwardTill,
}

impl CharFindKind {
    /// Find kind introduced by `key` (`f`, `F`, `t`, `T`).
    #[must_use]
    pub const fn from_char(key: char) -> Option<Self> {
        match key {
            'f' => Some(Self::ForwardTo),
            'F' => Some(Self::BackwardTo),
            't' => Some(Self::ForwardTill),
            'T' => Some(Self::BackwardTill),
            _ => None,
        }
    }

    /// Same reach in the opposite direction (`,`).
    #[must_use]
    pub const fn reversed(self) -> Self {
        match self {
            Self::ForwardTo => Self::BackwardTo,
            Self::BackwardTo => Self::ForwardTo,
            Self::ForwardTill => Self::BackwardTill,
            Self::BackwardTill => Self::ForwardTill,
        }
    }
}

/// `(virtual row, char index)` document position, ordered row-major.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub row: u32,
    pub col: u32,
}

impl Pos {
    /// Construct a position.
    #[must_use]
    pub const fn new(row: u32, col: u32) -> Self {
        Self { row, col }
    }
}

/// Read-only 2D cursor, independent of `nav.scroll_top` (`6` fields).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CursorState {
    /// 0-based virtual row.
    pub row: u32,
    /// 0-based Unicode char index in the logical row text.
    pub col: u32,
    /// Sticky column restored on wider rows (`u32::MAX` after `$`).
    pub desired_col: u32,
    pub active_pane: DiffPane,
    pub pending_count: CountPrefix,
    pub last_char_find: Option<(CharFindKind, char)>,
}

impl CursorState {
    /// Current document position.
    #[must_use]
    pub const fn pos(self) -> Pos {
        Pos::new(self.row, self.col)
    }

    /// Place the cursor and make its column sticky.
    pub const fn place(&mut self, pos: Pos) {
        self.row = pos.row;
        self.col = pos.col;
        self.desired_col = pos.col;
    }
}

/// Clamp `col` onto a row of `len` chars (`0` on empty rows). Mirrors `Collet.Motion.clampCol`.
#[must_use]
pub const fn clamp_col(col: u32, len: u32) -> u32 {
    let last = len.saturating_sub(1);
    if col > last { last } else { col }
}

fn push_key(out: &mut String, key: KeyPress) {
    if let collet_tui::KeyCode::Char(c) = key.code {
        if key.mods.ctrl {
            out.push('^');
        }
        out.push(if key.mods.ctrl {
            c.to_ascii_uppercase()
        } else {
            c
        });
    }
}

/// Pending operator / count / prefix as typed (`"2y3"`, `"g"`), or `None` when idle.
#[must_use]
pub fn pending_keys_text(state: &SeamState) -> Option<String> {
    let mut out = String::new();
    if let Some(op_count) = state.nav.pending_yank {
        if let Some(n) = op_count.get() {
            out.push_str(&n.to_string());
        }
        out.push('y');
    }
    if let Some(n) = state.cursor.pending_count.get() {
        out.push_str(&n.to_string());
    }
    if let Some(prefix) = state.nav.pending_prefix {
        push_key(&mut out, prefix);
    }
    if out.is_empty() { None } else { Some(out) }
}
