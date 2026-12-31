//! Key Canon keyboard & mouse input dispatch for `SeamReducer`
//! (RFC-0009 §4.3–§4.4, Issue #41).

use collet_schema::format_loc_text;
use collet_tui::{
    CANON_FOCUS_NEXT, CANON_FOCUS_PREV, CANON_FOLD, CANON_HALF_PAGE_DOWN, CANON_HALF_PAGE_UP,
    CANON_NEXT_CHANGE, CANON_NEXT_FILE, CANON_PREV_CHANGE, CANON_PREV_FILE, CANON_YANK_REF,
    CountPrefix, FieldKeyOutcome, InputEvent, Intent, KeyCode, KeyPress, Modifiers, Resolution,
    handle_field_key, osc52_sequence,
};

use crate::cursor::Pos;
use crate::cursor_nav::{
    cursor_hunk, jump_to_file, jump_to_hunk, page_by, place_cursor, relayout, step_file,
    toggle_fold, toggle_json_table,
};
use crate::folding::{cursor_fold, rail_order, visible_hunks};
use crate::keymap::{
    ACT_CHAR_FIND, ACT_EDIT_LOC, ACT_NEXT_FILE, ACT_PANE_OTHER, ACT_PANE_RIGHT, ACT_PREV_FILE,
    ACT_TEXT_OBJECT, ACT_TOGGLE_SIDEBAR, ACT_TOGGLE_SPLIT, ACT_TOGGLE_TABLE, ACT_YANK_LINE,
    ACT_YANK_OBJECT, SEAM_KEYMAP, seam_mode_for,
};
use crate::reducer::{FocusPane, SeamAction, SeamState, SearchState};
use crate::reducer_motion::{
    dispatch_motion, feed_argument, go_to_first_hit, step_search_hit, yank_visual,
};
use crate::reducer_search::{
    format_hunk_as_patch, format_locate_target, format_marked_hunks, search_virtual_rows,
};
use crate::reducer_select::handle_mouse;
use crate::row_text::cursor_location;
use crate::virtual_index::{DocumentKind, ViewMode, next_hunk_index, prev_hunk_index};

pub(crate) fn handle_input(state: &mut SeamState, ev: InputEvent, actions: &mut Vec<SeamAction>) {
    match ev {
        InputEvent::Resize { cols, rows } => {
            relayout(state, |s| {
                s.nav.viewport_cols = cols.max(1);
                s.nav.viewport_rows = rows.max(1);
            });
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
    resolve_key(state, KeyPress::new(code, mods), actions);
}

/// Resolve one Command-posture key through pending arguments, counts, and the Key Canon.
fn resolve_key(state: &mut SeamState, key: KeyPress, actions: &mut Vec<SeamAction>) {
    let mut pending = state.nav.pending_prefix.take();
    if pending.is_none() {
        state.toast = None;
    }
    if let Some(prefix) = pending
        && feed_argument(state, prefix, key, actions)
    {
        return;
    }
    let mode = seam_mode_for(state, state.nav.viewport_cols);
    let mut resolution = SEAM_KEYMAP.resolve(mode, pending, key);
    if pending == Some(YANK_KEY) && resolution == Resolution::Unbound {
        // `y` + anything but `yy` / `yh` is the yank operator awaiting a motion.
        state.nav.pending_yank = Some(core::mem::take(&mut state.cursor.pending_count));
        pending = None;
        resolution = SEAM_KEYMAP.resolve(mode, None, key);
    }
    if pending.is_none() && (push_count_digit(state, key) || yank_selection(state, key, actions)) {
        return;
    }
    if pending.is_none() && key == YANK_KEY && state.nav.pending_yank.is_some() {
        // `y2y`: the second `y` closes the operator instead of opening a new one.
        resolution = Resolution::Intent(Intent::Local(ACT_YANK_LINE));
    }
    apply_resolution(state, key, resolution, actions);
}

const YANK_KEY: KeyPress = KeyPress::char('y');

fn push_count_digit(state: &mut SeamState, key: KeyPress) -> bool {
    let digit = state.cursor.pending_count.accepts(key.code);
    let Some(digit) = digit.filter(|_| key.mods == Modifiers::NONE) else {
        return false;
    };
    state.cursor.pending_count = state.cursor.pending_count.push_digit(digit);
    true
}

/// `y` in visual mode copies at once instead of waiting for a motion.
fn yank_selection(state: &mut SeamState, key: KeyPress, actions: &mut Vec<SeamAction>) -> bool {
    if key != YANK_KEY || state.selection.visual.is_none() {
        return false;
    }
    state.cursor.pending_count = CountPrefix::NONE;
    yank_visual(state, false, actions)
}

fn apply_resolution(
    state: &mut SeamState,
    key: KeyPress,
    resolution: Resolution,
    actions: &mut Vec<SeamAction>,
) {
    let selecting = state.selection.visual.is_some() || state.nav.pending_yank.is_some();
    let intent = match resolution {
        Resolution::Pending | Resolution::Intent(Intent::Local(ACT_CHAR_FIND)) => {
            state.nav.pending_prefix = Some(key);
            return;
        }
        Resolution::Intent(Intent::Local(ACT_TEXT_OBJECT)) if selecting => {
            state.nav.pending_prefix = Some(key);
            return;
        }
        Resolution::Unbound | Resolution::Intent(Intent::Local(ACT_TEXT_OBJECT)) => {
            state.cursor.pending_count = CountPrefix::NONE;
            state.nav.pending_yank = None;
            return;
        }
        Resolution::Intent(intent) => intent,
    };
    let count = core::mem::take(&mut state.cursor.pending_count);
    let op = state.nav.pending_yank.take();
    if state.ui.focus_pane == FocusPane::Sidebar && handle_sidebar_intent(state, intent, count) {
        return;
    }
    if !dispatch_motion(state, intent, count, op, actions) {
        dispatch_intent(state, intent, count.or_one(), actions);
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
                go_to_first_hit(state);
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
    } else if state.nav.pending_prefix.is_some()
        || state.nav.pending_yank.is_some()
        || state.cursor.pending_count.is_pending()
    {
        state.nav.pending_prefix = None;
        state.nav.pending_yank = None;
        state.cursor.pending_count = CountPrefix::NONE;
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

pub(crate) fn refresh_search(state: &mut SeamState) {
    let mode = state.effective_mode();
    state.search.hits = search_virtual_rows(&state.doc, &state.vidx, mode, state.search.query());
    state.search.hit_cursor = 0;
}

/// Keys handled by the focused file rail. Text motions have no meaning there and are swallowed.
fn handle_sidebar_intent(state: &mut SeamState, intent: Intent, count: CountPrefix) -> bool {
    let order = match &state.doc {
        DocumentKind::Diff(d) => rail_order(d.files.len(), &d.folds),
        _ => Vec::new(),
    };
    let last = order.len().saturating_sub(1);
    let at = order
        .iter()
        .position(|&f| f == state.nav.sidebar_cursor)
        .unwrap_or(0);
    let step = count.or_one() as usize;
    let file_at = |pos: usize| order.get(pos.min(last)).copied().unwrap_or(0);
    match intent {
        Intent::MoveDown => state.nav.sidebar_cursor = file_at(at.saturating_add(step)),
        Intent::MoveUp => state.nav.sidebar_cursor = file_at(at.saturating_sub(step)),
        Intent::Top => state.nav.sidebar_cursor = file_at(0),
        Intent::Bottom => state.nav.sidebar_cursor = file_at(last),
        Intent::Confirm => {
            let idx = state.nav.sidebar_cursor;
            jump_to_file(state, idx);
            state.ui.focus_pane = FocusPane::Diff;
        }
        Intent::Local(CANON_FOCUS_NEXT | CANON_FOCUS_PREV | ACT_PANE_RIGHT | ACT_PANE_OTHER) => {
            state.ui.focus_pane = FocusPane::Diff;
        }
        Intent::Local(id) => return (20..=54).contains(&id) && id != ACT_YANK_OBJECT,
        _ => return false,
    }
    true
}

fn dispatch_intent(
    state: &mut SeamState,
    intent: Intent,
    count: u32,
    actions: &mut Vec<SeamAction>,
) {
    let page = pages(state.body_rows(), count);
    match intent {
        Intent::Quit => actions.push(SeamAction::Quit),
        Intent::PageDown => page_by(state, page),
        Intent::PageUp => page_by(state, -page),
        Intent::Search => {
            state.search.editing = true;
            state.search.backward = false;
            state.search.field.clear();
        }
        Intent::NextMatch | Intent::PrevMatch => {
            let forward = intent == Intent::NextMatch;
            if state.search.active {
                step_search_hit(state, forward != state.search.backward, count);
            } else {
                step_hunks(state, forward, count);
            }
        }
        Intent::Mark => toggle_mark_active_hunk(state),
        Intent::Confirm => handle_enter_key(state, actions),
        Intent::Back => handle_back(state),
        Intent::Help => state.ui.show_help = !state.ui.show_help,
        Intent::Local(id) => dispatch_local_intent(state, id, count, actions),
        // Motions and `yy` were consumed by `dispatch_motion`.
        Intent::MoveDown | Intent::MoveUp | Intent::Top | Intent::Bottom | Intent::Yank => {}
    }
}

fn pages(rows: u32, count: u32) -> i32 {
    i32::try_from(rows.max(1).saturating_mul(count)).unwrap_or(i32::MAX)
}

fn dispatch_local_intent(state: &mut SeamState, id: u8, count: u32, actions: &mut Vec<SeamAction>) {
    let half = pages(state.body_rows() / 2, count);
    match id {
        CANON_HALF_PAGE_DOWN => page_by(state, half),
        CANON_HALF_PAGE_UP => page_by(state, -half),
        CANON_FOLD => toggle_fold(state),
        CANON_FOCUS_NEXT | CANON_FOCUS_PREV => {
            if state.sidebar_visible() {
                state.ui.focus_pane = FocusPane::Sidebar;
            }
        }
        CANON_YANK_REF => yank_reference(state, actions),
        CANON_NEXT_CHANGE => step_hunks(state, true, count),
        CANON_PREV_CHANGE => step_hunks(state, false, count),
        CANON_NEXT_FILE | ACT_NEXT_FILE => step_file(state, true),
        CANON_PREV_FILE | ACT_PREV_FILE => step_file(state, false),
        ACT_TOGGLE_SPLIT => relayout(state, |s| {
            s.ui.view_mode = match s.ui.view_mode {
                ViewMode::Split => ViewMode::Unified,
                ViewMode::Unified => ViewMode::Split,
            };
        }),
        ACT_TOGGLE_SIDEBAR => {
            relayout(state, |s| {
                s.ui.show_sidebar = !s.ui.show_sidebar;
                s.ui.sidebar_explicit = true;
            });
            if !state.sidebar_visible() {
                state.ui.focus_pane = FocusPane::Diff;
            }
        }
        ACT_TOGGLE_TABLE => toggle_json_table(state),
        ACT_EDIT_LOC => handle_edit_loc_key(state, actions),
        ACT_YANK_OBJECT => yank_active_object(state, actions),
        _ => {}
    }
}

fn toggle_mark_active_hunk(state: &mut SeamState) {
    let Some(idx) = cursor_hunk(state) else {
        state.toast = Some("no hunk selected".to_string());
        return;
    };
    if !state.marked_hunks.remove(&idx) {
        state.marked_hunks.insert(idx);
    }
    state.toast = Some(format!(
        "{} hunk(s) marked (Enter to emit)",
        state.marked_hunks.len()
    ));
}

fn handle_edit_loc_key(state: &mut SeamState, actions: &mut Vec<SeamAction>) {
    if let Some(fmt) = state.ui.locate {
        if let Some(loc) = format_locate_target(state, fmt) {
            actions.push(SeamAction::LocateStdout(loc));
            actions.push(SeamAction::Quit);
        }
        return;
    }
    if let Some(loc) = cursor_location(state) {
        let txt = format_loc_text(&loc);
        actions.push(SeamAction::YankOsc52(osc52_sequence(&txt)));
        state.toast = Some(format!("yanked {txt} via OSC 52"));
    }
}

fn handle_enter_key(state: &mut SeamState, actions: &mut Vec<SeamAction>) {
    if yank_visual(state, false, actions) {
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
    toggle_fold(state);
}

fn step_hunks(state: &mut SeamState, forward: bool, count: u32) {
    if matches!(state.doc, DocumentKind::Locations(_)) {
        for _ in 0..count {
            let before = state.cursor.row;
            step_landmark(state, forward);
            if state.cursor.row == before {
                return;
            }
        }
        return;
    }
    // Hunks inside closed files are skipped. `at` indexes the visible ones.
    let visible = visible_hunks(&state.vidx);
    let total = visible.len();
    if total == 0 {
        return;
    }
    let found = if cursor_fold(state).is_some() {
        let mode = state.effective_mode();
        Err(visible.partition_point(|&pos| {
            state
                .vidx
                .hunk_top_row(mode, pos)
                .is_some_and(|row| row < state.cursor.row)
        }))
    } else {
        visible.binary_search(&state.nav.active_hunk)
    };
    // Between two visible hunks, the first step lands on a neighbour rather than skipping one.
    let start = match found {
        Ok(at) => at,
        Err(gap) if forward => gap.checked_sub(1).unwrap_or(total.saturating_sub(1)),
        Err(gap) => gap % total,
    };
    let mut target = None;
    // Hunk stepping wraps, so only the remainder of a huge count matters.
    let steps = count.max(1) as usize;
    let steps = if steps > total { steps % total } else { steps };
    for _ in 0..steps {
        let at = target.unwrap_or(start);
        target = if forward {
            next_hunk_index(total, at)
        } else {
            prev_hunk_index(total, at)
        };
    }
    if let Some(&pos) = target.and_then(|at| visible.get(at)) {
        jump_to_hunk(state, pos);
    }
}

fn step_landmark(state: &mut SeamState, forward: bool) {
    if let DocumentKind::Locations(ref l) = state.doc
        && let Some(row) = l.step_landmark_row(state.cursor.row as usize, forward)
    {
        place_cursor(state, Pos::new(row, 0));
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
    if yank_visual(state, false, actions) {
        return;
    }
    match &state.doc {
        DocumentKind::Hex(h) => {
            let row_txt = h.format_visible_row_plain(state.cursor.row as usize);
            actions.push(SeamAction::YankOsc52(osc52_sequence(&row_txt)));
            state.toast = Some("yanked hex row via OSC 52".to_string());
        }
        DocumentKind::JsonStream(j) => {
            let path = j.jsonpath_for_visible_row(state.cursor.row as usize);
            actions.push(SeamAction::YankOsc52(osc52_sequence(&path)));
            state.toast = Some(format!("yanked {path} via OSC 52"));
        }
        DocumentKind::PlainText(p) => {
            if let Some(raw) = p.lines.get(state.cursor.row as usize) {
                let s = String::from_utf8_lossy(raw);
                actions.push(SeamAction::YankOsc52(osc52_sequence(&s)));
                state.toast = Some("yanked line via OSC 52".to_string());
            }
        }
        DocumentKind::Locations(l) => {
            if let Some(item) = l.get(state.cursor.row as usize) {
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

/// `Y`: `path:line` under the cursor (JSONPath, `path:offset`, or the full location elsewhere).
fn yank_reference(state: &mut SeamState, actions: &mut Vec<SeamAction>) {
    if yank_visual(state, true, actions) {
        return;
    }
    let row = state.cursor.row as usize;
    let reference = match &state.doc {
        DocumentKind::Diff(_) | DocumentKind::PlainText(_) => {
            cursor_location(state).map(|loc| format!("{}:{}", loc.path, loc.line))
        }
        DocumentKind::Hex(h) => Some(format!("{}:{}", h.title, h.selected_offset(row))),
        DocumentKind::JsonStream(j) => Some(j.jsonpath_for_visible_row(row)),
        DocumentKind::Locations(l) => l.get(row).map(format_loc_text),
    };
    let Some(reference) = reference else {
        return;
    };
    actions.push(SeamAction::YankOsc52(osc52_sequence(&reference)));
    state.toast = Some(format!("yanked {reference} via OSC 52"));
}
