//! Pure 2D multiline Vi + Emacs line-editor state & reducer (RFC-0004 §2.4, Law V, Issue #19).
//!
//! Eliminates Bash `PS2 > ` lock-in by storing an entire multiline command as one contiguous
//! UTF-8 buffer with grapheme-aligned [`Cursor2D`], sticky `preferred_col`, bounded 128-step
//! undo/redo, Emacs insert chords, and full modal Vi motions/operators/text-objects.

use collet_term::grapheme_width;
use collet_tui::{KeyCode, Modifiers};
use unicode_segmentation::UnicodeSegmentation;

use crate::editor_ops::{
    clamp_normal_row_end, handle_insert_key, next_ghost_word_end, snap_to_grapheme_boundary,
};
use crate::editor_vi::handle_vi_normal_key;
use crate::types::UndoCapacity;

/// Active line-editor keymap mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum KeymapMode {
    #[default]
    Vi,
    Emacs,
}

/// Pending Vi operator waiting for a motion or text object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViOp {
    Delete,
    Change,
    Yank,
}

/// Active Vi modal submode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ViSubmode {
    #[default]
    Insert,
    Normal,
    OperatorPending(ViOp, u16),
    OperatorTextObj {
        op: ViOp,
        count: u16,
        around: bool,
    },
    VisualChar(usize),
    VisualLine(u16),
    ReplaceChar,
    PendingG,
    FindChar {
        forward: bool,
        till: bool,
        op: Option<ViOp>,
        count: u16,
    },
}

/// Grapheme-aligned 2D cursor inside the contiguous multiline buffer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cursor2D {
    pub byte_pos: usize,
    pub row: u16,
    pub visual_col: u16,
    pub preferred_col: u16,
}

/// Typed effect returned by [`LineEditor::handle_key`] to the edge loop / `libstride.so`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorEffect {
    None,
    Submit(String),
    OpenHistoryDrawer,
    RequestCompletion,
    HistoryPrev,
    HistoryNext,
    ClearScreen,
    YankOsc52(String),
    Interrupt,
    Eof,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EditSnapshot {
    pub buf: String,
    pub cursor: Cursor2D,
}

#[derive(Debug, Clone)]
pub(crate) struct UndoHistory {
    pub undo: Vec<EditSnapshot>,
    pub redo: Vec<EditSnapshot>,
    pub cap: UndoCapacity,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ViRegs {
    pub register: String,
    pub linewise: bool,
    pub count: u16,
    pub last_find: Option<(char, bool, bool)>,
    pub last_dot: Option<DotAction>,
}

#[derive(Debug, Clone)]
pub(crate) enum DotAction {
    DeleteChar(u16),
    DeleteLine(u16),
    InsertText(String),
}

/// Pure 2D multiline Vi/Emacs line-editor state machine (6 fields <= 12).
#[derive(Debug, Clone)]
pub struct LineEditor {
    pub(crate) buf: String,
    pub(crate) cursor: Cursor2D,
    pub(crate) keymap: KeymapMode,
    pub(crate) vi_mode: ViSubmode,
    pub(crate) history: UndoHistory,
    pub(crate) vi: ViRegs,
}

impl Default for LineEditor {
    fn default() -> Self {
        Self::new(KeymapMode::Vi, UndoCapacity::DEFAULT)
    }
}

impl LineEditor {
    /// Create a fresh empty 2D line editor.
    #[must_use]
    pub fn new(keymap: KeymapMode, undo_cap: UndoCapacity) -> Self {
        Self {
            buf: String::new(),
            cursor: Cursor2D::default(),
            keymap,
            vi_mode: ViSubmode::Insert,
            history: UndoHistory {
                undo: Vec::new(),
                redo: Vec::new(),
                cap: undo_cap,
            },
            vi: ViRegs::default(),
        }
    }

    /// Borrow the full contiguous multiline buffer.
    #[must_use]
    pub fn buffer(&self) -> &str {
        &self.buf
    }

    /// Return the current 2D cursor.
    #[must_use]
    pub const fn cursor(&self) -> Cursor2D {
        self.cursor
    }

    /// Return active Vi submode.
    #[must_use]
    pub const fn vi_mode(&self) -> ViSubmode {
        self.vi_mode
    }

    /// Returns `true` when Vi Normal/Visual/Operator mode is active (flips caret `▸` -> `◂`).
    #[must_use]
    pub const fn is_vi_normal_like(&self) -> bool {
        matches!(self.keymap, KeymapMode::Vi) && !matches!(self.vi_mode, ViSubmode::Insert)
    }

    /// Return the `DECSCUSR` cursor shape sequence (`""` when `adaptive == false`).
    #[must_use]
    pub const fn decscusr_sequence(&self, adaptive: bool) -> &'static str {
        if !adaptive {
            return "";
        }
        if self.is_vi_normal_like() {
            "\x1b[2 q"
        } else {
            "\x1b[6 q"
        }
    }

    /// Replace the entire buffer (e.g., from history recall or `Ctrl-R` selection).
    pub fn set_buffer(&mut self, text: &str) {
        push_undo(self);
        self.buf.clear();
        self.buf.push_str(text);
        self.cursor.byte_pos = self.buf.len();
        self.recompute_cursor(true);
    }

    /// Accept the full Tier 1 ghost-text suffix when cursor sits at end of buffer.
    pub fn accept_ghost_full(&mut self, suffix: &str) -> bool {
        if suffix.is_empty() || self.cursor.byte_pos != self.buf.len() {
            return false;
        }
        push_undo(self);
        self.buf.push_str(suffix);
        self.cursor.byte_pos = self.buf.len();
        self.recompute_cursor(true);
        true
    }

    /// Accept the next shell word/path segment of a Tier 1 ghost-text suffix.
    pub fn accept_ghost_word(&mut self, suffix: &str) -> bool {
        if suffix.is_empty() || self.cursor.byte_pos != self.buf.len() {
            return false;
        }
        let end = next_ghost_word_end(suffix);
        let chunk = suffix.get(..end).unwrap_or(suffix);
        if chunk.is_empty() {
            return false;
        }
        push_undo(self);
        self.buf.push_str(chunk);
        self.cursor.byte_pos = self.buf.len();
        self.recompute_cursor(true);
        true
    }

    /// Handle one decoded keystroke and return any [`EditorEffect`].
    pub fn handle_key(&mut self, code: KeyCode, mods: Modifiers) -> EditorEffect {
        if self.keymap == KeymapMode::Vi && self.vi_mode != ViSubmode::Insert {
            return handle_vi_normal_key(self, code, mods);
        }
        handle_insert_key(self, code, mods)
    }

    /// Handle a bracketed paste payload directly into the 2D buffer.
    pub fn handle_paste(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        push_undo(self);
        let pos = self.cursor.byte_pos.min(self.buf.len());
        self.buf.insert_str(pos, &normalized);
        self.cursor.byte_pos = pos.saturating_add(normalized.len());
        self.vi.last_dot = Some(DotAction::InsertText(normalized));
        self.recompute_cursor(true);
    }

    /// Undo the last edit, restoring exact buffer and 2D cursor.
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.history.undo.pop() else {
            return false;
        };
        self.history.redo.push(EditSnapshot {
            buf: self.buf.clone(),
            cursor: self.cursor,
        });
        self.buf = prev.buf;
        self.cursor = prev.cursor;
        self.clamp_cursor_valid();
        self.cursor.preferred_col = self.cursor.visual_col;
        true
    }

    /// Redo the last undone edit.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.history.redo.pop() else {
            return false;
        };
        self.history.undo.push(EditSnapshot {
            buf: self.buf.clone(),
            cursor: self.cursor,
        });
        self.buf = next.buf;
        self.cursor = next.cursor;
        self.clamp_cursor_valid();
        true
    }

    /// Number of `\n`-delimited lines in the 2D buffer (`>= 1`).
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.buf
            .bytes()
            .filter(|&b| b == b'\n')
            .count()
            .saturating_add(1)
    }

    pub(crate) fn clamp_cursor_valid(&mut self) {
        let mut pos = self.cursor.byte_pos.min(self.buf.len());
        while pos > 0 && !self.buf.is_char_boundary(pos) {
            pos = pos.saturating_sub(1);
        }
        pos = snap_to_grapheme_boundary(&self.buf, pos);
        if self.is_vi_normal_like() {
            pos = clamp_normal_row_end(&self.buf, pos);
        }
        self.cursor.byte_pos = pos;
        self.recompute_cursor(false);
    }

    pub(crate) fn recompute_cursor(&mut self, update_preferred: bool) {
        let pos = self.cursor.byte_pos.min(self.buf.len());
        let before = self.buf.get(..pos).unwrap_or("");
        let row = u16::try_from(before.bytes().filter(|&b| b == b'\n').count()).unwrap_or(u16::MAX);
        let row_start = before.rfind('\n').map_or(0, |idx| idx.saturating_add(1));
        let row_prefix = self.buf.get(row_start..pos).unwrap_or("");
        let visual_col = u16::try_from(
            row_prefix
                .graphemes(true)
                .fold(0usize, |acc, g| acc.saturating_add(grapheme_width(g))),
        )
        .unwrap_or(u16::MAX);
        self.cursor.row = row;
        self.cursor.visual_col = visual_col;
        if update_preferred {
            self.cursor.preferred_col = visual_col;
        }
    }
}

pub(crate) fn push_undo(ed: &mut LineEditor) {
    ed.history.redo.clear();
    let cap = ed.history.cap.as_usize();
    if ed.history.undo.len() >= cap {
        ed.history.undo.remove(0);
    }
    ed.history.undo.push(EditSnapshot {
        buf: ed.buf.clone(),
        cursor: ed.cursor,
    });
}
