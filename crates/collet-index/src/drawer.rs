//! Pure non-alt-screen `SurfaceMode::InlineDrawer` reducer for `Ctrl-R` history,
//! `zi` jump, and `stride pick` (RFC-0004 §2.2, Issues #20, #25 & #30).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics or slice indexing.

use collet_tui::{KeyCode, Modifiers};

pub use crate::drawer_render::render_drawer_grid;
use crate::schema::HistoryScopeWire;

/// Mode of the inline fuzzy drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerKind {
    History,
    Jump,
    Pick { multi: bool },
}

/// Single ranked candidate shown inside the inline drawer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawerCandidate {
    pub id: u64,
    pub label: String,
    pub meta: String,
    pub score: u32,
    pub positions: Vec<u16>,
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
    pub query: String,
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
            query: initial_query.to_string(),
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

    /// Process one decoded keystroke and return the resulting [`DrawerAction`].
    pub fn handle_key(
        &mut self,
        code: KeyCode,
        mods: Modifiers,
        visible_rows: usize,
    ) -> DrawerAction {
        if mods.ctrl {
            return self.handle_ctrl_key(code, visible_rows);
        }
        if mods.alt && code == KeyCode::Enter {
            return self.accept_action(true);
        }
        self.handle_plain_key(code, visible_rows)
    }

    fn handle_ctrl_key(&mut self, code: KeyCode, visible_rows: usize) -> DrawerAction {
        match code {
            KeyCode::Char('c' | 'g') => DrawerAction::Cancel,
            KeyCode::Char('p' | 'k') => {
                self.move_cursor(-1, visible_rows);
                DrawerAction::Continue
            }
            KeyCode::Char('n' | 'j') => {
                self.move_cursor(1, visible_rows);
                DrawerAction::Continue
            }
            KeyCode::Char('u') => {
                self.query.clear();
                DrawerAction::Refilter
            }
            KeyCode::Char('w') => {
                delete_query_word(&mut self.query);
                DrawerAction::Refilter
            }
            KeyCode::Char('s') if self.kind == DrawerKind::History => {
                self.scope = self.scope.next();
                DrawerAction::Refilter
            }
            KeyCode::Char('o') if self.kind == DrawerKind::History => {
                self.exit_zero_only = !self.exit_zero_only;
                DrawerAction::Refilter
            }
            KeyCode::Char('a') if matches!(self.kind, DrawerKind::Pick { multi: true }) => {
                self.toggle_mark_all();
                DrawerAction::Continue
            }
            _ => DrawerAction::Continue,
        }
    }

    fn handle_plain_key(&mut self, code: KeyCode, visible_rows: usize) -> DrawerAction {
        match code {
            KeyCode::Escape => DrawerAction::Cancel,
            KeyCode::Enter => self.accept_action(false),
            KeyCode::Tab => self.handle_tab(visible_rows),
            KeyCode::Up => {
                self.move_cursor(-1, visible_rows);
                DrawerAction::Continue
            }
            KeyCode::Down => {
                self.move_cursor(1, visible_rows);
                DrawerAction::Continue
            }
            KeyCode::PageUp => {
                let step = i32::try_from(visible_rows.max(1)).unwrap_or(5);
                self.move_cursor(-step, visible_rows);
                DrawerAction::Continue
            }
            KeyCode::PageDown => {
                let step = i32::try_from(visible_rows.max(1)).unwrap_or(5);
                self.move_cursor(step, visible_rows);
                DrawerAction::Continue
            }
            KeyCode::Backspace => {
                if self.query.pop().is_some() {
                    DrawerAction::Refilter
                } else {
                    DrawerAction::Continue
                }
            }
            KeyCode::Char(' ')
                if matches!(self.kind, DrawerKind::Pick { multi: true })
                    && self.query.is_empty() =>
            {
                self.toggle_current_mark();
                self.move_cursor(1, visible_rows);
                DrawerAction::Continue
            }
            KeyCode::Char(ch) if !ch.is_control() => {
                self.query.push(ch);
                DrawerAction::Refilter
            }
            _ => DrawerAction::Continue,
        }
    }

    fn handle_tab(&mut self, visible_rows: usize) -> DrawerAction {
        if matches!(self.kind, DrawerKind::Pick { multi: true }) {
            self.toggle_current_mark();
            self.move_cursor(1, visible_rows);
            return DrawerAction::Continue;
        }
        self.accept_action(false)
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

fn delete_query_word(query: &mut String) {
    while query.ends_with(' ') {
        query.pop();
    }
    while let Some(ch) = query.chars().last() {
        if ch == ' ' {
            break;
        }
        query.pop();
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
                },
                DrawerCandidate {
                    id: 2,
                    label: "git status".to_string(),
                    meta: "0  12ms".to_string(),
                    score: 50,
                    positions: vec![],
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
}
