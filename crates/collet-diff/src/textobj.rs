//! Read-only text objects for visual mode and operator-pending `y` (RFC-0014 §3.2, Issue #51).
//! Mirrored by `Collet.Motion` Law M-V.
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use crate::cursor::Pos;
use crate::line_source::{LineSource, char_class, row_len, run_end, run_start};
use crate::motions::find_partner;

/// Text-object family selected by the key after `i` / `a`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextObject {
    Word { big: bool },
    Quote(char),
    Bracket(char, char),
    Paragraph,
}

impl TextObject {
    /// Object named by `key` (`w W " ' \` ( ) [ ] { } p`).
    #[must_use]
    pub const fn from_char(key: char) -> Option<Self> {
        match key {
            'w' => Some(Self::Word { big: false }),
            'W' => Some(Self::Word { big: true }),
            '"' | '\'' | '`' => Some(Self::Quote(key)),
            '(' | ')' => Some(Self::Bracket('(', ')')),
            '[' | ']' => Some(Self::Bracket('[', ']')),
            '{' | '}' => Some(Self::Bracket('{', '}')),
            'p' => Some(Self::Paragraph),
            _ => None,
        }
    }
}

/// Resolved inclusive span; `linewise` covers whole rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectSpan {
    pub start: Pos,
    pub end: Pos,
    pub linewise: bool,
}

const fn charwise(start: Pos, end: Pos) -> ObjectSpan {
    ObjectSpan {
        start,
        end,
        linewise: false,
    }
}

fn to_col(i: usize) -> Option<u32> {
    u32::try_from(i).ok()
}

/// Half-open `[start, end)` word span on one row. Mirrors `Collet.Motion.wordObject`.
#[must_use]
pub fn word_span(line: &[char], col: usize, big: bool, around: bool) -> Option<(usize, usize)> {
    let class = char_class(*line.get(col)?, big);
    let start = run_start(line, col, class, big);
    let end = run_end(line, col, class, big);
    if !around {
        return Some((start, end));
    }
    if class == 0 {
        let next = line
            .get(end)
            .map_or(end, |&c| run_end(line, end, char_class(c, big), big));
        return Some((start, next));
    }
    let trailing = run_end(line, end, 0, big);
    if trailing > end {
        return Some((start, trailing));
    }
    Some((run_start(line, start, 0, big), end))
}

/// Inclusive columns of the quote pair containing `col`, honouring backslash escapes.
fn quote_pair(line: &[char], col: usize, quote: char) -> Option<(usize, usize)> {
    let mut open: Option<usize> = None;
    let mut escaped = false;
    for (i, &c) in line.iter().enumerate() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            match open.take() {
                Some(o) if o <= col && col <= i => return Some((o, i)),
                Some(_) => {}
                None if i > col => return None,
                None => open = Some(i),
            }
        }
    }
    None
}

fn quote_object<S: LineSource>(src: &S, at: Pos, quote: char, around: bool) -> Option<ObjectSpan> {
    let (open, close) = quote_pair(&src.line(at.row), at.col as usize, quote)?;
    let (lo, hi) = if around {
        (open, close)
    } else {
        (open.saturating_add(1), close.saturating_sub(1))
    };
    if lo > hi {
        return None;
    }
    Some(charwise(
        Pos::new(at.row, to_col(lo)?),
        Pos::new(at.row, to_col(hi)?),
    ))
}

fn enclosing_pair<S: LineSource>(src: &S, at: Pos, open: char, close: char) -> Option<(Pos, Pos)> {
    let under = src.line(at.row).get(at.col as usize).copied();
    if under == Some(open) {
        return Some((at, find_partner(src, at, open, close, true)?));
    }
    let start = find_partner(src, at, close, open, false)?;
    if under == Some(close) {
        return Some((start, at));
    }
    Some((start, find_partner(src, at, open, close, true)?))
}

/// Contents of a bracket pair, trimming the bare newline after `{` and the closer's indent.
fn bracket_inner<S: LineSource>(src: &S, open: Pos, close: Pos) -> Option<(Pos, Pos)> {
    let mut start = Pos::new(open.row, open.col.saturating_add(1));
    if start.col >= row_len(&src.line(open.row)) && close.row > open.row {
        start = Pos::new(open.row.saturating_add(1), 0);
    }
    let close_line = src.line(close.row);
    let head = close_line.get(..close.col as usize).unwrap_or(&close_line);
    let end = if close.row > open.row && head.iter().all(|c| c.is_whitespace()) {
        let row = close.row.saturating_sub(1);
        Pos::new(row, row_len(&src.line(row)).saturating_sub(1))
    } else {
        Pos::new(close.row, close.col.checked_sub(1)?)
    };
    (start <= end).then_some((start, end))
}

fn paragraph_object<S: LineSource>(src: &S, at: Pos, around: bool) -> ObjectSpan {
    let last = src.rows().saturating_sub(1);
    let kind = src.is_boundary(at.row);
    let extend_down = |mut row: u32, want: bool| {
        while row < last && src.is_boundary(row.saturating_add(1)) == want {
            row = row.saturating_add(1);
        }
        row
    };
    let extend_up = |mut row: u32, want: bool| {
        while row > 0 && src.is_boundary(row.saturating_sub(1)) == want {
            row = row.saturating_sub(1);
        }
        row
    };
    let mut start = extend_up(at.row, kind);
    let mut end = extend_down(at.row, kind);
    if around {
        if end < last {
            end = extend_down(end.saturating_add(1), !kind);
        } else if start > 0 {
            start = extend_up(start.saturating_sub(1), !kind);
        }
    }
    ObjectSpan {
        start: Pos::new(start, 0),
        end: Pos::new(end, row_len(&src.line(end)).saturating_sub(1)),
        linewise: true,
    }
}

/// Resolve `object` around the cursor `at`, or `None` when no such object contains it.
#[must_use]
pub fn resolve_text_object<S: LineSource>(
    src: &S,
    at: Pos,
    object: TextObject,
    around: bool,
) -> Option<ObjectSpan> {
    if at.row >= src.rows() {
        return None;
    }
    match object {
        TextObject::Word { big } => {
            let (lo, hi) = word_span(&src.line(at.row), at.col as usize, big, around)?;
            Some(charwise(
                Pos::new(at.row, to_col(lo)?),
                Pos::new(at.row, to_col(hi.checked_sub(1)?)?),
            ))
        }
        TextObject::Quote(q) => quote_object(src, at, q, around),
        TextObject::Bracket(open, close) => {
            let (o, c) = enclosing_pair(src, at, open, close)?;
            if around {
                return Some(charwise(o, c));
            }
            bracket_inner(src, o, c).map(|(s, e)| charwise(s, e))
        }
        TextObject::Paragraph => Some(paragraph_object(src, at, around)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motions::tests::Lines;

    fn text(src: &Lines, at: (u32, u32), key: char, around: bool) -> Option<String> {
        let obj = TextObject::from_char(key).expect("object key");
        let s = resolve_text_object(src, Pos::new(at.0, at.1), obj, around)?;
        let mut rows = Vec::new();
        for row in s.start.row..=s.end.row {
            let line = src.line(row);
            let lo = if row == s.start.row { s.start.col } else { 0 } as usize;
            let hi = if row == s.end.row {
                s.end.col as usize + 1
            } else {
                line.len()
            };
            rows.push(line[lo..hi.min(line.len())].iter().collect::<String>());
        }
        Some(rows.join("\n"))
    }

    #[test]
    fn words_quotes_brackets_and_paragraphs() {
        let s = Lines::new(concat!(
            "let msg = greet(\"hi \\\"you\\\"\", [1, 2]);\n",
            "if ok {\n    run(a);\n    stop();\n}\n\nend f()"
        ));
        assert_eq!(text(&s, (0, 5), 'w', false).as_deref(), Some("msg"));
        assert_eq!(text(&s, (0, 5), 'w', true).as_deref(), Some("msg "));
        assert_eq!(text(&s, (6, 5), 'W', true).as_deref(), Some(" f()"));
        assert_eq!(
            text(&s, (0, 18), '"', false).as_deref(),
            Some("hi \\\"you\\\"")
        );
        assert_eq!(text(&s, (0, 0), '"', false), None);
        assert_eq!(text(&s, (0, 31), '[', false).as_deref(), Some("1, 2"));
        assert_eq!(text(&s, (0, 31), '[', true).as_deref(), Some("[1, 2]"));
        assert_eq!(
            text(&s, (0, 31), ')', true).as_deref(),
            Some("(\"hi \\\"you\\\"\", [1, 2])")
        );
        assert_eq!(
            text(&s, (3, 6), '{', false).as_deref(),
            Some("    run(a);\n    stop();")
        );
        assert_eq!(text(&s, (6, 5), '(', false), None);
        assert_eq!(text(&s, (6, 5), 'p', false).as_deref(), Some("end f()"));
        let ap = resolve_text_object(&s, Pos::new(2, 0), TextObject::Paragraph, true);
        assert_eq!(ap.map(|o| (o.start.row, o.end.row)), Some((0, 5)));
    }
}
