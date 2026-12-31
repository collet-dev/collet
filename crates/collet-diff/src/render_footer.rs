//! Bottom `KeycapRail`, `FIND` live search bar, and derived help overlay for `seam`
//! (RFC-0006 §3.2, RFC-0009 §6.3, Issues #34 & #41).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use core::fmt::Write as _;

use collet_term::{
    MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle,
    display_width_sanitized, sanitize,
};
use collet_tui::{CellGrid, HankoStamp, KeycapRail, cut};

use crate::cursor::pending_keys_text;
use crate::json_doc::JsonViewMode;
use crate::keymap::{SEAM_KEYMAP, seam_mode_for};
use crate::reducer::SeamState;
use crate::render::{SeamFrameMeta, SeamHankoSpan};
use crate::render_panes::fill_span;
use crate::row_text::cursor_line_number;
use crate::selection::VisualKind;
use crate::syntax_contrast::clamp_fg_for_bg;
use crate::virtual_index::DocumentKind;

/// Paint the bottom rail: `FIND` raised bar during active/editing search, or derived `KeycapRail`.
pub(crate) fn paint_status_bar(
    state: &SeamState,
    cols: u16,
    row: u16,
    tokens: &SemanticTokens,
    meta: &mut SeamFrameMeta,
    grid: &mut CellGrid,
) {
    if state.search.editing || (state.search.active && !state.search.query().is_empty()) {
        paint_find_bar(state, cols, row, tokens, meta, grid);
        return;
    }

    let mode = seam_mode_for(state, cols);
    let chords = SEAM_KEYMAP.footer_chords(mode);
    let right = status_right_text(state);
    KeycapRail {
        stamp: None,
        chords: &chords,
        right_text: Some(&right),
    }
    .paint(grid, row, tokens, tokens.planes.surface);
    meta.keycap_rows.push(row);
}

/// `VISUAL` / `V-LINE` or pending-key readout shown ahead of the position.
fn mode_text(state: &SeamState) -> Option<String> {
    if let Some(keys) = pending_keys_text(state) {
        return Some(keys);
    }
    let (lo, hi, kind) = state.visual_span()?;
    let name = match kind {
        VisualKind::Char => "VISUAL",
        VisualKind::Line => "V-LINE",
    };
    let count = hi.row.saturating_sub(lo.row).saturating_add(1);
    let unit = if count == 1 { "line" } else { "lines" };
    Some(format!("{name} · {count} {unit} · y copy · Esc cancel"))
}

fn status_right_text(state: &SeamState) -> String {
    if state.selection.visual.is_none()
        && let Some(ref toast) = state.toast
    {
        return sanitize(toast);
    }
    match mode_text(state) {
        Some(mode) if state.selection.visual.is_some() => mode,
        Some(keys) => format!("{keys} · {}", position_text(state)),
        None => position_text(state),
    }
}

fn position_text(state: &SeamState) -> String {
    let col = state.cursor.col.saturating_add(1);
    let total = state.vidx.total_rows(state.effective_mode());
    let row = state.cursor.row.saturating_add(1).min(total.max(1));
    match &state.doc {
        DocumentKind::Diff(d) => diff_status_right(state, d),
        DocumentKind::PlainText(_) | DocumentKind::Hex(_) => format!("Ln {row}/{total}, Col {col}"),
        DocumentKind::JsonStream(j) => {
            let mode = match j.view_mode {
                JsonViewMode::Tree => "JSON stream",
                JsonViewMode::Table => "JSON table",
            };
            format!("Ln {row}/{total}, Col {col} · {mode}")
        }
        DocumentKind::Locations(l) => format!("loc {row}/{total}, Col {col} · {}", l.source_kind),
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
    let mut out = format!("hunk {h_cur}/{h_tot}");
    if !base.is_empty() {
        let _ = write!(out, " · {}", sanitize(base));
    }
    if let Some(line) = cursor_line_number(state) {
        let col = state.cursor.col.saturating_add(1);
        let _ = write!(out, " · Ln {line}, Col {col}");
    }
    out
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

    let mode = mode_text(state).filter(|_| !state.search.editing);
    let hint = mode.as_deref().unwrap_or("n next · N prev · Esc done");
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
    let clean_q = sanitize(state.search.query());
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

/// Paint the centered help card derived directly from [`SEAM_KEYMAP`].
pub(crate) fn paint_help_card(cols: u16, rows: u16, tokens: &SemanticTokens, grid: &mut CellGrid) {
    let entries = SEAM_KEYMAP.help_entries();
    let mut lines: Vec<String> = vec![" seam — Key Canon (Esc / ? / F1 to close) ".to_string()];
    let columns: usize = if cols >= 72 { 3 } else { 2 };
    for row in entries.chunks(columns) {
        let mut line = String::from(" ");
        for (key, label) in row {
            let _ = write!(line, "{key:<9} {label:<12} ");
        }
        lines.push(line);
    }
    let card_w = u16::try_from(columns.saturating_mul(23).saturating_add(1)).unwrap_or(47);
    let max_lines = usize::from(rows.saturating_sub(2)).max(1);
    let shown = lines.get(..lines.len().min(max_lines)).unwrap_or(&[]);
    let card_h = u16::try_from(shown.len()).unwrap_or(1);
    let x0 = cols.saturating_sub(card_w) / 2;
    let y0 = rows.saturating_sub(card_h) / 2;
    let fg = clamp_fg_for_bg(
        tokens.inks.ink,
        tokens.planes.raised,
        tokens,
        MIN_WCAG_CONTRAST_X100,
    );
    let style = SgrStyle::fg(fg).with_bg(tokens.planes.raised);
    let w = card_w.min(cols.saturating_sub(x0));
    for (i, text) in shown.iter().enumerate() {
        let r = y0.saturating_add(u16::try_from(i).unwrap_or(0));
        fill_span(grid, x0, r, w, style);
        let fit = cut::fit_back(usize::from(w), text);
        grid.put_str(x0, r, w, &fit, style);
    }
}
