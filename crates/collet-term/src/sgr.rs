//! Pure, zero-panic safe SGR and `man`/groff overstrike parser (RFC-0010 §3.1,
//! Laws `L-I` & `L-II`, Issue #45).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.
//! Mirrors `Collet.Lens.parseSafeSgr` and `Collet.Lens.parseManOverstrike`.

use crate::sanitize::is_forbidden_control;
use crate::tokens::{Rgb, SgrStyle, TermColor};

/// Half-open UTF-8 byte span `[start, end)` carrying a sanitized [`SgrStyle`] (`3` fields <= 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StyleRun {
    pub start: u32,
    pub end: u32,
    pub style: SgrStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScanState {
    Normal,
    Esc,
    Csi,
    Osc,
    OscEsc,
    StringSeq,
    StringEsc,
}

const MAX_CSI_PARAMS: usize = 64;
const OV_BOLD: u8 = 1;
const OV_UNDERLINE: u8 = 2;

fn merge_overstrike(mut st: SgrStyle, ov: u8) -> SgrStyle {
    if (ov & OV_BOLD) != 0 {
        st.bold = true;
    }
    if (ov & OV_UNDERLINE) != 0 {
        st.underline = true;
    }
    st
}

fn parse_sgr_params(buf: &[u8]) -> Option<Vec<u16>> {
    if buf.is_empty() {
        return Some(vec![0]);
    }
    let mut out = Vec::with_capacity(8);
    let mut cur: Option<u16> = None;
    for &b in buf {
        if b == b';' || b == b':' {
            out.push(cur.unwrap_or(0));
            cur = None;
            if out.len() >= MAX_CSI_PARAMS {
                break;
            }
        } else if b.is_ascii_digit() {
            let d = u16::from(b.saturating_sub(b'0'));
            let next = cur.unwrap_or(0).saturating_mul(10).saturating_add(d);
            cur = Some(next.min(999));
        } else {
            return None;
        }
    }
    out.push(cur.unwrap_or(0));
    Some(out)
}

fn apply_extended_color(params: &[u16], i: usize, is_bg: bool, st: &mut SgrStyle) -> usize {
    let mode = params.get(i.saturating_add(1)).copied();
    if mode == Some(5)
        && let Some(&n) = params.get(i.saturating_add(2))
    {
        if let Ok(idx) = u8::try_from(n) {
            if is_bg {
                st.bg = TermColor::Ansi256(idx);
            } else {
                st.fg = TermColor::Ansi256(idx);
            }
        }
        return i.saturating_add(3);
    }
    if mode == Some(2)
        && let (Some(&r), Some(&g), Some(&b)) = (
            params.get(i.saturating_add(2)),
            params.get(i.saturating_add(3)),
            params.get(i.saturating_add(4)),
        )
    {
        if let (Ok(r8), Ok(g8), Ok(b8)) = (u8::try_from(r), u8::try_from(g), u8::try_from(b)) {
            let c = TermColor::Rgb(Rgb::new(r8, g8, b8));
            if is_bg {
                st.bg = c;
            } else {
                st.fg = c;
            }
        }
        return i.saturating_add(5);
    }
    i.saturating_add(1)
}

fn apply_sgr_single(code: u16, st: &mut SgrStyle) {
    match code {
        0 => *st = SgrStyle::PLAIN,
        1 => st.bold = true,
        2 => st.dim = true,
        3 => st.italic = true,
        4 => st.underline = true,
        7 => st.reverse = true,
        22 => {
            st.bold = false;
            st.dim = false;
        }
        23 => st.italic = false,
        24 => st.underline = false,
        27 => st.reverse = false,
        30..=37 => st.fg = TermColor::Ansi16((code - 30) as u8),
        39 => st.fg = TermColor::Default,
        40..=47 => st.bg = TermColor::Ansi16((code - 40) as u8),
        49 => st.bg = TermColor::Default,
        90..=97 => st.fg = TermColor::Ansi16(8 + (code - 90) as u8),
        100..=107 => st.bg = TermColor::Ansi16(8 + (code - 100) as u8),
        _ => {}
    }
}

fn apply_sgr_params(mut st: SgrStyle, params: &[u16]) -> SgrStyle {
    let mut i = 0usize;
    while let Some(&code) = params.get(i) {
        if code == 38 {
            i = apply_extended_color(params, i, false, &mut st);
        } else if code == 48 {
            i = apply_extended_color(params, i, true, &mut st);
        } else {
            apply_sgr_single(code, &mut st);
            i = i.saturating_add(1);
        }
    }
    st
}

fn push_styled_char(plain: &mut String, runs: &mut Vec<StyleRun>, ch: char, style: SgrStyle) {
    let start = u32::try_from(plain.len()).unwrap_or(u32::MAX);
    plain.push(ch);
    let end = u32::try_from(plain.len()).unwrap_or(u32::MAX);
    if style == SgrStyle::PLAIN || end <= start {
        return;
    }
    if let Some(last) = runs.last_mut()
        && last.style == style
        && last.end == start
    {
        last.end = end;
        return;
    }
    runs.push(StyleRun { start, end, style });
}

struct SgrScanner {
    state: ScanState,
    cur_style: SgrStyle,
    csi_buf: Vec<u8>,
    plain: String,
    runs: Vec<StyleRun>,
}

impl SgrScanner {
    fn new(cap: usize) -> Self {
        Self {
            state: ScanState::Normal,
            cur_style: SgrStyle::PLAIN,
            csi_buf: Vec::with_capacity(32),
            plain: String::with_capacity(cap),
            runs: Vec::new(),
        }
    }

    fn feed(&mut self, ch: char, ov: u8) {
        match self.state {
            ScanState::Normal => self.step_normal(ch, ov),
            ScanState::Esc => self.step_esc(ch),
            ScanState::Csi => self.step_csi(ch),
            ScanState::Osc => self.step_osc(ch),
            ScanState::OscEsc => self.step_osc_esc(ch),
            ScanState::StringSeq => self.step_string_seq(ch),
            ScanState::StringEsc => self.step_string_esc(ch),
        }
    }

    fn step_normal(&mut self, ch: char, ov: u8) {
        if ch == '\x1b' {
            self.state = ScanState::Esc;
        } else if ch == '\t' {
            let st = merge_overstrike(self.cur_style, ov);
            push_styled_char(&mut self.plain, &mut self.runs, ' ', st);
        } else if !is_forbidden_control(ch) {
            let st = merge_overstrike(self.cur_style, ov);
            push_styled_char(&mut self.plain, &mut self.runs, ch, st);
        }
    }

    fn step_esc(&mut self, ch: char) {
        let cp = ch as u32;
        if ch == '[' {
            self.csi_buf.clear();
            self.state = ScanState::Csi;
        } else if ch == ']' {
            self.state = ScanState::Osc;
        } else if matches!(ch, 'P' | 'X' | '^' | '_') {
            self.state = ScanState::StringSeq;
        } else if (0x20..=0x2F).contains(&cp) || ch == '\x1b' {
            self.state = ScanState::Esc;
        } else {
            self.state = ScanState::Normal;
        }
    }

    fn step_csi(&mut self, ch: char) {
        let cp = ch as u32;
        if (0x40..=0x7E).contains(&cp) {
            if ch == 'm'
                && let Some(params) = parse_sgr_params(&self.csi_buf)
            {
                self.cur_style = apply_sgr_params(self.cur_style, &params);
            }
            self.csi_buf.clear();
            self.state = ScanState::Normal;
        } else if ch == '\x1b' {
            self.csi_buf.clear();
            self.state = ScanState::Esc;
        } else if self.csi_buf.len() < 128 && cp <= 0x7F {
            self.csi_buf.push(cp as u8);
        }
    }

    fn step_osc(&mut self, ch: char) {
        if ch == '\x07' {
            self.state = ScanState::Normal;
        } else if ch == '\x1b' {
            self.state = ScanState::OscEsc;
        }
    }

    fn step_osc_esc(&mut self, ch: char) {
        if ch == '\\' {
            self.state = ScanState::Normal;
        } else if ch == '\x1b' {
            self.state = ScanState::OscEsc;
        } else {
            self.state = ScanState::Osc;
        }
    }

    fn step_string_seq(&mut self, ch: char) {
        if ch == '\x1b' {
            self.state = ScanState::StringEsc;
        }
    }

    fn step_string_esc(&mut self, ch: char) {
        if ch == '\\' {
            self.state = ScanState::Normal;
        } else if ch == '\x1b' {
            self.state = ScanState::StringEsc;
        } else {
            self.state = ScanState::StringSeq;
        }
    }

    fn finish(self) -> (String, Vec<StyleRun>) {
        (self.plain, self.runs)
    }
}

/// Parse safe SGR sequences from `raw`, stripping all unsafe CSI/OSC/DCS/C0 controls
/// and returning `(sanitized_plain, non_overlapping_style_runs)` (Law `L-I`).
#[must_use]
pub fn parse_safe_sgr(raw: &[u8]) -> (String, Vec<StyleRun>) {
    let text = String::from_utf8_lossy(raw);
    let mut scanner = SgrScanner::new(text.len());
    for ch in text.chars() {
        scanner.feed(ch, 0);
    }
    scanner.finish()
}

fn combine_overstrike(prev: Option<(char, u8)>, next: char) -> (char, u8) {
    let Some((p, attr)) = prev else {
        return (next, 0);
    };
    if p == next {
        (p, attr | OV_BOLD)
    } else if p == '_' {
        (next, attr | OV_UNDERLINE)
    } else if (p == '+' && next == 'o') || (p == 'o' && next == '+') {
        ('·', attr)
    } else {
        (next, attr)
    }
}

/// Decode groff/nroff `man` overstrike (`c\bc` -> bold, `_\bc` -> underline,
/// `+\bo`/`o\b+` -> `·`) and mixed ANSI SGR into `(sanitized_plain, style_runs)` (Law `L-II`).
#[must_use]
pub fn parse_man_overstrike(raw: &[u8]) -> (String, Vec<StyleRun>) {
    let text = String::from_utf8_lossy(raw);
    let mut scanner = SgrScanner::new(text.len());
    let mut prev: Option<(char, u8)> = None;
    let mut pending_bs = false;

    for ch in text.chars() {
        if ch == '\x08' {
            pending_bs = true;
            continue;
        }
        if pending_bs {
            prev = Some(combine_overstrike(prev, ch));
            pending_bs = false;
            continue;
        }
        if let Some((p, attr)) = prev.replace((ch, 0)) {
            scanner.feed(p, attr);
        }
    }
    if let Some((p, attr)) = prev {
        scanner.feed(p, attr);
    }
    scanner.finish()
}

fn scan_csi_sgr(bytes: &[u8], start: usize) -> (bool, usize) {
    let mut j = start;
    let mut valid_params = true;
    while let Some(&b) = bytes.get(j) {
        if b == b'm' {
            return (valid_params, j.saturating_add(1));
        }
        if !(b.is_ascii_digit() || b == b';' || b == b':') {
            valid_params = false;
            if (0x40..=0x7E).contains(&b) {
                return (false, j.saturating_add(1));
            }
        }
        j = j.saturating_add(1);
    }
    (false, j)
}

/// Return `true` iff `bytes` contains at least one safe ANSI SGR sequence (`\x1b[...m`).
#[must_use]
pub fn has_ansi_sgr(bytes: &[u8]) -> bool {
    let mut i = 0usize;
    while let Some(rel) = bytes
        .get(i..)
        .and_then(|s| s.iter().position(|&b| b == 0x1b))
    {
        let esc = i.saturating_add(rel);
        if bytes.get(esc.saturating_add(1)) == Some(&b'[') {
            let (found, next_i) = scan_csi_sgr(bytes, esc.saturating_add(2));
            if found {
                return true;
            }
            i = next_i;
        } else {
            i = esc.saturating_add(1);
        }
    }
    false
}

/// Return `true` iff `bytes` contains at least one groff/nroff `man` overstrike sequence
/// (`c\bc`, `_\bc`, `+\bo`, or `o\b+`).
#[must_use]
pub fn has_man_overstrike(bytes: &[u8]) -> bool {
    if !bytes.contains(&0x08) {
        return false;
    }
    let text = String::from_utf8_lossy(bytes);
    let mut prev: Option<char> = None;
    let mut saw_bs = false;
    for ch in text.chars() {
        if ch == '\x08' {
            saw_bs = true;
            continue;
        }
        if saw_bs {
            if let Some(p) = prev
                && !is_forbidden_control(ch)
                && (p == ch || p == '_' || (p == '+' && ch == 'o') || (p == 'o' && ch == '+'))
            {
                return true;
            }
            saw_bs = false;
        }
        prev = Some(ch);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_safe_sgr_decodes_colors_and_strips_unsafe_controls() {
        let raw = "\x1b[1;31merr\x1b[0m \x1b]0;evil\x07\x1b[2J\x1b[38;5;208morange\x1b[38;2;10;20;30mrgb\x1b[0m\u{202E}".as_bytes();
        let (plain, runs) = parse_safe_sgr(raw);
        assert_eq!(plain, "err orangergb");
        assert!(plain.chars().all(|c| !is_forbidden_control(c)));
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0].start, 0);
        assert_eq!(runs[0].end, 3);
        assert!(runs[0].style.bold);
        assert_eq!(runs[0].style.fg, TermColor::Ansi16(1));
        assert_eq!(runs[1].style.fg, TermColor::Ansi256(208));
        assert_eq!(runs[2].style.fg, TermColor::Rgb(Rgb::new(10, 20, 30)));
        for r in &runs {
            assert!(r.start < r.end && (r.end as usize) <= plain.len());
        }
    }

    #[test]
    fn parse_man_overstrike_handles_bold_underline_bullet_and_mixed_sgr() {
        let raw = b"N\x08NA\x08AM\x08ME\x08E  _\x08-_\x08f  +\x08o \x1b[1;32mok\x1b[0m";
        assert!(has_man_overstrike(raw));
        assert!(has_ansi_sgr(raw));
        let (plain, runs) = parse_man_overstrike(raw);
        assert_eq!(plain, "NAME  -f  · ok");
        assert!(plain.len() <= raw.len());
        assert!(!plain.contains('\x08'));
        assert!(runs[0].style.bold);
        assert_eq!(&plain[runs[0].start as usize..runs[0].end as usize], "NAME");
        assert!(runs[1].style.underline);
        assert_eq!(&plain[runs[1].start as usize..runs[1].end as usize], "-f");
        assert!(runs[2].style.bold);
        assert_eq!(runs[2].style.fg, TermColor::Ansi16(2));
        assert_eq!(&plain[runs[2].start as usize..runs[2].end as usize], "ok");
    }
}
