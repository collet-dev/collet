//! Read-only Vim motion engine over an abstract line source (RFC-0014 §3.2, Issue #50).
//! Mirrored by `Collet.Motion` and checked by `collet-calc motion`.
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_term::char_cell_width;

use crate::cursor::{CharFindKind, Pos, clamp_col};
use crate::line_source::{LineSource, char_class, row_len, run_end, run_start};

/// Rows scanned in either direction while matching a bracket.
pub const MAX_BRACKET_SCAN_ROWS: u32 = 2_000;

/// Word-motion flavour (`w`, `b`, `e`, `ge`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordStep {
    NextStart,
    PrevStart,
    NextEnd,
    PrevEnd,
}

/// Read-only motion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    LineStart,
    FirstNonBlank,
    LineEnd,
    Word {
        step: WordStep,
        big: bool,
    },
    Find {
        kind: CharFindKind,
        ch: char,
        repeat: bool,
    },
    MatchBracket,
    Paragraph {
        forward: bool,
    },
    GotoRow(u32),
}

/// How an operator treats the span between origin and target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanKind {
    /// Target char excluded.
    Exclusive,
    /// Target char included.
    Inclusive,
    /// Whole rows.
    Linewise,
}

/// Motion target plus operator span kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Landing {
    pub pos: Pos,
    pub span: SpanKind,
}

impl Landing {
    const fn exclusive(pos: Pos) -> Self {
        Self {
            pos,
            span: SpanKind::Exclusive,
        }
    }

    const fn inclusive(pos: Pos) -> Self {
        Self {
            pos,
            span: SpanKind::Inclusive,
        }
    }

    const fn linewise(pos: Pos) -> Self {
        Self {
            pos,
            span: SpanKind::Linewise,
        }
    }
}

/// Cached row walker, so long counts never re-materialize the same row.
struct Walker<'a, S: LineSource> {
    src: &'a S,
    big: bool,
    row: u32,
    col: usize,
    line: Vec<char>,
    /// Set once a forward motion ran out of document.
    at_end: bool,
}

impl<'a, S: LineSource> Walker<'a, S> {
    fn new(src: &'a S, from: Pos, big: bool) -> Self {
        Self {
            src,
            big,
            row: from.row,
            col: from.col as usize,
            line: src.line(from.row),
            at_end: false,
        }
    }

    fn pos(&self) -> Pos {
        Pos::new(self.row, u32::try_from(self.col).unwrap_or(u32::MAX))
    }

    fn enter_next_row(&mut self) -> bool {
        let next = self.row.saturating_add(1);
        if next >= self.src.rows() {
            self.col = self.col.max(self.line.len().saturating_sub(1));
            self.at_end = true;
            return false;
        }
        self.row = next;
        self.line = self.src.line(next);
        self.col = 0;
        true
    }

    fn enter_prev_row(&mut self) -> bool {
        let Some(prev) = self.row.checked_sub(1) else {
            self.col = 0;
            return false;
        };
        self.row = prev;
        self.line = self.src.line(prev);
        self.col = self.line.len();
        true
    }

    /// `w` / `W`: start of the next word; empty rows are stops.
    fn next_start(&mut self) {
        let mut at = self.col;
        if let Some(&c) = self.line.get(at) {
            let class = char_class(c, self.big);
            if class != 0 {
                at = run_end(&self.line, at, class, self.big);
            }
        }
        loop {
            at = run_end(&self.line, at, 0, self.big);
            if at < self.line.len() {
                self.col = at;
                return;
            }
            if !self.enter_next_row() || self.line.is_empty() {
                return;
            }
            at = 0;
        }
    }

    /// `b` / `B`: start of the previous word; empty rows are stops.
    fn prev_start(&mut self) {
        loop {
            let end = run_start(&self.line, self.col, 0, self.big);
            if let Some(last) = end.checked_sub(1)
                && let Some(&c) = self.line.get(last)
            {
                self.col = run_start(&self.line, end, char_class(c, self.big), self.big);
                return;
            }
            if !self.enter_prev_row() || self.line.is_empty() {
                return;
            }
        }
    }

    /// `e` / `E`: end of the next word.
    fn next_end(&mut self) {
        let mut at = self.col.saturating_add(1);
        loop {
            at = run_end(&self.line, at, 0, self.big);
            if let Some(&c) = self.line.get(at) {
                let class = char_class(c, self.big);
                self.col = run_end(&self.line, at, class, self.big).saturating_sub(1);
                return;
            }
            if !self.enter_next_row() {
                return;
            }
            at = 0;
        }
    }

    /// `ge` / `gE`: end of the previous word; empty rows are stops.
    fn prev_end(&mut self) {
        let mut before = self.col;
        if let Some(&c) = self.line.get(self.col) {
            let class = char_class(c, self.big);
            if class != 0 {
                before = run_start(&self.line, self.col, class, self.big);
            }
        }
        loop {
            let end = run_start(&self.line, before, 0, self.big);
            if let Some(last) = end.checked_sub(1) {
                self.col = last;
                return;
            }
            if !self.enter_prev_row() || self.line.is_empty() {
                return;
            }
            before = self.line.len();
        }
    }

    fn step(&mut self, step: WordStep) {
        match step {
            WordStep::NextStart => self.next_start(),
            WordStep::PrevStart => self.prev_start(),
            WordStep::NextEnd => self.next_end(),
            WordStep::PrevEnd => self.prev_end(),
        }
    }
}

fn word_landing<S: LineSource>(
    src: &S,
    from: Pos,
    step: WordStep,
    big: bool,
    count: u32,
) -> Landing {
    let mut w = Walker::new(src, from, big);
    for _ in 0..count.max(1) {
        let before = w.pos();
        w.step(step);
        if w.pos() == before {
            break;
        }
    }
    let inclusive = w.at_end || matches!(step, WordStep::NextEnd | WordStep::PrevEnd);
    if inclusive {
        Landing::inclusive(w.pos())
    } else {
        Landing::exclusive(w.pos())
    }
}

/// Operator span of `yw`: like `w`, but the last word never drags in the next row's indent.
#[must_use]
pub fn word_yank_landing<S: LineSource>(src: &S, from: Pos, big: bool, count: u32) -> Landing {
    let mut w = Walker::new(src, from, big);
    let mut last = from;
    for _ in 0..count.max(1) {
        last = w.pos();
        w.next_start();
        if w.at_end || w.pos() == last {
            break;
        }
    }
    if w.at_end || w.row > last.row {
        let len = row_len(&src.line(last.row));
        return Landing::inclusive(Pos::new(last.row, len.saturating_sub(1).max(last.col)));
    }
    Landing::exclusive(w.pos())
}

/// Column reached by `f`/`F`/`t`/`T` on `line`, or `None` when there are fewer than `count` hits.
///
/// `repeat` lets `;` / `,` step past the adjacent hit a till-motion is already resting against.
#[must_use]
pub fn char_find(
    line: &[char],
    col: u32,
    kind: CharFindKind,
    ch: char,
    count: u32,
    repeat: bool,
) -> Option<u32> {
    let nth = count.max(1).saturating_sub(1) as usize;
    let at = col as usize;
    let till = matches!(kind, CharFindKind::ForwardTill | CharFindKind::BackwardTill);
    let skip = usize::from(till && repeat);
    let hit = match kind {
        CharFindKind::ForwardTo | CharFindKind::ForwardTill => {
            let start = at.saturating_add(1).saturating_add(skip);
            line.iter()
                .enumerate()
                .skip(start)
                .filter(|&(_, &c)| c == ch)
                .nth(nth)
                .map(|(i, _)| if till { i.saturating_sub(1) } else { i })
        }
        CharFindKind::BackwardTo | CharFindKind::BackwardTill => {
            let end = at.saturating_sub(skip).min(line.len());
            line.get(..end)
                .unwrap_or(&[])
                .iter()
                .enumerate()
                .rev()
                .filter(|&(_, &c)| c == ch)
                .nth(nth)
                .map(|(i, _)| if till { i.saturating_add(1) } else { i })
        }
    };
    hit.and_then(|i| u32::try_from(i).ok())
}

const fn bracket_partner(c: char) -> Option<(char, bool)> {
    match c {
        '(' => Some((')', true)),
        '[' => Some((']', true)),
        '{' => Some(('}', true)),
        ')' => Some(('(', false)),
        ']' => Some(('[', false)),
        '}' => Some(('{', false)),
        _ => None,
    }
}

/// Column in `line` (scanning from `depth` open pairs) where the pair closes, or the new depth.
fn scan_pair(
    chars: impl Iterator<Item = (usize, char)>,
    open: char,
    close: char,
    depth: &mut u32,
) -> Option<usize> {
    for (i, c) in chars {
        if c == open {
            *depth = depth.saturating_add(1);
        } else if c == close {
            *depth = depth.saturating_sub(1);
            if *depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// Find the `close` balancing an already-open `open`, strictly after (`forward`) or before `from`.
pub(crate) fn find_partner<S: LineSource>(
    src: &S,
    from: Pos,
    open: char,
    close: char,
    forward: bool,
) -> Option<Pos> {
    let mut depth = 1u32;
    let mut row = from.row;
    let mut line = src.line(row);
    let mut bound = if forward {
        from.col.saturating_add(1) as usize
    } else {
        from.col as usize
    };
    for _ in 0..MAX_BRACKET_SCAN_ROWS {
        let hit = if forward {
            let it = line.iter().copied().enumerate().skip(bound);
            scan_pair(it, open, close, &mut depth)
        } else {
            let head = line.get(..bound).unwrap_or(&line);
            scan_pair(
                head.iter().copied().enumerate().rev(),
                open,
                close,
                &mut depth,
            )
        };
        if let Some(i) = hit {
            return Some(Pos::new(row, u32::try_from(i).ok()?));
        }
        row = if forward {
            row.checked_add(1).filter(|&r| r < src.rows())?
        } else {
            row.checked_sub(1)?
        };
        line = src.line(row);
        bound = if forward { 0 } else { line.len() };
    }
    None
}

fn match_bracket<S: LineSource>(src: &S, from: Pos) -> Option<Pos> {
    let line = src.line(from.row);
    let (col, c) = line
        .iter()
        .copied()
        .enumerate()
        .skip(from.col as usize)
        .find(|&(_, c)| bracket_partner(c).is_some())?;
    let (partner, forward) = bracket_partner(c)?;
    let at = Pos::new(from.row, u32::try_from(col).ok()?);
    find_partner(src, at, c, partner, forward)
}

fn paragraph_row<S: LineSource>(src: &S, from: u32, forward: bool) -> Option<u32> {
    let step = |r: u32| {
        if forward {
            r.checked_add(1).filter(|&n| n < src.rows())
        } else {
            r.checked_sub(1)
        }
    };
    let mut row = from;
    while src.is_boundary(row) {
        row = step(row)?;
    }
    while !src.is_boundary(row) {
        row = step(row)?;
    }
    Some(row)
}

fn paragraph_landing<S: LineSource>(src: &S, from: Pos, forward: bool, count: u32) -> Landing {
    let mut row = from.row;
    for _ in 0..count.max(1) {
        match paragraph_row(src, row, forward) {
            Some(next) => row = next,
            None if forward => {
                let last = src.rows().saturating_sub(1);
                let len = row_len(&src.line(last));
                return Landing::inclusive(Pos::new(last, len.saturating_sub(1)));
            }
            None => return Landing::exclusive(Pos::new(0, 0)),
        }
    }
    Landing::exclusive(Pos::new(row, 0))
}

fn is_cursor_stop(c: char) -> bool {
    !c.is_control() && char_cell_width(c) > 0
}

/// Move `count` visible chars along `line`, skipping zero-width and control chars.
fn horizontal(line: &[char], col: u32, count: u32, forward: bool) -> u32 {
    let stops = line.iter().enumerate().filter(|&(_, &c)| is_cursor_stop(c));
    let nth = count.max(1).saturating_sub(1) as usize;
    let at = col as usize;
    let target = if forward {
        let ahead = stops.map(|(i, _)| i).filter(|&i| i > at);
        ahead.take(nth.saturating_add(1)).last()
    } else {
        let behind: Vec<usize> = stops.map(|(i, _)| i).take_while(|&i| i < at).collect();
        behind
            .len()
            .checked_sub(nth.saturating_add(1))
            .and_then(|i| behind.get(i).copied())
            .or_else(|| behind.first().copied())
    };
    target.and_then(|i| u32::try_from(i).ok()).unwrap_or(col)
}

fn vertical<S: LineSource>(src: &S, row: u32, desired: u32) -> Landing {
    let clamped = row.min(src.rows().saturating_sub(1));
    let len = row_len(&src.line(clamped));
    Landing::linewise(Pos::new(clamped, clamp_col(desired, len)))
}

/// Evaluate `motion` from `from`. `None` means the motion failed and nothing may move or be yanked.
///
/// `desired` is the sticky column used by vertical motions.
#[must_use]
pub fn apply_motion<S: LineSource>(
    src: &S,
    from: Pos,
    desired: u32,
    motion: Motion,
    count: u32,
) -> Option<Landing> {
    if src.rows() == 0 {
        return None;
    }
    let n = count.max(1);
    let on_row = |col: u32| Pos::new(from.row, col);
    let landing = match motion {
        Motion::Left => {
            Landing::exclusive(on_row(horizontal(&src.line(from.row), from.col, n, false)))
        }
        Motion::Right => {
            Landing::exclusive(on_row(horizontal(&src.line(from.row), from.col, n, true)))
        }
        Motion::Up => vertical(src, from.row.saturating_sub(n), desired),
        Motion::Down => vertical(src, from.row.saturating_add(n), desired),
        Motion::GotoRow(row) => vertical(src, row, desired),
        Motion::LineStart => Landing::exclusive(on_row(0)),
        Motion::FirstNonBlank => {
            let line = src.line(from.row);
            let col = run_end(&line, 0, 0, true).min(line.len().saturating_sub(1));
            Landing::exclusive(on_row(u32::try_from(col).unwrap_or(0)))
        }
        Motion::LineEnd => {
            let down = vertical(src, from.row.saturating_add(n.saturating_sub(1)), u32::MAX);
            Landing::inclusive(down.pos)
        }
        Motion::Word { step, big } => word_landing(src, from, step, big, n),
        Motion::Find { kind, ch, repeat } => {
            let col = char_find(&src.line(from.row), from.col, kind, ch, n, repeat)?;
            match kind {
                CharFindKind::ForwardTo | CharFindKind::ForwardTill => {
                    Landing::inclusive(on_row(col))
                }
                CharFindKind::BackwardTo | CharFindKind::BackwardTill => {
                    Landing::exclusive(on_row(col))
                }
            }
        }
        Motion::MatchBracket => Landing::inclusive(match_bracket(src, from)?),
        Motion::Paragraph { forward } => paragraph_landing(src, from, forward, n),
    };
    Some(landing)
}

/// Order two endpoints. Mirrors `Collet.Motion.normalize` (Law M-IV).
#[must_use]
pub fn normalize(a: Pos, b: Pos) -> (Pos, Pos) {
    if a <= b { (a, b) } else { (b, a) }
}

/// Inclusive char span yanked by an exclusive or inclusive landing, or `None` when it is empty.
#[must_use]
pub fn inclusive_span<S: LineSource>(src: &S, from: Pos, landing: Landing) -> Option<(Pos, Pos)> {
    let (lo, hi) = normalize(from, landing.pos);
    if landing.span != SpanKind::Exclusive {
        return Some((lo, hi));
    }
    if lo == hi {
        return None;
    }
    if hi.col > 0 {
        return Some((lo, Pos::new(hi.row, hi.col.saturating_sub(1))));
    }
    let prev = hi.row.saturating_sub(1);
    let len = row_len(&src.line(prev));
    Some((lo, Pos::new(prev, len.saturating_sub(1)).max(lo)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) struct Lines(pub Vec<Vec<char>>);

    impl Lines {
        pub(crate) fn new(text: &str) -> Self {
            Self(text.split('\n').map(|l| l.chars().collect()).collect())
        }
    }

    impl LineSource for Lines {
        fn rows(&self) -> u32 {
            row_len_of(self.0.len())
        }
        fn line(&self, row: u32) -> Vec<char> {
            self.0.get(row as usize).cloned().unwrap_or_default()
        }
    }

    fn row_len_of(n: usize) -> u32 {
        u32::try_from(n).expect("small")
    }

    fn go(src: &Lines, from: (u32, u32), m: Motion, n: u32) -> Option<(u32, u32)> {
        apply_motion(src, Pos::new(from.0, from.1), from.1, m, n).map(|l| (l.pos.row, l.pos.col))
    }

    const fn word(step: WordStep) -> Motion {
        Motion::Word { step, big: false }
    }

    #[test]
    fn word_motions_match_vim_across_rows_and_punctuation() {
        let s = Lines::new("let x = foo.bar(1);\n\n  next_word 漢字");
        assert_eq!(go(&s, (0, 0), word(WordStep::NextStart), 1), Some((0, 4)));
        assert_eq!(go(&s, (0, 8), word(WordStep::NextStart), 1), Some((0, 11)));
        // Empty row is a stop, then the indent is skipped.
        assert_eq!(go(&s, (0, 17), word(WordStep::NextStart), 1), Some((1, 0)));
        assert_eq!(go(&s, (1, 0), word(WordStep::NextStart), 1), Some((2, 2)));
        assert_eq!(go(&s, (2, 12), word(WordStep::NextStart), 5), Some((2, 13)));
        assert_eq!(go(&s, (2, 2), word(WordStep::PrevStart), 1), Some((1, 0)));
        assert_eq!(go(&s, (0, 9), word(WordStep::PrevStart), 1), Some((0, 8)));
        assert_eq!(go(&s, (0, 2), word(WordStep::PrevStart), 9), Some((0, 0)));
        assert_eq!(go(&s, (0, 0), word(WordStep::NextEnd), 1), Some((0, 2)));
        assert_eq!(go(&s, (0, 18), word(WordStep::NextEnd), 1), Some((2, 10)));
        assert_eq!(go(&s, (0, 8), word(WordStep::PrevEnd), 1), Some((0, 6)));
        let big = Motion::Word {
            step: WordStep::NextStart,
            big: true,
        };
        assert_eq!(go(&s, (0, 8), big, 1), Some((1, 0)));
    }

    #[test]
    fn finds_brackets_paragraphs_and_sticky_columns() {
        let s = Lines::new("call(a, [b, c])\nfn f() {\n  body\n}\n\ntail");
        let find = |kind, ch, repeat| Motion::Find { kind, ch, repeat };
        assert_eq!(
            go(&s, (0, 0), find(CharFindKind::ForwardTo, ',', false), 2),
            Some((0, 10))
        );
        assert_eq!(
            go(&s, (0, 0), find(CharFindKind::ForwardTill, ',', false), 1),
            Some((0, 5))
        );
        // `;` after `t` advances past the adjacent hit instead of sticking.
        assert_eq!(
            go(&s, (0, 5), find(CharFindKind::ForwardTill, ',', true), 1),
            Some((0, 9))
        );
        assert_eq!(
            go(&s, (0, 0), find(CharFindKind::ForwardTo, 'z', false), 1),
            None
        );
        assert_eq!(go(&s, (0, 0), Motion::MatchBracket, 1), Some((0, 14)));
        assert_eq!(go(&s, (0, 14), Motion::MatchBracket, 1), Some((0, 4)));
        assert_eq!(go(&s, (1, 7), Motion::MatchBracket, 1), Some((3, 0)));
        assert_eq!(go(&s, (3, 0), Motion::MatchBracket, 1), Some((1, 7)));
        let para = |forward| Motion::Paragraph { forward };
        assert_eq!(go(&s, (0, 3), para(true), 1), Some((4, 0)));
        assert_eq!(go(&s, (5, 0), para(false), 1), Some((4, 0)));
        assert_eq!(go(&s, (5, 0), para(true), 1), Some((5, 3)));
        let down = apply_motion(&s, Pos::new(0, 12), 12, Motion::Down, 3).expect("down");
        assert_eq!(down.pos, Pos::new(3, 0));
        let up = apply_motion(&s, down.pos, 12, Motion::Up, 3).expect("up");
        assert_eq!(up.pos, Pos::new(0, 12));
    }

    #[test]
    fn horizontal_moves_skip_zero_width_and_empty_docs_fail_cleanly() {
        let s = Lines::new("\te\u{301}x");
        assert_eq!(go(&s, (0, 1), Motion::Right, 1), Some((0, 3)));
        assert_eq!(go(&s, (0, 3), Motion::Left, 1), Some((0, 1)));
        assert_eq!(go(&s, (0, 3), Motion::Right, 9), Some((0, 3)));
        let empty = Lines(Vec::new());
        assert_eq!(go(&empty, (0, 0), Motion::Down, 1), None);
        assert_eq!(go(&empty, (0, 0), word(WordStep::NextStart), 1), None);
    }

    #[test]
    fn yank_spans_cover_exactly_what_vim_would() {
        let s = Lines::new("alpha beta\n  gamma");
        let l = word_yank_landing(&s, Pos::new(0, 6), false, 1);
        assert_eq!(
            inclusive_span(&s, Pos::new(0, 6), l),
            Some((Pos::new(0, 6), Pos::new(0, 9)))
        );
        let l = word_yank_landing(&s, Pos::new(0, 0), false, 1);
        assert_eq!(
            inclusive_span(&s, Pos::new(0, 0), l),
            Some((Pos::new(0, 0), Pos::new(0, 5)))
        );
        let l = word_yank_landing(&s, Pos::new(1, 2), false, 1);
        assert_eq!(
            inclusive_span(&s, Pos::new(1, 2), l),
            Some((Pos::new(1, 2), Pos::new(1, 6)))
        );
        let l = apply_motion(&s, Pos::new(0, 0), 0, Motion::Left, 1).expect("h");
        assert_eq!(inclusive_span(&s, Pos::new(0, 0), l), None);
    }
}
