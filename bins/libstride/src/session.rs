//! Pure-safe (`#![forbid(unsafe_code)]`) Stage B/C in-process session state for `libstride.so`
//! (RFC-0004 §2.5, RFC-0006 §3.3 & §4.6, Issues #22, #29 & #31).
//!
//! Drives `collet_index::editor::LineEditor` (full modal Vi `h/j/k/l`, motions, operators,
//! text objects, Visual, 2D multiline `┆` gutter + Emacs chords in Insert),
//! `collet_tui::KeyDecoder`, `render_2d::render_editor_frame`, `InlineOverlayState`,
//! read-only `stride-index.bin` prefix lookup, and DrvFS-guarded `$PATH` cache with zero forks.

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, VecDeque};
use std::path::Path;

use collet_index::{
    BASH_BUILTINS, EditorEffect, IndexSnapshotView, KeymapMode, LineEditor, LocalityCtx,
    UndoCapacity, blake3_128_pair,
};
use collet_term::{ColorTier, PaletteId, SemanticTokens, TermCaps, TermEnv};
use collet_tui::{DECSCUSR_STEADY_BAR, InputEvent, KeyCode, KeyDecoder, Modifiers};
use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, accessat, fstat, fstatfs, open};
use rustix::io::{Errno, read};
use rustix::time::{ClockId, clock_gettime};

use crate::render_2d::{
    EditorFrameArgs, Frame2DState, append_osc52_yank, render_clear_transient, render_editor_frame,
};

const MAX_INDEX_BYTES: usize = 8 * 1024 * 1024;
const V9FS_MAGIC: i64 = 0x0102_1997;
const CIFS_MAGIC: i64 = 0xFF53_4D42_u32 as i64;
const SMB2_MAGIC: i64 = 0xFE53_4D42_u32 as i64;
const NFS_MAGIC: i64 = 0x6969;
const DRVFS_CAP: usize = 4_096;
const DRVFS_TTL_US: u64 = 60_000_000;

/// Environment values pulled from Bash variables at prompt startup (`11` fields <= 12).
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
    pub keymap: KeymapMode,
}

/// Typed step returned by [`StrideSession::handle_input_event`] to the thin C-ABI shim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionStep {
    /// Key was handled in-process; write synchronized ANSI `bytes` and sync `rl_line_buffer`.
    Redraw(Vec<u8>),
    /// Command is complete; write clean final `bytes`, sync `rl_line_buffer`, return `\r` to Readline.
    Submit { bytes: Vec<u8>, cmd: String },
    /// Hand off control byte (`Ctrl-R`, `Ctrl-P`/`Ctrl-N`, `Tab`, `Ctrl-C`, `Ctrl-D`, `Ctrl-L`).
    PassToReadline {
        bytes: Vec<u8>,
        rl_byte: u8,
        sync_buf: bool,
    },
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

/// 2D display & Readline synchronization flags (`8` fields <= 12).
#[derive(Debug, Default)]
struct DisplayState {
    frame2d: Frame2DState,
    custom_prefix: Option<String>,
    keymap: KeymapMode,
    prompt_drawn: bool,
    submitting: bool,
    external_rl_pending: bool,
    last_exit_code: i32,
}

/// Decoded keystroke & byte queue (`2` fields <= 12).
#[derive(Debug, Default)]
pub struct InputPipeline {
    decoder: KeyDecoder,
    pending_events: VecDeque<InputEvent>,
}

impl InputPipeline {
    /// Feed one raw input byte into [`KeyDecoder`]; returns `true` when an event is ready.
    pub fn feed_byte(&mut self, byte: u8) -> bool {
        for ev in self.decoder.feed(&[byte]) {
            self.pending_events.push_back(ev);
        }
        !self.pending_events.is_empty()
    }

    /// Flush a lone pending `ESC` byte as [`KeyCode::Escape`] after read timeout.
    pub fn flush_escape(&mut self) -> bool {
        if let Some(ev) = self.decoder.flush_pending() {
            self.pending_events.push_back(ev);
        }
        !self.pending_events.is_empty()
    }

    /// Pop the next decoded [`InputEvent`] waiting to be dispatched.
    pub fn pop_event(&mut self) -> Option<InputEvent> {
        self.pending_events.pop_front()
    }

    /// Discard any buffered events on prompt reset.
    pub fn clear(&mut self) {
        self.pending_events.clear();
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
    display: DisplayState,
    pub input: InputPipeline,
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
            display: DisplayState {
                frame2d: Frame2DState::new(),
                ..DisplayState::default()
            },
            input: InputPipeline::default(),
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
    /// Resets the 2D `LineEditor` cleanly for the new prompt line.
    pub fn on_prompt_start(&mut self, env: &BashPromptEnv) {
        self.locality.cwd.clone_from(&env.pwd);
        self.locality.grove_id.clone_from(&env.grove_id);
        self.theme = resolve_theme(env);
        self.display.keymap = env.keymap;
        self.display.frame2d.reset();
        self.display.frame2d.term_cols = env.cols.max(1);
        self.display.prompt_drawn = false;
        self.display.submitting = false;
        self.display.external_rl_pending = false;
        self.editor = LineEditor::new(env.keymap, UndoCapacity::DEFAULT);
        self.input.clear();
        self.path_cache.refresh(&env.path);
        if !env.index_path.is_empty() {
            self.index.reload_if_changed(Path::new(&env.index_path));
        }
    }

    /// Update active terminal columns and optional non-stride custom prompt prefix.
    pub fn set_layout_metrics(
        &mut self,
        term_cols: u16,
        prompt_col: usize,
        custom_prefix: Option<String>,
    ) {
        self.display.frame2d.term_cols = term_cols.max(1);
        self.display.frame2d.custom_prompt_width = prompt_col;
        self.display.custom_prefix = custom_prefix;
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

    /// Pure `<5 µs` Tier 1 ghost-text suffix lookup (0 syscalls, 0 allocations when None).
    #[must_use]
    pub fn suggest_ghost<'a>(&'a self, buf: &str) -> Option<&'a str> {
        if buf.is_empty() || self.index.bytes.is_empty() {
            return None;
        }
        let view = IndexSnapshotView::parse(&self.index.bytes)?;
        view.suggest(buf, &self.locality)
    }

    /// Instant in-memory command check (`0` syscalls).
    #[must_use]
    pub fn is_known_cmd(&self, cmd: &str) -> bool {
        self.path_cache.cmds.contains(cmd) || BASH_BUILTINS.contains(&cmd)
    }

    /// Decide how `stride_redisplay_hook` should interact with Readline's `orig_redisplay`.
    ///
    /// Returns `(call_orig_redisplay, ansi_bytes_to_write)`.
    pub fn plan_redisplay(&mut self, rl_buf: &str) -> (bool, Vec<u8>) {
        if !self.display.prompt_drawn {
            self.display.prompt_drawn = true;
            if self.display.external_rl_pending {
                self.display.external_rl_pending = false;
                if rl_buf != self.editor.buffer() {
                    self.editor.set_buffer(rl_buf);
                }
                return (true, self.render_current_frame(false));
            }
            return (true, DECSCUSR_STEADY_BAR.to_vec());
        }
        if self.display.submitting {
            return (false, Vec::new());
        }
        if self.display.external_rl_pending {
            self.display.external_rl_pending = false;
            if rl_buf != self.editor.buffer() {
                self.editor.set_buffer(rl_buf);
            }
        }
        (false, self.render_current_frame(false))
    }

    /// Handle one decoded [`InputEvent`] through [`LineEditor`] and return a [`SessionStep`].
    pub fn handle_input_event(&mut self, ev: InputEvent) -> SessionStep {
        match ev {
            InputEvent::Paste(text) => {
                self.editor.handle_paste(&text);
                SessionStep::Redraw(self.render_current_frame(false))
            }
            InputEvent::Key { code, mods } => self.handle_key_event(code, mods),
            InputEvent::Resize { cols, .. } => {
                self.display.frame2d.term_cols = cols.max(1);
                SessionStep::Redraw(self.render_current_frame(false))
            }
            InputEvent::Mouse { .. } => SessionStep::Redraw(Vec::new()),
        }
    }

    /// Render the current 2D live editor frame wrapped in `DECSET 2026`.
    pub fn render_current_frame(&mut self, submitting: bool) -> Vec<u8> {
        let (tokens, tier) = self.theme;
        let ghost = if !submitting
            && !self.editor.is_vi_normal_like()
            && self.editor.line_count() == 1
            && self.editor.cursor().byte_pos == self.editor.buffer().len()
        {
            self.suggest_ghost(self.editor.buffer()).map(str::to_string)
        } else {
            None
        };
        let path_cmds = &self.path_cache.cmds;
        let is_known = |cmd: &str| path_cmds.contains(cmd) || BASH_BUILTINS.contains(&cmd);
        let mut out = Vec::with_capacity(256);
        let args = EditorFrameArgs {
            editor: &self.editor,
            ghost: ghost.as_deref(),
            tokens,
            tier,
            last_exit_code: self.display.last_exit_code,
            custom_prompt_prefix: self.display.custom_prefix.as_deref(),
            submitting,
            is_known_cmd: &is_known,
            extra_tail_rows: 0,
        };
        render_editor_frame(&mut self.display.frame2d, &args, &mut out);
        out
    }

    fn handle_key_event(&mut self, code: KeyCode, mods: Modifiers) -> SessionStep {
        // Insert-mode Tier 1 ghost accept: Right arrow (full) / Alt-f (next word) at EOL.
        if !self.editor.is_vi_normal_like()
            && self.editor.line_count() == 1
            && self.editor.cursor().byte_pos == self.editor.buffer().len()
        {
            if code == KeyCode::Right
                && mods == Modifiers::NONE
                && let Some(suf) = self.suggest_ghost(self.editor.buffer()).map(str::to_string)
                && self.editor.accept_ghost_full(&suf)
            {
                return SessionStep::Redraw(self.render_current_frame(false));
            }
            if code == KeyCode::Char('f')
                && mods == Modifiers::ALT
                && let Some(suf) = self.suggest_ghost(self.editor.buffer()).map(str::to_string)
                && self.editor.accept_ghost_word(&suf)
            {
                return SessionStep::Redraw(self.render_current_frame(false));
            }
        }

        let eff = self.editor.handle_key(code, mods);
        self.apply_editor_effect(eff)
    }

    fn apply_editor_effect(&mut self, eff: EditorEffect) -> SessionStep {
        match eff {
            EditorEffect::None => SessionStep::Redraw(self.render_current_frame(false)),
            EditorEffect::YankOsc52(yanked) => {
                let mut bytes = Vec::with_capacity(yanked.len().saturating_mul(2) + 256);
                append_osc52_yank(&yanked, &mut bytes);
                bytes.extend_from_slice(&self.render_current_frame(false));
                SessionStep::Redraw(bytes)
            }
            EditorEffect::Submit(cmd) => {
                let bytes = self.render_current_frame(true);
                self.display.submitting = true;
                SessionStep::Submit { bytes, cmd }
            }
            EditorEffect::OpenHistoryDrawer => self.handoff_to_readline(0x12, true, false),
            EditorEffect::HistoryPrev => self.handoff_to_readline(0x10, true, false),
            EditorEffect::HistoryNext => self.handoff_to_readline(0x0e, true, false),
            EditorEffect::RequestCompletion => self.handoff_to_readline(b'\t', true, false),
            EditorEffect::ClearScreen => self.handoff_to_readline(0x0c, true, true),
            EditorEffect::Interrupt => {
                self.editor = LineEditor::new(self.display.keymap, UndoCapacity::DEFAULT);
                self.handoff_to_readline(0x03, false, true)
            }
            EditorEffect::Eof => self.handoff_to_readline(0x04, false, true),
        }
    }

    fn handoff_to_readline(
        &mut self,
        rl_byte: u8,
        sync_buf: bool,
        reset_prompt: bool,
    ) -> SessionStep {
        let mut bytes = Vec::new();
        render_clear_transient(&mut self.display.frame2d, &mut bytes);
        if reset_prompt {
            self.display.prompt_drawn = false;
        }
        self.display.external_rl_pending = sync_buf;
        SessionStep::PassToReadline {
            bytes,
            rl_byte,
            sync_buf,
        }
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
    fn modal_vi_transitions_decscusr_and_2d_multiline_work_end_to_end() {
        let mut session = StrideSession::new();
        assert!(StrideSession::verify_bash_version("5.3.9(1)-release"));
        assert!(!StrideSession::verify_bash_version("5.0.17(1)-release"));
        session.set_layout_metrics(80, 2, None);

        // Type "echo hello world"
        for ch in "echo hello world".chars() {
            let step = session.handle_input_event(InputEvent::Key {
                code: KeyCode::Char(ch),
                mods: Modifiers::NONE,
            });
            assert!(matches!(step, SessionStep::Redraw(_)));
        }

        // Esc -> Vi Normal mode (NOR pill + DECSCUSR 2)
        let SessionStep::Redraw(nor_bytes) = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Escape,
            mods: Modifiers::NONE,
        }) else {
            panic!("expected Redraw");
        };
        let nor_s = String::from_utf8(nor_bytes).expect("utf8");
        assert!(nor_s.contains(" NOR "), "missing NOR pill: {nor_s:?}");
        assert!(nor_s.contains("\x1b[2 q"), "missing DECSCUSR 2: {nor_s:?}");

        // `b` -> `dw` deletes "world"
        for ch in ['b', 'd', 'w'] {
            let _ = session.handle_input_event(InputEvent::Key {
                code: KeyCode::Char(ch),
                mods: Modifiers::NONE,
            });
        }
        assert_eq!(session.editor.buffer(), "echo hello ");

        // `i` returns to Insert mode (DECSCUSR 6)
        let SessionStep::Redraw(ins_bytes) = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Char('i'),
            mods: Modifiers::NONE,
        }) else {
            panic!("expected Redraw");
        };
        let ins_s = String::from_utf8(ins_bytes).expect("utf8");
        assert!(ins_s.contains("\x1b[6 q"), "missing DECSCUSR 6: {ins_s:?}");
        assert!(!ins_s.contains(" NOR "));
    }

    #[test]
    fn issue_31_gaugeog_transition_emits_csi_0k_and_zero_ghost_on_submit() {
        let mut session = StrideSession::new();
        session.load_index_bytes(encode_snapshot(
            &[seed_entry(1, "git log --oneline")],
            1_700_000_999_000,
        ));
        session.locality.cwd = "/workspace".to_string();
        session.set_layout_metrics(80, 2, None);

        let SessionStep::Redraw(b1) = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Char('g'),
            mods: Modifiers::NONE,
        }) else {
            panic!("expected redraw");
        };
        let s1 = String::from_utf8(b1).expect("utf8");
        assert!(s1.contains("it log --oneline"));
        assert!(s1.contains("\x1b[K"));

        let mut last = Vec::new();
        for ch in "auge".chars() {
            if let SessionStep::Redraw(b) = session.handle_input_event(InputEvent::Key {
                code: KeyCode::Char(ch),
                mods: Modifiers::NONE,
            }) {
                last = b;
            }
        }
        let s2 = String::from_utf8(last).expect("utf8");
        assert!(s2.contains("\x1b[K"));
        assert!(!s2.contains("it log"));

        let SessionStep::Submit { bytes, cmd } = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Enter,
            mods: Modifiers::NONE,
        }) else {
            panic!("expected submit");
        };
        assert_eq!(cmd, "gauge");
        assert!(String::from_utf8(bytes).expect("utf8").contains("\x1b[K"));
    }
}
