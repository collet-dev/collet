//! Pure-safe (`#![forbid(unsafe_code)]`) Stage B/C in-process session state for `libstride.so`
//! (RFC-0004 §2.5, RFC-0006 §3.3 & §4.6, Issues #22, #29, #30 & #31).
//!
//! Drives `collet_index::editor::LineEditor`, `complete_popup::CompletionPopup`,
//! `collet_tui::KeyDecoder`, `render_2d::render_editor_frame`, and read-only caches
//! with zero forks.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::path::Path;

use collet_index::{
    BASH_BUILTINS, EditorEffect, IndexSnapshotView, KeymapMode, LineEditor, LocalityCtx,
    UndoCapacity, parse_completion_context, suggest_command,
};
use collet_term::{ColorTier, PaletteId, SemanticTokens};
use collet_tui::{DECSCUSR_STEADY_BAR, InputEvent, KeyCode, KeyDecoder, Modifiers};

use crate::caches::{IndexCache, resolve_theme};
use crate::complete_popup::{
    CompletionPopup, Tier2Query, resolve_completions, should_query_compreply,
};
use crate::path_cache::PathCache;
use crate::render_2d::{
    EditorFrameArgs, Frame2DState, append_osc52_yank, render_clear_transient, render_editor_frame,
};

/// Environment values pulled from Bash variables at prompt startup (`12` fields <= 12).
#[derive(Debug, Clone, Default)]
pub struct BashPromptEnv {
    pub pwd: String,
    pub home: String,
    pub path: String,
    pub index_path: String,
    pub specs_dir: String,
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
    /// Hand off control byte (`Ctrl-R`, `Ctrl-P`/`Ctrl-N`, `Ctrl-C`, `Ctrl-D`, `Ctrl-L`).
    PassToReadline {
        bytes: Vec<u8>,
        rl_byte: u8,
        sync_buf: bool,
    },
    /// No Tier 2 static/user spec matched; lazily query Bash `programmable_completions` and
    /// feed the result into [`StrideSession::complete_with_compreply`].
    QueryCompreply {
        cmd: String,
        text: String,
        start: usize,
        end: usize,
    },
}

#[derive(Debug, Default)]
struct HostPaths {
    home_dir: String,
    specs_dir: String,
}

/// 2D display & Readline synchronization flags (`9` fields <= 12).
#[derive(Debug, Default)]
struct DisplayState {
    frame2d: Frame2DState,
    custom_prefix: Option<String>,
    keymap: KeymapMode,
    prompt_drawn: bool,
    submitting: bool,
    external_rl_pending: bool,
    last_exit_code: i32,
    pending_clear_below: bool,
    paths: HostPaths,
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

/// In-process read-only Stage B/C session (`10` fields <= 12).
#[derive(Debug)]
pub struct StrideSession {
    pub attached: bool,
    pub bash_version: String,
    pub editor: LineEditor,
    pub locality: LocalityCtx,
    index: IndexCache,
    pub(crate) path_cache: PathCache,
    theme: (SemanticTokens, ColorTier),
    display: DisplayState,
    pub input: InputPipeline,
    pub popup: CompletionPopup,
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
            popup: CompletionPopup::default(),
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
    ///
    /// Returns `true` when the aborted line left transient rows painted below the cursor (a
    /// completion popup, the Vi status strip, or lower rows of a multiline buffer): `SIGINT`
    /// (`Ctrl-C`) aborts the line inside Readline and never reaches a key handler, so the
    /// caller must erase below the cursor before the new prompt is drawn.
    #[must_use]
    pub fn on_prompt_start(&mut self, env: &BashPromptEnv) -> bool {
        let stale_rows = !self.display.submitting
            && (self.popup.active || self.display.frame2d.prev_total_rows > 1);
        self.locality.cwd.clone_from(&env.pwd);
        self.locality.grove_id.clone_from(&env.grove_id);
        self.display.paths.home_dir.clone_from(&env.home);
        self.display.paths.specs_dir.clone_from(&env.specs_dir);
        self.theme = resolve_theme(env);
        self.display.keymap = env.keymap;
        self.display.frame2d.reset();
        self.display.frame2d.term_cols = env.cols.max(1);
        self.display.prompt_drawn = false;
        self.display.submitting = false;
        self.display.external_rl_pending = false;
        self.display.pending_clear_below = false;
        self.editor = LineEditor::new(env.keymap, UndoCapacity::DEFAULT);
        self.input.clear();
        self.popup.close();
        self.path_cache.refresh(&env.path);
        if !env.index_path.is_empty() {
            self.index.reload_if_changed(Path::new(&env.index_path));
        }
        stale_rows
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

    /// Pure Tier 1 ghost-text suffix lookup (0 syscalls): the best history match, else the
    /// cached `$PATH` / builtin command completing a never-run command word (ADR-0004).
    #[must_use]
    pub fn suggest_ghost<'a>(&'a self, buf: &str) -> Option<&'a str> {
        if buf.is_empty() {
            return None;
        }
        IndexSnapshotView::parse(&self.index.bytes)
            .and_then(|view| view.suggest(buf, &self.locality))
            .or_else(|| suggest_command(buf, &self.path_cache.cmds))
    }

    /// Instant in-memory command check (`0` syscalls).
    #[must_use]
    pub fn is_known_cmd(&self, cmd: &str) -> bool {
        self.path_cache.contains(cmd) || BASH_BUILTINS.contains(&cmd)
    }

    /// Decide how `stride_redisplay_hook` should interact with Readline's `orig_redisplay`.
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

    /// Handle one decoded [`InputEvent`] through [`CompletionPopup`] / [`LineEditor`].
    pub fn handle_input_event(&mut self, ev: InputEvent) -> SessionStep {
        match ev {
            InputEvent::Paste(text) => {
                if self.popup.active {
                    self.popup.close();
                    self.display.pending_clear_below = true;
                }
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

    /// Finish a `Tab` completion request with optional lazy Bash `COMPREPLY` candidates.
    pub fn complete_with_compreply(&mut self, compreply: &[String]) -> SessionStep {
        let query = Tier2Query {
            line: self.editor.buffer(),
            cursor_byte: self.editor.cursor().byte_pos,
            cwd: Path::new(&self.locality.cwd),
            home_dir: &self.display.paths.home_dir,
            specs_dir: Path::new(&self.display.paths.specs_dir),
            path: &self.path_cache,
            index: &self.index.bytes,
        };
        let (ctx, items) = resolve_completions(&query, compreply);
        if items.is_empty() {
            if self.popup.active {
                self.popup.close();
                self.display.pending_clear_below = true;
                return SessionStep::Redraw(self.render_current_frame(false));
            }
            return SessionStep::Redraw(Vec::new());
        }
        if items.len() == 1
            && let Some(only) = items.first()
        {
            replace_editor_token(
                &mut self.editor,
                ctx.token_start,
                ctx.token_end,
                &only.insert,
            );
            if self.popup.active {
                self.popup.close();
                self.display.pending_clear_below = true;
            }
            return SessionStep::Redraw(self.render_current_frame(false));
        }
        self.popup.ctx = ctx;
        self.popup.items = items;
        self.popup.selected = 0;
        self.popup.active = true;
        SessionStep::Redraw(self.render_current_frame(false))
    }

    /// Render the current 2D live editor frame (plus optional `R1a` completion popup card).
    pub fn render_current_frame(&mut self, submitting: bool) -> Vec<u8> {
        let (tokens, tier) = self.theme;
        let ghost = if !submitting
            && !self.popup.active
            && !self.editor.is_vi_normal_like()
            && self.editor.line_count() == 1
            && self.editor.cursor().byte_pos == self.editor.buffer().len()
        {
            self.suggest_ghost(self.editor.buffer()).map(str::to_string)
        } else {
            None
        };
        let popup_card = if !submitting && self.popup.active && !self.popup.items.is_empty() {
            let card = self
                .popup
                .build_card(self.display.frame2d.term_cols, &tokens);
            self.popup.card_rows = usize::from(card.rows());
            Some(card)
        } else {
            None
        };
        let clear_below = submitting || self.display.pending_clear_below;
        self.display.pending_clear_below = false;

        let path_cache = &self.path_cache;
        let is_known = |cmd: &str| path_cache.contains(cmd) || BASH_BUILTINS.contains(&cmd);
        let mut out = Vec::with_capacity(512);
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
            clear_below,
            popup_card: popup_card.as_ref(),
        };
        render_editor_frame(&mut self.display.frame2d, &args, &mut out);
        out
    }

    fn handle_key_event(&mut self, code: KeyCode, mods: Modifiers) -> SessionStep {
        if self.popup.active {
            return self.handle_popup_key(code, mods);
        }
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

    fn handle_popup_key(&mut self, code: KeyCode, mods: Modifiers) -> SessionStep {
        match (code, mods.ctrl) {
            (KeyCode::Tab | KeyCode::Down, false) | (KeyCode::Char('n'), true) => {
                self.popup.select_next();
                SessionStep::Redraw(self.render_current_frame(false))
            }
            (KeyCode::BackTab | KeyCode::Up, false) | (KeyCode::Char('p'), true) => {
                self.popup.select_prev();
                SessionStep::Redraw(self.render_current_frame(false))
            }
            (KeyCode::Enter, false) => {
                if let Some(item) = self.popup.current_item().cloned() {
                    let start = self.popup.ctx.token_start;
                    let end = self.popup.ctx.token_end;
                    replace_editor_token(&mut self.editor, start, end, &item.insert);
                }
                self.popup.close();
                self.display.pending_clear_below = true;
                SessionStep::Redraw(self.render_current_frame(false))
            }
            (KeyCode::Escape, false) | (KeyCode::Char('g' | 'c'), true) => {
                self.popup.close();
                self.display.pending_clear_below = true;
                SessionStep::Redraw(self.render_current_frame(false))
            }
            (KeyCode::Char(c), false) if !mods.alt && !c.is_control() => {
                let _ = self.editor.handle_key(code, mods);
                self.complete_with_compreply(&[])
            }
            (KeyCode::Backspace, false) => {
                let _ = self.editor.handle_key(code, mods);
                self.complete_with_compreply(&[])
            }
            _ => {
                self.popup.close();
                self.display.pending_clear_below = true;
                let eff = self.editor.handle_key(code, mods);
                self.apply_editor_effect(eff)
            }
        }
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
                self.popup.close();
                let bytes = self.render_current_frame(true);
                self.display.submitting = true;
                SessionStep::Submit { bytes, cmd }
            }
            EditorEffect::RequestCompletion => {
                let ctx =
                    parse_completion_context(self.editor.buffer(), self.editor.cursor().byte_pos);
                if should_query_compreply(&ctx, Path::new(&self.display.paths.specs_dir)) {
                    SessionStep::QueryCompreply {
                        cmd: ctx.cmd_name,
                        text: ctx.prefix,
                        start: ctx.token_start,
                        end: ctx.token_end,
                    }
                } else {
                    self.complete_with_compreply(&[])
                }
            }
            EditorEffect::OpenHistoryDrawer => self.handoff_to_readline(0x12, true, false),
            EditorEffect::HistoryPrev => self.handoff_to_readline(0x10, true, false),
            EditorEffect::HistoryNext => self.handoff_to_readline(0x0e, true, false),
            EditorEffect::ClearScreen => self.handoff_to_readline(0x0c, true, true),
            EditorEffect::Interrupt => {
                self.popup.close();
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
        if self.popup.active {
            self.popup.close();
            bytes.extend_from_slice(b"\x1b[J");
        }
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

fn replace_editor_token(editor: &mut LineEditor, start: usize, end: usize, insert: &str) {
    let cur_buf = editor.buffer().to_string();
    let s = start.min(cur_buf.len());
    let e = end.clamp(s, cur_buf.len());
    let head = cur_buf.get(..s).unwrap_or("");
    let tail = cur_buf.get(e..).unwrap_or("");
    let mut next = String::with_capacity(
        head.len()
            .saturating_add(insert.len())
            .saturating_add(tail.len()),
    );
    next.push_str(head);
    next.push_str(insert);
    next.push_str(tail);
    editor.set_buffer(&next);
    for _ in 0..tail.chars().count() {
        let _ = editor.handle_key(KeyCode::Left, Modifiers::NONE);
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

        for ch in "echo hello world".chars() {
            let step = session.handle_input_event(InputEvent::Key {
                code: KeyCode::Char(ch),
                mods: Modifiers::NONE,
            });
            assert!(matches!(step, SessionStep::Redraw(_)));
        }
        let SessionStep::Redraw(nor_bytes) = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Escape,
            mods: Modifiers::NONE,
        }) else {
            panic!("expected Redraw");
        };
        let nor_s = String::from_utf8(nor_bytes).expect("utf8");
        assert!(nor_s.contains(" NOR "));
        assert!(nor_s.contains("\x1b[2 q"));

        for ch in ['b', 'd', 'w'] {
            let _ = session.handle_input_event(InputEvent::Key {
                code: KeyCode::Char(ch),
                mods: Modifiers::NONE,
            });
        }
        assert_eq!(session.editor.buffer(), "echo hello ");

        let SessionStep::Redraw(ins_bytes) = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Char('i'),
            mods: Modifiers::NONE,
        }) else {
            panic!("expected Redraw");
        };
        let ins_s = String::from_utf8(ins_bytes).expect("utf8");
        assert!(ins_s.contains("\x1b[6 q"));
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
        assert!(
            String::from_utf8(b1)
                .expect("utf8")
                .contains("it log --oneline")
        );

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
    }

    #[test]
    fn ghost_proposes_never_run_path_command_and_history_outranks_it() {
        let mut session = StrideSession::new();
        session.path_cache.cmds = vec!["gauge".to_string(), "gawk".to_string()];
        session.locality.cwd = "/workspace".to_string();
        session.set_layout_metrics(80, 2, None);

        // No history at all: `gau` proposes the `$PATH` executable `gauge` in faint italic.
        let mut last = Vec::new();
        for ch in "gau".chars() {
            if let SessionStep::Redraw(b) = session.handle_input_event(InputEvent::Key {
                code: KeyCode::Char(ch),
                mods: Modifiers::NONE,
            }) {
                last = b;
            }
        }
        let frame = String::from_utf8(last).expect("utf8");
        let ghost_at = frame.rfind("mge\x1b[0m").expect("ghost `ge` painted");
        let sgr_at = frame.get(..ghost_at).and_then(|head| head.rfind("\x1b["));
        let sgr = sgr_at.and_then(|at| frame.get(at..ghost_at)).unwrap_or("");
        assert!(
            sgr.starts_with("\x1b[3;"),
            "ghost must be italic: {frame:?}"
        );
        assert!(
            frame.contains("mgau\x1b[0m"),
            "typed word stays intact: {frame:?}"
        );

        // `Right` accepts it; a finished command name grows no further tail.
        let _ = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Right,
            mods: Modifiers::NONE,
        });
        assert_eq!(session.editor.buffer(), "gauge");
        assert_eq!(session.suggest_ghost("gauge"), None);
        assert_eq!(session.suggest_ghost("gauge "), None);
        assert!(session.is_known_cmd("gauge") && !session.is_known_cmd("gau"));

        // A history match always outranks a bare `$PATH` command; others still fall back.
        session.load_index_bytes(encode_snapshot(
            &[seed_entry(1, "gawk -f run.awk")],
            1_700_000_999_000,
        ));
        assert_eq!(session.suggest_ghost("ga"), Some("wk -f run.awk"));
        assert_eq!(session.suggest_ghost("gau"), Some("ge"));
    }

    #[test]
    fn tab_inserts_a_unique_prefix_match_and_lists_fuzzy_ones_only_as_a_fallback() {
        let tab = || InputEvent::Key {
            code: KeyCode::Tab,
            mods: Modifiers::NONE,
        };
        let mut session = StrideSession::new();
        session.set_layout_metrics(100, 2, None);
        session.path_cache.cmds = ["gauge", "gnusha1sum", "gtk-launch"]
            .map(String::from)
            .to_vec();

        // `gnusha1sum` and `gtk-launch` contain `g`, `a`, `u` in order, but only `gauge`
        // starts with `gau`: it is inserted directly and no list opens.
        session.editor.set_buffer("gau");
        let _ = session.handle_input_event(tab());
        assert!(!session.popup.active);
        assert_eq!(session.editor.buffer(), "gauge");

        session.editor.set_buffer("gt");
        let _ = session.handle_input_event(tab());
        assert!(!session.popup.active);
        assert_eq!(session.editor.buffer(), "gtk-launch");

        // Nothing starts with `gsm`: the fuzzy match is offered instead of nothing.
        session.editor.set_buffer("gsm");
        let _ = session.handle_input_event(tab());
        assert_eq!(session.editor.buffer(), "gnusha1sum");

        session.editor.set_buffer("g");
        let _ = session.handle_input_event(tab());
        assert!(session.popup.active);
        assert_eq!(session.popup.items.len(), 3);
    }

    #[test]
    fn aliases_and_functions_are_known_proposed_and_listed_ahead_of_path() {
        use crate::path_cache::PathDir;

        let mut session = StrideSession::new();
        session.set_layout_metrics(120, 2, None);
        session.path_cache.dirs = vec![PathDir::listing("/usr/bin", &["zq-gs", "zq-gsettings"])];
        assert!(!session.is_known_cmd("zq-gst"));
        assert_eq!(session.suggest_ghost("zq-mk"), None);

        // What Bash reports at a prompt: aliases, then functions.
        let names = |list: &[&str]| list.iter().map(ToString::to_string).collect::<Vec<_>>();
        session
            .path_cache
            .set_shell_names([names(&["zq-gs", "zq-gst"]), names(&["zq-mkcd"])]);
        assert!(session.is_known_cmd("zq-gst") && session.is_known_cmd("zq-mkcd"));
        assert!(session.is_known_cmd("zq-gsettings"));
        assert_eq!(session.suggest_ghost("zq-mk"), Some("cd"));

        // `zq-gs` is an alias and a file on `$PATH`: Bash runs the alias, so that is shown.
        session.editor.set_buffer("zq-");
        let _ = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Tab,
            mods: Modifiers::NONE,
        });
        let mut listed: Vec<String> = session
            .popup
            .items
            .iter()
            .map(|i| format!("{} {}", i.display, i.desc.trim_end()))
            .collect();
        listed.sort_unstable();
        assert_eq!(
            listed,
            [
                "zq-gs alias",
                "zq-gsettings /usr/bin",
                "zq-gst alias",
                "zq-mkcd function"
            ]
        );

        // An alias removed with `unalias` is unknown again at the next prompt.
        session
            .path_cache
            .set_shell_names([names(&["zq-gs"]), names(&["zq-mkcd"])]);
        assert!(!session.is_known_cmd("zq-gst"));
    }

    #[test]
    fn command_list_says_where_each_command_lives_and_whether_it_was_run() {
        use crate::bash_abi::realtime_ms;
        use crate::path_cache::PathDir;

        let tab = || InputEvent::Key {
            code: KeyCode::Tab,
            mods: Modifiers::NONE,
        };
        let descs = |session: &StrideSession| -> Vec<String> {
            let items = session.popup.items.iter();
            items.map(|i| format!("{} {}", i.display, i.desc)).collect()
        };
        let mut session = StrideSession::new();
        session.set_layout_metrics(120, 2, None);
        session.display.paths.home_dir = "/home/zq".to_string();
        // `zq-gauge` is in two directories: the first on `$PATH` is the one Bash runs.
        session.path_cache.dirs = vec![
            PathDir::listing("/home/zq/.local/bin", &["zq-gauge"]),
            PathDir::listing("/home/zqx/bin", &["zq-gate"]),
            PathDir::listing("/usr/bin", &["zq-gauge", "zq-gawk"]),
        ];
        session.path_cache.cmds = ["zq-gate", "zq-gauge", "zq-gawk"]
            .map(String::from)
            .to_vec();

        // No history snapshot loaded: the place is known, the history column stays empty.
        session.editor.set_buffer("zq-ga");
        let _ = session.handle_input_event(tab());
        assert_eq!(
            descs(&session),
            [
                "zq-gate /home/zqx/bin\t",
                "zq-gawk /usr/bin\t",
                "zq-gauge ~/.local/bin\t"
            ]
        );

        // With a (complete) snapshot: run counts and age, or "not run yet".
        let mut gawk = seed_entry(1, "zq-gawk -f x.awk");
        gawk.last_seen_unix_ms = realtime_ms().saturating_sub(21 * 86_400_000);
        let mut gate = seed_entry(2, "sudo zq-gate");
        gate.exec_count = 1;
        gate.last_seen_unix_ms = realtime_ms().saturating_sub(5 * 60_000);
        let mentions = seed_entry(3, "echo zq-gauge");
        session
            .index
            .load_bytes(encode_snapshot(&[mentions, gate, gawk], 1_700_000_000_000));
        session.popup.close();
        session.editor.set_buffer("zq-ga");
        let SessionStep::Redraw(frame) = session.handle_input_event(tab()) else {
            panic!("expected popup redraw");
        };
        assert_eq!(
            descs(&session),
            [
                "zq-gate /home/zqx/bin\tran once, 5 min ago",
                "zq-gawk /usr/bin\tran 3 times, 3 weeks ago",
                "zq-gauge ~/.local/bin\tnot run yet"
            ]
        );
        let frame = String::from_utf8(frame).expect("utf8");
        assert!(frame.contains("commands"), "{frame:?}");
        assert!(frame.contains("matching zq-ga"), "{frame:?}");
        assert!(frame.contains("not run yet"), "{frame:?}");
        assert!(!frame.contains(" ms"), "no timing hint: {frame:?}");
    }

    #[test]
    fn tab_popup_opens_cycles_accepts_and_dismisses_cleanly() {
        let mut session = StrideSession::new();
        session.set_layout_metrics(100, 2, None);
        session.editor.set_buffer("cargo --");

        let SessionStep::Redraw(open_bytes) = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Tab,
            mods: Modifiers::NONE,
        }) else {
            panic!("expected popup redraw");
        };
        assert!(session.popup.active);
        let open_s = String::from_utf8(open_bytes).expect("utf8");
        assert!(open_s.contains("completions"));
        assert!(open_s.contains("╭─ "));

        let first = session.popup.current_item().expect("first").insert.clone();
        let _ = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Tab,
            mods: Modifiers::NONE,
        });
        let second = session.popup.current_item().expect("second").insert.clone();
        assert_ne!(first, second);

        let SessionStep::Redraw(acc_bytes) = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Enter,
            mods: Modifiers::NONE,
        }) else {
            panic!("expected accept redraw");
        };
        assert!(!session.popup.active);
        assert_eq!(session.editor.buffer(), format!("cargo {second}"));
        assert!(
            String::from_utf8(acc_bytes)
                .expect("utf8")
                .contains("\x1b[J")
        );

        // `Ctrl-C` is a `SIGINT`: Readline aborts the line and the popup never sees a key.
        // The next prompt start must report the stale card exactly once so it gets erased.
        session.editor.set_buffer("cargo ");
        let _ = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Tab,
            mods: Modifiers::NONE,
        });
        assert!(session.popup.active);
        let env = BashPromptEnv {
            cols: 100,
            ..BashPromptEnv::default()
        };
        assert!(
            session.on_prompt_start(&env),
            "stale popup must be reported"
        );
        assert!(!session.popup.active);
        assert!(
            !session.on_prompt_start(&env),
            "a clean prompt erases nothing"
        );

        // The Vi status strip is left behind the same way; a submitted line is not stale.
        session.editor.set_buffer("abc");
        let _ = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Escape,
            mods: Modifiers::NONE,
        });
        assert!(session.on_prompt_start(&env), "stale strip is reported");
        session.editor.set_buffer("echo a\necho b");
        let step = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Enter,
            mods: Modifiers::NONE,
        });
        assert!(matches!(step, SessionStep::Submit { .. }));
        assert!(!session.on_prompt_start(&env), "submitted rows are output");

        session.editor.set_buffer("cargo ");
        let _ = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Tab,
            mods: Modifiers::NONE,
        });
        assert!(session.popup.active);
        let SessionStep::Redraw(esc_bytes) = session.handle_input_event(InputEvent::Key {
            code: KeyCode::Escape,
            mods: Modifiers::NONE,
        }) else {
            panic!("expected dismiss redraw");
        };
        assert!(!session.popup.active);
        assert!(!session.editor.is_vi_normal_like());
        assert_eq!(session.editor.buffer(), "cargo ");
        assert!(
            String::from_utf8(esc_bytes)
                .expect("utf8")
                .contains("\x1b[J")
        );
    }
}
