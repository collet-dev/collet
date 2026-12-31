//! Pure interactive pager & diff reviewer state reducer (`SeamState`, `SeamEvent`,
//! `SeamAction`) implementing RFC-0003 §7.3 keybindings.
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use std::collections::BTreeSet;

use collet_schema::ColletLocV1;
use collet_tui::{
    ColSpan, DockLayout, DockSide, InputEvent, KeyPress, LineField, Reducer, resolve_split_dock,
};

use crate::hex_render::{hex_decode_dock_rows, hex_ruler_rows};
use crate::model::FileDiff;
use crate::reducer_keys::handle_input;
use crate::render_sidebar::{
    SIDEBAR_DOCK_COLS, SIDEBAR_MIN_COLS, SIDEBAR_WIDE_DOCK_COLS, SIDEBAR_WIDE_MIN_COLS,
};
use crate::selection::{ScreenSelection, SelectionState, format_copied_toast};
use crate::virtual_index::{
    BlockKind, DocumentKind, MIN_SPLIT_COLS, ViewMode, VirtualDocIndex, clamp_viewport_scroll,
};

/// Active keyboard focus target.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FocusPane {
    #[default]
    Diff,
    Sidebar,
}

/// Output encoding for `seam --locate[=text|nul]` (RFC-0010 §6.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LocateFormat {
    #[default]
    Text,
    Nul,
}

/// Initial UI configuration flags supplied by `bins/seam`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SeamUiConfig {
    pub initial_mode: ViewMode,
    pub hide_sidebar: bool,
    pub pick_hunk: bool,
    pub locate: Option<LocateFormat>,
}

/// Navigation coordinates & viewport geometry (`7` fields <= 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NavState {
    pub scroll_top: u32,
    pub h_scroll: u16,
    pub active_hunk: usize,
    pub sidebar_cursor: usize,
    pub viewport_cols: u16,
    pub viewport_rows: u16,
    pub pending_prefix: Option<KeyPress>,
}

impl Default for NavState {
    fn default() -> Self {
        Self {
            scroll_top: 0,
            h_scroll: 0,
            active_hunk: 0,
            sidebar_cursor: 0,
            viewport_cols: 120,
            viewport_rows: 30,
            pending_prefix: None,
        }
    }
}

/// Interactive view toggles (`8` fields <= 12).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UiFlags {
    pub view_mode: ViewMode,
    pub show_sidebar: bool,
    pub sidebar_explicit: bool,
    pub focus_pane: FocusPane,
    pub wrap_lines: bool,
    pub show_help: bool,
    pub pick_hunk: bool,
    pub locate: Option<LocateFormat>,
}

/// Incremental search state (`6` fields <= 12).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchState {
    pub active: bool,
    pub editing: bool,
    pub backward: bool,
    pub field: LineField,
    pub hits: Vec<u32>,
    pub hit_cursor: usize,
}

impl SearchState {
    /// Current search query slice.
    #[must_use]
    pub fn query(&self) -> &str {
        self.field.text()
    }
}

/// Non-blocking streaming `stdin` progress flags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StreamStatus {
    pub in_progress: bool,
    pub truncated: bool,
}

/// Complete pure interactive state for `seam` (`9` fields <= 12).
#[derive(Debug, Clone)]
pub struct SeamState {
    pub doc: DocumentKind,
    pub vidx: VirtualDocIndex,
    pub nav: NavState,
    pub ui: UiFlags,
    pub search: SearchState,
    pub stream: StreamStatus,
    pub toast: Option<String>,
    pub marked_hunks: BTreeSet<usize>,
    pub selection: SelectionState,
}

impl SeamState {
    /// Construct initial pager state for `doc` and `cfg`.
    #[must_use]
    pub fn new(doc: DocumentKind, cfg: SeamUiConfig, streaming: bool) -> Self {
        let vidx = VirtualDocIndex::build(&doc);
        let has_diff = matches!(doc, DocumentKind::Diff(_));
        Self {
            doc,
            vidx,
            nav: NavState::default(),
            ui: UiFlags {
                view_mode: cfg.initial_mode,
                show_sidebar: has_diff && !cfg.hide_sidebar,
                sidebar_explicit: cfg.hide_sidebar,
                focus_pane: FocusPane::Diff,
                wrap_lines: false,
                show_help: false,
                pick_hunk: cfg.pick_hunk,
                locate: cfg.locate,
            },
            search: SearchState::default(),
            stream: StreamStatus {
                in_progress: streaming,
                truncated: false,
            },
            toast: None,
            marked_hunks: BTreeSet::new(),
            selection: SelectionState::default(),
        }
    }

    /// Resolve the `SplitDock` Left File Rail geometry for `cols` (`34` cols at `>= 160c`, `28` at `88..=159c`).
    #[must_use]
    pub const fn sidebar_dock_for(&self, cols: u16) -> DockLayout {
        if !matches!(self.doc, DocumentKind::Diff(_)) || !self.ui.show_sidebar {
            return DockLayout::Collapsed {
                primary: ColSpan::new(0, cols),
            };
        }
        let dock_cols = if cols >= SIDEBAR_WIDE_MIN_COLS {
            SIDEBAR_WIDE_DOCK_COLS
        } else {
            SIDEBAR_DOCK_COLS
        };
        resolve_split_dock(cols, SIDEBAR_MIN_COLS, dock_cols, DockSide::Left)
    }

    /// Whether the Changed Files sidebar is currently visible for the current terminal width.
    #[must_use]
    pub const fn sidebar_visible(&self) -> bool {
        matches!(
            self.sidebar_dock_for(self.nav.viewport_cols),
            DockLayout::Split { .. }
        )
    }

    /// Width of the Changed Files sidebar in columns (`0` when hidden).
    #[must_use]
    pub const fn sidebar_cols(&self) -> u16 {
        match self.sidebar_dock_for(self.nav.viewport_cols) {
            DockLayout::Split { dock, .. } => dock.len,
            DockLayout::Collapsed { .. } => 0,
        }
    }

    /// Diff pane width in columns after subtracting sidebar + separator.
    #[must_use]
    pub const fn diff_pane_cols(&self) -> u16 {
        match self.sidebar_dock_for(self.nav.viewport_cols) {
            DockLayout::Split { primary, .. } | DockLayout::Collapsed { primary } => primary.len,
        }
    }

    /// Effective projection mode for `cols`, accounting for `< 80`-column Unified fallback.
    #[must_use]
    pub const fn effective_mode_for(&self, cols: u16) -> ViewMode {
        if !matches!(self.doc, DocumentKind::Diff(_)) {
            return ViewMode::Unified;
        }
        let pane_cols = match self.sidebar_dock_for(cols) {
            DockLayout::Split { primary, .. } | DockLayout::Collapsed { primary } => primary.len,
        };
        match self.ui.view_mode {
            ViewMode::Split if pane_cols >= MIN_SPLIT_COLS => ViewMode::Split,
            _ => ViewMode::Unified,
        }
    }

    /// Effective projection mode accounting for `< 80`-column auto-responsive Unified fallback.
    #[must_use]
    pub const fn effective_mode(&self) -> ViewMode {
        self.effective_mode_for(self.nav.viewport_cols)
    }

    /// Visible body row height (excluding Row 0 masthead, Row 1 hairline, rulers/docks, and footer).
    #[must_use]
    pub const fn body_rows(&self) -> u32 {
        let base = self.nav.viewport_rows.saturating_sub(3);
        let extra = match self.doc {
            DocumentKind::Hex(_) => hex_ruler_rows(self.nav.viewport_rows)
                .saturating_add(hex_decode_dock_rows(self.nav.viewport_rows)),
            _ => 0,
        };
        let r = base.saturating_sub(extra);
        if r < 1 { 1 } else { r as u32 }
    }

    pub(crate) fn clamp_scroll(&mut self) {
        let mode = self.effective_mode();
        let total = self.vidx.total_rows(mode);
        let max_scroll = match self.doc {
            DocumentKind::Locations(_) | DocumentKind::JsonStream(_) => total.saturating_sub(1),
            _ => total.saturating_sub(self.body_rows()),
        };
        if self.nav.scroll_top > max_scroll {
            self.nav.scroll_top = max_scroll;
        }
    }

    pub(crate) fn scroll_by(&mut self, delta: i32) {
        let next = if delta >= 0 {
            self.nav.scroll_top.saturating_add(delta as u32)
        } else {
            self.nav.scroll_top.saturating_sub(delta.unsigned_abs())
        };
        self.nav.scroll_top = next;
        self.clamp_scroll();
        self.sync_active_hunk_from_scroll();
    }

    pub(crate) fn sync_active_hunk_from_scroll(&mut self) {
        if self.vidx.hunk_table.is_empty() {
            return;
        }
        let mode = self.effective_mode();
        let top = self.nav.scroll_top;
        let mut best = 0usize;
        for (idx, _) in self.vidx.hunk_table.iter().enumerate() {
            if let Some(h_top) = self.vidx.hunk_top_row(mode, idx)
                && h_top <= top.saturating_add(2)
            {
                best = idx;
            }
        }
        self.nav.active_hunk = best;
        if let Some(entry) = self.vidx.hunk_table.get(best) {
            self.nav.sidebar_cursor = entry.file_idx as usize;
        }
    }

    pub(crate) fn jump_to_hunk(&mut self, pos: usize) {
        let mode = self.effective_mode();
        let total = self.vidx.total_rows(mode);
        let h = self.body_rows();
        if let Some(row) = self.vidx.hunk_top_row(mode, pos) {
            self.nav.active_hunk = pos;
            self.nav.scroll_top = clamp_viewport_scroll(total, h, row, row);
            if let Some(entry) = self.vidx.hunk_table.get(pos) {
                self.nav.sidebar_cursor = entry.file_idx as usize;
            }
        }
    }

    pub(crate) fn jump_to_file(&mut self, file_idx: usize) {
        let mode = self.effective_mode();
        if let Some(row) = self.vidx.file_top_row(mode, file_idx) {
            self.nav.sidebar_cursor = file_idx;
            self.nav.scroll_top = row;
            self.clamp_scroll();
            self.sync_active_hunk_from_scroll();
        }
    }

    pub(crate) fn step_file(&mut self, forward: bool) {
        if let DocumentKind::Locations(ref loc) = self.doc {
            if let Some(row) = loc.step_file_row(self.nav.scroll_top as usize, forward) {
                self.nav.scroll_top = row;
                self.clamp_scroll();
            }
            return;
        }
        let count = self.vidx.file_start_blocks.len();
        if count == 0 {
            return;
        }
        let next = if forward {
            self.nav.sidebar_cursor.saturating_add(1) % count
        } else if self.nav.sidebar_cursor == 0 {
            count.saturating_sub(1)
        } else {
            self.nav.sidebar_cursor.saturating_sub(1)
        };
        self.jump_to_file(next);
    }

    pub(crate) fn toggle_gap_near_cursor(&mut self) {
        let mode = self.effective_mode();
        let start = self.nav.scroll_top;
        let end = start.saturating_add(self.body_rows());
        for (b_idx, blk) in self.vidx.blocks.iter().enumerate() {
            let b_top = blk.cum_top(mode);
            if b_top >= start && b_top < end && matches!(blk.kind, BlockKind::CollapsedGap { .. }) {
                self.vidx.toggle_fold(b_idx);
                self.clamp_scroll();
                return;
            }
        }
    }

    pub(crate) fn active_file_and_hunk(&self) -> Option<(&FileDiff, Option<&crate::model::Hunk>)> {
        let DocumentKind::Diff(ref d) = self.doc else {
            return None;
        };
        if let Some(entry) = self.vidx.hunk_table.get(self.nav.active_hunk)
            && let Some(file) = d.files.get(entry.file_idx as usize)
        {
            return Some((file, file.hunks().get(entry.hunk_idx as usize)));
        }
        let file = d.files.get(self.nav.sidebar_cursor)?;
        Some((file, file.hunks().first()))
    }
}

/// Inbound reducer events.
#[derive(Debug, Clone)]
pub enum SeamEvent {
    Input(InputEvent),
    ReplaceDoc(Box<DocumentKind>),
    SetDiffLabel(String),
    AppendFiles(Vec<FileDiff>),
    AppendPlainLines(Vec<Vec<u8>>),
    AppendLocations(Vec<ColletLocV1>),
    StreamFinished { truncated: bool },
    SelectionCopied { lines: usize, chars: usize },
}

/// Outbound synchronous edge actions executed by `bins/seam`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeamAction {
    Quit,
    YankOsc52(String),
    CopyScreenSelection(ScreenSelection),
    PickHunkStdout(String),
    LocateStdout(String),
}

/// Zero-I/O pure reducer for `seam`.
pub struct SeamReducer;

impl Reducer for SeamReducer {
    type State = SeamState;
    type Event = SeamEvent;
    type Action = SeamAction;

    fn reduce(mut state: Self::State, event: Self::Event) -> (Self::State, Vec<Self::Action>) {
        let mut actions = Vec::new();
        match event {
            SeamEvent::ReplaceDoc(next_doc) => {
                let is_diff = matches!(*next_doc, DocumentKind::Diff(_));
                state.doc = *next_doc;
                state.vidx = VirtualDocIndex::build(&state.doc);
                if !state.ui.sidebar_explicit {
                    state.ui.show_sidebar = is_diff;
                }
                state.clamp_scroll();
            }
            SeamEvent::SetDiffLabel(label) => {
                if let DocumentKind::Diff(ref mut d) = state.doc {
                    d.source_label = label;
                }
            }
            SeamEvent::AppendFiles(more) => {
                if let DocumentKind::Diff(ref mut d) = state.doc
                    && !more.is_empty()
                {
                    d.push_files(more);
                    state.vidx = VirtualDocIndex::build(&state.doc);
                    state.clamp_scroll();
                }
            }
            SeamEvent::AppendPlainLines(more) => {
                if let DocumentKind::PlainText(ref mut p) = state.doc
                    && !more.is_empty()
                {
                    p.push_lines(more);
                    state.vidx = VirtualDocIndex::build(&state.doc);
                    state.clamp_scroll();
                }
            }
            SeamEvent::AppendLocations(more) => {
                if let DocumentKind::Locations(ref mut l) = state.doc
                    && !more.is_empty()
                {
                    l.push_items(more);
                    state.vidx = VirtualDocIndex::build(&state.doc);
                    state.clamp_scroll();
                }
            }
            SeamEvent::StreamFinished { truncated } => {
                state.stream.in_progress = false;
                state.stream.truncated = truncated;
            }
            SeamEvent::SelectionCopied { lines, chars } => {
                state.toast = Some(format_copied_toast(lines, chars));
            }
            SeamEvent::Input(ev) => handle_input(&mut state, ev, &mut actions),
        }
        (state, actions)
    }
}

#[cfg(test)]
mod tests {
    use collet_tui::{KeyCode, Modifiers};

    use super::*;
    use crate::patch::parse_unified_patch;
    use crate::virtual_index::{DiffDocument, ViewMode};

    #[test]
    fn multi_hunk_space_marking_emits_selected_hunks_as_clean_patch() {
        let patch = concat!(
            "diff --git a/a.rs b/a.rs\n",
            "--- a/a.rs\n",
            "+++ b/a.rs\n",
            "@@ -1,2 +1,2 @@\n",
            "-let a = 1;\n",
            "+let a = 2;\n",
            " fn keep1() {}\n",
            "@@ -20,2 +20,2 @@\n",
            "-let b = 1;\n",
            "+let b = 2;\n",
            " fn keep2() {}\n",
        );
        let files = parse_unified_patch(patch.as_bytes());
        let doc = DocumentKind::Diff(DiffDocument::new("test", files));
        let state = SeamState::new(
            doc,
            SeamUiConfig {
                initial_mode: ViewMode::Unified,
                hide_sidebar: true,
                pick_hunk: true,
                locate: None,
            },
            false,
        );
        assert_eq!(state.vidx.hunk_table.len(), 2);

        let key = |c| {
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Char(c),
                mods: Modifiers::NONE,
            })
        };
        let (state, _) = SeamReducer::reduce(state, key(' '));
        assert!(state.marked_hunks.contains(&0));
        let (state, _) = SeamReducer::reduce(state, key('n'));
        assert_eq!(state.nav.active_hunk, 1);
        let (state, _) = SeamReducer::reduce(state, key(' '));
        assert_eq!(state.marked_hunks.len(), 2);

        // Y yanks path:line reference via OSC 52 without quitting
        let (state, ref_actions) = SeamReducer::reduce(state, key('Y'));
        assert!(
            ref_actions
                .iter()
                .any(|a| matches!(a, SeamAction::YankOsc52(_))),
            "Y must yank reference via OSC 52"
        );
        assert!(
            !ref_actions.iter().any(|a| matches!(a, SeamAction::Quit)),
            "Y must not quit"
        );

        // Enter emits selected hunks & quits in --pick-hunk
        let (_, actions) = SeamReducer::reduce(
            state,
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Enter,
                mods: Modifiers::NONE,
            }),
        );
        let emitted = actions.iter().find_map(|a| match a {
            SeamAction::PickHunkStdout(p) => Some(p.as_str()),
            _ => None,
        });
        let patch_out = emitted.expect("expected PickHunkStdout");
        assert!(patch_out.contains("@@ -1,2 +1,2 @@"));
        assert!(patch_out.contains("@@ -20,2 +20,2 @@"));
    }
}
