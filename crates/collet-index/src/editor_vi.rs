//! Modal Vi Normal & Operator-Pending dispatch for [`LineEditor`] (RFC-0004 §2.4.3).

use collet_tui::{KeyCode, Modifiers};

use crate::editor::{DotAction, EditorEffect, LineEditor, ViOp, ViSubmode};
use crate::editor_ops::{
    delete_grapheme_back, handle_smart_enter, insert_newline_indented, move_down_or_history,
    move_left, move_right, move_row_end, move_row_start, move_to_row, move_up_or_history,
    move_word_back, move_word_forward, next_grapheme_pos, prev_grapheme_pos, row_bounds,
};
use crate::editor_textobj::{
    apply_range_op, delete_chars_n, handle_find_char, handle_text_object, handle_visual,
    jump_matching_bracket, linewise_range, linewise_range_with_nl, paste_register, repeat_dot,
    repeat_find, resolve_motion_end, word_end_pos,
};

const MAX_VI_COUNT: u16 = 4096;

pub(crate) fn handle_vi_normal_key(
    ed: &mut LineEditor,
    code: KeyCode,
    mods: Modifiers,
) -> EditorEffect {
    if mods.ctrl {
        return handle_vi_ctrl(ed, code);
    }
    match ed.vi_mode {
        ViSubmode::ReplaceChar => {
            handle_replace_char(ed, code);
            EditorEffect::None
        }
        ViSubmode::PendingG => {
            handle_pending_g(ed, code);
            EditorEffect::None
        }
        ViSubmode::FindChar {
            forward,
            till,
            op,
            count,
        } => handle_find_char(ed, code, forward, till, op, count),
        ViSubmode::OperatorPending(op, count) => handle_operator_pending(ed, code, op, count),
        ViSubmode::OperatorTextObj { op, around, .. } => handle_text_object(ed, code, op, around),
        ViSubmode::VisualChar(anchor) => handle_visual(ed, code, anchor, false),
        ViSubmode::VisualLine(anchor_row) => handle_visual(ed, code, usize::from(anchor_row), true),
        ViSubmode::Normal => handle_plain_normal(ed, code),
        ViSubmode::Insert => EditorEffect::None,
    }
}

fn handle_vi_ctrl(ed: &mut LineEditor, code: KeyCode) -> EditorEffect {
    match code {
        KeyCode::Char('r') => {
            ed.redo();
            EditorEffect::None
        }
        KeyCode::Char('l') => EditorEffect::ClearScreen,
        KeyCode::Char('c') => EditorEffect::Interrupt,
        _ => EditorEffect::None,
    }
}

fn take_count(ed: &mut LineEditor) -> u16 {
    let c = ed.vi.count.max(1);
    ed.vi.count = 0;
    c
}

fn push_count_digit(ed: &mut LineEditor, digit: char) {
    let d = u16::try_from(digit.to_digit(10).unwrap_or(0)).unwrap_or(0);
    ed.vi.count = ed
        .vi
        .count
        .saturating_mul(10)
        .saturating_add(d)
        .min(MAX_VI_COUNT);
}

fn handle_plain_normal(ed: &mut LineEditor, code: KeyCode) -> EditorEffect {
    match code {
        KeyCode::Char(d @ '1'..='9') => {
            push_count_digit(ed, d);
            EditorEffect::None
        }
        KeyCode::Char('0') if ed.vi.count > 0 => {
            push_count_digit(ed, '0');
            EditorEffect::None
        }
        KeyCode::Char('0') | KeyCode::Home => {
            ed.vi.count = 0;
            move_row_start(ed);
            EditorEffect::None
        }
        KeyCode::Char('^') => {
            ed.vi.count = 0;
            move_first_non_ws(ed);
            EditorEffect::None
        }
        KeyCode::Char('$') | KeyCode::End => {
            ed.vi.count = 0;
            move_row_end(ed);
            EditorEffect::None
        }
        KeyCode::Char('h') | KeyCode::Left => {
            let n = take_count(ed);
            move_left(ed, n);
            EditorEffect::None
        }
        KeyCode::Char('l') | KeyCode::Right => {
            let n = take_count(ed);
            move_right(ed, n);
            EditorEffect::None
        }
        KeyCode::Char('k') | KeyCode::Up => move_vertical_n(ed, true),
        KeyCode::Char('j') | KeyCode::Down => move_vertical_n(ed, false),
        KeyCode::Char('w' | 'W') => {
            let n = take_count(ed);
            move_word_forward(ed, n);
            EditorEffect::None
        }
        KeyCode::Char('b' | 'B') => {
            let n = take_count(ed);
            move_word_back(ed, n);
            EditorEffect::None
        }
        KeyCode::Char('e' | 'E') => {
            let n = take_count(ed);
            move_word_end(ed, n);
            EditorEffect::None
        }
        KeyCode::Char('g') => {
            ed.vi_mode = ViSubmode::PendingG;
            EditorEffect::None
        }
        KeyCode::Char('G') => {
            let last = u16::try_from(ed.line_count().saturating_sub(1)).unwrap_or(u16::MAX);
            ed.vi.count = 0;
            move_to_row(ed, last);
            EditorEffect::None
        }
        KeyCode::Char('/') => {
            ed.vi.count = 0;
            EditorEffect::OpenHistoryDrawer
        }
        KeyCode::Enter => handle_smart_enter(ed),
        other => handle_normal_edits(ed, other),
    }
}

fn handle_normal_edits(ed: &mut LineEditor, code: KeyCode) -> EditorEffect {
    match code {
        KeyCode::Char('i') => {
            ed.vi.count = 0;
            ed.vi_mode = ViSubmode::Insert;
            EditorEffect::None
        }
        KeyCode::Char('a') => {
            ed.vi.count = 0;
            let (_, end) = row_bounds(&ed.buf, ed.cursor.row);
            if ed.cursor.byte_pos < end {
                ed.cursor.byte_pos = next_grapheme_pos(&ed.buf, ed.cursor.byte_pos);
            }
            ed.vi_mode = ViSubmode::Insert;
            ed.recompute_cursor(true);
            EditorEffect::None
        }
        KeyCode::Char('I') => {
            ed.vi.count = 0;
            move_first_non_ws(ed);
            ed.vi_mode = ViSubmode::Insert;
            EditorEffect::None
        }
        KeyCode::Char('A') => {
            ed.vi.count = 0;
            ed.cursor.byte_pos = row_bounds(&ed.buf, ed.cursor.row).1;
            ed.vi_mode = ViSubmode::Insert;
            ed.recompute_cursor(true);
            EditorEffect::None
        }
        KeyCode::Char('o') => {
            ed.vi.count = 0;
            ed.cursor.byte_pos = row_bounds(&ed.buf, ed.cursor.row).1;
            ed.vi_mode = ViSubmode::Insert;
            insert_newline_indented(ed);
            EditorEffect::None
        }
        KeyCode::Char('O') => {
            open_line_above(ed);
            EditorEffect::None
        }
        KeyCode::Char('x') => {
            let n = take_count(ed);
            delete_chars_n(ed, n);
            ed.vi.last_dot = Some(DotAction::DeleteChar(n));
            EditorEffect::None
        }
        KeyCode::Char('X') => {
            let n = take_count(ed);
            for _ in 0..n {
                delete_grapheme_back(ed);
            }
            ed.clamp_cursor_valid();
            EditorEffect::None
        }
        KeyCode::Char('s') => {
            let n = take_count(ed);
            delete_chars_n(ed, n);
            ed.vi_mode = ViSubmode::Insert;
            EditorEffect::None
        }
        KeyCode::Char('S') => {
            let n = take_count(ed);
            let (s, e) = linewise_range(ed, n);
            apply_range_op(ed, s, e, ViOp::Change, false)
        }
        KeyCode::Char('D') => {
            ed.vi.count = 0;
            let (_, end) = row_bounds(&ed.buf, ed.cursor.row);
            apply_range_op(ed, ed.cursor.byte_pos, end, ViOp::Delete, false)
        }
        KeyCode::Char('C') => {
            ed.vi.count = 0;
            let (_, end) = row_bounds(&ed.buf, ed.cursor.row);
            apply_range_op(ed, ed.cursor.byte_pos, end, ViOp::Change, false)
        }
        KeyCode::Char('~') => {
            toggle_case_at_cursor(ed);
            EditorEffect::None
        }
        KeyCode::Char('r') => {
            ed.vi_mode = ViSubmode::ReplaceChar;
            EditorEffect::None
        }
        KeyCode::Char('u') => {
            ed.vi.count = 0;
            ed.undo();
            EditorEffect::None
        }
        KeyCode::Char('p') => {
            paste_register(ed, true);
            EditorEffect::None
        }
        KeyCode::Char('P') => {
            paste_register(ed, false);
            EditorEffect::None
        }
        KeyCode::Char('.') => {
            repeat_dot(ed);
            EditorEffect::None
        }
        other => handle_normal_modes(ed, other),
    }
}

fn handle_normal_modes(ed: &mut LineEditor, code: KeyCode) -> EditorEffect {
    match code {
        KeyCode::Char('d') => {
            let c = take_count(ed);
            ed.vi_mode = ViSubmode::OperatorPending(ViOp::Delete, c);
        }
        KeyCode::Char('c') => {
            let c = take_count(ed);
            ed.vi_mode = ViSubmode::OperatorPending(ViOp::Change, c);
        }
        KeyCode::Char('y') => {
            let c = take_count(ed);
            ed.vi_mode = ViSubmode::OperatorPending(ViOp::Yank, c);
        }
        KeyCode::Char('v') => {
            ed.vi.count = 0;
            ed.vi_mode = ViSubmode::VisualChar(ed.cursor.byte_pos);
        }
        KeyCode::Char('V') => {
            ed.vi.count = 0;
            ed.vi_mode = ViSubmode::VisualLine(ed.cursor.row);
        }
        KeyCode::Char('f') => start_find(ed, true, false, None),
        KeyCode::Char('F') => start_find(ed, false, false, None),
        KeyCode::Char('t') => start_find(ed, true, true, None),
        KeyCode::Char('T') => start_find(ed, false, true, None),
        KeyCode::Char(';') => repeat_find(ed, false),
        KeyCode::Char(',') => repeat_find(ed, true),
        KeyCode::Char('%') => jump_matching_bracket(ed),
        KeyCode::Escape => {
            ed.vi.count = 0;
            ed.vi_mode = ViSubmode::Normal;
        }
        _ => ed.vi.count = 0,
    }
    EditorEffect::None
}

fn handle_operator_pending(
    ed: &mut LineEditor,
    code: KeyCode,
    op: ViOp,
    count: u16,
) -> EditorEffect {
    match code {
        KeyCode::Char(d @ '1'..='9') => {
            push_count_digit(ed, d);
            EditorEffect::None
        }
        KeyCode::Char('i') => {
            let total = count.saturating_mul(take_count(ed)).min(MAX_VI_COUNT);
            ed.vi_mode = ViSubmode::OperatorTextObj {
                op,
                count: total,
                around: false,
            };
            EditorEffect::None
        }
        KeyCode::Char('a') => {
            let total = count.saturating_mul(take_count(ed)).min(MAX_VI_COUNT);
            ed.vi_mode = ViSubmode::OperatorTextObj {
                op,
                count: total,
                around: true,
            };
            EditorEffect::None
        }
        KeyCode::Char('d') if op == ViOp::Delete => {
            let n = count.saturating_mul(take_count(ed)).min(MAX_VI_COUNT);
            let (s, e) = linewise_range_with_nl(ed, n);
            ed.vi.last_dot = Some(DotAction::DeleteLine(n));
            apply_range_op(ed, s, e, ViOp::Delete, true)
        }
        KeyCode::Char('c') if op == ViOp::Change => {
            let n = count.saturating_mul(take_count(ed)).min(MAX_VI_COUNT);
            let (s, e) = linewise_range(ed, n);
            apply_range_op(ed, s, e, ViOp::Change, false)
        }
        KeyCode::Char('y') if op == ViOp::Yank => {
            let n = count.saturating_mul(take_count(ed)).min(MAX_VI_COUNT);
            let (s, e) = linewise_range(ed, n);
            apply_range_op(ed, s, e, ViOp::Yank, true)
        }
        KeyCode::Char('f') => {
            start_find(ed, true, false, Some(op));
            EditorEffect::None
        }
        KeyCode::Char('t') => {
            start_find(ed, true, true, Some(op));
            EditorEffect::None
        }
        KeyCode::Escape => {
            ed.vi.count = 0;
            ed.vi_mode = ViSubmode::Normal;
            EditorEffect::None
        }
        motion => {
            let total = count.saturating_mul(take_count(ed)).min(MAX_VI_COUNT);
            let start = ed.cursor.byte_pos;
            let end = resolve_motion_end(ed, motion, total);
            ed.vi_mode = ViSubmode::Normal;
            if let Some(target) = end {
                let (lo, hi) = if start <= target {
                    (start, target)
                } else {
                    (target, start)
                };
                apply_range_op(ed, lo, hi, op, false)
            } else {
                EditorEffect::None
            }
        }
    }
}

fn move_vertical_n(ed: &mut LineEditor, up: bool) -> EditorEffect {
    let n = take_count(ed);
    for _ in 0..n {
        let eff = if up {
            move_up_or_history(ed)
        } else {
            move_down_or_history(ed)
        };
        if eff != EditorEffect::None {
            return eff;
        }
    }
    EditorEffect::None
}

fn move_first_non_ws(ed: &mut LineEditor) {
    let (start, end) = row_bounds(&ed.buf, ed.cursor.row);
    let line = ed.buf.get(start..end).unwrap_or("");
    let off = line
        .bytes()
        .position(|b| b != b' ' && b != b'\t')
        .unwrap_or(0);
    ed.cursor.byte_pos = start.saturating_add(off);
    ed.clamp_cursor_valid();
    ed.cursor.preferred_col = ed.cursor.visual_col;
}

fn move_word_end(ed: &mut LineEditor, count: u16) {
    let pos = word_end_pos(&ed.buf, ed.cursor.byte_pos, count);
    ed.cursor.byte_pos = prev_grapheme_pos(&ed.buf, pos);
    ed.clamp_cursor_valid();
    ed.cursor.preferred_col = ed.cursor.visual_col;
}

fn open_line_above(ed: &mut LineEditor) {
    ed.vi.count = 0;
    crate::editor::push_undo(ed);
    let start = row_bounds(&ed.buf, ed.cursor.row).0;
    ed.buf.insert(start, '\n');
    ed.cursor.byte_pos = start;
    ed.vi_mode = ViSubmode::Insert;
    ed.recompute_cursor(true);
}

fn toggle_case_at_cursor(ed: &mut LineEditor) {
    let pos = ed.cursor.byte_pos;
    let Some(ch) = ed.buf.get(pos..).and_then(|s| s.chars().next()) else {
        return;
    };
    let swapped = if ch.is_ascii_lowercase() {
        ch.to_ascii_uppercase()
    } else if ch.is_ascii_uppercase() {
        ch.to_ascii_lowercase()
    } else {
        ch
    };
    crate::editor::push_undo(ed);
    let next = pos.saturating_add(ch.len_utf8());
    ed.buf.replace_range(pos..next, &swapped.to_string());
    move_right(ed, 1);
}

fn handle_replace_char(ed: &mut LineEditor, code: KeyCode) {
    ed.vi_mode = ViSubmode::Normal;
    let KeyCode::Char(ch) = code else {
        return;
    };
    let pos = ed.cursor.byte_pos;
    let (_, row_end) = row_bounds(&ed.buf, ed.cursor.row);
    if pos >= row_end {
        return;
    }
    crate::editor::push_undo(ed);
    let next = next_grapheme_pos(&ed.buf, pos);
    ed.buf.replace_range(pos..next, &ch.to_string());
    ed.clamp_cursor_valid();
}

fn handle_pending_g(ed: &mut LineEditor, code: KeyCode) {
    ed.vi_mode = ViSubmode::Normal;
    if code == KeyCode::Char('g') {
        ed.vi.count = 0;
        move_to_row(ed, 0);
    }
}

fn start_find(ed: &mut LineEditor, forward: bool, till: bool, op: Option<ViOp>) {
    let count = take_count(ed);
    ed.vi_mode = ViSubmode::FindChar {
        forward,
        till,
        op,
        count,
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::KeymapMode;
    use crate::types::UndoCapacity;

    #[test]
    fn multiline_vi_ci_quote_and_undo_redo_work_end_to_end() {
        let mut ed = LineEditor::new(KeymapMode::Vi, UndoCapacity::DEFAULT);
        for ch in "for x in a b; do".chars() {
            ed.handle_key(KeyCode::Char(ch), Modifiers::NONE);
        }
        assert_eq!(
            ed.handle_key(KeyCode::Enter, Modifiers::NONE),
            EditorEffect::None
        );
        for ch in "echo \"hello\"".chars() {
            ed.handle_key(KeyCode::Char(ch), Modifiers::NONE);
        }
        assert_eq!(ed.line_count(), 2);

        ed.handle_key(KeyCode::Escape, Modifiers::NONE);
        assert!(ed.is_vi_normal_like());
        ed.handle_key(KeyCode::Char('h'), Modifiers::NONE);
        ed.handle_key(KeyCode::Char('c'), Modifiers::NONE);
        ed.handle_key(KeyCode::Char('i'), Modifiers::NONE);
        ed.handle_key(KeyCode::Char('"'), Modifiers::NONE);
        assert!(!ed.is_vi_normal_like());
        for ch in "world".chars() {
            ed.handle_key(KeyCode::Char(ch), Modifiers::NONE);
        }
        assert_eq!(ed.buffer(), "for x in a b; do\n  echo \"world\"");

        ed.handle_key(KeyCode::Escape, Modifiers::NONE);
        for _ in 0..6 {
            ed.handle_key(KeyCode::Char('u'), Modifiers::NONE);
        }
        assert_eq!(ed.buffer(), "for x in a b; do\n  echo \"hello\"");
    }
}
