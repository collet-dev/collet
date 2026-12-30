//! Zero-unsafe table-driven 7-role lexical syntax highlighter with 64-line 1-byte
//! multi-line state checkpoints and WCAG `>= 4.5:1` diff-wash contrast clamping
//! (RFC-0003 §2.5, Issue #9).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use crate::syntax_tables::{
    FLAG_BACKTICK, FLAG_NESTED_BLOCK, FLAG_RAW_RUST, FLAG_SINGLE_QUOTE, FLAG_TRIPLE_QUOTE, LangId,
    LangSpec,
};

/// Number of lines between saved multi-line lexer checkpoints (`1 KiB` per `65,536` lines).
pub const CHECKPOINT_STRIDE: usize = 64;

/// Restrained 7-role diff-first semantic token palette.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SyntaxRole {
    #[default]
    Plain,
    Comment,
    String,
    Keyword,
    Type,
    FunctionOrMacro,
    ConstantOrNumber,
}

/// Half-open byte span `[start, end)` tagged with one of the 7 [`SyntaxRole`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntaxSpan {
    pub start: u32,
    pub end: u32,
    pub role: SyntaxRole,
}

/// Compact 1-byte multi-line lexer carry-over state.
///
/// Encoding:
/// - `0x00`: Normal
/// - `0x01..=0x3F`: BlockComment with nesting depth `1..=63`
/// - `0x40..=0x7F`: Rust raw string with `0..=63` `#` delimiters
/// - `0x80`: Triple double-quote (`"""`)
/// - `0x81`: Triple single-quote (`'''`)
/// - `0x82`: Backtick multi-line template string
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct LineLexState(u8);

impl LineLexState {
    pub const NORMAL: Self = Self(0x00);
    pub const TRIPLE_DOUBLE: Self = Self(0x80);
    pub const TRIPLE_SINGLE: Self = Self(0x81);
    pub const BACKTICK: Self = Self(0x82);

    /// Construct a block comment state with nesting depth clamped to `1..=63`.
    #[must_use]
    pub const fn block_comment(depth: u8) -> Self {
        let d = if depth == 0 {
            0
        } else if depth > 63 {
            63
        } else {
            depth
        };
        Self(d)
    }

    /// Construct a Rust raw-string state with `#` count clamped to `0..=63`.
    #[must_use]
    pub const fn raw_string(hashes: u8) -> Self {
        let h = if hashes > 63 { 63 } else { hashes };
        Self(0x40 | h)
    }

    /// Extract block-comment nesting depth if inside a block comment.
    #[must_use]
    pub const fn comment_depth(self) -> Option<u8> {
        if self.0 >= 1 && self.0 <= 63 {
            Some(self.0)
        } else {
            None
        }
    }

    /// Extract Rust raw-string `#` count if inside a raw string.
    #[must_use]
    pub const fn raw_hashes(self) -> Option<u8> {
        if self.0 >= 0x40 && self.0 <= 0x7F {
            Some(self.0 & 0x3F)
        } else {
            None
        }
    }
}

/// 64-line 1-byte checkpoint table enabling `< 25 µs` viewport replay on full files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LexCheckpoints {
    lang: LangId,
    states: Vec<LineLexState>,
}

impl LexCheckpoints {
    /// Build checkpoints over `lines` in a single linear pass.
    #[must_use]
    pub fn build(lang: LangId, lines: &[&[u8]]) -> Self {
        let cap = (lines.len() / CHECKPOINT_STRIDE).saturating_add(1);
        let mut states = Vec::with_capacity(cap);
        let mut cur = LineLexState::NORMAL;
        for (idx, line) in lines.iter().enumerate() {
            if idx % CHECKPOINT_STRIDE == 0 {
                states.push(cur);
            }
            cur = advance_line_state(lang, line, cur);
        }
        Self { lang, states }
    }

    /// Replay at most `CHECKPOINT_STRIDE - 1` lines from the nearest checkpoint to recover
    /// the entry [`LineLexState`] of `target_line`.
    #[must_use]
    pub fn state_at_line(&self, lines: &[&[u8]], target_line: usize) -> LineLexState {
        let cp_idx = target_line / CHECKPOINT_STRIDE;
        let start_line = cp_idx.saturating_mul(CHECKPOINT_STRIDE);
        let mut cur = self
            .states
            .get(cp_idx)
            .copied()
            .unwrap_or(LineLexState::NORMAL);
        let end_line = target_line.min(lines.len());
        for idx in start_line..end_line {
            let line = lines.get(idx).copied().unwrap_or(&[]);
            cur = advance_line_state(self.lang, line, cur);
        }
        cur
    }

    /// Number of stored 1-byte checkpoints.
    #[must_use]
    pub fn checkpoint_count(&self) -> usize {
        self.states.len()
    }
}

/// Heuristic entry state for an isolated streamed unified-diff hunk fragment.
#[must_use]
pub fn initial_hunk_state(lang: LangId, first_line: &[u8]) -> LineLexState {
    let spec = lang.spec();
    if spec.block_open == b"/*" {
        let trimmed = trim_leading_ws(first_line);
        if trimmed.starts_with(b"* ") || trimmed == b"*" || trimmed.starts_with(b"*/") {
            return LineLexState::block_comment(1);
        }
    }
    LineLexState::NORMAL
}

fn trim_leading_ws(line: &[u8]) -> &[u8] {
    let mut i = 0;
    while matches!(line.get(i), Some(b' ' | b'\t')) {
        i = i.saturating_add(1);
    }
    line.get(i..).unwrap_or(&[])
}

fn starts_at(line: &[u8], pos: usize, needle: &[u8]) -> bool {
    !needle.is_empty() && line.get(pos..).is_some_and(|s| s.starts_with(needle))
}

fn push_span(out: &mut Vec<SyntaxSpan>, start: usize, end: usize, role: SyntaxRole) {
    if start >= end {
        return;
    }
    let s32 = u32::try_from(start).unwrap_or(u32::MAX);
    let e32 = u32::try_from(end).unwrap_or(u32::MAX);
    if let Some(last) = out.last_mut()
        && last.role == role
        && last.end == s32
    {
        last.end = e32;
        return;
    }
    out.push(SyntaxSpan {
        start: s32,
        end: e32,
        role,
    });
}

fn scan_block_comment(
    line: &[u8],
    mut i: usize,
    spec: &LangSpec,
    mut depth: u8,
) -> (usize, LineLexState) {
    while i < line.len() {
        if spec.has_flag(FLAG_NESTED_BLOCK) && starts_at(line, i, spec.block_open) {
            depth = depth.saturating_add(1).min(63);
            i = i.saturating_add(spec.block_open.len());
        } else if starts_at(line, i, spec.block_close) {
            i = i.saturating_add(spec.block_close.len());
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return (i, LineLexState::NORMAL);
            }
        } else {
            i = i.saturating_add(1);
        }
    }
    (i, LineLexState::block_comment(depth))
}

fn scan_raw_string(line: &[u8], mut i: usize, hashes: u8) -> (usize, LineLexState) {
    while i < line.len() {
        if line.get(i) == Some(&b'"') {
            let mut h = 0u8;
            let mut j = i.saturating_add(1);
            while h < hashes && line.get(j) == Some(&b'#') {
                h = h.saturating_add(1);
                j = j.saturating_add(1);
            }
            if h == hashes {
                return (j, LineLexState::NORMAL);
            }
        }
        i = i.saturating_add(1);
    }
    (i, LineLexState::raw_string(hashes))
}

fn scan_triple_quote(line: &[u8], mut i: usize, quote: u8) -> (usize, LineLexState) {
    let delim = [quote, quote, quote];
    let carry = if quote == b'"' {
        LineLexState::TRIPLE_DOUBLE
    } else {
        LineLexState::TRIPLE_SINGLE
    };
    while i < line.len() {
        if line.get(i) == Some(&b'\\') {
            i = i.saturating_add(2).min(line.len());
        } else if starts_at(line, i, &delim) {
            return (i.saturating_add(3), LineLexState::NORMAL);
        } else {
            i = i.saturating_add(1);
        }
    }
    (i, carry)
}

fn scan_quoted(line: &[u8], start: usize, quote: u8, multi_line: bool) -> (usize, LineLexState) {
    let mut i = start;
    while i < line.len() {
        let Some(&b) = line.get(i) else {
            break;
        };
        if b == b'\\' {
            i = i.saturating_add(2).min(line.len());
        } else if b == quote {
            return (i.saturating_add(1), LineLexState::NORMAL);
        } else {
            i = i.saturating_add(1);
        }
    }
    let next = if multi_line && quote == b'`' {
        LineLexState::BACKTICK
    } else {
        LineLexState::NORMAL
    };
    (i, next)
}

fn try_rust_raw_open(line: &[u8], pos: usize) -> Option<(usize, u8)> {
    let b0 = line.get(pos).copied()?;
    let mut j = if b0 == b'r' {
        pos.saturating_add(1)
    } else if b0 == b'b' && line.get(pos.saturating_add(1)) == Some(&b'r') {
        pos.saturating_add(2)
    } else {
        return None;
    };
    let mut hashes = 0u8;
    while line.get(j) == Some(&b'#') && hashes < 63 {
        hashes = hashes.saturating_add(1);
        j = j.saturating_add(1);
    }
    if line.get(j) == Some(&b'"') {
        Some((j.saturating_add(1), hashes))
    } else {
        None
    }
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn classify_ident(word: &str, next_byte: Option<u8>, spec: &LangSpec) -> SyntaxRole {
    if spec.is_keyword(word) {
        return SyntaxRole::Keyword;
    }
    if spec.is_type(word) {
        return SyntaxRole::Type;
    }
    if matches!(next_byte, Some(b'(' | b'!')) {
        return SyntaxRole::FunctionOrMacro;
    }
    let bytes = word.as_bytes();
    if bytes.len() >= 2
        && bytes
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_')
    {
        return SyntaxRole::ConstantOrNumber;
    }
    if bytes.first().is_some_and(u8::is_ascii_uppercase) {
        return SyntaxRole::Type;
    }
    SyntaxRole::Plain
}

fn scan_number(line: &[u8], mut i: usize) -> usize {
    while let Some(&b) = line.get(i) {
        if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.') {
            i = i.saturating_add(1);
        } else {
            break;
        }
    }
    i
}

fn scan_ident(line: &[u8], start: usize, spec: &LangSpec) -> (usize, SyntaxRole) {
    let mut end = start.saturating_add(1);
    while let Some(&b) = line.get(end) {
        if is_ident_cont(b) {
            end = end.saturating_add(1);
        } else {
            break;
        }
    }
    let role = match line
        .get(start..end)
        .and_then(|s| core::str::from_utf8(s).ok())
    {
        Some(word) => classify_ident(word, line.get(end).copied(), spec),
        None => SyntaxRole::Plain,
    };
    (end, role)
}

fn scan_carry_state(
    line: &[u8],
    i: usize,
    spec: &LangSpec,
    state: LineLexState,
) -> (usize, SyntaxRole, LineLexState) {
    if let Some(depth) = state.comment_depth() {
        let (end, next) = scan_block_comment(line, i, spec, depth);
        return (end, SyntaxRole::Comment, next);
    }
    if let Some(hashes) = state.raw_hashes() {
        let (end, next) = scan_raw_string(line, i, hashes);
        return (end, SyntaxRole::String, next);
    }
    if state == LineLexState::TRIPLE_DOUBLE {
        let (end, next) = scan_triple_quote(line, i, b'"');
        return (end, SyntaxRole::String, next);
    }
    if state == LineLexState::TRIPLE_SINGLE {
        let (end, next) = scan_triple_quote(line, i, b'\'');
        return (end, SyntaxRole::String, next);
    }
    let (end, next) = scan_quoted(line, i, b'`', true);
    (end, SyntaxRole::String, next)
}

fn scan_normal_token(line: &[u8], i: usize, spec: &LangSpec) -> (usize, SyntaxRole, LineLexState) {
    if starts_at(line, i, spec.line_comment) {
        return (line.len(), SyntaxRole::Comment, LineLexState::NORMAL);
    }
    if starts_at(line, i, spec.block_open) {
        let after_open = i.saturating_add(spec.block_open.len());
        let (end, next) = scan_block_comment(line, after_open, spec, 1);
        return (end, SyntaxRole::Comment, next);
    }
    if spec.has_flag(FLAG_RAW_RUST)
        && let Some((after_open, hashes)) = try_rust_raw_open(line, i)
    {
        let (end, next) = scan_raw_string(line, after_open, hashes);
        return (end, SyntaxRole::String, next);
    }
    scan_literal_or_ident(line, i, spec)
}

fn scan_literal_or_ident(
    line: &[u8],
    i: usize,
    spec: &LangSpec,
) -> (usize, SyntaxRole, LineLexState) {
    let b = line.get(i).copied().unwrap_or(0);
    if b == b'"' {
        if spec.has_flag(FLAG_TRIPLE_QUOTE) && starts_at(line, i, b"\"\"\"") {
            let (end, next) = scan_triple_quote(line, i.saturating_add(3), b'"');
            return (end, SyntaxRole::String, next);
        }
        let (end, next) = scan_quoted(line, i.saturating_add(1), b'"', false);
        return (end, SyntaxRole::String, next);
    }
    if b == b'\'' && spec.has_flag(FLAG_SINGLE_QUOTE) {
        if spec.has_flag(FLAG_TRIPLE_QUOTE) && starts_at(line, i, b"'''") {
            let (end, next) = scan_triple_quote(line, i.saturating_add(3), b'\'');
            return (end, SyntaxRole::String, next);
        }
        let (end, next) = scan_quoted(line, i.saturating_add(1), b'\'', false);
        return (end, SyntaxRole::String, next);
    }
    if b == b'`' && spec.has_flag(FLAG_BACKTICK) {
        let (end, next) = scan_quoted(line, i.saturating_add(1), b'`', true);
        return (end, SyntaxRole::String, next);
    }
    if b.is_ascii_digit() {
        return (
            scan_number(line, i),
            SyntaxRole::ConstantOrNumber,
            LineLexState::NORMAL,
        );
    }
    if is_ident_start(b) {
        let (end, role) = scan_ident(line, i, spec);
        return (end, role, LineLexState::NORMAL);
    }
    (i.saturating_add(1), SyntaxRole::Plain, LineLexState::NORMAL)
}

/// Advance multi-line lexer state across `line` without allocating syntax spans.
#[must_use]
pub fn advance_line_state(lang: LangId, line: &[u8], mut state: LineLexState) -> LineLexState {
    if lang == LangId::PLAIN || line.is_empty() {
        return LineLexState::NORMAL;
    }
    let spec = lang.spec();
    let mut i = 0usize;
    while i < line.len() {
        let (end, _, next) = if state != LineLexState::NORMAL {
            scan_carry_state(line, i, spec, state)
        } else {
            scan_normal_token(line, i, spec)
        };
        state = next;
        i = end.max(i.saturating_add(1));
    }
    state
}

/// Highlight a single line into merged [`SyntaxSpan`]s plus its exit [`LineLexState`].
#[must_use]
pub fn highlight_line(
    lang: LangId,
    line: &[u8],
    mut state: LineLexState,
) -> (Vec<SyntaxSpan>, LineLexState) {
    if line.is_empty() {
        return (Vec::new(), state);
    }
    if lang == LangId::PLAIN {
        return (
            vec![SyntaxSpan {
                start: 0,
                end: u32::try_from(line.len()).unwrap_or(u32::MAX),
                role: SyntaxRole::Plain,
            }],
            LineLexState::NORMAL,
        );
    }
    let spec = lang.spec();
    let mut spans = Vec::with_capacity(16);
    let mut i = 0usize;
    while i < line.len() {
        let (end, role, next) = if state != LineLexState::NORMAL {
            scan_carry_state(line, i, spec, state)
        } else {
            scan_normal_token(line, i, spec)
        };
        let clamped_end = end.max(i.saturating_add(1)).min(line.len());
        push_span(&mut spans, i, clamped_end, role);
        state = next;
        i = clamped_end;
    }
    (spans, state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax_contrast::role_style;
    use crate::syntax_tables::detect_language;
    use collet_term::{ColorTier, PaletteId, Rgb, SemanticTokens, TermColor};

    fn f64_srgb(c: u8) -> f64 {
        let v = f64::from(c) / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }

    fn f64_contrast(a: Rgb, b: Rgb) -> f64 {
        let la = 0.2126 * f64_srgb(a.r) + 0.7152 * f64_srgb(a.g) + 0.0722 * f64_srgb(a.b);
        let lb = 0.2126 * f64_srgb(b.r) + 0.7152 * f64_srgb(b.g) + 0.0722 * f64_srgb(b.b);
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn all_7_roles_meet_wcag_4_5_over_all_diff_washes_and_palettes() {
        let palettes = [
            PaletteId::StropCopper,
            PaletteId::AlderOlive,
            PaletteId::AlderDark,
            PaletteId::ColletDark,
            PaletteId::AlderLight,
            PaletteId::ColletLight,
        ];
        let roles = [
            SyntaxRole::Plain,
            SyntaxRole::Comment,
            SyntaxRole::String,
            SyntaxRole::Keyword,
            SyntaxRole::Type,
            SyntaxRole::FunctionOrMacro,
            SyntaxRole::ConstantOrNumber,
        ];
        for pal in palettes {
            let tokens = SemanticTokens::for_palette(pal);
            let type_st = role_style(
                SyntaxRole::Type,
                &tokens,
                tokens.planes.ground,
                ColorTier::TrueColor,
            );
            assert_ne!(
                type_st.fg, tokens.accents.focus,
                "palette {pal:?}: SyntaxRole::Type must never alias accents.focus"
            );
            let bgs = [
                tokens.planes.ground,
                tokens.planes.surface,
                tokens.planes.diff_add_bg,
                tokens.planes.diff_del_bg,
                tokens.planes.diff_add_word_bg,
                tokens.planes.diff_del_word_bg,
            ];
            for bg in bgs {
                let TermColor::Rgb(bg_rgb) = bg else {
                    panic!("expected RGB background");
                };
                for role in roles {
                    let style = role_style(role, &tokens, bg, ColorTier::TrueColor);
                    let TermColor::Rgb(fg_rgb) = style.fg else {
                        panic!("expected RGB foreground");
                    };
                    let ratio = f64_contrast(fg_rgb, bg_rgb);
                    assert!(
                        ratio >= 4.5,
                        "palette {pal:?} role {role:?} bg {bg_rgb:?} fg {fg_rgb:?}: {ratio:.2}:1 < 4.5:1"
                    );
                }
            }
        }
        // AnsiInherited and NoColor never panic and NoColor drops colors.
        let ansi = SemanticTokens::for_palette(PaletteId::AnsiInherited);
        let no_col = role_style(
            SyntaxRole::Keyword,
            &ansi,
            TermColor::Default,
            ColorTier::NoColor,
        );
        assert_eq!(no_col.fg, TermColor::Default);
        assert_eq!(no_col.bg, TermColor::Default);
    }

    #[test]
    fn language_detection_checkpoints_and_nested_comments() {
        assert_eq!(
            detect_language(Some("crates/collet-diff/src/lib.rs"), None),
            LangId::RUST
        );
        assert_eq!(
            detect_language(Some("lean/Collet/Diff.lean"), None),
            LangId::LEAN
        );
        assert_eq!(
            detect_language(Some("Containerfile"), None),
            LangId::DOCKERFILE
        );
        assert_eq!(
            detect_language(None, Some(b"#!/usr/bin/env python3")),
            LangId::PYTHON
        );

        let lines: Vec<&[u8]> = vec![
            b"/* outer /* nested",
            b"   still comment */",
            b"   still outer */",
            b"pub fn ok() -> usize { 42 }",
        ];
        let cps = LexCheckpoints::build(LangId::RUST, &lines);
        assert_eq!(cps.checkpoint_count(), 1);
        let st2 = cps.state_at_line(&lines, 2);
        assert_eq!(st2.comment_depth(), Some(1));
        let st3 = cps.state_at_line(&lines, 3);
        assert_eq!(st3, LineLexState::NORMAL);
        let (spans, next) = highlight_line(LangId::RUST, lines[3], st3);
        assert_eq!(next, LineLexState::NORMAL);
        assert!(spans.iter().any(|s| s.role == SyntaxRole::Keyword));
        assert!(spans.iter().any(|s| s.role == SyntaxRole::FunctionOrMacro));
        assert!(spans.iter().any(|s| s.role == SyntaxRole::ConstantOrNumber));
    }

    #[test]
    fn adversarial_inputs_stay_linear_and_panic_free() {
        let mut big = vec![b'"'; 8192];
        big.extend_from_slice(b"/*/*/*/*unclosed\x00\xFF\xFE");
        let (spans, _) = highlight_line(LangId::RUST, &big, LineLexState::NORMAL);
        assert!(!spans.is_empty());
        let covered: u32 = spans.iter().map(|s| s.end - s.start).sum();
        assert_eq!(covered as usize, big.len());
    }
}
