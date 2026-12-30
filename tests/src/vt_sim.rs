//! Deterministic virtual ANSI terminal line & overlay simulator (`VtLineSim`, RFC-0006 §6.3).
//!
//! Interprets `\r`, `\n`, `\x08`, `CSI n A/B/C/D/G/H`, `CSI 0K/1K/2K`, `CSI 2J`,
//! `DECSC`/`DECRC` (`\x1b7`/`\x1b8`), `DECSET 2026`, `DECSET 1049`, `DECSCUSR` (`\x1b[N q`),
//! and SGR sequences so `InlineOverlayState` and `SurfaceMode::InlineDrawer` can be
//! verified without spawning external PTYs for every edit step.
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::char_cell_width;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParseState {
    Normal,
    Esc,
    Csi,
}

/// Virtual ANSI character-cell terminal simulator (`12` fields <= 12).
#[derive(Debug, Clone)]
pub struct VtLineSim {
    cols: usize,
    rows: usize,
    cells: Vec<char>,
    col: usize,
    row: usize,
    saved: (usize, usize),
    state: ParseState,
    csi_buf: String,
    cursor_shape: Option<u8>,
    sync_depth: i32,
    alt_screen_seen: bool,
    clear_screen_seen: bool,
}

impl VtLineSim {
    /// Create a blank `cols x rows` virtual terminal screen.
    #[must_use]
    pub fn new(cols: usize, rows: usize) -> Self {
        let c = cols.max(1);
        let r = rows.max(1);
        Self {
            cols: c,
            rows: r,
            cells: vec![' '; c.saturating_mul(r)],
            col: 0,
            row: 0,
            saved: (0, 0),
            state: ParseState::Normal,
            csi_buf: String::new(),
            cursor_shape: None,
            sync_depth: 0,
            alt_screen_seen: false,
            clear_screen_seen: false,
        }
    }

    /// Feed raw ANSI/UTF-8 bytes into the virtual terminal.
    pub fn feed(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        for ch in text.chars() {
            match self.state {
                ParseState::Normal => self.feed_normal(ch),
                ParseState::Esc => self.feed_esc(ch),
                ParseState::Csi => self.feed_csi(ch),
            }
        }
    }

    /// Model GNU Readline's incremental redraw from `prev_rl` to `next_rl` starting at `prompt_col`.
    ///
    /// Overwrites `[0, next_rl_cols)` starting at `prompt_col`, erases `[next_rl_cols, prev_rl_cols)`
    /// only when Readline thinks the line shrunk (`next_rl_cols < prev_rl_cols`), leaving any
    /// previously painted ghost tail beyond `max(prev_rl_cols, next_rl_cols)` stranded!
    pub fn apply_readline_redraw(
        &mut self,
        prompt_col: usize,
        prev_rl: &str,
        next_rl: &str,
        cursor_col: usize,
    ) {
        let prev_w: usize = prev_rl.chars().map(char_cell_width).sum();
        let next_w: usize = next_rl.chars().map(char_cell_width).sum();
        self.set_linear_pos(prompt_col);
        for ch in next_rl.chars() {
            self.put_char(ch);
        }
        if next_w < prev_w {
            let diff = prev_w.saturating_sub(next_w);
            for _ in 0..diff {
                self.put_char(' ');
            }
        }
        self.set_linear_pos(prompt_col.saturating_add(cursor_col.min(next_w)));
    }

    /// Return the exact `cols`-character string of `row`.
    #[must_use]
    pub fn row_text(&self, row: usize) -> String {
        if row >= self.rows {
            return String::new();
        }
        let start = row.saturating_mul(self.cols);
        let end = start.saturating_add(self.cols);
        self.cells
            .get(start..end)
            .map(|slice| slice.iter().collect())
            .unwrap_or_default()
    }

    /// Return `row` with trailing spaces trimmed.
    #[must_use]
    pub fn row_text_trimmed(&self, row: usize) -> String {
        self.row_text(row).trim_end_matches(' ').to_string()
    }

    /// Flatten all visible text starting at `(0, prompt_col)` across wrapped rows, trimming trailing spaces.
    #[must_use]
    pub fn line_text_from(&self, prompt_col: usize) -> String {
        if prompt_col >= self.cells.len() {
            return String::new();
        }
        let flat: String = self
            .cells
            .get(prompt_col..)
            .map(|s| s.iter().collect())
            .unwrap_or_default();
        flat.trim_end_matches(' ').to_string()
    }

    /// Current `(col, row)` hardware cursor coordinates (0-indexed).
    #[must_use]
    pub const fn cursor_pos(&self) -> (usize, usize) {
        (self.col, self.row)
    }

    /// Last `DECSCUSR` cursor shape observed (`Some(2)` block, `Some(6)` bar).
    #[must_use]
    pub const fn cursor_shape(&self) -> Option<u8> {
        self.cursor_shape
    }

    /// Whether every `DECSET 2026h` was closed by a matching `DECSET 2026l`.
    #[must_use]
    pub const fn sync_balanced(&self) -> bool {
        self.sync_depth == 0
    }

    /// Whether an alt-screen (`CSI ?1049h`) sequence was ever emitted.
    #[must_use]
    pub const fn alt_screen_seen(&self) -> bool {
        self.alt_screen_seen
    }

    /// Whether a full clear-screen (`CSI 2J`) sequence was ever emitted.
    #[must_use]
    pub const fn clear_screen_seen(&self) -> bool {
        self.clear_screen_seen
    }

    fn set_linear_pos(&mut self, abs_col: usize) {
        self.row = (abs_col / self.cols).min(self.rows.saturating_sub(1));
        self.col = abs_col % self.cols;
    }

    fn write_cell(&mut self, row: usize, col: usize, ch: char) {
        if row >= self.rows || col >= self.cols {
            return;
        }
        let idx = row.saturating_mul(self.cols).saturating_add(col);
        if let Some(slot) = self.cells.get_mut(idx) {
            *slot = ch;
        }
    }

    fn put_char(&mut self, ch: char) {
        let w = char_cell_width(ch).max(1);
        if self.col >= self.cols {
            self.col = 0;
            self.row = self.row.saturating_add(1).min(self.rows.saturating_sub(1));
        }
        self.write_cell(self.row, self.col, ch);
        self.col = self.col.saturating_add(w);
        if self.col >= self.cols {
            self.col = 0;
            self.row = self.row.saturating_add(1).min(self.rows.saturating_sub(1));
        }
    }

    fn feed_normal(&mut self, ch: char) {
        match ch {
            '\x1b' => self.state = ParseState::Esc,
            '\r' => self.col = 0,
            '\n' => self.row = self.row.saturating_add(1).min(self.rows.saturating_sub(1)),
            '\x08' => self.col = self.col.saturating_sub(1),
            c if c.is_control() => {}
            c => self.put_char(c),
        }
    }

    fn feed_esc(&mut self, ch: char) {
        match ch {
            '[' => {
                self.csi_buf.clear();
                self.state = ParseState::Csi;
            }
            '7' => {
                self.saved = (self.col, self.row);
                self.state = ParseState::Normal;
            }
            '8' => {
                self.col = self.saved.0.min(self.cols.saturating_sub(1));
                self.row = self.saved.1.min(self.rows.saturating_sub(1));
                self.state = ParseState::Normal;
            }
            _ => self.state = ParseState::Normal,
        }
    }

    fn feed_csi(&mut self, ch: char) {
        let cp = ch as u32;
        if (0x40..=0x7E).contains(&cp) {
            let params = self.csi_buf.clone();
            self.exec_csi(&params, ch);
            self.state = ParseState::Normal;
        } else {
            self.csi_buf.push(ch);
        }
    }

    fn exec_csi(&mut self, params: &str, final_ch: char) {
        if let Some(priv_p) = params.strip_prefix('?') {
            self.exec_private_csi(priv_p, final_ch);
            return;
        }
        if final_ch == 'q'
            && let Some(shape_s) = params.strip_suffix(' ')
            && let Ok(shape) = shape_s.parse::<u8>()
        {
            self.cursor_shape = Some(shape);
            return;
        }
        let n1 = params
            .split(';')
            .next()
            .and_then(|s| s.parse::<usize>().ok());
        match final_ch {
            'A' => self.row = self.row.saturating_sub(n1.unwrap_or(1).max(1)),
            'B' => {
                let d = n1.unwrap_or(1).max(1);
                self.row = self.row.saturating_add(d).min(self.rows.saturating_sub(1));
            }
            'C' => {
                let d = n1.unwrap_or(1).max(1);
                self.col = self.col.saturating_add(d).min(self.cols.saturating_sub(1));
            }
            'D' => self.col = self.col.saturating_sub(n1.unwrap_or(1).max(1)),
            'G' => {
                let c1 = n1.unwrap_or(1).max(1).saturating_sub(1);
                self.col = c1.min(self.cols.saturating_sub(1));
            }
            'H' => self.exec_cup(params),
            'K' => self.exec_erase_line(n1.unwrap_or(0)),
            'J' => match n1.unwrap_or(0) {
                0 => self.exec_erase_to_end(),
                2 => {
                    self.clear_screen_seen = true;
                    self.cells.fill(' ');
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn exec_private_csi(&mut self, priv_p: &str, final_ch: char) {
        match (priv_p, final_ch) {
            ("2026", 'h') => self.sync_depth = self.sync_depth.saturating_add(1),
            ("2026", 'l') => self.sync_depth = self.sync_depth.saturating_sub(1),
            ("1049", 'h') => self.alt_screen_seen = true,
            _ => {}
        }
    }

    fn exec_cup(&mut self, params: &str) {
        let mut it = params.split(';');
        let r = it
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(1)
            .max(1)
            .saturating_sub(1);
        let c = it
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(1)
            .max(1)
            .saturating_sub(1);
        self.row = r.min(self.rows.saturating_sub(1));
        self.col = c.min(self.cols.saturating_sub(1));
    }

    fn exec_erase_to_end(&mut self) {
        for c in self.col..self.cols {
            self.write_cell(self.row, c, ' ');
        }
        for r in self.row.saturating_add(1)..self.rows {
            for c in 0..self.cols {
                self.write_cell(r, c, ' ');
            }
        }
    }

    fn exec_erase_line(&mut self, mode: usize) {
        let (start, end) = match mode {
            0 => (self.col, self.cols),
            1 => (0, self.col.saturating_add(1).min(self.cols)),
            2 => (0, self.cols),
            _ => return,
        };
        for c in start..end {
            self.write_cell(self.row, c, ' ');
        }
    }
}
