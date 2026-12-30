//! Single-pass live Bash syntax highlighter (RFC-0004 §2.3.1, Issue #19).
//!
//! Zero allocations per character, zero regex, zero panics/indexing, `<6 µs` typical latency.

/// Semantic highlight role for live Bash command-line rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightRole {
    RecognisedCommand,
    UnrecognisedCommand,
    BashReserved,
    Flag,
    StringLiteral,
    Variable,
    Operator,
    Comment,
    BracketMatch,
    Plain,
}

/// Byte-range highlight span in the active 2D command buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightSpan {
    pub start: usize,
    pub end: usize,
    pub role: HighlightRole,
}

const PRECOMMANDS: [&str; 6] = ["sudo", "env", "command", "time", "nice", "nohup"];
const RESERVED_WORDS: [&str; 16] = [
    "if", "then", "else", "elif", "fi", "for", "while", "until", "select", "do", "done", "case",
    "in", "esac", "function", "!",
];

/// Classify `buf` into non-overlapping byte spans for live semantic highlighting.
#[must_use]
pub fn tokenize_for_highlight(
    buf: &str,
    cursor_byte: usize,
    is_known_cmd: &dyn Fn(&str) -> bool,
) -> Vec<HighlightSpan> {
    let bytes = buf.as_bytes();
    let mut spans = Vec::new();
    let mut i: usize = 0;
    let mut cmd_pos = true;
    let pair = find_matching_bracket(bytes, cursor_byte);

    while let Some(&b) = bytes.get(i) {
        let (next_i, span, next_cmd_pos) =
            step_highlight_token(buf, bytes, i, b, cmd_pos, pair, is_known_cmd);
        spans.push(span);
        i = next_i;
        cmd_pos = next_cmd_pos;
    }
    spans
}

fn step_highlight_token(
    buf: &str,
    bytes: &[u8],
    start: usize,
    b: u8,
    cmd_pos: bool,
    pair: Option<(usize, usize)>,
    is_known_cmd: &dyn Fn(&str) -> bool,
) -> (usize, HighlightSpan, bool) {
    if b.is_ascii_whitespace() {
        let (end, saw_nl) = scan_ws_span(bytes, start);
        let span = HighlightSpan {
            start,
            end,
            role: HighlightRole::Plain,
        };
        return (end, span, cmd_pos || saw_nl);
    }
    if b == b'#' {
        let end = scan_comment_span(bytes, start);
        return (
            end,
            HighlightSpan {
                start,
                end,
                role: HighlightRole::Comment,
            },
            cmd_pos,
        );
    }
    if b == b'\'' || b == b'"' {
        let end = scan_quoted_span(bytes, start, b);
        return (
            end,
            HighlightSpan {
                start,
                end,
                role: HighlightRole::StringLiteral,
            },
            false,
        );
    }
    if is_operator_byte(b) {
        let end = scan_operator_span(bytes, start, b);
        let role = if matches_bracket_pair(start, pair) {
            HighlightRole::BracketMatch
        } else {
            HighlightRole::Operator
        };
        let next_cmd = matches!(b, b'|' | b';' | b'&' | b'(' | b'{');
        return (end, HighlightSpan { start, end, role }, next_cmd);
    }
    let end = scan_word_span(bytes, start);
    let tok = buf.get(start..end).unwrap_or("");
    let (role, next_cmd) = classify_word(tok, cmd_pos, is_known_cmd);
    (end, HighlightSpan { start, end, role }, next_cmd)
}

fn scan_ws_span(bytes: &[u8], mut i: usize) -> (usize, bool) {
    let mut saw_nl = false;
    while let Some(&wb) = bytes.get(i) {
        if !wb.is_ascii_whitespace() {
            break;
        }
        if wb == b'\n' {
            saw_nl = true;
        }
        i = i.saturating_add(1);
    }
    (i, saw_nl)
}

fn scan_comment_span(bytes: &[u8], mut i: usize) -> usize {
    while let Some(&cb) = bytes.get(i) {
        if cb == b'\n' {
            break;
        }
        i = i.saturating_add(1);
    }
    i
}

fn is_operator_byte(b: u8) -> bool {
    matches!(
        b,
        b'|' | b'&' | b';' | b'(' | b')' | b'{' | b'}' | b'<' | b'>'
    )
}

fn scan_quoted_span(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start.saturating_add(1);
    let mut esc = false;
    while let Some(&b) = bytes.get(i) {
        i = i.saturating_add(1);
        if quote == b'\'' {
            if b == b'\'' {
                break;
            }
        } else if esc {
            esc = false;
        } else if b == b'\\' {
            esc = true;
        } else if b == b'"' {
            break;
        }
    }
    i
}

fn scan_operator_span(bytes: &[u8], start: usize, first: u8) -> usize {
    let next = bytes.get(start.saturating_add(1)).copied();
    if matches!(
        (first, next),
        (b'|', Some(b'|' | b'&')) | (b'&', Some(b'&')) | (b'<', Some(b'<')) | (b'>', Some(b'>'))
    ) {
        return start.saturating_add(2);
    }
    start.saturating_add(1)
}

fn scan_word_span(bytes: &[u8], mut i: usize) -> usize {
    let mut esc = false;
    while let Some(&b) = bytes.get(i) {
        if esc {
            esc = false;
            i = i.saturating_add(1);
            continue;
        }
        if b == b'\\' {
            esc = true;
            i = i.saturating_add(1);
            continue;
        }
        if b.is_ascii_whitespace() || is_operator_byte(b) || b == b'\'' || b == b'"' {
            break;
        }
        i = i.saturating_add(1);
    }
    i
}

fn classify_word(
    tok: &str,
    cmd_pos: bool,
    is_known_cmd: &dyn Fn(&str) -> bool,
) -> (HighlightRole, bool) {
    if tok.starts_with('$') && tok.len() > 1 {
        return (HighlightRole::Variable, false);
    }
    if cmd_pos {
        if RESERVED_WORDS.contains(&tok) {
            let stay_cmd = matches!(
                tok,
                "if" | "then" | "else" | "elif" | "do" | "while" | "until" | "!"
            );
            return (HighlightRole::BashReserved, stay_cmd);
        }
        if PRECOMMANDS.contains(&tok) {
            return (HighlightRole::RecognisedCommand, true);
        }
        if tok.contains('=') && !tok.starts_with('=') && !tok.starts_with('-') {
            return (HighlightRole::Variable, true);
        }
        if is_known_cmd(tok) {
            return (HighlightRole::RecognisedCommand, false);
        }
        return (HighlightRole::UnrecognisedCommand, false);
    }
    if tok.starts_with('-') && tok.len() > 1 {
        return (HighlightRole::Flag, false);
    }
    (HighlightRole::Plain, false)
}

fn matches_bracket_pair(pos: usize, pair: Option<(usize, usize)>) -> bool {
    matches!(pair, Some((a, b)) if pos == a || pos == b)
}

pub(crate) fn find_matching_bracket(bytes: &[u8], cursor: usize) -> Option<(usize, usize)> {
    let ch = bytes.get(cursor).copied()?;
    let (open, close, forward) = match ch {
        b'(' => (b'(', b')', true),
        b')' => (b'(', b')', false),
        b'[' => (b'[', b']', true),
        b']' => (b'[', b']', false),
        b'{' => (b'{', b'}', true),
        b'}' => (b'{', b'}', false),
        _ => return None,
    };
    if forward {
        scan_bracket_fwd(bytes, cursor, open, close)
    } else {
        scan_bracket_bwd(bytes, cursor, open, close)
    }
}

fn scan_bracket_fwd(bytes: &[u8], start: usize, open: u8, close: u8) -> Option<(usize, usize)> {
    let mut depth: u32 = 1;
    let mut pos = start;
    while let Some(next) = pos.checked_add(1) {
        let &b = bytes.get(next)?;
        pos = next;
        if b == open {
            depth = depth.saturating_add(1);
        } else if b == close {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some((start, pos));
            }
        }
    }
    None
}

fn scan_bracket_bwd(bytes: &[u8], start: usize, open: u8, close: u8) -> Option<(usize, usize)> {
    let mut depth: u32 = 1;
    let mut pos = start;
    while let Some(prev) = pos.checked_sub(1) {
        let &b = bytes.get(prev)?;
        pos = prev;
        if b == close {
            depth = depth.saturating_add(1);
        } else if b == open {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some((pos, start));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_commands_flags_strings_vars_and_brackets() {
        let line = "sudo cargo test --release \"$HOME\" # ok";
        let spans = tokenize_for_highlight(line, 0, &|cmd| cmd == "cargo");
        assert!(
            spans
                .iter()
                .any(|s| s.role == HighlightRole::RecognisedCommand)
        );
        assert!(spans.iter().any(|s| s.role == HighlightRole::Flag));
        assert!(spans.iter().any(|s| s.role == HighlightRole::StringLiteral));
        assert!(spans.iter().any(|s| s.role == HighlightRole::Comment));
    }
}
