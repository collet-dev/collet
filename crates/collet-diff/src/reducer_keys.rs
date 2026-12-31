//! Key Canon keyboard & mouse input dispatch for `SeamReducer`
//! (RFC-0009 §4.3–§4.4, Issue #41).

use collet_schema::format_loc_text;
use collet_tui::{
    CANON_FOCUS_NEXT, CANON_FOCUS_PREV, CANON_FOLD, CANON_HALF_PAGE_DOWN, CANON_HALF_PAGE_UP,
    CANON_NEXT_CHANGE, CANON_NEXT_FILE, CANON_PAN_LEFT, CANON_PAN_RESET, CANON_PAN_RIGHT,
    CANON_PREV_CHANGE, CANON_PREV_FILE, CANON_VISUAL_SELECT, CANON_YANK_REF, FieldKeyOutcome,
    InputEvent, Intent, KeyCode, KeyPress, Modifiers, Resolution, handle_field_key,
};

use crate::keymap::{
    ACT_EDIT_LOC, ACT_NEXT_FILE, ACT_PREV_FILE, ACT_TOGGLE_SIDEBAR, ACT_TOGGLE_SPLIT,
    ACT_TOGGLE_TABLE, ACT_TOGGLE_WRAP, SEAM_KEYMAP, seam_mode_for,
};
use crate::reducer::{FocusPane, SeamAction, SeamState, SearchState};
use crate::reducer_search::{
    active_location, format_hunk_as_patch, format_locate_target, format_marked_hunks,
    osc52_sequence, search_virtual_rows,
};
use crate::reducer_select::{
    handle_mouse, jump_visual_or_scroll, move_visual_or_scroll, toggle_visual_select,
    yank_visual_selection,
};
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
        InputEvent::Mouse { kind, col, row, .. } => handle_mouse(state, kind, col, row, actions),
        InputEvent::Key { code, mods } => handle_key(state, code, mods, actions),
        InputEvent::Paste(text) => {
            if state.search.editing && state.search.field.insert_str(&text) {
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
        handle_search_edit_key(state, code, mods);
        return;
    }
    if state.ui.show_help
        && matches!(
            code,
            KeyCode::Escape | KeyCode::F(1) | KeyCode::Char('?' | 'q')
        )
    {
        state.ui.show_help = false;
        return;
    }
    if code == KeyCode::Escape && !mods.ctrl && !mods.alt {
        handle_back(state);
        return;
    }
    let key = KeyPress::new(code, mods);
    let pending = state.nav.pending_prefix.take();
    if pending.is_none() {
        state.toast = None;
    }
    let mode = seam_mode_for(state, state.nav.viewport_cols);
    match SEAM_KEYMAP.resolve(mode, pending, key) {
        Resolution::Pending => {
            state.nav.pending_prefix = Some(key);
        }
        Resolution::Unbound => {}
        Resolution::Intent(intent) => {
            if state.ui.focus_pane == FocusPane::Sidebar && handle_sidebar_intent(state, intent) {
                return;
            }
            dispatch_intent(state, intent, actions);
        }
    }
}

fn handle_search_edit_key(state: &mut SeamState, code: KeyCode, mods: Modifiers) {
    if !mods.ctrl && !mods.alt {
        match code {
            KeyCode::Escape => {
                state.search = SearchState::default();
                return;
            }
            KeyCode::Enter => {
                state.search.editing = false;
                state.search.active = !state.search.query().is_empty();
                refresh_search(state);
                if let Some(&row) = state.search.hits.first() {
                    state.nav.scroll_top = row;
                    state.clamp_scroll();
                }
                return;
            }
            _ => {}
        }
    }
    if handle_field_key(&mut state.search.field, code, mods) == FieldKeyOutcome::Changed {
        refresh_search(state);
    }
}

/// Unwind strictly one dismissible modal layer per `Esc` press (Law C-V, RFC-0009 §4.4).
fn handle_back(state: &mut SeamState) {
    if state.ui.show_help {
        state.ui.show_help = false;
    } else if state.nav.pending_prefix.is_some() {
        state.nav.pending_prefix = None;
    } else if state.selection.mouse.is_some() || state.selection.visual.is_some() {
        state.selection.clear();
        state.toast = None;
    } else if state.search.active {
        state.search = SearchState::default();
    } else if !state.marked_hunks.is_empty() {
        state.marked_hunks.clear();
        state.toast = None;
    }
}

fn refresh_search(state: &mut SeamState) {
    let mode = state.effective_mode();
    state.search.hits = search_virtual_rows(&state.doc, &state.vidx, mode, state.search.query());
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
        if matches!(state.doc, DocumentKind::Locations(_)) {
            state.nav.scroll_top = row;
            state.clamp_scroll();
        } else {
            let mode = state.effective_mode();
            let total = state.vidx.total_rows(mode);
            let h = state.body_rows();
            state.nav.scroll_top = clamp_viewport_scroll(total, h, row, state.nav.scroll_top);
        }
    }
}

fn handle_sidebar_intent(state: &mut SeamState, intent: Intent) -> bool {
    let count = state.vidx.file_start_blocks.len();
    match intent {
        Intent::MoveDown => {
            if count > 0 {
                state.nav.sidebar_cursor =
                    state.nav.sidebar_cursor.saturating_add(1).min(count - 1);
            }
            true
        }
        Intent::MoveUp => {
            state.nav.sidebar_cursor = state.nav.sidebar_cursor.saturating_sub(1);
            true
        }
        Intent::Confirm => {
            let idx = state.nav.sidebar_cursor;
            state.jump_to_file(idx);
            state.ui.focus_pane = FocusPane::Diff;
            true
        }
        Intent::Local(CANON_FOCUS_NEXT | CANON_FOCUS_PREV) => {
            state.ui.focus_pane = FocusPane::Diff;
            true
        }
        _ => false,
    }
}

fn dispatch_intent(state: &mut SeamState, intent: Intent, actions: &mut Vec<SeamAction>) {
    let page = i32::try_from(state.body_rows()).unwrap_or(20);
    match intent {
        Intent::Quit => actions.push(SeamAction::Quit),
        Intent::MoveDown => move_visual_or_scroll(state, 1),
        Intent::MoveUp => move_visual_or_scroll(state, -1),
        Intent::PageDown => move_visual_or_scroll(state, page),
        Intent::PageUp => move_visual_or_scroll(state, -page),
        Intent::Top => jump_visual_or_scroll(state, 0),
        Intent::Bottom => {
            let total = state.vidx.total_rows(state.effective_mode());
            let target = match state.doc {
                DocumentKind::Locations(_) | DocumentKind::JsonStream(_) => total.saturating_sub(1),
                _ if state.selection.visual.is_some() => total.saturating_sub(1),
                _ => total.saturating_sub(state.body_rows()),
            };
            jump_visual_or_scroll(state, target);
        }
        Intent::Search => {
            state.search.editing = true;
            state.search.backward = false;
            state.search.field.clear();
        }
        Intent::NextMatch => {
            if state.search.active {
                step_search_hit(state, !state.search.backward);
            } else {
                step_hunk(state, true);
            }
        }
        Intent::PrevMatch => {
            if state.search.active {
                step_search_hit(state, state.search.backward);
            } else {
                step_hunk(state, false);
            }
        }
        Intent::Mark => toggle_mark_active_hunk(state),
        Intent::Confirm => handle_enter_key(state, actions),
        Intent::Back => handle_back(state),
        Intent::Help => state.ui.show_help = !state.ui.show_help,
        Intent::Yank => yank_active_object(state, actions),
        Intent::Local(id) => dispatch_local_intent(state, id, actions),
    }
}

fn dispatch_local_intent(state: &mut SeamState, id: u8, actions: &mut Vec<SeamAction>) {
    let half = i32::try_from((state.body_rows() / 2).max(1)).unwrap_or(10);
    match id {
        CANON_HALF_PAGE_DOWN => move_visual_or_scroll(state, half),
        CANON_HALF_PAGE_UP => move_visual_or_scroll(state, -half),
        CANON_PAN_LEFT => state.nav.h_scroll = state.nav.h_scroll.saturating_sub(8),
        CANON_PAN_RIGHT => state.nav.h_scroll = state.nav.h_scroll.saturating_add(8),
        CANON_PAN_RESET => state.nav.h_scroll = 0,
        CANON_FOLD => handle_fold_key(state),
        CANON_FOCUS_NEXT | CANON_FOCUS_PREV => {
            if state.sidebar_visible() {
                state.ui.focus_pane = match state.ui.focus_pane {
                    FocusPane::Diff => FocusPane::Sidebar,
                    FocusPane::Sidebar => FocusPane::Diff,
                };
            }
        }
        CANON_YANK_REF => yank_reference(state, actions),
        CANON_NEXT_CHANGE => step_hunk(state, true),
        CANON_PREV_CHANGE => step_hunk(state, false),
        CANON_NEXT_FILE | ACT_NEXT_FILE => state.step_file(true),
        CANON_PREV_FILE | ACT_PREV_FILE => state.step_file(false),
        ACT_TOGGLE_SPLIT => {
            state.ui.view_mode = match state.ui.view_mode {
                ViewMode::Split => ViewMode::Unified,
                ViewMode::Unified => ViewMode::Split,
            };
            state.clamp_scroll();
        }
        ACT_TOGGLE_SIDEBAR => {
            state.ui.show_sidebar = !state.ui.show_sidebar;
            state.ui.sidebar_explicit = true;
            if !state.sidebar_visible() {
                state.ui.focus_pane = FocusPane::Diff;
            }
            state.clamp_scroll();
        }
        ACT_TOGGLE_WRAP => state.ui.wrap_lines = !state.ui.wrap_lines,
        ACT_TOGGLE_TABLE => toggle_json_table_view(state),
        ACT_EDIT_LOC => handle_edit_loc_key(state, actions),
        CANON_VISUAL_SELECT => toggle_visual_select(state),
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
        "{} hunk(s) marked (Enter to emit)",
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

fn handle_edit_loc_key(state: &mut SeamState, actions: &mut Vec<SeamAction>) {
    if let Some(fmt) = state.ui.locate {
        if let Some(loc) = format_locate_target(state, fmt) {
            actions.push(SeamAction::LocateStdout(loc));
            actions.push(SeamAction::Quit);
        }
        return;
    }
    if let Some(loc) = active_location(state) {
        let txt = format_loc_text(&loc);
        actions.push(SeamAction::YankOsc52(osc52_sequence(&txt)));
        state.toast = Some(format!("yanked {txt} via OSC 52"));
    }
}

fn handle_enter_key(state: &mut SeamState, actions: &mut Vec<SeamAction>) {
    if yank_visual_selection(state, actions) {
        return;
    }
    if let Some(fmt) = state.ui.locate {
        if let Some(loc) = format_locate_target(state, fmt) {
            actions.push(SeamAction::LocateStdout(loc));
            actions.push(SeamAction::Quit);
        }
        return;
    }
    if state.ui.pick_hunk && matches!(state.doc, DocumentKind::Diff(_)) {
        emit_pick_hunk(state, actions);
        return;
    }
    if matches!(state.doc, DocumentKind::Locations(_)) {
        handle_edit_loc_key(state, actions);
        return;
    }
    handle_fold_key(state);
}

fn step_hunk(state: &mut SeamState, forward: bool) {
    if let DocumentKind::Locations(ref l) = state.doc {
        if let Some(row) = l.step_landmark_row(state.nav.scroll_top as usize, forward) {
            state.nav.scroll_top = row;
            state.clamp_scroll();
        }
        return;
    }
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

fn emit_pick_hunk(state: &mut SeamState, actions: &mut Vec<SeamAction>) {
    if !state.marked_hunks.is_empty() {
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
    actions.push(SeamAction::PickHunkStdout(patch));
    actions.push(SeamAction::Quit);
}

fn yank_active_object(state: &mut SeamState, actions: &mut Vec<SeamAction>) {
    if yank_visual_selection(state, actions) {
        return;
    }
    match &state.doc {
        DocumentKind::Hex(h) => {
            let row_txt = h.format_visible_row_plain(state.nav.scroll_top as usize);
            actions.push(SeamAction::YankOsc52(osc52_sequence(&row_txt)));
            state.toast = Some("yanked hex row via OSC 52".to_string());
        }
        DocumentKind::JsonStream(j) => {
            let path = j.jsonpath_for_visible_row(state.nav.scroll_top as usize);
            actions.push(SeamAction::YankOsc52(osc52_sequence(&path)));
            state.toast = Some(format!("yanked {path} via OSC 52"));
        }
        DocumentKind::PlainText(p) => {
            if let Some(raw) = p.lines.get(state.nav.scroll_top as usize) {
                let s = String::from_utf8_lossy(raw);
                actions.push(SeamAction::YankOsc52(osc52_sequence(&s)));
                state.toast = Some("yanked line via OSC 52".to_string());
            }
        }
        DocumentKind::Locations(l) => {
            if let Some(item) = l.get(state.nav.scroll_top as usize) {
                let txt = format_loc_text(item);
                actions.push(SeamAction::YankOsc52(osc52_sequence(&txt)));
                state.toast = Some(format!("yanked {txt} via OSC 52"));
            }
        }
        DocumentKind::Diff(_) => {
            let Some((file, Some(hunk))) = state.active_file_and_hunk() else {
                state.toast = Some("no hunk selected".to_string());
                return;
            };
            let patch = format_hunk_as_patch(file, hunk);
            actions.push(SeamAction::YankOsc52(osc52_sequence(&patch)));
            state.toast = Some(format!(
                "yanked hunk ({} +{} -{}) via OSC 52",
                file.effective_path(),
                hunk.lines_added,
                hunk.lines_deleted
            ));
        }
    }
}

fn yank_reference(state: &mut SeamState, actions: &mut Vec<SeamAction>) {
    let reference = match &state.doc {
        DocumentKind::Diff(_) => {
            let Some((file, hunk_opt)) = state.active_file_and_hunk() else {
                return;
            };
            let line = hunk_opt.map_or(1, |h| h.new_start.max(1));
            format!("{}:{line}", file.effective_path())
        }
        DocumentKind::PlainText(p) => {
            let line = state.nav.scroll_top.saturating_add(1);
            format!("{}:{line}", p.title)
        }
        DocumentKind::Hex(h) => {
            let offset = h.selected_offset(state.nav.scroll_top as usize);
            format!("{}:{offset}", h.title)
        }
        DocumentKind::JsonStream(j) => j.jsonpath_for_visible_row(state.nav.scroll_top as usize),
        DocumentKind::Locations(l) => {
            let Some(item) = l.get(state.nav.scroll_top as usize) else {
                return;
            };
            format_loc_text(item)
        }
    };
    actions.push(SeamAction::YankOsc52(osc52_sequence(&reference)));
    state.toast = Some(format!("yanked {reference} via OSC 52"));
}
