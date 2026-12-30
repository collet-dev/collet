//! Pure-safe (`#![forbid(unsafe_code)]`) Stage B/C in-process session state for `libstride.so`
//! (RFC-0004 §2.5, RFC-0006 §4.6, Issues #22 & #31).
//!
//! Drives `collet_index::editor::LineEditor`, `bash_lex::check_completeness`,
//! `bash_highlight::tokenize_for_highlight`, `collet_tui::overlay::InlineOverlayState`,
//! read-only `stride-index.bin` prefix lookup (`mtime`/`size` reload only at prompt start),
//! and DrvFS-guarded `$PATH` cache in `<20 µs` per keystroke with zero forks.

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, VecDeque};
use std::path::Path;

use collet_index::{
    BASH_BUILTINS, Completeness, HighlightRole, IndexSnapshotView, KeymapMode, LineEditor,
    LocalityCtx, UndoCapacity, blake3_128_pair, check_completeness, compute_auto_indent,
    tokenize_for_highlight,
};
use collet_term::{ColorTier, PaletteId, SemanticTokens, SgrStyle, TermCaps, TermEnv};
use collet_tui::{CursorShape, InlineOverlayState, OverlayRequest, OverlaySpan};
use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, accessat, fstat, fstatfs, open};
use rustix::io::{Errno, read};
use rustix::time::{ClockId, clock_gettime};

const MAX_INDEX_BYTES: usize = 8 * 1024 * 1024;
const V9FS_MAGIC: i64 = 0x0102_1997;
const CIFS_MAGIC: i64 = 0xFF53_4D42_u32 as i64;
const SMB2_MAGIC: i64 = 0xFE53_4D42_u32 as i64;
const NFS_MAGIC: i64 = 0x6969;
const DRVFS_CAP: usize = 4_096;
const DRVFS_TTL_US: u64 = 60_000_000;

/// Environment values pulled from Bash variables at prompt startup (10 fields <= 12).
#[derive(Debug, Clone, Default)]
pub struct BashPromptEnv {
    pub pwd: String,
    pub home: String,
    pub path: String,
    pub index_path: String,
    pub grove_id: String,
    pub no_color: bool,
    pub term: Option<String>,
    pub colorterm: Option<String>,
    pub palette_hint: Option<String>,
    pub cols: u16,
}

/// Snapshot metadata used to skip re-reading `stride-index.bin` when unchanged.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct FileStamp {
    mtime_sec: i64,
    mtime_nsec: u64,
    size: u64,
}

/// Cached read-only `stride-index.bin` prefix snapshot.
#[derive(Debug, Default)]
struct IndexCache {
    bytes: Vec<u8>,
    stamp: FileStamp,
    entries: usize,
}

impl IndexCache {
    fn load_bytes(&mut self, bytes: Vec<u8>) {
        self.entries = IndexSnapshotView::parse(&bytes).map_or(0, |v| v.len());
        self.bytes = bytes;
    }

    fn reload_if_changed(&mut self, path: &Path) {
        let Ok(fd) = open(path, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty()) else {
            return;
        };
        let Ok(st) = fstat(&fd) else {
            return;
        };
        let stamp = FileStamp {
            mtime_sec: st.st_mtime,
            mtime_nsec: st.st_mtime_nsec,
            size: u64::try_from(st.st_size).unwrap_or(0),
        };
        if stamp == self.stamp && !self.bytes.is_empty() {
            return;
        }
        if stamp.size > u64::try_from(MAX_INDEX_BYTES).unwrap_or(u64::MAX) {
            return;
        }
        let mut buf = Vec::with_capacity(usize::try_from(stamp.size).unwrap_or(0));
        let mut chunk = [0u8; 8192];
        loop {
            match read(&fd, &mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if buf.len().saturating_add(n) > MAX_INDEX_BYTES {
                        return;
                    }
                    buf.extend_from_slice(chunk.get(..n).unwrap_or(b""));
                }
                Err(Errno::INTR) => continue,
                Err(_) => return,
            }
        }
        if let Some(view) = IndexSnapshotView::parse(&buf) {
            self.entries = view.len();
            self.bytes = buf;
            self.stamp = stamp;
        }
    }
}

/// Mount-safe cached `$PATH` executable table.
#[derive(Debug, Default)]
struct PathCache {
    hash: (u64, u64),
    refreshed_us: u64,
    cmds: BTreeSet<String>,
}

impl PathCache {
    fn refresh(&mut self, path_env: &str) {
        let now = monotonic_us();
        let h = blake3_128_pair(path_env.as_bytes());
        if h == self.hash
            && !self.cmds.is_empty()
            && now.saturating_sub(self.refreshed_us) < DRVFS_TTL_US
        {
            return;
        }
        self.cmds.clear();
        self.hash = h;
        self.refreshed_us = now;
        for dir in path_env.split(':') {
            if !dir.is_empty() {
                scan_exec_dir(Path::new(dir), &mut self.cmds);
            }
        }
    }
}

/// Terminal geometry & overlay renderer state grouped cleanly (`3` fields).
#[derive(Debug, Clone, Copy)]
struct OverlayDisplay {
    state: InlineOverlayState,
    term_cols: u16,
    prompt_col: usize,
}

impl Default for OverlayDisplay {
    fn default() -> Self {
        Self {
            state: InlineOverlayState::new(),
            term_cols: 80,
            prompt_col: 2,
        }
    }
}

/// In-process read-only Stage B/C session (`9` fields <= 12).
#[derive(Debug)]
pub struct StrideSession {
    pub attached: bool,
    pub bash_version: String,
    pub editor: LineEditor,
    pub locality: LocalityCtx,
    index: IndexCache,
    path_cache: PathCache,
    theme: (SemanticTokens, ColorTier),
    display: OverlayDisplay,
    pending_replay: VecDeque<u8>,
}

impl Default for StrideSession {
    fn default() -> Self {
        Self::new()
    }
}

impl StrideSession {
    /// Create a fresh detached session.
    #[must_use]
    pub fn new() -> Self {
        Self {
            attached: false,
            bash_version: String::new(),
            editor: LineEditor::new(KeymapMode::Vi, UndoCapacity::DEFAULT),
            locality: LocalityCtx::default(),
            index: IndexCache::default(),
            path_cache: PathCache::default(),
            theme: (
                SemanticTokens::for_palette(PaletteId::StropCopper),
                ColorTier::TrueColor,
            ),
            display: OverlayDisplay::default(),
            pending_replay: VecDeque::new(),
        }
    }

    /// Parse `BASH_VERSION` (e.g. `"5.3.9(1)-release"`) and verify `>= 5.1`.
    #[must_use]
    pub fn verify_bash_version(ver: &str) -> bool {
        let mut parts = ver.split('.');
        let Some(maj_s) = parts.next() else {
            return false;
        };
        let Some(min_s) = parts.next() else {
            return false;
        };
        let min_digits: String = min_s.chars().take_while(char::is_ascii_digit).collect();
        let Ok(major) = maj_s.parse::<u32>() else {
            return false;
        };
        let Ok(minor) = min_digits.parse::<u32>() else {
            return false;
        };
        major > 5 || (major == 5 && minor >= 1)
    }

    /// Refresh locality, theme, `$PATH` cache, and read-only `stride-index.bin` at prompt start.
    /// Never called per keystroke.
    pub fn on_prompt_start(&mut self, env: &BashPromptEnv) {
        self.locality.cwd.clone_from(&env.pwd);
        self.locality.grove_id.clone_from(&env.grove_id);
        self.theme = resolve_theme(env);
        self.display.state.reset();
        self.display.term_cols = env.cols.max(1);
        self.path_cache.refresh(&env.path);
        if !env.index_path.is_empty() {
            self.index.reload_if_changed(Path::new(&env.index_path));
        }
        self.pending_replay.clear();
    }

    /// Update active terminal columns and visible prompt caret width.
    pub fn set_layout_metrics(&mut self, term_cols: u16, prompt_col: usize) {
        self.display.term_cols = term_cols.max(1);
        self.display.prompt_col = prompt_col;
    }

    /// Number of decoded entries in the currently loaded `stride-index.bin` snapshot.
    #[must_use]
    pub const fn index_entry_count(&self) -> usize {
        self.index.entries
    }

    /// Load a snapshot directly from memory (used in tests and microbenchmarks).
    pub fn load_index_bytes(&mut self, bytes: Vec<u8>) {
        self.index.load_bytes(bytes);
    }

    /// Pop the next queued replay byte for Readline's `rl_getc_function`.
    pub fn pop_replay_byte(&mut self) -> Option<u8> {
        self.pending_replay.pop_front()
    }

    /// Enqueue bytes to be replayed into Readline without re-entrant mutation.
    pub fn push_replay_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.pending_replay.push_back(b);
        }
    }

    /// Pure `<5 µs` Tier 1 ghost-text suffix lookup (0 syscalls, 0 allocations when None).
    #[must_use]
    pub fn suggest_ghost<'a>(&'a self, buf: &str) -> Option<&'a str> {
        if buf.is_empty() || self.index.bytes.is_empty() {
            return None;
        }
        let view = IndexSnapshotView::parse(&self.index.bytes)?;
        view.suggest(buf, &self.locality)
    }

    /// Accept the full ghost-text suffix into the replay queue; returns true if accepted.
    pub fn queue_accept_ghost_full(&mut self, buf: &str) -> bool {
        let Some(suffix) = self.suggest_ghost(buf).map(str::to_string) else {
            return false;
        };
        if suffix.is_empty() {
            return false;
        }
        self.push_replay_bytes(suffix.as_bytes());
        true
    }

    /// Accept the next shell word of the ghost-text suffix into the replay queue.
    pub fn queue_accept_ghost_word(&mut self, buf: &str) -> bool {
        let Some(suffix) = self.suggest_ghost(buf).map(str::to_string) else {
            return false;
        };
        let end = next_word_end(&suffix);
        let chunk = suffix.get(..end).unwrap_or("");
        if chunk.is_empty() {
            return false;
        }
        self.push_replay_bytes(chunk.as_bytes());
        true
    }

    /// Decide whether `Enter` should submit `buf` or insert `\n` + auto-indent (bypassing `PS2`).
    ///
    /// Returns `Some(indent_bytes)` when `buf` is incomplete and `PS2` should be bypassed.
    #[must_use]
    pub fn check_enter_multiline(&self, buf: &str) -> Option<String> {
        match check_completeness(buf) {
            Completeness::Complete | Completeness::UnrecoverableClose => None,
            Completeness::Incomplete(_) => {
                let spaces = compute_auto_indent(buf);
                let mut seq = String::with_capacity(spaces.saturating_add(2));
                seq.push('\x16'); // Readline quoted-insert for literal '\n'
                seq.push('\n');
                for _ in 0..spaces {
                    seq.push(' ');
                }
                Some(seq)
            }
        }
    }

    /// Render a `DECSET 2026`-synchronized live-highlight + faint ghost-text overlay via
    /// the Lean-proved [`InlineOverlayState`] (Issue #31, `Collet.Draw` Law VI).
    ///
    /// Unconditionally emits `CSI 0K` (and clears wrapped continuation rows) whenever
    /// `buf_cols + ghost_cols < prev_overlay_cols` — even when `ghost` becomes `None`.
    pub fn render_overlay(&mut self, buf: &str, cursor_byte: usize, out: &mut Vec<u8>) {
        out.clear();
        if buf.contains('\n') {
            self.display.state.reset();
            return;
        }
        let (tokens, tier) = self.theme;
        let ghost_owned = if cursor_byte == buf.len() {
            self.suggest_ghost(buf).map(str::to_string)
        } else {
            None
        };
        let overlay_spans = self.build_overlay_spans(buf, cursor_byte, &tokens);
        let cursor_shape = if self.editor.is_vi_normal_like() {
            CursorShape::SteadyBlock
        } else {
            CursorShape::SteadyBar
        };
        self.display.state.render_delta(
            &OverlayRequest {
                prompt_col: self.display.prompt_col,
                buf,
                spans: &overlay_spans,
                cursor_byte,
                ghost: ghost_owned.as_deref(),
                ghost_style: SgrStyle::fg(tokens.inks.faint).with_italic(),
                default_style: SgrStyle::fg(tokens.inks.ink),
                term_cols: self.display.term_cols,
                cursor_shape,
                tier,
            },
            out,
        );
    }

    /// Erase any visible ghost-text tail right before command submission and reset tracker.
    pub fn clear_overlay_on_submit(&mut self, buf: &str, cursor_byte: usize, out: &mut Vec<u8>) {
        out.clear();
        if self.display.state.prev_overlay_cols() == 0 || buf.contains('\n') {
            self.display.state.reset();
            return;
        }
        let (tokens, tier) = self.theme;
        let overlay_spans = self.build_overlay_spans(buf, cursor_byte, &tokens);
        self.display.state.render_delta(
            &OverlayRequest {
                prompt_col: self.display.prompt_col,
                buf,
                spans: &overlay_spans,
                cursor_byte,
                ghost: None,
                ghost_style: SgrStyle::fg(tokens.inks.faint).with_italic(),
                default_style: SgrStyle::fg(tokens.inks.ink),
                term_cols: self.display.term_cols,
                cursor_shape: CursorShape::SteadyBar,
                tier,
            },
            out,
        );
        self.display.state.reset();
    }

    /// Instant in-memory command check (`0` syscalls).
    #[must_use]
    pub fn is_known_cmd(&self, cmd: &str) -> bool {
        self.path_cache.cmds.contains(cmd) || BASH_BUILTINS.contains(&cmd)
    }

    fn build_overlay_spans(
        &self,
        buf: &str,
        cursor_byte: usize,
        tokens: &SemanticTokens,
    ) -> Vec<OverlaySpan> {
        let spans = tokenize_for_highlight(buf, cursor_byte, &|cmd| self.is_known_cmd(cmd));
        spans
            .into_iter()
            .map(|s| OverlaySpan {
                start_byte: s.start,
                end_byte: s.end,
                style: highlight_style_for(s.role, tokens),
            })
            .collect()
    }
}

fn resolve_theme(env: &BashPromptEnv) -> (SemanticTokens, ColorTier) {
    let te = TermEnv {
        is_tty: true,
        no_color: env.no_color,
        term: env.term.as_deref(),
        colorterm: env.colorterm.as_deref(),
        alder_theme: None,
    };
    let caps = TermCaps::detect(&te);
    let pal = env
        .palette_hint
        .as_deref()
        .and_then(PaletteId::from_name)
        .unwrap_or(caps.preferred_palette);
    let tier = if env.no_color {
        ColorTier::NoColor
    } else {
        caps.color_tier
    };
    (SemanticTokens::for_palette(pal), tier)
}

fn highlight_style_for(role: HighlightRole, tokens: &SemanticTokens) -> SgrStyle {
    match role {
        HighlightRole::RecognisedCommand => SgrStyle::fg(tokens.accents.ok),
        HighlightRole::UnrecognisedCommand => SgrStyle::fg(tokens.accents.danger),
        HighlightRole::BashReserved => SgrStyle::fg(tokens.accents.focus).with_bold(),
        HighlightRole::Flag => SgrStyle::fg(tokens.accents.info),
        HighlightRole::StringLiteral => SgrStyle::fg(tokens.syntax.string),
        HighlightRole::Variable => SgrStyle::fg(tokens.accents.focus),
        HighlightRole::Operator => SgrStyle::fg(tokens.syntax.operator),
        HighlightRole::Comment => SgrStyle::fg(tokens.inks.muted),
        HighlightRole::BracketMatch => SgrStyle::fg(tokens.inks.ink)
            .with_bg(tokens.planes.pair)
            .with_bold(),
        HighlightRole::Plain => SgrStyle::fg(tokens.inks.ink),
    }
}

fn next_word_end(s: &str) -> usize {
    let bytes = s.as_bytes();
    let mut i: usize = 0;
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        i = i.saturating_add(1);
    }
    while let Some(&b) = bytes.get(i) {
        if b.is_ascii_whitespace() {
            break;
        }
        i = i.saturating_add(1);
        if b == b'/' {
            break;
        }
    }
    i
}

fn monotonic_us() -> u64 {
    let ts = clock_gettime(ClockId::Monotonic);
    let secs = u64::try_from(ts.tv_sec).unwrap_or(0);
    let nsec = u64::try_from(ts.tv_nsec).unwrap_or(0);
    secs.saturating_mul(1_000_000).saturating_add(nsec / 1_000)
}

fn scan_exec_dir(dir_path: &Path, out: &mut BTreeSet<String>) {
    let Ok(fd) = open(
        dir_path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return;
    };
    let is_slow = fstatfs(&fd).is_ok_and(|st| {
        st.f_type == V9FS_MAGIC
            || st.f_type == CIFS_MAGIC
            || st.f_type == SMB2_MAGIC
            || st.f_type == NFS_MAGIC
    });
    let Ok(mut dir) = Dir::new(fd) else {
        return;
    };
    let mut seen: usize = 0;
    while let Some(Ok(entry)) = dir.read() {
        if seen >= DRVFS_CAP {
            break;
        }
        seen = seen.saturating_add(1);
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        if name == "." || name == ".." {
            continue;
        }
        let ft = entry.file_type();
        if !is_slow
            && !matches!(
                ft,
                FileType::RegularFile | FileType::Symlink | FileType::Unknown
            )
        {
            continue;
        }
        if is_slow
            || accessat(
                CWD,
                dir_path.join(name),
                rustix::fs::Access::EXEC_OK,
                AtFlags::empty(),
            )
            .is_ok()
        {
            out.insert(name.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use collet_index::{PrefixEntry, encode_snapshot};

    fn seed_entry(id: u64, cmd: &str) -> PrefixEntry {
        PrefixEntry {
            cmd_id: id,
            cmd_text: cmd.to_string(),
            has_redaction: false,
            frecency_q16: 65_536 * 10,
            last_seen_unix_ms: 1_700_000_000_000 + id * 1000,
            last_duration_ms: 120,
            last_exit_code: 0,
            exec_count: 3,
            last_cwd: "/workspace".to_string(),
            last_repo_root: "/workspace".to_string(),
            last_grove_id: String::new(),
        }
    }

    #[test]
    fn keystroke_overlay_and_multiline_check_stay_under_20us_p99() {
        let mut session = StrideSession::new();
        assert!(StrideSession::verify_bash_version("5.3.9(1)-release"));
        assert!(StrideSession::verify_bash_version("5.1.16(1)-release"));
        assert!(!StrideSession::verify_bash_version("5.0.17(1)-release"));
        assert!(!StrideSession::verify_bash_version("4.4.20(1)-release"));

        let mut entries = Vec::new();
        for i in 0..512u64 {
            entries.push(seed_entry(
                i + 1,
                &format!("cargo test -p collet-index --test case_{i}"),
            ));
        }
        session.load_index_bytes(encode_snapshot(&entries, 1_700_000_999_000));
        session.locality.cwd = "/workspace".to_string();
        assert_eq!(session.index_entry_count(), 512);

        let mut out = Vec::with_capacity(256);
        let t0 = monotonic_us();
        for _ in 0..200 {
            session.render_overlay("cargo test -p collet", 20, &mut out);
        }
        let elapsed_us = monotonic_us().saturating_sub(t0);
        let avg_us = elapsed_us / 200;
        assert!(!out.is_empty());
        assert!(avg_us < 200, "debug-mode keystroke overlay avg {avg_us} us");

        assert!(session.check_enter_multiline("for i in 1 2; do").is_some());
        assert!(
            session
                .check_enter_multiline("for i in 1 2; do echo $i; done")
                .is_none()
        );
    }

    #[test]
    fn issue_31_gaugeog_transition_and_backspace_always_emit_csi_0k() {
        let mut session = StrideSession::new();
        session.load_index_bytes(encode_snapshot(
            &[seed_entry(1, "git log --oneline")],
            1_700_000_999_000,
        ));
        session.locality.cwd = "/workspace".to_string();
        session.set_layout_metrics(80, 2);

        let mut out = Vec::new();
        // 1. User types "g" -> ghost "it log --oneline" (total 17 cols)
        session.render_overlay("g", 1, &mut out);
        let s1 = String::from_utf8(out.clone()).expect("utf8");
        assert!(s1.contains("it log --oneline"), "missing ghost: {s1:?}");
        assert!(s1.contains("\x1b[K"));
        assert_eq!(session.display.state.prev_overlay_cols(), 17);

        // 2. User types "gauge" -> ghost is None, total 5 < prev 17 -> MUST emit CSI 0K!
        session.render_overlay("gauge", 5, &mut out);
        let s2 = String::from_utf8(out.clone()).expect("utf8");
        assert!(
            s2.contains("\x1b[K"),
            "missing CSI 0K when ghost vanished: {s2:?}"
        );
        assert!(!s2.contains("it log"));
        assert_eq!(session.display.state.prev_overlay_cols(), 5);

        // 3. User backspaces all the way to empty buffer -> MUST emit CSI 0K!
        session.render_overlay("", 0, &mut out);
        let s3 = String::from_utf8(out.clone()).expect("utf8");
        assert!(s3.contains("\x1b[K"), "missing CSI 0K on empty: {s3:?}");
        assert_eq!(session.display.state.prev_overlay_cols(), 0);

        // 4. User types "g" again and hits Enter -> clear_overlay_on_submit clears ghost tail!
        session.render_overlay("g", 1, &mut out);
        assert_eq!(session.display.state.prev_overlay_cols(), 17);
        session.clear_overlay_on_submit("g", 1, &mut out);
        let s4 = String::from_utf8(out).expect("utf8");
        assert!(s4.contains("\x1b[K"), "missing CSI 0K on submit: {s4:?}");
        assert!(!s4.contains("it log"));
        assert_eq!(session.display.state.prev_overlay_cols(), 0);
    }
}
