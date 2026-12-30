//! Insert-mode key handling, 2D cursor navigation, and grapheme boundary helpers
//! for [`LineEditor`] (RFC-0004 §2.4, Issue #19).

use collet_term::grapheme_width;
use collet_tui::{KeyCode, Modifiers};
use unicode_segmentation::UnicodeSegmentation;

use crate::bash_lex::{Completeness, check_completeness, compute_auto_indent};
use crate::editor::{EditorEffect, KeymapMode, LineEditor, ViSubmode};

pub(crate) fn handle_insert_key(
    ed: &mut LineEditor,
    code: KeyCode,
    mods: Modifiers,
) -> EditorEffect {
    if mods.ctrl {
        return handle_ctrl_key(ed, code);
    }
    if mods.alt {
        return handle_alt_key(ed, code);
    }
    match code {
        KeyCode::Escape if ed.keymap == KeymapMode::Vi => {
            enter_vi_normal(ed);
            EditorEffect::None
        }
        KeyCode::Enter if mods.shift => {
            insert_newline_indented(ed);
            EditorEffect::None
        }
        KeyCode::Enter => handle_smart_enter(ed),
        KeyCode::Tab => EditorEffect::RequestCompletion,
        KeyCode::Backspace => {
            delete_grapheme_back(ed);
            EditorEffect::None
        }
        KeyCode::Delete => {
            delete_grapheme_forward(ed);
            EditorEffect::None
        }
        KeyCode::Left => {
            move_left(ed, 1);
            EditorEffect::None
        }
        KeyCode::Right => {
            move_right(ed, 1);
            EditorEffect::None
        }
        KeyCode::Up => move_up_or_history(ed),
        KeyCode::Down => move_down_or_history(ed),
        KeyCode::Home => {
            move_row_start(ed);
            EditorEffect::None
        }
        KeyCode::End => {
            move_row_end(ed);
            EditorEffect::None
        }
        KeyCode::Char(ch) => {
            insert_char(ed, ch);
            EditorEffect::None
        }
        _ => EditorEffect::None,
    }
}

fn handle_ctrl_key(ed: &mut LineEditor, code: KeyCode) -> EditorEffect {
    match code {
        KeyCode::Char('a') => {
            move_row_start(ed);
            EditorEffect::None
        }
        KeyCode::Char('e') => {
            move_row_end(ed);
            EditorEffect::None
        }
        KeyCode::Char('w') => {
            kill_prev_word(ed);
            EditorEffect::None
        }
        KeyCode::Char('u') => {
            kill_to_row_start(ed);
            EditorEffect::None
        }
        KeyCode::Char('k') => {
            kill_to_row_end(ed);
            EditorEffect::None
        }
        KeyCode::Char('y') => {
            let txt = ed.vi.register.clone();
            ed.handle_paste(&txt);
            EditorEffect::None
        }
        KeyCode::Char('j') => {
            insert_newline_indented(ed);
            EditorEffect::None
        }
        KeyCode::Char('r') => EditorEffect::OpenHistoryDrawer,
        KeyCode::Char('l') => EditorEffect::ClearScreen,
        KeyCode::Char('c') => EditorEffect::Interrupt,
        KeyCode::Char('d') if ed.buf.is_empty() => EditorEffect::Eof,
        KeyCode::Char('d') => {
            delete_grapheme_forward(ed);
            EditorEffect::None
        }
        KeyCode::Char('[') if ed.keymap == KeymapMode::Vi => {
            enter_vi_normal(ed);
            EditorEffect::None
        }
        _ => EditorEffect::None,
    }
}

fn handle_alt_key(ed: &mut LineEditor, code: KeyCode) -> EditorEffect {
    match code {
        KeyCode::Enter => {
            insert_newline_indented(ed);
            EditorEffect::None
        }
        KeyCode::Char('b') | KeyCode::Left => {
            move_word_back(ed, 1);
            EditorEffect::None
        }
        KeyCode::Char('f') | KeyCode::Right => {
            move_word_forward(ed, 1);
            EditorEffect::None
        }
        KeyCode::Backspace => {
            kill_prev_word(ed);
            EditorEffect::None
        }
        _ => EditorEffect::None,
    }
}

pub(crate) fn enter_vi_normal(ed: &mut LineEditor) {
    ed.vi_mode = ViSubmode::Normal;
    ed.vi.count = 0;
    let row_start = row_bounds(&ed.buf, ed.cursor.row).0;
    if ed.cursor.byte_pos > row_start {
        ed.cursor.byte_pos = prev_grapheme_pos(&ed.buf, ed.cursor.byte_pos);
    }
    ed.clamp_cursor_valid();
    ed.cursor.preferred_col = ed.cursor.visual_col;
}

pub(crate) fn handle_smart_enter(ed: &mut LineEditor) -> EditorEffect {
    match check_completeness(&ed.buf) {
        Completeness::Incomplete(_) => {
            insert_newline_indented(ed);
            EditorEffect::None
        }
        Completeness::Complete | Completeness::UnrecoverableClose => {
            EditorEffect::Submit(ed.buf.clone())
        }
    }
}

pub(crate) fn insert_char(ed: &mut LineEditor, ch: char) {
    crate::editor::push_undo(ed);
    let pos = ed.cursor.byte_pos.min(ed.buf.len());
    ed.buf.insert(pos, ch);
    ed.cursor.byte_pos = pos.saturating_add(ch.len_utf8());
    ed.recompute_cursor(true);
}

pub(crate) fn insert_newline_indented(ed: &mut LineEditor) {
    crate::editor::push_undo(ed);
    let pos = ed.cursor.byte_pos.min(ed.buf.len());
    let prefix = ed.buf.get(..pos).unwrap_or("");
    let indent = compute_auto_indent(prefix);
    let mut insertion = String::with_capacity(indent.saturating_add(1));
    insertion.push('\n');
    for _ in 0..indent {
        insertion.push(' ');
    }
    ed.buf.insert_str(pos, &insertion);
    ed.cursor.byte_pos = pos.saturating_add(insertion.len());
    ed.recompute_cursor(true);
}

pub(crate) fn delete_grapheme_back(ed: &mut LineEditor) {
    if ed.cursor.byte_pos == 0 {
        return;
    }
    crate::editor::push_undo(ed);
    let prev = prev_grapheme_pos(&ed.buf, ed.cursor.byte_pos);
    ed.buf.drain(prev..ed.cursor.byte_pos);
    ed.cursor.byte_pos = prev;
    ed.recompute_cursor(true);
}

pub(crate) fn delete_grapheme_forward(ed: &mut LineEditor) {
    if ed.cursor.byte_pos >= ed.buf.len() {
        return;
    }
    crate::editor::push_undo(ed);
    let next = next_grapheme_pos(&ed.buf, ed.cursor.byte_pos);
    ed.buf.drain(ed.cursor.byte_pos..next);
    ed.clamp_cursor_valid();
    ed.cursor.preferred_col = ed.cursor.visual_col;
}

pub(crate) fn move_left(ed: &mut LineEditor, count: u16) {
    let row_start = row_bounds(&ed.buf, ed.cursor.row).0;
    let mut pos = ed.cursor.byte_pos;
    for _ in 0..count.max(1) {
        if pos <= row_start {
            break;
        }
        pos = prev_grapheme_pos(&ed.buf, pos);
    }
    ed.cursor.byte_pos = pos;
    ed.recompute_cursor(true);
}

pub(crate) fn move_right(ed: &mut LineEditor, count: u16) {
    let (_, row_end) = row_bounds(&ed.buf, ed.cursor.row);
    let mut pos = ed.cursor.byte_pos;
    for _ in 0..count.max(1) {
        if pos >= row_end {
            break;
        }
        let next = next_grapheme_pos(&ed.buf, pos);
        if ed.is_vi_normal_like() && next >= row_end {
            break;
        }
        pos = next.min(row_end);
    }
    ed.cursor.byte_pos = pos;
    ed.recompute_cursor(true);
}

pub(crate) fn move_up_or_history(ed: &mut LineEditor) -> EditorEffect {
    if ed.cursor.row == 0 {
        return EditorEffect::HistoryPrev;
    }
    move_to_row(ed, ed.cursor.row.saturating_sub(1));
    EditorEffect::None
}

pub(crate) fn move_down_or_history(ed: &mut LineEditor) -> EditorEffect {
    let last_row = u16::try_from(ed.line_count().saturating_sub(1)).unwrap_or(u16::MAX);
    if ed.cursor.row >= last_row {
        return EditorEffect::HistoryNext;
    }
    move_to_row(ed, ed.cursor.row.saturating_add(1));
    EditorEffect::None
}

pub(crate) fn move_to_row(ed: &mut LineEditor, target_row: u16) {
    let (start, end) = row_bounds(&ed.buf, target_row);
    let line = ed.buf.get(start..end).unwrap_or("");
    let target_col = usize::from(ed.cursor.preferred_col);
    let mut acc: usize = 0;
    let mut byte_off: usize = 0;
    for (idx, g) in line.grapheme_indices(true) {
        let gw = grapheme_width(g);
        if acc.saturating_add(gw) > target_col {
            byte_off = idx;
            break;
        }
        acc = acc.saturating_add(gw);
        byte_off = idx.saturating_add(g.len());
    }
    let mut pos = start.saturating_add(byte_off);
    if ed.is_vi_normal_like() {
        pos = clamp_normal_row_end(&ed.buf, pos);
    }
    ed.cursor.byte_pos = pos;
    ed.recompute_cursor(false);
}

pub(crate) fn move_row_start(ed: &mut LineEditor) {
    ed.cursor.byte_pos = row_bounds(&ed.buf, ed.cursor.row).0;
    ed.recompute_cursor(true);
}

pub(crate) fn move_row_end(ed: &mut LineEditor) {
    let (_, end) = row_bounds(&ed.buf, ed.cursor.row);
    ed.cursor.byte_pos = if ed.is_vi_normal_like() {
        clamp_normal_row_end(&ed.buf, end)
    } else {
        end
    };
    ed.recompute_cursor(true);
}

pub(crate) fn move_word_back(ed: &mut LineEditor, count: u16) {
    let mut pos = ed.cursor.byte_pos;
    for _ in 0..count.max(1) {
        pos = word_back_pos(&ed.buf, pos);
    }
    ed.cursor.byte_pos = pos;
    ed.clamp_cursor_valid();
    ed.cursor.preferred_col = ed.cursor.visual_col;
}

pub(crate) fn move_word_forward(ed: &mut LineEditor, count: u16) {
    let mut pos = ed.cursor.byte_pos;
    for _ in 0..count.max(1) {
        pos = word_forward_pos(&ed.buf, pos);
    }
    ed.cursor.byte_pos = pos;
    ed.clamp_cursor_valid();
    ed.cursor.preferred_col = ed.cursor.visual_col;
}

fn kill_prev_word(ed: &mut LineEditor) {
    let start = word_back_pos(&ed.buf, ed.cursor.byte_pos);
    if start < ed.cursor.byte_pos {
        crate::editor::push_undo(ed);
        ed.vi.register = ed
            .buf
            .get(start..ed.cursor.byte_pos)
            .unwrap_or("")
            .to_string();
        ed.vi.linewise = false;
        ed.buf.drain(start..ed.cursor.byte_pos);
        ed.cursor.byte_pos = start;
        ed.recompute_cursor(true);
    }
}

fn kill_to_row_start(ed: &mut LineEditor) {
    let start = row_bounds(&ed.buf, ed.cursor.row).0;
    if start < ed.cursor.byte_pos {
        crate::editor::push_undo(ed);
        ed.vi.register = ed
            .buf
            .get(start..ed.cursor.byte_pos)
            .unwrap_or("")
            .to_string();
        ed.vi.linewise = false;
        ed.buf.drain(start..ed.cursor.byte_pos);
        ed.cursor.byte_pos = start;
        ed.recompute_cursor(true);
    }
}

fn kill_to_row_end(ed: &mut LineEditor) {
    let (_, end) = row_bounds(&ed.buf, ed.cursor.row);
    if ed.cursor.byte_pos < end {
        crate::editor::push_undo(ed);
        ed.vi.register = ed
            .buf
            .get(ed.cursor.byte_pos..end)
            .unwrap_or("")
            .to_string();
        ed.vi.linewise = false;
        ed.buf.drain(ed.cursor.byte_pos..end);
        ed.clamp_cursor_valid();
        ed.cursor.preferred_col = ed.cursor.visual_col;
    }
}

pub(crate) fn row_bounds(buf: &str, target_row: u16) -> (usize, usize) {
    let mut cur_row: u16 = 0;
    let mut start: usize = 0;
    for (idx, b) in buf.bytes().enumerate() {
        if b == b'\n' {
            if cur_row == target_row {
                return (start, idx);
            }
            cur_row = cur_row.saturating_add(1);
            start = idx.saturating_add(1);
        }
    }
    (start, buf.len())
}

pub(crate) fn prev_grapheme_pos(buf: &str, pos: usize) -> usize {
    let prefix = buf.get(..pos.min(buf.len())).unwrap_or("");
    prefix
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(idx, _)| idx)
}

pub(crate) fn next_grapheme_pos(buf: &str, pos: usize) -> usize {
    let clamped = pos.min(buf.len());
    let rest = buf.get(clamped..).unwrap_or("");
    rest.graphemes(true)
        .next()
        .map_or(buf.len(), |g| clamped.saturating_add(g.len()))
}

pub(crate) fn snap_to_grapheme_boundary(buf: &str, pos: usize) -> usize {
    if pos >= buf.len() {
        return buf.len();
    }
    let mut last_valid: usize = 0;
    for (idx, _) in buf.grapheme_indices(true) {
        if idx == pos {
            return pos;
        }
        if idx > pos {
            return last_valid;
        }
        last_valid = idx;
    }
    last_valid
}

pub(crate) fn clamp_normal_row_end(buf: &str, pos: usize) -> usize {
    let before = buf.get(..pos.min(buf.len())).unwrap_or("");
    let row = u16::try_from(before.bytes().filter(|&b| b == b'\n').count()).unwrap_or(u16::MAX);
    let (start, end) = row_bounds(buf, row);
    if start == end {
        return start;
    }
    if pos >= end {
        prev_grapheme_pos(buf, end)
    } else {
        pos
    }
}

pub(crate) fn word_back_pos(buf: &str, pos: usize) -> usize {
    let bytes = buf.as_bytes();
    let mut i = pos.min(bytes.len());
    while i > 0
        && bytes
            .get(i.saturating_sub(1))
            .is_some_and(u8::is_ascii_whitespace)
    {
        i = i.saturating_sub(1);
    }
    while i > 0
        && bytes
            .get(i.saturating_sub(1))
            .is_some_and(|b| !b.is_ascii_whitespace())
    {
        i = i.saturating_sub(1);
    }
    snap_to_grapheme_boundary(buf, i)
}

pub(crate) fn word_forward_pos(buf: &str, pos: usize) -> usize {
    let bytes = buf.as_bytes();
    let mut i = pos.min(bytes.len());
    while bytes.get(i).is_some_and(|b| !b.is_ascii_whitespace()) {
        i = i.saturating_add(1);
    }
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        i = i.saturating_add(1);
    }
    snap_to_grapheme_boundary(buf, i.min(bytes.len()))
}

pub(crate) fn next_ghost_word_end(suffix: &str) -> usize {
    let bytes = suffix.as_bytes();
    let mut i: usize = 0;
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        i = i.saturating_add(1);
    }
    while bytes
        .get(i)
        .is_some_and(|&b| !b.is_ascii_whitespace() && b != b'/')
    {
        i = i.saturating_add(1);
    }
    if bytes.get(i) == Some(&b'/') {
        i = i.saturating_add(1);
    }
    i
}
