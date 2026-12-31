//! Sanzo Wada `R1d` `CellGrid` renderer for [`DrawerState`] (RFC-0006 §3.3, Issue #30, #37,
//! ADR-0010).
//!
//! Applies the shared readable typographic measure `min(cols - 1, 124)` on ultrawide monitors.
//! Rows, top to bottom: the query header, the candidates and the `KeycapRail`. History adds
//! a hairline and one row of facts about the selected command above the rail. A failed
//! command carries a `✗` mark as well as the `danger` colour, so it also reads without colour.
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics or slice indexing.

use collet_term::{
    MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle, TermColor, display_width_sanitized,
    grapheme_width, sanitize, wcag_contrast_x100,
};
use collet_tui::{CellGrid, CursorPlacement, CutMode, cut, fit_keycap_rail};
use unicode_segmentation::UnicodeSegmentation;

use crate::drawer::{DrawerCandidate, DrawerKind, DrawerState};
use crate::drawer_keymap::{STRIDE_DRAWER_KEYMAP, drawer_mode_for};
use crate::prompt::stride_measure_cols;
use crate::schema::HistoryScopeWire;

/// Widest `meta` and `place` columns, so a long folder never squeezes the command.
const MAX_FACT_COLS: u16 = 28;
/// The `place` column is dropped when the label would get fewer columns than this.
const MIN_LABEL_COLS: u16 = 40;

/// Number of candidate rows in a drawer `rows` tall: everything but the header, the
/// `KeycapRail` and, for history from six rows up, the hairline and the detail row.
///
/// The key handler must scroll by this same number, or the selection leaves the list.
#[must_use]
pub const fn drawer_list_rows(kind: DrawerKind, rows: u16) -> u16 {
    let height = if rows < 4 { 4 } else { rows };
    if has_detail_row(kind, height) {
        height.saturating_sub(4)
    } else {
        height.saturating_sub(2)
    }
}

const fn has_detail_row(kind: DrawerKind, height: u16) -> bool {
    matches!(kind, DrawerKind::History) && height >= 6
}

fn fill_row_width(grid: &mut CellGrid, row: u16, width: u16, style: SgrStyle) {
    let lim = width.min(grid.cols());
    for c in 0..lim {
        grid.set(c, row, " ", style);
    }
}

fn safe_accent_fg(raw: TermColor, bg: TermColor, tokens: &SemanticTokens) -> TermColor {
    if let (Some(f), Some(b)) = (raw.as_rgb(), bg.as_rgb())
        && wcag_contrast_x100(f, b) >= MIN_WCAG_CONTRAST_X100
    {
        return raw;
    }
    tokens.inks.ink
}

fn text_cols(text: &str) -> u16 {
    u16::try_from(display_width_sanitized(text)).unwrap_or(0)
}

/// Column positions shared by every candidate row, so facts line up down the list.
#[derive(Debug, Clone, Copy)]
struct RowCols {
    label_col: u16,
    label_w: u16,
    meta_col: u16,
    meta_w: u16,
    place_col: u16,
    place_w: u16,
}

fn plan_row_cols(items: &[DrawerCandidate], dw: u16) -> RowCols {
    let widest = |pick: fn(&DrawerCandidate) -> &str| {
        let cols = items.iter().map(|i| text_cols(pick(i))).max();
        cols.unwrap_or(0).min(MAX_FACT_COLS)
    };
    let flag_w = widest(|i| &i.flag);
    let label_col = if flag_w > 0 {
        flag_w.saturating_add(4)
    } else {
        3
    };
    let right = dw.saturating_sub(if dw >= 60 { 2 } else { 1 });
    let room = right.saturating_sub(label_col);
    let meta_w = if dw < 36 {
        0
    } else {
        widest(|i| &i.meta).min(room / 2)
    };
    let mut place_w = widest(|i| &i.place);
    if room
        < MIN_LABEL_COLS
            .saturating_add(meta_w)
            .saturating_add(place_w)
            .saturating_add(4)
    {
        place_w = 0;
    }
    let place_col = right.saturating_sub(place_w);
    let facts_col = if place_w > 0 {
        place_col.saturating_sub(2)
    } else {
        right
    };
    let meta_col = facts_col.saturating_sub(meta_w);
    let label_end = if meta_w > 0 {
        meta_col.saturating_sub(2)
    } else {
        facts_col
    };
    RowCols {
        label_col,
        label_w: label_end.saturating_sub(label_col),
        meta_col,
        meta_w,
        place_col,
        place_w,
    }
}

/// Render [`DrawerState`] into a `cols x rows` [`CellGrid`] matching RFC-0006 `R1d`.
#[must_use]
pub fn render_drawer_grid(
    state: &DrawerState,
    cols: u16,
    rows: u16,
    tokens: &SemanticTokens,
) -> (CellGrid, CursorPlacement) {
    let width = cols.max(16);
    let height = rows.max(4);
    let dw = stride_measure_cols(width).max(16).min(width);
    let ground_style = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.ground);
    let surface_style = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.surface);
    let mut grid = CellGrid::new(width, height);
    grid.clear(ground_style);
    for r in 0..height {
        fill_row_width(&mut grid, r, dw, surface_style);
    }

    let header_cursor_col = render_header_row(&mut grid, state, dw, tokens);
    let list_rows = drawer_list_rows(state.kind, height);
    let plan = plan_row_cols(&state.items, dw);
    if state.items.is_empty() {
        let muted = SgrStyle::fg(tokens.inks.muted).with_bg(tokens.planes.surface);
        grid.put_str(3, 1, dw.saturating_sub(4), "nothing matches", muted);
    }
    for r in 0..list_rows {
        let idx = state.scroll.saturating_add(usize::from(r));
        if let Some(item) = state.items.get(idx) {
            let is_cur = idx == state.cursor;
            let is_marked = state.is_marked(item.id);
            let row = r.saturating_add(1);
            render_one_candidate(&mut grid, row, dw, &plan, item, (is_cur, is_marked), tokens);
        }
    }
    let footer_row = height.saturating_sub(1);
    if has_detail_row(state.kind, height) {
        paint_divider_row(&mut grid, footer_row.saturating_sub(2), dw, tokens);
        render_detail_row(&mut grid, state, dw, footer_row.saturating_sub(1), tokens);
    }
    render_footer_row(&mut grid, state, dw, footer_row, tokens);

    let cursor = CursorPlacement {
        col: header_cursor_col.min(dw.saturating_sub(1)),
        row: 0,
        visible: true,
    };
    (grid, cursor)
}

fn paint_divider_row(grid: &mut CellGrid, row: u16, width: u16, tokens: &SemanticTokens) {
    let div_st = SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.surface);
    for x in 0..width {
        grid.set(x, row, "─", div_st);
    }
}

fn render_header_row(
    grid: &mut CellGrid,
    state: &DrawerState,
    dw: u16,
    tokens: &SemanticTokens,
) -> u16 {
    let bg = tokens.planes.raised;
    let hdr_style = SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold();
    let accent = SgrStyle::fg(tokens.accents.focus).with_bg(bg).with_bold();
    let prompt_sep = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    fill_row_width(grid, 0, dw, hdr_style);
    grid.set(0, 0, "▌", SgrStyle::fg(tokens.accents.focus).with_bg(bg));

    let title = match state.kind {
        DrawerKind::History => "history",
        DrawerKind::Jump => "jump",
        DrawerKind::Pick { multi: false } => "pick",
        DrawerKind::Pick { multi: true } => "pick*",
    };
    let mut col: u16 = 2;
    col = col.saturating_add(grid.put_str(col, 0, dw.saturating_sub(col), title, accent));
    let sep = if dw >= 60 { "  ❯  " } else { " ❯ " };
    col = col.saturating_add(grid.put_str(col, 0, dw.saturating_sub(col), sep, prompt_sep));

    let right_w = paint_header_pills_and_counts(grid, state, dw, col, tokens);
    let query_budget = dw
        .saturating_sub(col)
        .saturating_sub(right_w.saturating_add(2));
    let query_shown = cut::fit(CutMode::Back, usize::from(query_budget), state.query());
    let _ = grid.put_str(col, 0, query_budget, &query_shown, hdr_style);
    let cur_vis = u16::try_from(state.field.visual_col()).unwrap_or(0);
    col.saturating_add(cur_vis.min(query_budget))
}

/// Say in words which history is searched and where the selection stands in it
/// (`here first, then everywhere · 2 of 37`). Returns the columns used.
fn paint_header_pills_and_counts(
    grid: &mut CellGrid,
    state: &DrawerState,
    dw: u16,
    min_col: u16,
    tokens: &SemanticTokens,
) -> u16 {
    let r_margin: u16 = if dw >= 60 { 2 } else { 1 };
    let count_txt = if state.kind == DrawerKind::History {
        let at = state.cursor.saturating_add(1).min(state.items.len());
        format!("{at} of {}", state.total_source)
    } else {
        format!("{} / {}", state.items.len(), state.total_source)
    };
    let scope_txt = if state.kind == DrawerKind::History {
        let scope = match state.scope {
            HistoryScopeWire::Global => "here first, then everywhere",
            HistoryScopeWire::Cwd => "only this folder",
            HistoryScopeWire::Repo => "only this repository",
            HistoryScopeWire::Session => "only this session",
        };
        let hidden = if state.exit_zero_only {
            ", failed hidden"
        } else {
            ""
        };
        format!("{scope}{hidden} · {count_txt}")
    } else {
        String::new()
    };
    // The scope wording gives way before the count does, and both before the query.
    let fits = |text: &str| min_col.saturating_add(text_cols(text)).saturating_add(12) < dw;
    let shown = if !scope_txt.is_empty() && fits(&scope_txt) {
        scope_txt
    } else if min_col.saturating_add(text_cols(&count_txt)) < dw.saturating_sub(r_margin) {
        count_txt
    } else {
        return 0;
    };
    let shown_w = text_cols(&shown);
    let rx = dw.saturating_sub(r_margin).saturating_sub(shown_w);
    let style = SgrStyle::fg(tokens.inks.muted).with_bg(tokens.planes.raised);
    grid.put_str(rx, 0, shown_w, &shown, style);
    shown_w.saturating_add(r_margin)
}

fn render_one_candidate(
    grid: &mut CellGrid,
    row: u16,
    dw: u16,
    plan: &RowCols,
    item: &DrawerCandidate,
    (is_cur, is_marked): (bool, bool),
    tokens: &SemanticTokens,
) {
    let bg = if is_cur {
        tokens.planes.selection
    } else {
        tokens.planes.surface
    };
    let text_style = if is_cur {
        SgrStyle::fg(tokens.inks.ink).with_bg(bg)
    } else {
        SgrStyle::fg(tokens.inks.secondary).with_bg(bg)
    };
    // Matched letters are bold and underlined, so they also show without colour.
    let hi_style = SgrStyle::fg(tokens.inks.ink)
        .with_bg(bg)
        .with_bold()
        .with_underline();
    let fact_style = if is_cur {
        text_style
    } else {
        SgrStyle::fg(tokens.inks.muted).with_bg(bg)
    };
    fill_row_width(grid, row, dw, text_style);

    if is_cur {
        grid.set(0, row, "▌", SgrStyle::fg(tokens.accents.focus).with_bg(bg));
    }
    if is_marked {
        grid.set(1, row, "*", hi_style);
    }
    if !item.flag.is_empty() {
        let fg = safe_accent_fg(tokens.accents.danger, bg, tokens);
        let flag_w = plan.label_col.saturating_sub(4);
        let flag = cut::fit_back(usize::from(flag_w), &item.flag);
        grid.put_str(
            2,
            row,
            flag_w,
            &flag,
            SgrStyle::fg(fg).with_bg(bg).with_bold(),
        );
    }
    draw_highlighted_label(
        grid,
        plan.label_col,
        row,
        plan.label_w,
        &item.label,
        &item.positions,
        text_style,
        hi_style,
    );
    if plan.meta_w > 0 {
        let meta = cut::fit_back(usize::from(plan.meta_w), &item.meta);
        grid.put_str(plan.meta_col, row, plan.meta_w, &meta, fact_style);
    }
    if plan.place_w > 0 && !item.place.is_empty() {
        let place = cut::fit_front(usize::from(plan.place_w), &item.place);
        let fg = safe_accent_fg(tokens.accents.info, bg, tokens);
        grid.put_str(
            plan.place_col,
            row,
            plan.place_w,
            &place,
            SgrStyle::fg(fg).with_bg(bg),
        );
    }
}

/// One row under the list for the selected candidate: its full text, which the list may
/// have cut, and the facts the list has no column for. It never repeats the list row.
fn render_detail_row(
    grid: &mut CellGrid,
    state: &DrawerState,
    dw: u16,
    row: u16,
    tokens: &SemanticTokens,
) {
    let bg = tokens.planes.surface;
    let muted = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let Some(sel) = state.items.get(state.cursor) else {
        return;
    };
    let room = dw.saturating_sub(if dw >= 60 { 4 } else { 3 });
    // The facts get half the row, or whatever a short command leaves free.
    let spare = room.saturating_sub(text_cols(&sel.label).saturating_add(2));
    let detail = cut::fit_back(usize::from(spare.max(room / 2)), &sel.detail);
    let detail_w = text_cols(&detail);
    let gap: u16 = if detail_w > 0 { 2 } else { 0 };
    let label_w = room.saturating_sub(detail_w).saturating_sub(gap);
    let label = cut::fit_back(usize::from(label_w), &sel.label);
    let ink = SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold();
    let used = grid.put_str(2, row, label_w, &label, ink);
    if detail_w > 0 {
        let col = used.saturating_add(2).saturating_add(gap);
        grid.put_str(col, row, detail_w, &detail, muted);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_highlighted_label(
    grid: &mut CellGrid,
    start_col: u16,
    row: u16,
    max_cols: u16,
    label: &str,
    positions: &[u16],
    normal: SgrStyle,
    highlight: SgrStyle,
) {
    let clean = sanitize(label);
    let mut cur = start_col;
    let limit = start_col.saturating_add(max_cols);
    let mut byte_idx: usize = 0;
    for g in clean.graphemes(true) {
        let w = u16::try_from(grapheme_width(g)).unwrap_or(1);
        if w == 0 {
            byte_idx = byte_idx.saturating_add(g.len());
            continue;
        }
        if cur.saturating_add(w) > limit {
            break;
        }
        let is_match = u16::try_from(byte_idx)
            .ok()
            .is_some_and(|b| positions.contains(&b));
        let st = if is_match { highlight } else { normal };
        grid.set(cur, row, g, st);
        cur = cur.saturating_add(w);
        byte_idx = byte_idx.saturating_add(g.len());
    }
}

fn render_footer_row(
    grid: &mut CellGrid,
    state: &DrawerState,
    dw: u16,
    row: u16,
    tokens: &SemanticTokens,
) {
    let bg = tokens.planes.surface;
    fill_row_width(grid, row, dw, SgrStyle::fg(tokens.inks.muted).with_bg(bg));
    let mode = drawer_mode_for(state.kind);
    let mut chords = STRIDE_DRAWER_KEYMAP.footer_chords(mode);
    // In history, `^S` and `^O` say what the next press does instead of naming a setting.
    for chord in &mut chords {
        match chord.key {
            "^S" => {
                let next = match state.scope {
                    HistoryScopeWire::Global => "only this folder",
                    HistoryScopeWire::Cwd => "only this repository",
                    HistoryScopeWire::Repo => "only this session",
                    HistoryScopeWire::Session => "everywhere",
                };
                chord.label = next;
                chord.short_label = next.strip_prefix("only ");
            }
            "^O" if state.exit_zero_only => chord.label = "show failed",
            _ => {}
        }
    }
    // `Esc` closes the rail, as it does under the completion list.
    chords.sort_by_key(|chord| chord.key == "Esc");
    let right_text: Option<&'static str> = match state.kind {
        DrawerKind::Jump => Some("frecency"),
        DrawerKind::Pick { multi: true } => Some("multi"),
        DrawerKind::History | DrawerKind::Pick { multi: false } => None,
    };
    let r_margin: u16 = if dw >= 60 { 2 } else { 1 };
    let right_w = right_text.map_or(0, |s| {
        u16::try_from(display_width_sanitized(s)).unwrap_or(0)
    });
    let usable = dw.saturating_sub(r_margin.saturating_add(2));
    let plan = fit_keycap_rail(usable, 0, &chords, right_w);

    let chip_st = SgrStyle::fg(tokens.accents.focus)
        .with_bg(tokens.planes.raised)
        .with_bold();
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let mut x: u16 = 2;
    for (pos, kept) in plan.kept.iter().enumerate() {
        if pos > 0 {
            x = x.saturating_add(2);
        }
        let Some(chord) = chords.get(kept.index) else {
            continue;
        };
        let label = if kept.use_short {
            chord.short_label.unwrap_or(chord.label)
        } else {
            chord.label
        };
        let chip = format!(" {} ", chord.key);
        let cw = u16::try_from(display_width_sanitized(&chip)).unwrap_or(0);
        x = x.saturating_add(grid.put_str(x, row, cw, &chip, chip_st));
        let lbl = format!(" {label}");
        let lw = u16::try_from(display_width_sanitized(&lbl)).unwrap_or(0);
        x = x.saturating_add(grid.put_str(x, row, lw, &lbl, lbl_st));
    }
    if plan.show_right
        && let Some(rt) = right_text
        && right_w > 0
    {
        let rx = dw.saturating_sub(r_margin).saturating_sub(right_w);
        grid.put_str(rx, row, right_w, rt, lbl_st);
    }
}
