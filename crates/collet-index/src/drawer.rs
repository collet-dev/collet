//! Pure non-alt-screen `SurfaceMode::InlineDrawer` reducer for `Ctrl-R` history,
//! `zi` jump, and `stride pick` governed by Key Canon Query posture & `LineField`
//! (RFC-0004 §2.2, RFC-0009 §5, Issues #20, #25, #30 & #41).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics or slice indexing.

use collet_tui::{
    CANON_ACTIVATE_RUN, CANON_DELETE_WORD, CANON_MARK_ALL, FieldKeyOutcome, Intent, KeyCode,
    KeyPress, LineField, Modifiers, Resolution, handle_field_key,
};

use crate::drawer_keymap::{
    ACT_CYCLE_SCOPE, ACT_TOGGLE_OK_ONLY, STRIDE_DRAWER_KEYMAP, drawer_mode_for,
};
pub use crate::drawer_render::{drawer_list_rows, render_drawer_grid};
use crate::schema::HistoryScopeWire;

/// Mode of the inline fuzzy drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerKind {
    History,
    Jump,
    Pick { multi: bool },
}

/// Single ranked candidate shown inside the inline drawer (`8` fields <= 12).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DrawerCandidate {
    pub id: u64,
    pub label: String,
    /// Facts in the column right of the label, e.g. `   6.1s  9 min ago`.
    pub meta: String,
    pub score: u32,
    pub positions: Vec<u16>,
    /// Failure mark before the label, e.g. `✗ 101`; empty when the command succeeded.
    pub flag: String,
    /// Where it ran, after `meta`; empty when that is the current folder.
    pub place: String,
    /// Facts about the selected candidate for the row under the list,
    /// e.g. `ran 14 times · 2 failed · last exit 101`.
    pub detail: String,
}

/// Outcome returned by [`DrawerState::handle_key`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawerAction {
    Continue,
    Refilter,
    Accept {
        indices: Vec<usize>,
        execute_now: bool,
    },
    Cancel,
}

/// Pure inline fuzzy drawer state machine (`10` fields <= 12).
#[derive(Debug, Clone)]
pub struct DrawerState {
    pub kind: DrawerKind,
    pub field: LineField,
    pub scope: HistoryScopeWire,
    pub exit_zero_only: bool,
    pub items: Vec<DrawerCandidate>,
    pub cursor: usize,
    pub scroll: usize,
    pub marked_ids: Vec<u64>,
    pub total_source: usize,
    pub elapsed_us: u64,
}

impl DrawerState {
    /// Create a fresh drawer state for `kind` with optional initial query.
    #[must_use]
    pub fn new(kind: DrawerKind, initial_query: &str) -> Self {
        Self {
            kind,
            field: LineField::from_text(initial_query),
            scope: HistoryScopeWire::Global,
            exit_zero_only: false,
            items: Vec::new(),
            cursor: 0,
            scroll: 0,
            marked_ids: Vec::new(),
            total_source: 0,
            elapsed_us: 0,
        }
    }

    /// Current query text slice.
    #[must_use]
    pub fn query(&self) -> &str {
        self.field.text()
    }

    /// Insert pasted text into the query [`LineField`].
    pub fn paste(&mut self, text: &str) -> DrawerAction {
        if self.field.insert_str(text) {
            DrawerAction::Refilter
        } else {
            DrawerAction::Continue
        }
    }

    /// Replace the ranked candidate list and clamp cursor/scroll cleanly.
    pub fn set_items(&mut self, items: Vec<DrawerCandidate>, total_source: usize, elapsed_us: u64) {
        self.items = items;
        self.total_source = total_source;
        self.elapsed_us = elapsed_us;
        if self.items.is_empty() {
            self.cursor = 0;
            self.scroll = 0;
        } else if self.cursor >= self.items.len() {
            self.cursor = self.items.len().saturating_sub(1);
        }
    }

    /// Return whether `id` is currently multi-selected.
    #[must_use]
    pub fn is_marked(&self, id: u64) -> bool {
        self.marked_ids.contains(&id)
    }

    /// Process one decoded keystroke via [`STRIDE_DRAWER_KEYMAP`] and [`LineField`].
    pub fn handle_key(
        &mut self,
        code: KeyCode,
        mods: Modifiers,
        visible_rows: usize,
    ) -> DrawerAction {
        let mode = drawer_mode_for(self.kind);
        if let Resolution::Intent(intent) =
            STRIDE_DRAWER_KEYMAP.resolve(mode, None, KeyPress::new(code, mods))
        {
            return self.dispatch_intent(intent, visible_rows);
        }
        match handle_field_key(&mut self.field, code, mods) {
            FieldKeyOutcome::Changed => DrawerAction::Refilter,
            FieldKeyOutcome::Moved | FieldKeyOutcome::Unhandled => DrawerAction::Continue,
        }
    }

    fn dispatch_intent(&mut self, intent: Intent, visible_rows: usize) -> DrawerAction {
        let page = i32::try_from(visible_rows.max(1)).unwrap_or(5);
        match intent {
            Intent::Back | Intent::Quit => DrawerAction::Cancel,
            Intent::Confirm => self.accept_action(false),
            Intent::Mark => {
                self.toggle_current_mark();
                self.move_cursor(1, visible_rows);
                DrawerAction::Continue
            }
            Intent::MoveUp => {
                self.move_cursor(-1, visible_rows);
                DrawerAction::Continue
            }
            Intent::MoveDown => {
                self.move_cursor(1, visible_rows);
                DrawerAction::Continue
            }
            Intent::PageUp => {
                self.move_cursor(-page, visible_rows);
                DrawerAction::Continue
            }
            Intent::PageDown => {
                self.move_cursor(page, visible_rows);
                DrawerAction::Continue
            }
            Intent::Local(id) => self.dispatch_local(id),
            _ => DrawerAction::Continue,
        }
    }

    fn dispatch_local(&mut self, id: u8) -> DrawerAction {
        match id {
            CANON_ACTIVATE_RUN => self.accept_action(true),
            CANON_MARK_ALL => {
                self.toggle_mark_all();
                DrawerAction::Continue
            }
            CANON_DELETE_WORD => {
                if self.field.delete_word() {
                    DrawerAction::Refilter
                } else {
                    DrawerAction::Continue
                }
            }
            ACT_CYCLE_SCOPE => {
                self.scope = self.scope.next();
                DrawerAction::Refilter
            }
            ACT_TOGGLE_OK_ONLY => {
                self.exit_zero_only = !self.exit_zero_only;
                DrawerAction::Refilter
            }
            _ => DrawerAction::Continue,
        }
    }

    fn accept_action(&self, execute_now: bool) -> DrawerAction {
        if matches!(self.kind, DrawerKind::Pick { multi: true }) && !self.marked_ids.is_empty() {
            let mut indices = Vec::new();
            for (idx, item) in self.items.iter().enumerate() {
                if self.marked_ids.contains(&item.id) {
                    indices.push(idx);
                }
            }
            if !indices.is_empty() {
                return DrawerAction::Accept {
                    indices,
                    execute_now,
                };
            }
        }
        if self.items.is_empty() {
            return DrawerAction::Cancel;
        }
        DrawerAction::Accept {
            indices: vec![self.cursor.min(self.items.len().saturating_sub(1))],
            execute_now,
        }
    }

    fn toggle_current_mark(&mut self) {
        if let Some(item) = self.items.get(self.cursor) {
            let id = item.id;
            if let Some(pos) = self.marked_ids.iter().position(|&m| m == id) {
                self.marked_ids.remove(pos);
            } else {
                self.marked_ids.push(id);
            }
        }
    }

    fn toggle_mark_all(&mut self) {
        if self.marked_ids.len() == self.items.len() && !self.items.is_empty() {
            self.marked_ids.clear();
        } else {
            self.marked_ids = self.items.iter().map(|i| i.id).collect();
        }
    }

    fn move_cursor(&mut self, delta: i32, visible_rows: usize) {
        if self.items.is_empty() {
            self.cursor = 0;
            self.scroll = 0;
            return;
        }
        let max_idx = self.items.len().saturating_sub(1);
        if delta < 0 {
            let step = usize::try_from(delta.unsigned_abs()).unwrap_or(1);
            self.cursor = self.cursor.saturating_sub(step);
        } else {
            let step = usize::try_from(delta).unwrap_or(1);
            self.cursor = self.cursor.saturating_add(step).min(max_idx);
        }
        let vis = visible_rows.max(1);
        if self.cursor < self.scroll {
            self.scroll = self.cursor;
        } else if self.cursor >= self.scroll.saturating_add(vis) {
            self.scroll = self.cursor.saturating_add(1).saturating_sub(vis);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use collet_term::{PaletteId, SemanticTokens};

    #[test]
    fn drawer_cycles_scope_marks_multi_and_renders_well_formed_grid() {
        let mut st = DrawerState::new(DrawerKind::History, "");
        st.set_items(
            vec![
                DrawerCandidate {
                    id: 1,
                    label: "cargo test --workspace".to_string(),
                    meta: "0  120ms".to_string(),
                    score: 100,
                    positions: vec![0, 1, 2, 3, 4],
                    ..DrawerCandidate::default()
                },
                DrawerCandidate {
                    id: 2,
                    label: "git status".to_string(),
                    meta: "0  12ms".to_string(),
                    score: 50,
                    positions: vec![],
                    ..DrawerCandidate::default()
                },
            ],
            2,
            150,
        );
        assert_eq!(
            st.handle_key(KeyCode::Char('s'), Modifiers::CTRL, 8),
            DrawerAction::Refilter
        );
        assert_eq!(st.scope, HistoryScopeWire::Cwd);
        assert_eq!(
            st.handle_key(KeyCode::Char('o'), Modifiers::CTRL, 8),
            DrawerAction::Refilter
        );
        assert!(st.exit_zero_only);
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let (grid, cursor) = render_drawer_grid(&st, 80, 10, &tokens);
        assert!(grid.is_well_formed());
        assert!(cursor.visible);
    }

    #[test]
    fn pick_multi_uses_alt_a_for_mark_all_and_ctrl_a_for_line_home() {
        let mut st = DrawerState::new(DrawerKind::Pick { multi: true }, "abc");
        st.set_items(
            vec![
                DrawerCandidate {
                    id: 1,
                    label: "one".into(),
                    score: 10,
                    ..DrawerCandidate::default()
                },
                DrawerCandidate {
                    id: 2,
                    label: "two".into(),
                    score: 5,
                    ..DrawerCandidate::default()
                },
            ],
            2,
            10,
        );
        // Ctrl-A moves LineField cursor to start of query, NOT mark-all
        assert_eq!(
            st.handle_key(KeyCode::Char('a'), Modifiers::CTRL, 8),
            DrawerAction::Continue
        );
        assert_eq!(st.field.cursor_byte(), 0);
        assert!(st.marked_ids.is_empty());

        // Alt-A marks all items
        assert_eq!(
            st.handle_key(KeyCode::Char('a'), Modifiers::ALT, 8),
            DrawerAction::Continue
        );
        assert_eq!(st.marked_ids, vec![1, 2]);
    }
}
