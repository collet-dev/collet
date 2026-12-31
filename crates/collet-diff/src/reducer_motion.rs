//! Motion, operator-pending yank, text-object, and visual-mode dispatch for `SeamReducer`
//! (RFC-0014 §3, Issues #50 & #51).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_tui::{
    CANON_VISUAL_SELECT, CountPrefix, Intent, KeyCode, KeyPress, ScreenAnchor, format_copied_toast,
    osc52_sequence,
};

use crate::cursor::{CharFindKind, DiffPane, Pos};
use crate::cursor_nav::{
    align_cursor_row, anchor_row, place_cursor, place_row, reveal, settle, total_rows,
};
use crate::keymap as km;
use crate::line_source::{LineSource, char_class, run_end, run_start};
use crate::motions::{
    Landing, Motion, SpanKind, WordStep, apply_motion, inclusive_span, normalize, word_yank_landing,
};
use crate::reducer::{FocusPane, SeamAction, SeamState, SearchState};
use crate::reducer_keys::refresh_search;
use crate::row_text::{
    DocLines, extract_visual_chars, extract_visual_lines, row_for_line, row_text,
};
use crate::selection::{VisualKind, VisualSelection};
use crate::textobj::{TextObject, resolve_text_object};
use crate::virtual_index::ViewMode;

const fn word(step: WordStep, big: bool) -> Motion {
    Motion::Word { step, big }
}

/// Cursor motion bound to `intent`, if it is one. `None` for everything that cannot follow `y`.
fn motion_for(state: &SeamState, intent: Intent, count: CountPrefix) -> Option<Motion> {
    let last = total_rows(state).saturating_sub(1);
    let anchored = |a| Motion::GotoRow(anchor_row(state, a, count.or_one()));
    Some(match intent {
        Intent::MoveDown => Motion::Down,
        Intent::MoveUp => Motion::Up,
        Intent::Top => Motion::GotoRow(count.get().map_or(0, |n| row_for_line(state, n))),
        Intent::Bottom => Motion::GotoRow(count.get().map_or(last, |n| row_for_line(state, n))),
        Intent::Local(id) => match id {
            km::ACT_LEFT => Motion::Left,
            km::ACT_RIGHT => Motion::Right,
            km::ACT_LINE_START => Motion::LineStart,
            km::ACT_FIRST_NONBLANK => Motion::FirstNonBlank,
            km::ACT_LINE_END => Motion::LineEnd,
            km::ACT_WORD_NEXT => word(WordStep::NextStart, false),
            km::ACT_WORD_NEXT_BIG => word(WordStep::NextStart, true),
            km::ACT_WORD_PREV => word(WordStep::PrevStart, false),
            km::ACT_WORD_PREV_BIG => word(WordStep::PrevStart, true),
            km::ACT_WORD_END => word(WordStep::NextEnd, false),
            km::ACT_WORD_END_BIG => word(WordStep::NextEnd, true),
            km::ACT_WORD_BACK_END => word(WordStep::PrevEnd, false),
            km::ACT_WORD_BACK_END_BIG => word(WordStep::PrevEnd, true),
            km::ACT_FIND_NEXT | km::ACT_FIND_PREV => {
                let (kind, ch) = state.cursor.last_char_find?;
                Motion::Find {
                    kind: if id == km::ACT_FIND_NEXT {
                        kind
                    } else {
                        kind.reversed()
                    },
                    ch,
                    repeat: true,
                }
            }
            km::ACT_MATCH_BRACKET => Motion::MatchBracket,
            km::ACT_PARA_NEXT => Motion::Paragraph { forward: true },
            km::ACT_PARA_PREV => Motion::Paragraph { forward: false },
            km::ACT_SCREEN_TOP => anchored(ScreenAnchor::Top),
            km::ACT_SCREEN_MIDDLE => anchored(ScreenAnchor::Middle),
            km::ACT_SCREEN_BOTTOM => anchored(ScreenAnchor::Bottom),
            _ => return None,
        },
        _ => return None,
    })
}

fn land(state: &mut SeamState, motion: Motion, landing: Landing) {
    match motion {
        Motion::Up | Motion::Down | Motion::GotoRow(_) => place_row(state, landing.pos.row),
        Motion::LineEnd => {
            state.cursor.desired_col = u32::MAX;
            place_row(state, landing.pos.row);
        }
        _ => place_cursor(state, landing.pos),
    }
}

/// Run a resolved motion, or yank the text it covers while `y` is pending.
fn run_motion(
    state: &mut SeamState,
    motion: Motion,
    count: CountPrefix,
    op: Option<CountPrefix>,
    actions: &mut Vec<SeamAction>,
) {
    let n = op.unwrap_or(CountPrefix::NONE).combine(count).or_one();
    let from = state.cursor.pos();
    let src = DocLines::new(state);
    let landing = match motion {
        Motion::Word {
            step: WordStep::NextStart,
            big,
        } if op.is_some() => Some(word_yank_landing(&src, from, big, n)),
        _ => apply_motion(&src, from, state.cursor.desired_col, motion, n),
    };
    let Some(landing) = landing else {
        return;
    };
    if op.is_none() {
        land(state, motion, landing);
    } else if landing.span == SpanKind::Linewise {
        let (lo, hi) = normalize(from, landing.pos);
        // `yj` on the last row has nowhere to go, exactly like Vim.
        if lo.row != hi.row || !matches!(motion, Motion::Up | Motion::Down) {
            yank_rows(state, lo.row, hi.row, actions);
        }
    } else if let Some((lo, hi)) = inclusive_span(&src, from, landing) {
        yank_span(state, lo, hi, actions);
    }
}

pub(crate) fn emit_yank(
    state: &mut SeamState,
    (text, lines): (String, usize),
    actions: &mut Vec<SeamAction>,
) {
    if text.is_empty() {
        state.toast = Some("nothing to copy".to_string());
        return;
    }
    state.toast = Some(format_copied_toast(lines, text.chars().count()));
    actions.push(SeamAction::YankOsc52(osc52_sequence(&text)));
}

fn yank_rows(state: &mut SeamState, lo: u32, hi: u32, actions: &mut Vec<SeamAction>) {
    let copied = extract_visual_lines(state, lo, hi);
    if lo < state.cursor.row {
        place_row(state, lo);
    }
    emit_yank(state, copied, actions);
}

fn yank_span(state: &mut SeamState, lo: Pos, hi: Pos, actions: &mut Vec<SeamAction>) {
    let copied = extract_visual_chars(state, lo, hi);
    place_cursor(state, lo);
    emit_yank(state, copied, actions);
}

fn yank_line_count(state: &mut SeamState, count: CountPrefix, actions: &mut Vec<SeamAction>) {
    let lo = state.cursor.row;
    let last = total_rows(state).saturating_sub(1);
    let hi = lo
        .saturating_add(count.or_one().saturating_sub(1))
        .min(last);
    yank_rows(state, lo, hi, actions);
}

/// Yank and leave visual mode, optionally widening to whole rows. `false` when not in visual mode.
pub(crate) fn yank_visual(
    state: &mut SeamState,
    whole_rows: bool,
    actions: &mut Vec<SeamAction>,
) -> bool {
    let Some((lo, hi, kind)) = state.visual_span() else {
        return false;
    };
    state.selection.visual = None;
    if whole_rows || kind == VisualKind::Line {
        yank_rows(state, lo.row, hi.row, actions);
    } else {
        yank_span(state, lo, hi, actions);
    }
    true
}

fn set_visual(state: &mut SeamState, kind: VisualKind) {
    state.selection.mouse = None;
    state.toast = None;
    state.selection.visual = match state.selection.visual {
        Some(v) if v.kind == kind => None,
        Some(v) => Some(VisualSelection { kind, ..v }),
        None => Some(VisualSelection {
            anchor: state.cursor.pos(),
            kind,
        }),
    };
}

fn swap_visual_ends(state: &mut SeamState) {
    let cursor = state.cursor.pos();
    if let Some(ref mut v) = state.selection.visual {
        let anchor = v.anchor;
        v.anchor = cursor;
        place_cursor(state, anchor);
    }
}

fn select_text_object(
    state: &mut SeamState,
    object: TextObject,
    around: bool,
    op: bool,
    actions: &mut Vec<SeamAction>,
) {
    let found = resolve_text_object(&DocLines::new(state), state.cursor.pos(), object, around);
    let Some(span) = found else {
        state.toast = Some("no such text object here".to_string());
        return;
    };
    if op {
        if span.linewise {
            yank_rows(state, span.start.row, span.end.row, actions);
        } else {
            yank_span(state, span.start, span.end, actions);
        }
        return;
    }
    state.selection.visual = Some(VisualSelection {
        anchor: span.start,
        kind: if span.linewise {
            VisualKind::Line
        } else {
            VisualKind::Char
        },
    });
    place_cursor(state, span.end);
}

fn is_literal_prefix(key: KeyPress) -> bool {
    !key.mods.ctrl
        && !key.mods.alt
        && matches!(key.code, KeyCode::Char('f' | 'F' | 't' | 'T' | 'i' | 'a'))
}

/// Feed `key` to a pending `f`/`F`/`t`/`T`/`i`/`a`. `false` when `prefix` takes no argument.
pub(crate) fn feed_argument(
    state: &mut SeamState,
    prefix: KeyPress,
    key: KeyPress,
    actions: &mut Vec<SeamAction>,
) -> bool {
    if !is_literal_prefix(prefix) {
        return false;
    }
    let count = core::mem::take(&mut state.cursor.pending_count);
    let op = state.nav.pending_yank.take();
    let (KeyCode::Char(kind), KeyCode::Char(arg)) = (prefix.code, key.code) else {
        return true;
    };
    if key.mods.ctrl || key.mods.alt {
        return true;
    }
    if let Some(kind) = CharFindKind::from_char(kind) {
        state.cursor.last_char_find = Some((kind, arg));
        let motion = Motion::Find {
            kind,
            ch: arg,
            repeat: false,
        };
        run_motion(state, motion, count, op, actions);
    } else if let Some(object) = TextObject::from_char(arg) {
        select_text_object(state, object, kind == 'a', op.is_some(), actions);
    }
    true
}

/// Handle motion, visual, and yank-operator intents. `false` leaves `intent` to the caller.
pub(crate) fn dispatch_motion(
    state: &mut SeamState,
    intent: Intent,
    count: CountPrefix,
    op: Option<CountPrefix>,
    actions: &mut Vec<SeamAction>,
) -> bool {
    if let Some(motion) = motion_for(state, intent, count) {
        let count = if matches!(motion, Motion::GotoRow(_) | Motion::MatchBracket) {
            CountPrefix::NONE
        } else {
            count
        };
        run_motion(state, motion, count, op, actions);
        return true;
    }
    if op.is_some() {
        // Only motions and text objects may follow `y`; anything else just cancels it.
        if intent == Intent::Local(km::ACT_YANK_LINE) {
            yank_line_count(state, op.unwrap_or_default().combine(count), actions);
        }
        return true;
    }
    let Intent::Local(id) = intent else {
        return false;
    };
    match id {
        CANON_VISUAL_SELECT => set_visual(state, VisualKind::Char),
        km::ACT_VISUAL_LINE => set_visual(state, VisualKind::Line),
        km::ACT_VISUAL_SWAP => swap_visual_ends(state),
        km::ACT_YANK_LINE => yank_line_count(state, count, actions),
        km::ACT_ALIGN_CENTER => align_cursor_row(state, ScreenAnchor::Middle),
        km::ACT_ALIGN_TOP => align_cursor_row(state, ScreenAnchor::Top),
        km::ACT_ALIGN_BOTTOM => align_cursor_row(state, ScreenAnchor::Bottom),
        km::ACT_WORD_SEARCH => search_word(state, true, count),
        km::ACT_WORD_SEARCH_BACK => search_word(state, false, count),
        km::ACT_PANE_LEFT => focus_side(state, DiffPane::Left),
        km::ACT_PANE_RIGHT => focus_side(state, DiffPane::Right),
        km::ACT_PANE_OTHER => {
            let other = state.cursor.active_pane.other();
            focus_side(state, other);
        }
        km::ACT_FIND_NEXT | km::ACT_FIND_PREV => {}
        _ => return false,
    }
    true
}

/// `Ctrl-W h/l`: move between split halves, stepping onto the file rail left of the left half.
fn focus_side(state: &mut SeamState, side: DiffPane) {
    let split = state.effective_mode() == ViewMode::Split;
    let leftmost = !split || state.cursor.active_pane == DiffPane::Left;
    if side == DiffPane::Left && leftmost {
        if state.sidebar_visible() {
            state.ui.focus_pane = FocusPane::Sidebar;
        }
        return;
    }
    if split && state.cursor.active_pane != side {
        state.cursor.active_pane = side;
        state.selection.visual = None;
        state.cursor.col = state.cursor.desired_col;
        settle(state);
    }
}

/// Column of the first smart-case match of `query` in `line`.
fn match_col(line: &str, query: &str) -> Option<u32> {
    let exact = query.bytes().any(|b| b.is_ascii_uppercase());
    let byte = if exact {
        line.find(query)?
    } else {
        // ASCII lowering keeps byte offsets aligned with `line`.
        line.to_ascii_lowercase()
            .find(&query.to_ascii_lowercase())?
    };
    let head = line.get(..byte)?;
    u32::try_from(head.chars().count()).ok()
}

/// Put the cursor on hit `idx`, following the match into the other split half if needed.
fn go_to_hit(state: &mut SeamState, idx: usize) {
    let Some(&row) = state.search.hits.get(idx) else {
        return;
    };
    state.search.hit_cursor = idx;
    let mode = state.effective_mode();
    let pane = state.cursor.active_pane;
    let col_in = |pane| {
        let line = row_text(state, mode, pane, row)?;
        match_col(&line, state.search.query())
    };
    let own = col_in(pane);
    let sibling = if own.is_none() && mode == ViewMode::Split {
        col_in(pane.other())
    } else {
        None
    };
    if sibling.is_some() {
        state.cursor.active_pane = pane.other();
    }
    reveal(state, Pos::new(row, own.or(sibling).unwrap_or(0)));
}

/// Land a freshly confirmed `/` search on the first hit at or after the cursor.
pub(crate) fn go_to_first_hit(state: &mut SeamState) {
    let row = state.cursor.row;
    let at = state.search.hits.partition_point(|&h| h < row);
    let idx = if at < state.search.hits.len() { at } else { 0 };
    go_to_hit(state, idx);
}

/// `n` / `N`: step `count` hits from the cursor row, wrapping around the document.
pub(crate) fn step_search_hit(state: &mut SeamState, forward: bool, count: u32) {
    let hits = &state.search.hits;
    let len = hits.len();
    if len == 0 {
        state.toast = Some("no search matches".to_string());
        return;
    }
    let row = state.cursor.row;
    let extra = count.saturating_sub(1) as usize % len;
    let idx = if forward {
        let next = hits.partition_point(|&h| h <= row);
        next.saturating_add(extra) % len
    } else {
        let before = hits.partition_point(|&h| h < row);
        let back = extra.saturating_add(1);
        before.saturating_add(len).saturating_sub(back) % len
    };
    go_to_hit(state, idx);
}

/// Word (else punctuation run) under or after `col`, as `*` / `#` pick it.
fn word_at(line: &[char], col: usize) -> Option<String> {
    let is_word = |c: char| char_class(c, false) == 1;
    let from = line
        .iter()
        .enumerate()
        .skip(run_start(line, col, 1, false).min(col))
        .find(|&(i, &c)| is_word(c) && run_end(line, i, 1, false) > col)
        .map(|(i, _)| i)?;
    let end = run_end(line, from, 1, false);
    line.get(from..end).map(|w| w.iter().collect())
}

fn search_word(state: &mut SeamState, forward: bool, count: CountPrefix) {
    let line = DocLines::new(state).line(state.cursor.row);
    let Some(needle) = word_at(&line, state.cursor.col as usize) else {
        state.toast = Some("no word under cursor".to_string());
        return;
    };
    state.search = SearchState {
        active: true,
        backward: !forward,
        ..SearchState::default()
    };
    state.search.field.insert_str(&needle);
    refresh_search(state);
    step_search_hit(state, forward, count.or_one());
}
