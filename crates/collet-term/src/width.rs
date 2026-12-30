//! Extended grapheme display-width measurement and tab-stop math (RFC-0001 §3.1).

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::sanitize::{is_forbidden_control, sanitize, sanitize_expand_tabs};

/// Bounded tab-stop width (`1..=16`).
#[tauten::refined(value >= 1 && value <= 16, serde)]
#[tauten::persisted]
pub struct TabWidth(u8);

impl TabWidth {
    /// Default 4-column tab stop.
    pub const DEFAULT: Self = Self::lit::<4>();
    /// Standard 8-column terminal tab stop.
    pub const EIGHT: Self = Self::lit::<8>();

    /// Clamp any raw `u8` into `1..=16`.
    #[must_use]
    pub const fn clamped(raw: u8) -> Self {
        let bounded = if raw < 1 {
            1
        } else if raw > 16 {
            16
        } else {
            raw
        };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::DEFAULT,
        }
    }

    /// Return the underlying column count (`1..=16`).
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self.0
    }
}

/// Compute the next tab-stop column strictly greater than `col`.
///
/// Mirrors `Collet.Term.nextTabStop` and satisfies:
/// `col < next_tab_stop(col, tw) <= col + tw` and `next_tab_stop(col, tw) % tw == 0`.
#[must_use]
pub const fn next_tab_stop(col: usize, tab_width: TabWidth) -> usize {
    let tw = tab_width.as_u8() as usize;
    let rem = col % tw;
    col.saturating_add(tw - rem)
}

/// Terminal column width of a single sanitized Unicode scalar (`0`, `1`, or `2`).
#[must_use]
pub fn char_cell_width(ch: char) -> usize {
    if is_forbidden_control(ch) {
        return 0;
    }
    if ch.is_ascii() {
        return 1;
    }
    ch.width().unwrap_or(0).min(2)
}

/// Terminal column width of a single extended grapheme cluster (`0`, `1`, or `2`).
///
/// Handles ASCII fast-path, East Asian wide glyphs (2 cells), combining marks (0 cells),
/// and ZWJ/VS16 emoji sequences (clamped cleanly to at most 2 cells).
#[must_use]
pub fn grapheme_width(grapheme: &str) -> usize {
    if grapheme.is_empty() {
        return 0;
    }
    if grapheme.len() == 1 {
        let b = grapheme.as_bytes().first().copied().unwrap_or(0);
        return usize::from((0x20..=0x7E).contains(&b));
    }
    if grapheme.chars().all(is_forbidden_control) {
        return 0;
    }
    let has_emoji_join = grapheme.contains('\u{200D}') || grapheme.contains('\u{FE0F}');
    let raw = grapheme.width();
    if has_emoji_join && raw > 0 {
        return 2;
    }
    raw.min(2)
}

/// Measure display column width of an already-sanitized UTF-8 string.
#[must_use]
pub fn display_width_sanitized(text: &str) -> usize {
    let mut total: usize = 0;
    for g in text.graphemes(true) {
        total = total.saturating_add(grapheme_width(g));
    }
    total
}

/// Sanitize untrusted `text` and compute its terminal column width.
#[must_use]
pub fn display_width(text: &str) -> usize {
    let clean = sanitize(text);
    display_width_sanitized(&clean)
}

/// Sanitize untrusted `text` with deterministic tab expansion and compute its column width.
#[must_use]
pub fn display_width_with_tabs(text: &str, tab_width: TabWidth) -> usize {
    let expanded = sanitize_expand_tabs(text, tab_width);
    display_width_sanitized(&expanded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_ascii_cjk_combining_and_zwj() {
        assert_eq!(display_width("collet"), 6);
        assert_eq!(display_width("漢字"), 4);
        // 'e' + combining acute accent = 1 cell
        assert_eq!(display_width("e\u{0301}"), 1);
        // ZWJ emoji sequence fits in 2 cells
        assert_eq!(display_width("👩\u{200D}💻"), 2);
        // Escapes are stripped before width calculation
        assert_eq!(display_width("\x1b[38;2;227;165;75mhello\x1b[0m"), 5);
    }

    #[test]
    fn tab_stop_advances_to_multiple() {
        let tw = TabWidth::DEFAULT;
        assert_eq!(next_tab_stop(0, tw), 4);
        assert_eq!(next_tab_stop(1, tw), 4);
        assert_eq!(next_tab_stop(3, tw), 4);
        assert_eq!(next_tab_stop(4, tw), 8);
        assert_eq!(display_width_with_tabs("ab\tcd", tw), 6);
    }
}
