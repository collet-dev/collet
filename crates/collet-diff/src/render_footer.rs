//! Bottom `KeycapRail`, `FIND` live search bar, and derived help overlay for `seam`
//! (RFC-0006 §3.2, RFC-0009 §6.3, Issues #34 & #41).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use collet_term::{
    MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle,
    display_width_sanitized, sanitize,
};
use collet_tui::{CellGrid, HankoStamp, KeycapRail, cut};

use crate::hex_render::format_usize_commas;
use crate::json_doc::JsonViewMode;
use crate::keymap::{SEAM_KEYMAP, seam_mode_for};
use crate::reducer::SeamState;
use crate::render::{SeamFrameMeta, SeamHankoSpan};
use crate::render_panes::fill_span;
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

fn status_right_text(state: &SeamState) -> String {
    if let Some((lo, hi)) = state.selection.visual_range() {
        let count = hi.saturating_sub(lo).saturating_add(1);
        let unit = if count == 1 { "line" } else { "lines" };
        return format!("VISUAL · {count} {unit} · y copy · Esc cancel");
    }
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
        DocumentKind::Locations(l) => {
            let max_row = u32::try_from(l.len().max(1)).unwrap_or(u32::MAX);
            format!(
                "loc {}/{} · {}",
                state.nav.scroll_top.saturating_add(1).min(max_row),
                l.len(),
                l.source_kind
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
    for pair in entries.chunks(2) {
        let left = pair
            .first()
            .map_or_else(String::new, |(k, d)| format!("{k:<8} {d:<11}"));
        let right = pair
            .get(1)
            .map_or_else(String::new, |(k, d)| format!("{k:<8} {d:<11}"));
        lines.push(format!(" {left} {right} "));
    }
    let card_w: u16 = 44;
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
