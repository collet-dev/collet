//! Pure single-line grapheme-aware text field (`LineField`) shared across
//! `gauge` `/` filter, `seam` `/` search, and `stride` inline drawers
//! (RFC-0009 §5.1, Law C-IV, Issue #41).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_term::{display_width_sanitized, is_forbidden_control, sanitize};
use unicode_segmentation::UnicodeSegmentation;

use crate::keys::{KeyCode, Modifiers};

/// Maximum UTF-8 byte length permitted in a [`LineField`] (RFC-0009 §5.1).
pub const MAX_FIELD_BYTES: usize = 4096;

/// Outcome of handling a keystroke in [`handle_field_key`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKeyOutcome {
    /// Text content changed (caller should refilter / re-search).
    Changed,
    /// Only cursor position moved (caller should redraw caret).
    Moved,
    /// Keystroke is not a field editing chord.
    Unhandled,
}

/// Pure single-line text editor maintaining a valid UTF-8 grapheme cursor (`<= 4096` bytes).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineField {
    text: String,
    cursor_byte: usize,
}

impl LineField {
    /// Construct an empty field with cursor at byte `0`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            text: String::new(),
            cursor_byte: 0,
        }
    }

    /// Construct a field pre-populated with sanitized `initial` text and cursor at the end.
    #[must_use]
    pub fn from_text(initial: &str) -> Self {
        let mut field = Self::new();
        let _ = field.insert_str(initial);
        field
    }

    /// Current sanitized text slice.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Current cursor position in UTF-8 bytes (always a grapheme boundary `<= text().len()`).
    #[must_use]
    pub const fn cursor_byte(&self) -> usize {
        self.cursor_byte
    }

    /// Visual column offset of the cursor from the start of the field.
    #[must_use]
    pub fn visual_col(&self) -> usize {
        let prefix = self.text.get(..self.cursor_byte).unwrap_or("");
        display_width_sanitized(prefix)
    }

    /// Insert one non-control Unicode scalar at the cursor if within [`MAX_FIELD_BYTES`].
    pub fn insert_char(&mut self, ch: char) -> bool {
        if is_forbidden_control(ch) || ch.is_control() {
            return false;
        }
        let add_len = ch.len_utf8();
        if self.text.len().saturating_add(add_len) > MAX_FIELD_BYTES {
            return false;
        }
        let pos = self.cursor_byte.min(self.text.len());
        self.text.insert(pos, ch);
        self.cursor_byte = pos.saturating_add(add_len);
        true
    }

    /// Sanitize and insert a pasted string at the cursor up to [`MAX_FIELD_BYTES`].
    pub fn insert_str(&mut self, raw: &str) -> bool {
        let clean = sanitize(raw);
        let mut changed = false;
        for ch in clean.chars() {
            if self.insert_char(ch) {
                changed = true;
            }
        }
        changed
    }

    /// Delete the grapheme cluster immediately before the cursor.
    pub fn backspace(&mut self) -> bool {
        if self.cursor_byte == 0 {
            return false;
        }
        let prev = prev_grapheme_boundary(&self.text, self.cursor_byte);
        if prev == self.cursor_byte {
            return false;
        }
        self.text.drain(prev..self.cursor_byte);
        self.cursor_byte = prev;
        true
    }

    /// Delete the grapheme cluster at the cursor (`Delete` key).
    pub fn delete_forward(&mut self) -> bool {
        if self.cursor_byte >= self.text.len() {
            return false;
        }
        let next = next_grapheme_boundary(&self.text, self.cursor_byte);
        if next == self.cursor_byte {
            return false;
        }
        self.text.drain(self.cursor_byte..next);
        true
    }

    /// Delete the preceding whitespace + word before the cursor (`Ctrl-W`).
    pub fn delete_word(&mut self) -> bool {
        if self.cursor_byte == 0 {
            return false;
        }
        let start = prev_word_boundary(&self.text, self.cursor_byte);
        if start == self.cursor_byte {
            return false;
        }
        self.text.drain(start..self.cursor_byte);
        self.cursor_byte = start;
        true
    }

    /// Delete from start of line up to the cursor (`Ctrl-U`).
    pub fn kill_to_start(&mut self) -> bool {
        if self.cursor_byte == 0 {
            return false;
        }
        self.text.drain(..self.cursor_byte);
        self.cursor_byte = 0;
        true
    }

    /// Move cursor left by one grapheme cluster.
    pub fn move_left(&mut self) -> bool {
        let prev = prev_grapheme_boundary(&self.text, self.cursor_byte);
        if prev == self.cursor_byte {
            return false;
        }
        self.cursor_byte = prev;
        true
    }

    /// Move cursor right by one grapheme cluster.
    pub fn move_right(&mut self) -> bool {
        let next = next_grapheme_boundary(&self.text, self.cursor_byte);
        if next == self.cursor_byte {
            return false;
        }
        self.cursor_byte = next;
        true
    }

    /// Move cursor to start of field (`Home` / `Ctrl-A`).
    pub fn home(&mut self) {
        self.cursor_byte = 0;
    }

    /// Move cursor to end of field (`End` / `Ctrl-E`).
    pub fn end(&mut self) {
        self.cursor_byte = self.text.len();
    }

    /// Clear all text and reset cursor to `0`.
    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor_byte = 0;
    }
}

/// Move cursor left by one word (`Alt-B` / `Ctrl-Left`).
pub fn move_word_left(field: &mut LineField) -> bool {
    let target = prev_word_boundary(field.text(), field.cursor_byte());
    if target == field.cursor_byte() {
        return false;
    }
    field.cursor_byte = target;
    true
}

/// Move cursor right by one word (`Alt-F` / `Ctrl-Right`).
pub fn move_word_right(field: &mut LineField) -> bool {
    let target = next_word_boundary(field.text(), field.cursor_byte());
    if target == field.cursor_byte() {
        return false;
    }
    field.cursor_byte = target;
    true
}

/// Dispatch standard RFC-0009 §5.1 editing & cursor movement keystrokes on `field`.
pub fn handle_field_key(field: &mut LineField, code: KeyCode, mods: Modifiers) -> FieldKeyOutcome {
    if mods.ctrl && !mods.alt {
        return handle_field_ctrl(field, code);
    }
    if mods.alt && !mods.ctrl {
        return handle_field_alt(field, code);
    }
    if mods.ctrl || mods.alt {
        return FieldKeyOutcome::Unhandled;
    }
    match code {
        KeyCode::Left => moved_if(field.move_left()),
        KeyCode::Right => moved_if(field.move_right()),
        KeyCode::Home => {
            let was = field.cursor_byte();
            field.home();
            moved_if(field.cursor_byte() != was)
        }
        KeyCode::End => {
            let was = field.cursor_byte();
            field.end();
            moved_if(field.cursor_byte() != was)
        }
        KeyCode::Backspace => changed_if(field.backspace()),
        KeyCode::Delete => changed_if(field.delete_forward()),
        KeyCode::Char(ch) => changed_if(field.insert_char(ch)),
        _ => FieldKeyOutcome::Unhandled,
    }
}

fn handle_field_ctrl(field: &mut LineField, code: KeyCode) -> FieldKeyOutcome {
    match code {
        KeyCode::Char('a') => {
            let was = field.cursor_byte();
            field.home();
            moved_if(field.cursor_byte() != was)
        }
        KeyCode::Char('e') => {
            let was = field.cursor_byte();
            field.end();
            moved_if(field.cursor_byte() != was)
        }
        KeyCode::Char('b') => moved_if(field.move_left()),
        KeyCode::Char('f') => moved_if(field.move_right()),
        KeyCode::Left => moved_if(move_word_left(field)),
        KeyCode::Right => moved_if(move_word_right(field)),
        KeyCode::Char('w') => changed_if(field.delete_word()),
        KeyCode::Char('u') => changed_if(field.kill_to_start()),
        _ => FieldKeyOutcome::Unhandled,
    }
}

fn handle_field_alt(field: &mut LineField, code: KeyCode) -> FieldKeyOutcome {
    match code {
        KeyCode::Char('b') => moved_if(move_word_left(field)),
        KeyCode::Char('f') => moved_if(move_word_right(field)),
        _ => FieldKeyOutcome::Unhandled,
    }
}

const fn changed_if(b: bool) -> FieldKeyOutcome {
    if b {
        FieldKeyOutcome::Changed
    } else {
        FieldKeyOutcome::Moved
    }
}

const fn moved_if(_moved: bool) -> FieldKeyOutcome {
    FieldKeyOutcome::Moved
}

fn prev_grapheme_boundary(text: &str, cursor: usize) -> usize {
    let prefix = text.get(..cursor.min(text.len())).unwrap_or("");
    let mut prev = 0usize;
    for (idx, _) in prefix.grapheme_indices(true) {
        prev = idx;
    }
    prev
}

fn next_grapheme_boundary(text: &str, cursor: usize) -> usize {
    let pos = cursor.min(text.len());
    let suffix = text.get(pos..).unwrap_or("");
    match suffix.graphemes(true).next() {
        Some(g) => pos.saturating_add(g.len()),
        None => pos,
    }
}

fn prev_word_boundary(text: &str, cursor: usize) -> usize {
    let prefix = text.get(..cursor.min(text.len())).unwrap_or("");
    let mut idx = prefix.len();
    for (bi, ch) in prefix.char_indices().rev() {
        if !ch.is_whitespace() {
            break;
        }
        idx = bi;
    }
    let trimmed = prefix.get(..idx).unwrap_or("");
    let mut word_start = 0usize;
    for (bi, ch) in trimmed.char_indices().rev() {
        if ch.is_whitespace() {
            word_start = bi.saturating_add(ch.len_utf8());
            break;
        }
    }
    word_start
}

fn next_word_boundary(text: &str, cursor: usize) -> usize {
    let pos = cursor.min(text.len());
    let suffix = text.get(pos..).unwrap_or("");
    let mut seen_word = false;
    for (rel, ch) in suffix.char_indices() {
        if ch.is_whitespace() {
            if seen_word {
                return pos.saturating_add(rel);
            }
        } else {
            seen_word = true;
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_field_insert_backspace_cursor_and_word_ops() {
        let mut f = LineField::new();
        assert!(f.insert_str("cargo test --locked"));
        assert_eq!(f.text(), "cargo test --locked");
        assert_eq!(f.visual_col(), 19);

        assert!(f.delete_word());
        assert_eq!(f.text(), "cargo test ");
        f.home();
        assert_eq!(f.cursor_byte(), 0);
        assert!(move_word_right(&mut f));
        assert_eq!(f.cursor_byte(), 5);
        assert!(f.insert_char('!'));
        assert_eq!(f.text(), "cargo! test ");
        assert!(f.backspace());
        assert_eq!(f.text(), "cargo test ");
        f.end();
        assert_eq!(f.cursor_byte(), f.text().len());
        f.clear();
        assert_eq!(f.text(), "");
        assert_eq!(f.cursor_byte(), 0);
    }

    #[test]
    fn line_field_handles_wide_utf8_graphemes_and_cap() {
        let mut f = LineField::from_text("a漢b");
        assert_eq!(f.visual_col(), 4);
        assert!(f.move_left());
        assert_eq!(f.visual_col(), 3);
        assert!(f.backspace());
        assert_eq!(f.text(), "ab");
        assert_eq!(f.visual_col(), 1);

        let huge = "x".repeat(MAX_FIELD_BYTES + 100);
        let capped = LineField::from_text(&huge);
        assert_eq!(capped.text().len(), MAX_FIELD_BYTES);
    }
}
