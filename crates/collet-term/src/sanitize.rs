//! Mandatory untrusted text sanitization for terminal output (RFC-0001 §3.1, §4.4).
//!
//! Strips ANSI CSI/OSC/DCS/SOS/PM/APC escape sequences, C0/C1 control characters,
//! DEL, and Unicode bidirectional control/override codepoints before display width
//! measurement or cell grid placement.

use crate::width::{TabWidth, next_tab_stop};

/// Returns `true` if `ch` is a C0/C1 control, DEL, or Unicode bidi override codepoint
/// that must never reach a terminal cell grid or Readline prompt unframed.
#[must_use]
pub const fn is_forbidden_control(ch: char) -> bool {
    let cp = ch as u32;
    cp <= 0x1F
        || cp == 0x7F
        || (cp >= 0x80 && cp <= 0x9F)
        || (cp >= 0x202A && cp <= 0x202E)
        || (cp >= 0x2066 && cp <= 0x2069)
        || cp == 0x200E
        || cp == 0x200F
        || cp == 0x061C
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SanitizeState {
    Normal,
    Esc,
    Csi,
    Osc,
    OscEsc,
    StringSeq,
    StringEsc,
}

fn step_normal(ch: char) -> (SanitizeState, Option<char>) {
    if ch == '\x1b' {
        (SanitizeState::Esc, None)
    } else if is_forbidden_control(ch) {
        (SanitizeState::Normal, None)
    } else {
        (SanitizeState::Normal, Some(ch))
    }
}

fn step_esc(ch: char) -> (SanitizeState, Option<char>) {
    let cp = ch as u32;
    if ch == '[' {
        (SanitizeState::Csi, None)
    } else if ch == ']' {
        (SanitizeState::Osc, None)
    } else if matches!(ch, 'P' | 'X' | '^' | '_') {
        (SanitizeState::StringSeq, None)
    } else if (0x20..=0x2F).contains(&cp) || ch == '\x1b' {
        (SanitizeState::Esc, None)
    } else {
        (SanitizeState::Normal, None)
    }
}

fn step_csi(ch: char) -> (SanitizeState, Option<char>) {
    let cp = ch as u32;
    if (0x40..=0x7E).contains(&cp) {
        (SanitizeState::Normal, None)
    } else if ch == '\x1b' {
        (SanitizeState::Esc, None)
    } else {
        (SanitizeState::Csi, None)
    }
}

fn step_osc(ch: char) -> (SanitizeState, Option<char>) {
    if ch == '\x07' {
        (SanitizeState::Normal, None)
    } else if ch == '\x1b' {
        (SanitizeState::OscEsc, None)
    } else {
        (SanitizeState::Osc, None)
    }
}

fn step_osc_esc(ch: char) -> (SanitizeState, Option<char>) {
    if ch == '\\' {
        (SanitizeState::Normal, None)
    } else if ch == '\x1b' {
        (SanitizeState::OscEsc, None)
    } else {
        (SanitizeState::Osc, None)
    }
}

fn step_string_seq(ch: char) -> (SanitizeState, Option<char>) {
    if ch == '\x1b' {
        (SanitizeState::StringEsc, None)
    } else {
        (SanitizeState::StringSeq, None)
    }
}

fn step_string_esc(ch: char) -> (SanitizeState, Option<char>) {
    if ch == '\\' {
        (SanitizeState::Normal, None)
    } else if ch == '\x1b' {
        (SanitizeState::StringEsc, None)
    } else {
        (SanitizeState::StringSeq, None)
    }
}

fn sanitize_step(state: SanitizeState, ch: char) -> (SanitizeState, Option<char>) {
    match state {
        SanitizeState::Normal => step_normal(ch),
        SanitizeState::Esc => step_esc(ch),
        SanitizeState::Csi => step_csi(ch),
        SanitizeState::Osc => step_osc(ch),
        SanitizeState::OscEsc => step_osc_esc(ch),
        SanitizeState::StringSeq => step_string_seq(ch),
        SanitizeState::StringEsc => step_string_esc(ch),
    }
}

/// Strip all escape sequences, C0/C1 control characters, DEL, and Unicode bidi overrides.
///
/// Mirrors `Collet.Term.sanitize` character-for-character and is differentially tested
/// against `collet-calc term sanitize`.
#[must_use]
pub fn sanitize(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut state = SanitizeState::Normal;
    for ch in input.chars() {
        let (next, emitted) = sanitize_step(state, ch);
        state = next;
        if let Some(c) = emitted {
            out.push(c);
        }
    }
    out
}

/// Strip escape sequences and replace standalone forbidden controls with `placeholder`.
///
/// If `placeholder` itself is a forbidden control, `'?'` is substituted so the output
/// never contains forbidden control characters.
#[must_use]
pub fn sanitize_with_placeholder(input: &str, placeholder: char) -> String {
    let safe_ph = if is_forbidden_control(placeholder) {
        '?'
    } else {
        placeholder
    };
    let mut out = String::with_capacity(input.len());
    let mut state = SanitizeState::Normal;
    for ch in input.chars() {
        if state == SanitizeState::Normal && ch != '\x1b' && is_forbidden_control(ch) {
            out.push(safe_ph);
            continue;
        }
        let (next, emitted) = sanitize_step(state, ch);
        state = next;
        if let Some(c) = emitted {
            out.push(c);
        }
    }
    out
}

/// Sanitize `input` while expanding literal `\t` characters to spaces using `tab_width`.
#[must_use]
pub fn sanitize_expand_tabs(input: &str, tab_width: TabWidth) -> String {
    let mut out = String::with_capacity(input.len());
    let mut state = SanitizeState::Normal;
    let mut col: usize = 0;
    for ch in input.chars() {
        if state == SanitizeState::Normal && ch == '\t' {
            let next_col = next_tab_stop(col, tab_width);
            let spaces = next_col.saturating_sub(col);
            for _ in 0..spaces {
                out.push(' ');
            }
            col = next_col;
            continue;
        }
        let (next, emitted) = sanitize_step(state, ch);
        state = next;
        if let Some(c) = emitted {
            out.push(c);
            col = col.saturating_add(crate::width::char_cell_width(c));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_csi_osc_dcs_and_bidi() {
        let evil = "\x1b[31mred\x1b[0m \x1b]0;title\x07ok\x1b]8;;https://x\x1b\\link\x1bP1$r\x1b\\ \u{202E}rlo\x00\x7f\u{009B}31m";
        let clean = sanitize(evil);
        assert_eq!(clean, "red oklink rlo31m");
        assert!(clean.chars().all(|c| !is_forbidden_control(c)));
    }

    #[test]
    fn placeholder_replaces_standalone_controls_only() {
        let raw = "a\x1b[32mb\x00c\u{202E}d";
        assert_eq!(
            sanitize_with_placeholder(raw, '\u{FFFD}'),
            "ab\u{FFFD}c\u{FFFD}d"
        );
        assert_eq!(sanitize_with_placeholder(raw, '\x07'), "ab?c?d");
    }

    #[test]
    fn expands_tabs_deterministically() {
        let tw = TabWidth::DEFAULT; // 4
        assert_eq!(sanitize_expand_tabs("a\tb\x1b[31m\tc", tw), "a   b   c");
    }
}
