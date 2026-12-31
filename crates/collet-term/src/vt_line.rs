//! Unbounded-column logical-line VT projector (`VtLineProjector`, RFC-0013 §2.4).
//!
//! Collapses `\r` progress-bar overwrites, `\x08` backspaces, `CSI Ps K` (`0`/`1`/`2` EL),
//! `CSI Pn G` (CHA), `CSI Pn C` (CUF), and `CSI Pn D` (CUB) while stripping all other
//! CSI/OSC/DCS/APC escapes and forbidden control characters, preserving `\t`, and flushing
//! logical lines on `\n`.
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use crate::sanitize::is_forbidden_control;

const MAX_CSI_BUF_LEN: usize = 64;
const MAX_LOGICAL_COL: usize = 65_536;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VtScanState {
    Normal,
    Esc,
    Csi,
    Osc,
    OscEsc,
    StringSeq,
    StringEsc,
}

/// Unbounded-column logical-line virtual terminal line projector.
#[derive(Debug, Clone)]
pub struct VtLineProjector {
    lines: Vec<String>,
    cur: Vec<char>,
    col: usize,
    state: VtScanState,
    csi_buf: String,
    ended_with_newline: bool,
}

impl Default for VtLineProjector {
    fn default() -> Self {
        Self::new()
    }
}

impl VtLineProjector {
    /// Construct an empty logical-line projector.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            lines: Vec::new(),
            cur: Vec::new(),
            col: 0,
            state: VtScanState::Normal,
            csi_buf: String::new(),
            ended_with_newline: false,
        }
    }

    /// Feed raw PTY bytes (decoded lossily as UTF-8) into the projector.
    pub fn feed(&mut self, raw: &[u8]) {
        let text = String::from_utf8_lossy(raw);
        for ch in text.chars() {
            match self.state {
                VtScanState::Normal => self.step_normal(ch),
                VtScanState::Esc => self.step_esc(ch),
                VtScanState::Csi => self.step_csi(ch),
                VtScanState::Osc => self.step_osc(ch),
                VtScanState::OscEsc => self.step_osc_esc(ch),
                VtScanState::StringSeq => self.step_string_seq(ch),
                VtScanState::StringEsc => self.step_string_esc(ch),
            }
        }
    }

    /// Whether the most recently processed line-affecting content ended with `\n`.
    #[must_use]
    pub const fn ended_with_newline(&self) -> bool {
        self.ended_with_newline
    }

    /// Flush any pending partial line and return all projected logical lines.
    #[must_use]
    pub fn finish(mut self) -> Vec<String> {
        if !self.cur.is_empty() {
            self.lines.push(self.cur.iter().collect());
            self.cur.clear();
        }
        self.lines
    }

    fn step_normal(&mut self, ch: char) {
        match ch {
            '\x1b' => self.state = VtScanState::Esc,
            '\r' => self.col = 0,
            '\n' => {
                self.lines.push(self.cur.iter().collect());
                self.cur.clear();
                self.col = 0;
                self.ended_with_newline = true;
            }
            '\x08' => self.col = self.col.saturating_sub(1),
            '\t' => self.put_char('\t'),
            c if is_forbidden_control(c) => {}
            c => self.put_char(c),
        }
    }

    fn put_char(&mut self, ch: char) {
        let target = self.col.min(MAX_LOGICAL_COL);
        while self.cur.len() < target {
            self.cur.push(' ');
        }
        if let Some(slot) = self.cur.get_mut(target) {
            *slot = ch;
        } else {
            self.cur.push(ch);
        }
        self.col = target.saturating_add(1).min(MAX_LOGICAL_COL);
        self.ended_with_newline = false;
    }

    fn step_esc(&mut self, ch: char) {
        let cp = ch as u32;
        if ch == '[' {
            self.csi_buf.clear();
            self.state = VtScanState::Csi;
        } else if ch == ']' {
            self.state = VtScanState::Osc;
        } else if matches!(ch, 'P' | 'X' | '^' | '_') {
            self.state = VtScanState::StringSeq;
        } else if (0x20..=0x2F).contains(&cp) || ch == '\x1b' {
            self.state = VtScanState::Esc;
        } else {
            self.state = VtScanState::Normal;
        }
    }

    fn step_csi(&mut self, ch: char) {
        let cp = ch as u32;
        if (0x40..=0x7E).contains(&cp) {
            self.exec_csi(ch);
            self.csi_buf.clear();
            self.state = VtScanState::Normal;
        } else if ch == '\x1b' {
            self.csi_buf.clear();
            self.state = VtScanState::Esc;
        } else if self.csi_buf.len() < MAX_CSI_BUF_LEN {
            self.csi_buf.push(ch);
        }
    }

    fn exec_csi(&mut self, final_ch: char) {
        if self.csi_buf.starts_with('?') {
            return;
        }
        let n1 = self
            .csi_buf
            .split(';')
            .next()
            .and_then(|s| s.parse::<usize>().ok());
        match final_ch {
            'K' => self.exec_erase_line(n1.unwrap_or(0)),
            'G' => {
                let target = n1.unwrap_or(1).max(1).saturating_sub(1);
                self.col = target.min(MAX_LOGICAL_COL);
            }
            'C' => {
                let delta = n1.unwrap_or(1).max(1);
                self.col = self.col.saturating_add(delta).min(MAX_LOGICAL_COL);
            }
            'D' => {
                let delta = n1.unwrap_or(1).max(1);
                self.col = self.col.saturating_sub(delta);
            }
            _ => {}
        }
    }

    fn exec_erase_line(&mut self, mode: usize) {
        match mode {
            0 => self.cur.truncate(self.col),
            1 => {
                let end = self.col.saturating_add(1).min(self.cur.len());
                if let Some(slice) = self.cur.get_mut(..end) {
                    slice.fill(' ');
                }
            }
            2 => self.cur.clear(),
            _ => {}
        }
    }

    fn step_osc(&mut self, ch: char) {
        if ch == '\x07' {
            self.state = VtScanState::Normal;
        } else if ch == '\x1b' {
            self.state = VtScanState::OscEsc;
        }
    }

    fn step_osc_esc(&mut self, ch: char) {
        if ch == '\\' {
            self.state = VtScanState::Normal;
        } else if ch == '\x1b' {
            self.state = VtScanState::OscEsc;
        } else {
            self.state = VtScanState::Osc;
        }
    }

    fn step_string_seq(&mut self, ch: char) {
        if ch == '\x1b' {
            self.state = VtScanState::StringEsc;
        }
    }

    fn step_string_esc(&mut self, ch: char) {
        if ch == '\\' {
            self.state = VtScanState::Normal;
        } else if ch == '\x1b' {
            self.state = VtScanState::StringEsc;
        } else {
            self.state = VtScanState::StringSeq;
        }
    }
}

/// Project raw PTY bytes into clean logical lines (collapsing `\r`, `\x08`, `EL`, `CHA`, `CUF`, `CUB`).
#[must_use]
pub fn project_vt_lines(raw: &[u8]) -> Vec<String> {
    let mut projector = VtLineProjector::new();
    projector.feed(raw);
    projector.finish()
}

/// Project raw PTY bytes into clean plain text, preserving a trailing `\n` when present.
#[must_use]
pub fn strip_vt_bytes(raw: &[u8]) -> String {
    let mut projector = VtLineProjector::new();
    projector.feed(raw);
    let trailing_nl = projector.ended_with_newline();
    let lines = projector.finish();
    let mut out = lines.join("\n");
    if trailing_nl {
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapses_progress_overwrites_el_and_cursor_moves() {
        let raw = b"Downloading 10%\rDownloading 100%\rOK\x1b[K\n\x1b[32mcol1\tcol2\x1b[0m\n";
        assert_eq!(project_vt_lines(raw), vec!["OK", "col1\tcol2"]);
        assert_eq!(strip_vt_bytes(raw), "OK\ncol1\tcol2\n");
    }

    #[test]
    fn handles_bs_cha_cuf_cub_el1_el2_and_strips_controls() {
        assert_eq!(project_vt_lines(b"ab\x08c"), vec!["ac"]);
        assert_eq!(project_vt_lines(b"abcdef\x1b[3GX"), vec!["abXdef"]);
        assert_eq!(project_vt_lines(b"abcdef\x1b[3DXY"), vec!["abcXYf"]);
        assert_eq!(project_vt_lines(b"ab\x1b[2Ccd"), vec!["ab  cd"]);
        assert_eq!(project_vt_lines(b"hello\x1b[3D\x1b[1K"), vec!["   lo"]);
        assert_eq!(project_vt_lines(b"hello\x1b[2K\rbye"), vec!["bye"]);
        assert_eq!(
            project_vt_lines("\x1b]0;title\x07\x1bP1$r\x1b\\ok\u{202E}\x00".as_bytes()),
            vec!["ok"]
        );
    }

    #[test]
    fn preserves_empty_and_no_trailing_newline() {
        assert_eq!(project_vt_lines(b""), Vec::<String>::new());
        assert_eq!(strip_vt_bytes(b""), "");
        assert_eq!(strip_vt_bytes(b"no-nl"), "no-nl");
        assert_eq!(strip_vt_bytes(b"\n"), "\n");
    }
}
