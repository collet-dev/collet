//! Keyboard & mouse input dispatch for `SeamReducer` (RFC-0003 §7.3).
//!
//! Separated from `reducer.rs` to keep every file well under `max_file_prod_sloc = 500`.

use collet_tui::{InputEvent, KeyCode, Modifiers, MouseKind};

use crate::reducer::{FocusPane, SeamAction, SeamState, SearchState};
use crate::reducer_search::{format_hunk_as_patch, osc52_sequence, search_virtual_rows};
use crate::virtual_index::{
    DocumentKind, ViewMode, VirtualDocIndex, clamp_viewport_scroll, next_hunk_index,
    prev_hunk_index,
};

pub(crate) fn handle_input(state: &mut SeamState, ev: InputEvent, actions: &mut Vec<SeamAction>) {
    match ev {
        InputEvent::Resize { cols, rows } => {
            state.nav.viewport_cols = cols.max(1);
            state.nav.viewport_rows = rows.max(1);
            state.clamp_scroll();
        }
        InputEvent::Mouse { kind, .. } => match kind {
            MouseKind::ScrollUp => state.scroll_by(-3),
            MouseKind::ScrollDown => state.scroll_by(3),
            _ => {}
        },
        InputEvent::Key { code, mods } => handle_key(state, code, mods, actions),
        InputEvent::Paste(text) => {
            if state.search.editing {
                state.search.query.push_str(&collet_term::sanitize(&text));
                refresh_search(state);
            }
        }
    }
}

fn handle_key(
    state: &mut SeamState,
    code: KeyCode,
    mods: Modifiers,
    actions: &mut Vec<SeamAction>,
) {
    if mods.ctrl && code == KeyCode::Char('c') {
        actions.push(SeamAction::Quit);
        return;
    }
    if state.search.editing {
        handle_search_edit_key(state, code);
        return;
    }
    if state.ui.show_help && matches!(code, KeyCode::Escape | KeyCode::F(1) | KeyCode::Char('q')) {
        state.ui.show_help = false;
        return;
    }
    if let Some(prefix) = state.nav.pending_prefix.take() {
        handle_prefixed_key(state, prefix, code, actions);
        return;
    }
    state.toast = None;
    if state.ui.focus_pane == FocusPane::Sidebar && handle_sidebar_key(state, code) {
        return;
    }
    handle_normal_key(state, code, mods, actions);
}

fn handle_search_edit_key(state: &mut SeamState, code: KeyCode) {
    match code {
        KeyCode::Escape => state.search = SearchState::default(),
        KeyCode::Enter => {
            state.search.editing = false;
            state.search.active = !state.search.query.is_empty();
            refresh_search(state);
            if let Some(&row) = state.search.hits.first() {
                state.nav.scroll_top = row;
                state.clamp_scroll();
            }
        }
        KeyCode::Backspace => {
            state.search.query.pop();
            refresh_search(state);
        }
        KeyCode::Char(c) => {
            state.search.query.push(c);
            refresh_search(state);
        }
        _ => {}
    }
}

fn refresh_search(state: &mut SeamState) {
    let mode = state.effective_mode();
    state.search.hits = search_virtual_rows(&state.doc, &state.vidx, mode, &state.search.query);
    state.search.hit_cursor = 0;
}

fn step_search_hit(state: &mut SeamState, forward: bool) {
    let len = state.search.hits.len();
    if len == 0 {
        state.toast = Some("no search matches".to_string());
        return;
    }
    let next = if forward {
        state.search.hit_cursor.saturating_add(1) % len
    } else if state.search.hit_cursor == 0 {
        len.saturating_sub(1)
    } else {
        state.search.hit_cursor.saturating_sub(1)
    };
    state.search.hit_cursor = next;
    if let Some(&row) = state.search.hits.get(next) {
        let mode = state.effective_mode();
        let total = state.vidx.total_rows(mode);
        let h = state.body_rows();
        state.nav.scroll_top = clamp_viewport_scroll(total, h, row, state.nav.scroll_top);
    }
}

fn handle_prefixed_key(
    state: &mut SeamState,
    prefix: char,
    code: KeyCode,
    actions: &mut Vec<SeamAction>,
) {
    match (prefix, code) {
        (']', KeyCode::Char('c')) => step_hunk(state, true),
        ('[', KeyCode::Char('c')) => step_hunk(state, false),
        (']', KeyCode::Char('f')) => state.step_file(true),
        ('[', KeyCode::Char('f')) => state.step_file(false),
        ('y', KeyCode::Char('f')) => yank_file_location(state, actions),
        ('y', KeyCode::Char('y')) => yank_active_hunk(state, actions, false),
        _ => {}
    }
}

fn handle_sidebar_key(state: &mut SeamState, code: KeyCode) -> bool {
    let count = state.vidx.file_start_blocks.len();
    match code {
        KeyCode::Char('j') | KeyCode::Down => {
            if count > 0 {
                state.nav.sidebar_cursor =
                    state.nav.sidebar_cursor.saturating_add(1).min(count - 1);
            }
            true
        }
        KeyCode::Char('k') | KeyCode::Up => {
            state.nav.sidebar_cursor = state.nav.sidebar_cursor.saturating_sub(1);
            true
        }
        KeyCode::Enter => {
            let idx = state.nav.sidebar_cursor;
            state.jump_to_file(idx);
            state.ui.focus_pane = FocusPane::Diff;
            true
        }
        KeyCode::Tab | KeyCode::BackTab => {
            state.ui.focus_pane = FocusPane::Diff;
            true
        }
        _ => false,
    }
}

fn handle_normal_key(
    state: &mut SeamState,
    code: KeyCode,
    mods: Modifiers,
    actions: &mut Vec<SeamAction>,
) {
    if mods.ctrl {
        handle_ctrl_key(state, code);
        return;
    }
    match code {
        KeyCode::Char('q') => actions.push(SeamAction::Quit),
        KeyCode::Char('j') | KeyCode::Down => state.scroll_by(1),
        KeyCode::Char('k') | KeyCode::Up => state.scroll_by(-1),
        KeyCode::Char(' ') => {
            if state.ui.pick_hunk && matches!(state.doc, DocumentKind::Diff(_)) {
                toggle_mark_active_hunk(state);
            } else {
                let step = i32::try_from(state.body_rows()).unwrap_or(20);
                state.scroll_by(step);
            }
        }
        KeyCode::PageDown => {
            let step = i32::try_from(state.body_rows()).unwrap_or(20);
            state.scroll_by(step);
        }
        KeyCode::PageUp => {
            let step = i32::try_from(state.body_rows()).unwrap_or(20);
            state.scroll_by(-step);
        }
        KeyCode::Char('g') | KeyCode::Home => {
            state.nav.scroll_top = 0;
            state.sync_active_hunk_from_scroll();
        }
        KeyCode::Char('G') | KeyCode::End => {
            let total = state.vidx.total_rows(state.effective_mode());
            state.nav.scroll_top = total.saturating_sub(state.body_rows());
            state.sync_active_hunk_from_scroll();
        }
        KeyCode::Char('n') => {
            if state.search.active {
                step_search_hit(state, !state.search.backward);
            } else {
                step_hunk(state, true);
            }
        }
        KeyCode::Char('N') => {
            if state.search.active {
                step_search_hit(state, state.search.backward);
            } else {
                step_hunk(state, false);
            }
        }
        KeyCode::Char('p') => step_hunk(state, false),
        KeyCode::Char('J') => state.step_file(true),
        KeyCode::Char('K') => state.step_file(false),
        other => handle_view_and_action_key(state, other, actions),
    }
}

fn handle_ctrl_key(state: &mut SeamState, code: KeyCode) {
    let half = i32::try_from((state.body_rows() / 2).max(1)).unwrap_or(10);
    match code {
        KeyCode::Char('d') => state.scroll_by(half),
        KeyCode::Char('u') => state.scroll_by(-half),
        _ => {}
    }
}

fn handle_view_and_action_key(state: &mut SeamState, code: KeyCode, actions: &mut Vec<SeamAction>) {
    match code {
        KeyCode::Char('s') => {
            state.ui.view_mode = match state.ui.view_mode {
                ViewMode::Split => ViewMode::Unified,
                ViewMode::Unified => ViewMode::Split,
            };
            state.clamp_scroll();
        }
        KeyCode::Char('b') => {
            state.ui.show_sidebar = !state.ui.show_sidebar;
            state.ui.sidebar_explicit = true;
            if !state.sidebar_visible() {
                state.ui.focus_pane = FocusPane::Diff;
            }
            state.clamp_scroll();
        }
        KeyCode::Tab | KeyCode::BackTab => {
            if state.sidebar_visible() {
                state.ui.focus_pane = match state.ui.focus_pane {
                    FocusPane::Diff => FocusPane::Sidebar,
                    FocusPane::Sidebar => FocusPane::Diff,
                };
            }
        }
        KeyCode::Char('h') | KeyCode::Left => {
            state.nav.h_scroll = state.nav.h_scroll.saturating_sub(8);
        }
        KeyCode::Char('l') | KeyCode::Right => {
            state.nav.h_scroll = state.nav.h_scroll.saturating_add(8);
        }
        KeyCode::Char('0') => state.nav.h_scroll = 0,
        KeyCode::Char('w') => state.ui.wrap_lines = !state.ui.wrap_lines,
        KeyCode::Char('t') => toggle_json_table_view(state),
        KeyCode::Char('z') => handle_fold_key(state),
        KeyCode::Enter => handle_enter_key(state, actions),
        KeyCode::Char('/') => {
            state.search.editing = true;
            state.search.backward = false;
            state.search.query.clear();
        }
        KeyCode::Char('?') | KeyCode::F(1) => state.ui.show_help = !state.ui.show_help,
        KeyCode::Escape => state.search = SearchState::default(),
        KeyCode::Char(']') => state.nav.pending_prefix = Some(']'),
        KeyCode::Char('[') => state.nav.pending_prefix = Some('['),
        KeyCode::Char('y') => yank_active_hunk(state, actions, false),
        KeyCode::Char('Y') => yank_active_hunk(state, actions, true),
        _ => {}
    }
}

fn toggle_mark_active_hunk(state: &mut SeamState) {
    if state.vidx.hunk_table.is_empty() {
        return;
    }
    let idx = state.nav.active_hunk;
    if !state.marked_hunks.remove(&idx) {
        state.marked_hunks.insert(idx);
    }
    state.toast = Some(format!(
        "{} hunk(s) marked (Y or Enter to emit)",
        state.marked_hunks.len()
    ));
}

fn toggle_json_table_view(state: &mut SeamState) {
    if let DocumentKind::JsonStream(ref mut j) = state.doc
        && j.toggle_view_mode()
    {
        state.vidx = VirtualDocIndex::build(&state.doc);
        state.clamp_scroll();
    }
}

fn handle_fold_key(state: &mut SeamState) {
    match &mut state.doc {
        DocumentKind::JsonStream(j) => {
            if j.toggle_fold_at_row(state.nav.scroll_top as usize) {
                state.vidx = VirtualDocIndex::build(&state.doc);
                state.clamp_scroll();
            }
        }
        DocumentKind::Hex(h) => {
            if h.toggle_zero_fold() {
                state.vidx = VirtualDocIndex::build(&state.doc);
                state.clamp_scroll();
            }
        }
        _ => state.toggle_gap_near_cursor(),
    }
}

fn handle_enter_key(state: &mut SeamState, actions: &mut Vec<SeamAction>) {
    if state.ui.locate {
        if let Some(loc) = format_locate_target(state) {
            actions.push(SeamAction::LocateStdout(loc));
            actions.push(SeamAction::Quit);
        }
        return;
    }
    if state.ui.pick_hunk && matches!(state.doc, DocumentKind::Diff(_)) {
        yank_active_hunk(state, actions, true);
        return;
    }
    handle_fold_key(state);
}

fn format_locate_target(state: &SeamState) -> Option<String> {
    match &state.doc {
        DocumentKind::Diff(_) => {
            let (file, hunk_opt) = state.active_file_and_hunk()?;
            let line = hunk_opt.map_or(1, |h| h.new_start.max(1));
            Some(format!("{}:{line}:1\n", file.effective_path()))
        }
        DocumentKind::PlainText(p) => {
            let line = state.nav.scroll_top.saturating_add(1);
            Some(format!("{}:{line}:1\n", p.title))
        }
        DocumentKind::Hex(h) => {
            let offset = h.selected_offset(state.nav.scroll_top as usize);
            Some(format!("{}:{offset}:1\n", h.title))
        }
        DocumentKind::JsonStream(j) => {
            let line = state.nav.scroll_top.saturating_add(1);
            Some(format!("{}:{line}:1\n", j.title))
        }
    }
}

fn step_hunk(state: &mut SeamState, forward: bool) {
    let total = state.vidx.hunk_table.len();
    let next = if forward {
        next_hunk_index(total, state.nav.active_hunk)
    } else {
        prev_hunk_index(total, state.nav.active_hunk)
    };
    if let Some(pos) = next {
        state.jump_to_hunk(pos);
    }
}

fn yank_active_hunk(state: &mut SeamState, actions: &mut Vec<SeamAction>, to_stdout: bool) {
    match &state.doc {
        DocumentKind::Hex(h) => {
            let row_txt = h.format_visible_row_plain(state.nav.scroll_top as usize);
            actions.push(SeamAction::YankOsc52(osc52_sequence(&row_txt)));
            state.toast = Some("yanked hex row via OSC 52".to_string());
            return;
        }
        DocumentKind::JsonStream(j) => {
            let path = j.jsonpath_for_visible_row(state.nav.scroll_top as usize);
            actions.push(SeamAction::YankOsc52(osc52_sequence(&path)));
            state.toast = Some(format!("yanked {path} via OSC 52"));
            return;
        }
        DocumentKind::PlainText(p) => {
            if let Some(raw) = p.lines.get(state.nav.scroll_top as usize) {
                let s = String::from_utf8_lossy(raw);
                actions.push(SeamAction::YankOsc52(osc52_sequence(&s)));
                state.toast = Some("yanked line via OSC 52".to_string());
            }
            return;
        }
        DocumentKind::Diff(_) => {}
    }

    if (to_stdout || state.ui.pick_hunk) && !state.marked_hunks.is_empty() {
        let patch = format_marked_hunks(state);
        actions.push(SeamAction::PickHunkStdout(patch));
        actions.push(SeamAction::Quit);
        return;
    }

    let Some((file, Some(hunk))) = state.active_file_and_hunk() else {
        state.toast = Some("no hunk selected".to_string());
        return;
    };
    let patch = format_hunk_as_patch(file, hunk);
    if to_stdout || state.ui.pick_hunk {
        actions.push(SeamAction::PickHunkStdout(patch));
        actions.push(SeamAction::Quit);
    } else {
        actions.push(SeamAction::YankOsc52(osc52_sequence(&patch)));
        state.toast = Some(format!(
            "yanked hunk ({} +{} -{}) via OSC 52",
            file.effective_path(),
            hunk.lines_added,
            hunk.lines_deleted
        ));
    }
}

fn format_marked_hunks(state: &SeamState) -> String {
    let DocumentKind::Diff(ref d) = state.doc else {
        return String::new();
    };
    let mut out = String::new();
    for &h_pos in &state.marked_hunks {
        if let Some(entry) = state.vidx.hunk_table.get(h_pos)
            && let Some(file) = d.files.get(entry.file_idx as usize)
            && let Some(hunk) = file.hunks().get(entry.hunk_idx as usize)
        {
            out.push_str(&format_hunk_as_patch(file, hunk));
        }
    }
    out
}

fn yank_file_location(state: &mut SeamState, actions: &mut Vec<SeamAction>) {
    let Some((file, hunk_opt)) = state.active_file_and_hunk() else {
        return;
    };
    let line = hunk_opt.map_or(1, |h| h.new_start.max(1));
    let loc = format!("{}:{line}", file.effective_path());
    actions.push(SeamAction::YankOsc52(osc52_sequence(&loc)));
    state.toast = Some(format!("yanked {loc} via OSC 52"));
}
