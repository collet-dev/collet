//! Bottom `KeycapRail`, `FIND` live search bar, and help overlay for `seam` v0.2
//! (Studies `S1`, `S2`, `S3a`, `S3b`, RFC-0006 §3.2, Issue #34).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use collet_term::{
    MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle,
    display_width_sanitized, sanitize,
};
use collet_tui::{CellGrid, HankoStamp, KeyChord, KeycapRail, cut};

use crate::hex_render::format_usize_commas;
use crate::json_doc::JsonViewMode;
use crate::reducer::SeamState;
use crate::render::{SeamFrameMeta, SeamHankoSpan};
use crate::render_panes::fill_span;
use crate::syntax_contrast::clamp_fg_for_bg;
use crate::virtual_index::{DocumentKind, ViewMode};

const fn chord(
    key: &'static str,
    label: &'static str,
    short_label: Option<&'static str>,
    rank: u8,
) -> KeyChord<'static> {
    KeyChord {
        key,
        label,
        short_label,
        rank,
    }
}

const DIFF_SPLIT_CHORDS: [KeyChord<'static>; 7] = [
    chord("n/p", "hunk", None, 0),
    chord("s", "unified", Some("uni"), 0),
    chord("b", "files", None, 1),
    chord("Tab", "focus rail", Some("rail"), 2),
    chord("/", "find", None, 1),
    chord("y", "yank", None, 2),
    chord("q", "quit", None, 0),
];

const DIFF_UNIFIED_CHORDS: [KeyChord<'static>; 7] = [
    chord("n/p", "hunk", None, 0),
    chord("s", "split", None, 0),
    chord("b", "files", None, 1),
    chord("z", "expand gap", Some("gap"), 2),
    chord("/", "find", None, 1),
    chord("y", "yank", None, 2),
    chord("q", "quit", None, 0),
];

const PICK_HUNK_CHORDS: [KeyChord<'static>; 7] = [
    chord("Space", "mark hunk", Some("mark"), 0),
    chord("n/p", "next/prev", Some("hunk"), 0),
    chord("z", "expand gap", Some("gap"), 2),
    chord("/", "search", Some("find"), 1),
    chord("Enter", "emit patch", Some("emit"), 0),
    chord("s", "split", None, 2),
    chord("q", "cancel", Some("quit"), 0),
];

const HEX_CHORDS: [KeyChord<'static>; 5] = [
    chord("/", "hex / ascii find", Some("find"), 0),
    chord("z", "fold zero-runs", Some("fold"), 0),
    chord("g", "top", None, 2),
    chord("y", "yank row", Some("yank"), 1),
    chord("q", "quit", None, 0),
];

const JSON_CHORDS: [KeyChord<'static>; 5] = [
    chord("z/↵", "fold/unfold", Some("fold"), 0),
    chord("t", "auto-table", Some("tbl"), 0),
    chord("/", "filter key", Some("find"), 1),
    chord("y", "yank path", Some("yank"), 2),
    chord("q", "quit", None, 0),
];

const PLAIN_CHORDS: [KeyChord<'static>; 4] = [
    chord("j/k", "scroll", None, 0),
    chord("/", "search", Some("find"), 0),
    chord("y", "yank", None, 1),
    chord("q", "quit", None, 0),
];

/// Paint the bottom rail: `FIND` raised bar during active/editing search, or `KeycapRail` otherwise.
pub(crate) fn paint_status_bar(
    state: &SeamState,
    cols: u16,
    row: u16,
    tokens: &SemanticTokens,
    meta: &mut SeamFrameMeta,
    grid: &mut CellGrid,
) {
    if state.search.editing || (state.search.active && !state.search.query.is_empty()) {
        paint_find_bar(state, cols, row, tokens, meta, grid);
        return;
    }

    let chords: &[KeyChord<'static>] = match &state.doc {
        DocumentKind::Diff(_) => {
            if state.ui.pick_hunk {
                &PICK_HUNK_CHORDS
            } else if state.effective_mode_for(cols) == ViewMode::Split {
                &DIFF_SPLIT_CHORDS
            } else {
                &DIFF_UNIFIED_CHORDS
            }
        }
        DocumentKind::Hex(_) => &HEX_CHORDS,
        DocumentKind::JsonStream(_) => &JSON_CHORDS,
        DocumentKind::PlainText(_) => &PLAIN_CHORDS,
    };

    let right = status_right_text(state);
    KeycapRail {
        stamp: None,
        chords,
        right_text: Some(&right),
    }
    .paint(grid, row, tokens, tokens.planes.surface);
    meta.keycap_rows.push(row);
}

fn status_right_text(state: &SeamState) -> String {
    if let Some(ref toast) = state.toast {
        return sanitize(toast);
    }
    match &state.doc {
        DocumentKind::Diff(d) => diff_status_right(state, d),
        DocumentKind::PlainText(p) => {
            format!(
                "line {}/{}",
                state.nav.scroll_top.saturating_add(1),
                p.lines.len()
            )
        }
        DocumentKind::Hex(h) => {
            format!(
                "{} B · {} rows · O(1) slice",
                format_usize_commas(h.bytes.len()),
                format_usize_commas(h.row_count())
            )
        }
        DocumentKind::JsonStream(j) => {
            let mode = match j.view_mode {
                JsonViewMode::Tree => "JSON stream",
                JsonViewMode::Table => "JSON table",
            };
            let max_row = u32::try_from(j.visible_row_count().max(1)).unwrap_or(u32::MAX);
            format!(
                "row {}/{} · {mode}",
                state.nav.scroll_top.saturating_add(1).min(max_row),
                j.visible_row_count()
            )
        }
    }
}

fn diff_status_right(state: &SeamState, d: &crate::virtual_index::DiffDocument) -> String {
    let h_tot = state.vidx.hunk_table.len();
    if state.ui.pick_hunk {
        return format!(
            "{}/{h_tot} marked · stdout patch ready",
            state.marked_hunks.len()
        );
    }
    let h_cur = if h_tot == 0 {
        0
    } else {
        state.nav.active_hunk.saturating_add(1).min(h_tot)
    };
    let base = d
        .files
        .get(state.nav.sidebar_cursor)
        .map_or("", |f| f.effective_path().rsplit('/').next().unwrap_or(""));
    if base.is_empty() {
        format!(
            "hunk {h_cur}/{h_tot} · +{} −{}",
            state.vidx.total_adds, state.vidx.total_dels
        )
    } else {
        format!(
            "hunk {h_cur}/{h_tot} · {} · +{} −{}",
            sanitize(base),
            state.vidx.total_adds,
            state.vidx.total_dels
        )
    }
}

fn paint_find_bar(
    state: &SeamState,
    cols: u16,
    row: u16,
    tokens: &SemanticTokens,
    meta: &mut SeamFrameMeta,
    grid: &mut CellGrid,
) {
    let raised = tokens.planes.raised;
    grid.fill_row(row, SgrStyle::fg(tokens.inks.ink).with_bg(raised));

    let stamp = HankoStamp::focus("FIND", tokens);
    let sw = stamp.paint(grid, 0, row);
    meta.hanko_spans.push(SeamHankoSpan {
        row,
        start_col: 0,
        len: sw,
    });

    let hint = "n next · N prev · Esc done";
    let hint_w = u16::try_from(display_width_sanitized(hint)).unwrap_or(0);
    let right_limit = if cols > sw.saturating_add(hint_w).saturating_add(22) {
        let hx = cols.saturating_sub(hint_w.saturating_add(1));
        let mfg = clamp_fg_for_bg(tokens.inks.muted, raised, tokens, MIN_MUTED_CONTRAST_X100);
        grid.put_str(hx, row, hint_w, hint, SgrStyle::fg(mfg).with_bg(raised));
        hx.saturating_sub(2)
    } else {
        cols.saturating_sub(1)
    };

    let qx = sw.saturating_add(2);
    let clean_q = sanitize(&state.search.query);
    let query_txt = format!("/ {clean_q}");
    let q_avail = right_limit.saturating_sub(qx);
    let q_fit = cut::fit_back(usize::from(q_avail), &query_txt);
    let ink_fg = clamp_fg_for_bg(tokens.inks.ink, raised, tokens, MIN_WCAG_CONTRAST_X100);
    let qw = grid.put_str(
        qx,
        row,
        q_avail,
        &q_fit,
        SgrStyle::fg(ink_fg).with_bg(raised).with_bold(),
    );
    let caret_x = qx.saturating_add(qw);
    if caret_x < right_limit {
        grid.set(
            caret_x,
            row,
            "▏",
            SgrStyle::fg(tokens.accents.focus).with_bg(raised),
        );
    }

    let count_x = caret_x.saturating_add(4);
    if count_x.saturating_add(8) <= right_limit {
        let total = state.search.hits.len();
        let (msg, raw_fg) = if total == 0 {
            ("0 matches".to_string(), tokens.accents.warn)
        } else {
            let cur = state.search.hit_cursor.saturating_add(1).min(total);
            (format!("{cur} / {total} matches"), tokens.accents.ok)
        };
        let cfg = clamp_fg_for_bg(raw_fg, raised, tokens, MIN_WCAG_CONTRAST_X100);
        let rem = right_limit.saturating_sub(count_x);
        let fit_m = cut::fit_back(usize::from(rem), &msg);
        grid.put_str(count_x, row, rem, &fit_m, SgrStyle::fg(cfg).with_bg(raised));
    }
}

pub(crate) fn paint_help_card(cols: u16, rows: u16, tokens: &SemanticTokens, grid: &mut CellGrid) {
    let lines = [
        " seam — Keybindings (Esc / F1 to close) ",
        " j/k ↑/↓     scroll   Ctrl-d/u  half-page ",
        " n/p ]c/[c   hunk     ]f/[f J/K file      ",
        " s           split    b / Tab   sidebar   ",
        " h/l 0       pan      z / Enter expand gap",
        " /           search   y/yf/Y    yank patch",
    ];
    let card_w: u16 = 44;
    let card_h = u16::try_from(lines.len()).unwrap_or(6);
    let x0 = cols.saturating_sub(card_w) / 2;
    let y0 = rows.saturating_sub(card_h) / 2;
    let fg = clamp_fg_for_bg(
        tokens.inks.ink,
        tokens.planes.raised,
        tokens,
        MIN_WCAG_CONTRAST_X100,
    );
    let style = SgrStyle::fg(fg).with_bg(tokens.planes.raised);
    for (i, text) in lines.iter().enumerate() {
        let r = y0.saturating_add(u16::try_from(i).unwrap_or(0));
        fill_span(grid, x0, r, card_w.min(cols.saturating_sub(x0)), style);
        grid.put_str(x0, r, card_w.min(cols.saturating_sub(x0)), text, style);
    }
}
