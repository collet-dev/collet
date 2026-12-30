//! Vi text-objects, intra-line char search (`f/F/t/T`), bracket matching (`%`),
//! Visual selection, and register paste/repeat helpers for [`LineEditor`].

use collet_tui::KeyCode;

use crate::bash_highlight::find_matching_bracket;
use crate::editor::{DotAction, EditorEffect, LineEditor, ViOp, ViSubmode};
use crate::editor_ops::{
    clamp_normal_row_end, move_down_or_history, move_left, move_right, move_up_or_history,
    next_grapheme_pos, prev_grapheme_pos, row_bounds, word_back_pos, word_forward_pos,
};

pub(crate) fn handle_text_object(
    ed: &mut LineEditor,
    code: KeyCode,
    op: ViOp,
    around: bool,
) -> EditorEffect {
    ed.vi_mode = ViSubmode::Normal;
    let KeyCode::Char(obj) = code else {
        return EditorEffect::None;
    };
    let range = match obj {
        'w' | 'W' => word_text_object(&ed.buf, ed.cursor.byte_pos, around),
        '"' | '\'' | '`' => quote_text_object(&ed.buf, ed.cursor.byte_pos, obj, around),
        ')' | '(' | 'b' => delim_text_object(&ed.buf, ed.cursor.byte_pos, b'(', b')', around),
        ']' | '[' => delim_text_object(&ed.buf, ed.cursor.byte_pos, b'[', b']', around),
        '}' | '{' | 'B' => delim_text_object(&ed.buf, ed.cursor.byte_pos, b'{', b'}', around),
        _ => None,
    };
    match range {
        Some((lo, hi)) => apply_range_op(ed, lo, hi, op, false),
        None => EditorEffect::None,
    }
}

pub(crate) fn handle_visual(
    ed: &mut LineEditor,
    code: KeyCode,
    anchor: usize,
    linewise: bool,
) -> EditorEffect {
    match code {
        KeyCode::Escape => {
            ed.vi_mode = ViSubmode::Normal;
            EditorEffect::None
        }
        KeyCode::Char('h') | KeyCode::Left => {
            move_left(ed, 1);
            EditorEffect::None
        }
        KeyCode::Char('l') | KeyCode::Right => {
            move_right(ed, 1);
            EditorEffect::None
        }
        KeyCode::Char('j') | KeyCode::Down => {
            let _ = move_down_or_history(ed);
            EditorEffect::None
        }
        KeyCode::Char('k') | KeyCode::Up => {
            let _ = move_up_or_history(ed);
            EditorEffect::None
        }
        KeyCode::Char('w' | 'W') => {
            crate::editor_ops::move_word_forward(ed, 1);
            EditorEffect::None
        }
        KeyCode::Char('b' | 'B') => {
            crate::editor_ops::move_word_back(ed, 1);
            EditorEffect::None
        }
        KeyCode::Char('e' | 'E') => {
            let pos = word_end_pos(&ed.buf, ed.cursor.byte_pos, 1);
            ed.cursor.byte_pos = prev_grapheme_pos(&ed.buf, pos);
            ed.clamp_cursor_valid();
            ed.cursor.preferred_col = ed.cursor.visual_col;
            EditorEffect::None
        }
        KeyCode::Char('0') | KeyCode::Home => {
            crate::editor_ops::move_row_start(ed);
            EditorEffect::None
        }
        KeyCode::Char('$') | KeyCode::End => {
            crate::editor_ops::move_row_end(ed);
            EditorEffect::None
        }
        KeyCode::Char('v') if !linewise => {
            ed.vi_mode = ViSubmode::Normal;
            EditorEffect::None
        }
        KeyCode::Char('V') if linewise => {
            ed.vi_mode = ViSubmode::Normal;
            EditorEffect::None
        }
        KeyCode::Char(op_ch @ ('d' | 'c' | 'y')) => {
            let op = match op_ch {
                'd' => ViOp::Delete,
                'c' => ViOp::Change,
                _ => ViOp::Yank,
            };
            let (lo, hi) = visual_bounds(ed, anchor, linewise);
            ed.vi_mode = ViSubmode::Normal;
            apply_range_op(ed, lo, hi, op, linewise)
        }
        _ => EditorEffect::None,
    }
}

fn visual_bounds(ed: &LineEditor, anchor: usize, linewise: bool) -> (usize, usize) {
    if linewise {
        let r1 = u16::try_from(anchor).unwrap_or(0);
        let r2 = ed.cursor.row;
        let (r_lo, r_hi) = if r1 <= r2 { (r1, r2) } else { (r2, r1) };
        (row_bounds(&ed.buf, r_lo).0, row_bounds(&ed.buf, r_hi).1)
    } else {
        let cur = ed.cursor.byte_pos;
        let (lo, hi_start) = if anchor <= cur {
            (anchor, cur)
        } else {
            (cur, anchor)
        };
        (lo, next_grapheme_pos(&ed.buf, hi_start))
    }
}

pub(crate) fn apply_range_op(
    ed: &mut LineEditor,
    lo: usize,
    hi: usize,
    op: ViOp,
    linewise: bool,
) -> EditorEffect {
    let clamped_hi = hi.min(ed.buf.len());
    let clamped_lo = lo.min(clamped_hi);
    let yanked = ed.buf.get(clamped_lo..clamped_hi).unwrap_or("").to_string();
    ed.vi.register = yanked.clone();
    ed.vi.linewise = linewise;
    match op {
        ViOp::Yank => {
            ed.vi_mode = ViSubmode::Normal;
            EditorEffect::YankOsc52(yanked)
        }
        ViOp::Delete => {
            crate::editor::push_undo(ed);
            ed.buf.drain(clamped_lo..clamped_hi);
            ed.cursor.byte_pos = clamped_lo;
            ed.vi_mode = ViSubmode::Normal;
            ed.clamp_cursor_valid();
            ed.cursor.preferred_col = ed.cursor.visual_col;
            EditorEffect::None
        }
        ViOp::Change => {
            crate::editor::push_undo(ed);
            ed.buf.drain(clamped_lo..clamped_hi);
            ed.cursor.byte_pos = clamped_lo;
            ed.vi_mode = ViSubmode::Insert;
            ed.recompute_cursor(true);
            EditorEffect::None
        }
    }
}

pub(crate) fn handle_find_char(
    ed: &mut LineEditor,
    code: KeyCode,
    forward: bool,
    till: bool,
    op: Option<ViOp>,
    count: u16,
) -> EditorEffect {
    ed.vi_mode = ViSubmode::Normal;
    let KeyCode::Char(target) = code else {
        return EditorEffect::None;
    };
    ed.vi.last_find = Some((target, forward, till));
    apply_find_motion(ed, target, forward, till, op, count)
}

pub(crate) fn repeat_find(ed: &mut LineEditor, invert: bool) {
    let Some((ch, fwd, till)) = ed.vi.last_find else {
        return;
    };
    let forward = if invert { !fwd } else { fwd };
    let _ = apply_find_motion(ed, ch, forward, till, None, 1);
}

fn apply_find_motion(
    ed: &mut LineEditor,
    target: char,
    forward: bool,
    till: bool,
    op: Option<ViOp>,
    count: u16,
) -> EditorEffect {
    let (row_start, row_end) = row_bounds(&ed.buf, ed.cursor.row);
    let Some(hit) = find_char_in_row(
        &ed.buf,
        row_start,
        row_end,
        ed.cursor.byte_pos,
        target,
        forward,
        count,
    ) else {
        return EditorEffect::None;
    };
    let dest = if till {
        if forward {
            prev_grapheme_pos(&ed.buf, hit)
        } else {
            next_grapheme_pos(&ed.buf, hit)
        }
    } else {
        hit
    };
    if let Some(op_kind) = op {
        let (lo, hi) = if ed.cursor.byte_pos <= dest {
            (ed.cursor.byte_pos, next_grapheme_pos(&ed.buf, dest))
        } else {
            (dest, ed.cursor.byte_pos)
        };
        return apply_range_op(ed, lo, hi, op_kind, false);
    }
    ed.cursor.byte_pos = clamp_normal_row_end(&ed.buf, dest);
    ed.recompute_cursor(true);
    EditorEffect::None
}

fn find_char_in_row(
    buf: &str,
    row_start: usize,
    row_end: usize,
    cursor: usize,
    target: char,
    forward: bool,
    count: u16,
) -> Option<usize> {
    let mut remaining = count.max(1);
    if forward {
        let after = next_grapheme_pos(buf, cursor).min(row_end);
        let slice = buf.get(after..row_end)?;
        for (rel, ch) in slice.char_indices() {
            if ch == target {
                remaining = remaining.saturating_sub(1);
                if remaining == 0 {
                    return Some(after.saturating_add(rel));
                }
            }
        }
    } else {
        let slice = buf.get(row_start..cursor)?;
        for (rel, ch) in slice.char_indices().rev() {
            if ch == target {
                remaining = remaining.saturating_sub(1);
                if remaining == 0 {
                    return Some(row_start.saturating_add(rel));
                }
            }
        }
    }
    None
}

pub(crate) fn jump_matching_bracket(ed: &mut LineEditor) {
    let Some((a, b)) = find_matching_bracket(ed.buf.as_bytes(), ed.cursor.byte_pos) else {
        return;
    };
    let dest = if ed.cursor.byte_pos == a { b } else { a };
    ed.cursor.byte_pos = clamp_normal_row_end(&ed.buf, dest);
    ed.recompute_cursor(true);
}

pub(crate) fn resolve_motion_end(ed: &LineEditor, code: KeyCode, count: u16) -> Option<usize> {
    match code {
        KeyCode::Char('w' | 'W') => {
            let mut pos = ed.cursor.byte_pos;
            for _ in 0..count {
                pos = word_forward_pos(&ed.buf, pos);
            }
            Some(pos)
        }
        KeyCode::Char('b' | 'B') => {
            let mut pos = ed.cursor.byte_pos;
            for _ in 0..count {
                pos = word_back_pos(&ed.buf, pos);
            }
            Some(pos)
        }
        KeyCode::Char('e' | 'E') => Some(word_end_pos(&ed.buf, ed.cursor.byte_pos, count)),
        KeyCode::Char('$') => Some(row_bounds(&ed.buf, ed.cursor.row).1),
        KeyCode::Char('0') => Some(row_bounds(&ed.buf, ed.cursor.row).0),
        KeyCode::Char('l') => {
            let mut pos = ed.cursor.byte_pos;
            let end = row_bounds(&ed.buf, ed.cursor.row).1;
            for _ in 0..count {
                if pos < end {
                    pos = next_grapheme_pos(&ed.buf, pos);
                }
            }
            Some(pos)
        }
        KeyCode::Char('h') => {
            let mut pos = ed.cursor.byte_pos;
            let start = row_bounds(&ed.buf, ed.cursor.row).0;
            for _ in 0..count {
                if pos > start {
                    pos = prev_grapheme_pos(&ed.buf, pos);
                }
            }
            Some(pos)
        }
        _ => None,
    }
}

pub(crate) fn word_end_pos(buf: &str, start: usize, count: u16) -> usize {
    let bytes = buf.as_bytes();
    let mut i = start.min(bytes.len());
    for _ in 0..count.max(1) {
        if i < bytes.len() {
            i = i.saturating_add(1);
        }
        while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
            i = i.saturating_add(1);
        }
        while bytes.get(i).is_some_and(|b| !b.is_ascii_whitespace()) {
            i = i.saturating_add(1);
        }
    }
    i.min(bytes.len())
}

pub(crate) fn paste_register(ed: &mut LineEditor, after: bool) {
    if ed.vi.register.is_empty() {
        return;
    }
    crate::editor::push_undo(ed);
    let text = ed.vi.register.clone();
    let pos = if after {
        let (_, end) = row_bounds(&ed.buf, ed.cursor.row);
        if ed.cursor.byte_pos < end {
            next_grapheme_pos(&ed.buf, ed.cursor.byte_pos)
        } else {
            end
        }
    } else {
        ed.cursor.byte_pos
    };
    ed.buf.insert_str(pos, &text);
    ed.cursor.byte_pos = pos.saturating_add(text.len());
    ed.clamp_cursor_valid();
    ed.cursor.preferred_col = ed.cursor.visual_col;
}

pub(crate) fn linewise_range(ed: &LineEditor, count: u16) -> (usize, usize) {
    let start = row_bounds(&ed.buf, ed.cursor.row).0;
    let last_row = u16::try_from(ed.line_count().saturating_sub(1)).unwrap_or(0);
    let end_row = ed
        .cursor
        .row
        .saturating_add(count.saturating_sub(1))
        .min(last_row);
    (start, row_bounds(&ed.buf, end_row).1)
}

pub(crate) fn linewise_range_with_nl(ed: &LineEditor, count: u16) -> (usize, usize) {
    let (mut start, mut end) = linewise_range(ed, count);
    if ed.buf.as_bytes().get(end) == Some(&b'\n') {
        end = end.saturating_add(1);
    } else if start > 0 && ed.buf.as_bytes().get(start.saturating_sub(1)) == Some(&b'\n') {
        start = start.saturating_sub(1);
    }
    (start, end)
}

pub(crate) fn repeat_dot(ed: &mut LineEditor) {
    match ed.vi.last_dot.clone() {
        Some(DotAction::DeleteChar(n)) => delete_chars_n(ed, n),
        Some(DotAction::DeleteLine(n)) => {
            let (s, e) = linewise_range_with_nl(ed, n);
            let _ = apply_range_op(ed, s, e, ViOp::Delete, true);
        }
        Some(DotAction::InsertText(t)) => ed.handle_paste(&t),
        None => {}
    }
}

pub(crate) fn delete_chars_n(ed: &mut LineEditor, count: u16) {
    let (_, row_end) = row_bounds(&ed.buf, ed.cursor.row);
    let mut hi = ed.cursor.byte_pos;
    for _ in 0..count.max(1) {
        if hi >= row_end {
            break;
        }
        hi = next_grapheme_pos(&ed.buf, hi);
    }
    if hi > ed.cursor.byte_pos {
        let _ = apply_range_op(ed, ed.cursor.byte_pos, hi, ViOp::Delete, false);
    }
}

fn word_text_object(buf: &str, pos: usize, around: bool) -> Option<(usize, usize)> {
    let bytes = buf.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let idx = pos.min(bytes.len().saturating_sub(1));
    let mut lo = idx;
    while lo > 0
        && bytes
            .get(lo.saturating_sub(1))
            .is_some_and(|b| !b.is_ascii_whitespace())
    {
        lo = lo.saturating_sub(1);
    }
    let mut hi = idx;
    while bytes.get(hi).is_some_and(|b| !b.is_ascii_whitespace()) {
        hi = hi.saturating_add(1);
    }
    if around {
        while bytes.get(hi).is_some_and(|&b| b == b' ' || b == b'\t') {
            hi = hi.saturating_add(1);
        }
    }
    (lo < hi).then_some((lo, hi))
}

fn quote_text_object(buf: &str, pos: usize, q: char, around: bool) -> Option<(usize, usize)> {
    let qb = u8::try_from(q as u32).ok()?;
    let bytes = buf.as_bytes();
    let mut lo = None;
    for i in (0..=pos.min(bytes.len().saturating_sub(1))).rev() {
        if bytes.get(i) == Some(&qb) {
            lo = Some(i);
            break;
        }
    }
    let open = lo?;
    let mut close = None;
    for i in open.saturating_add(1)..bytes.len() {
        if bytes.get(i) == Some(&qb) {
            close = Some(i);
            break;
        }
    }
    let end = close?;
    if around {
        Some((open, end.saturating_add(1)))
    } else {
        Some((open.saturating_add(1), end))
    }
}

fn delim_text_object(
    buf: &str,
    pos: usize,
    open: u8,
    close: u8,
    around: bool,
) -> Option<(usize, usize)> {
    let bytes = buf.as_bytes();
    let mut lo = None;
    let mut depth: u32 = 0;
    for i in (0..=pos.min(bytes.len().saturating_sub(1))).rev() {
        let &b = bytes.get(i)?;
        if b == close && i != pos {
            depth = depth.saturating_add(1);
        } else if b == open {
            if depth == 0 {
                lo = Some(i);
                break;
            }
            depth = depth.saturating_sub(1);
        }
    }
    let start = lo?;
    let mut rdepth: u32 = 1;
    let mut end = None;
    for i in start.saturating_add(1)..bytes.len() {
        let &b = bytes.get(i)?;
        if b == open {
            rdepth = rdepth.saturating_add(1);
        } else if b == close {
            rdepth = rdepth.saturating_sub(1);
            if rdepth == 0 {
                end = Some(i);
                break;
            }
        }
    }
    let close_idx = end?;
    if around {
        Some((start, close_idx.saturating_add(1)))
    } else {
        Some((start.saturating_add(1), close_idx))
    }
}
