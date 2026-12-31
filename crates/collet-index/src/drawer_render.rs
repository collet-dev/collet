//! Sanzo Wada `R1d` `CellGrid` renderer for [`DrawerState`] (RFC-0006 §3.3, Issue #30, #37).
//!
//! Applies the shared readable typographic measure `min(cols - 1, 124)` on ultrawide monitors,
//! symmetric pill rhythm, top breathing row, semantic `ok`/`danger` exit-code badges, and a
//! hairline-framed `planes.cursorline` preview strip above `KeycapRail`.
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics or slice indexing.

use collet_term::{
    MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle, TermColor, display_width_sanitized,
    grapheme_width, sanitize, wcag_contrast_x100,
};
use collet_tui::{CellGrid, CursorPlacement, CutMode, KeyChord, cut, fit_keycap_rail};
use unicode_segmentation::UnicodeSegmentation;

use crate::drawer::{DrawerCandidate, DrawerKind, DrawerState};
use crate::prompt::stride_measure_cols;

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

const HISTORY_CHORDS: [KeyChord<'static>; 6] = [
    chord("↵", "insert", Some("ok"), 0),
    chord("Alt+↵", "run", None, 1),
    chord("^S", "scope", Some("scp"), 1),
    chord("^O", "ok-only", Some("ok"), 2),
    chord("^W", "del word", Some("del"), 2),
    chord("Esc", "cancel", Some("esc"), 0),
];

const JUMP_CHORDS: [KeyChord<'static>; 2] = [
    chord("↵", "cd", None, 0),
    chord("Esc", "cancel", Some("esc"), 0),
];

const PICK_MULTI_CHORDS: [KeyChord<'static>; 4] = [
    chord("Tab", "mark", None, 0),
    chord("^A", "all", None, 1),
    chord("↵", "confirm", Some("ok"), 0),
    chord("Esc", "cancel", Some("esc"), 0),
];

const PICK_SINGLE_CHORDS: [KeyChord<'static>; 2] = [
    chord("↵", "select", Some("ok"), 0),
    chord("Esc", "cancel", Some("esc"), 0),
];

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

/// Render [`DrawerState`] into a `cols x rows` [`CellGrid`] matching RFC-0006 `R1d` v0.2.1.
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
    let has_div = height >= 5;
    let has_preview = height >= 8;
    let has_bottom_rule = height >= 10;
    let has_top_pad = height >= 11;

    if has_div {
        paint_divider_row(&mut grid, 1, dw, tokens);
    }
    let list_top: u16 = if has_div {
        if has_top_pad { 3 } else { 2 }
    } else {
        1
    };
    let footer_row = height.saturating_sub(1);
    let preview_reserve: u16 = if has_preview && has_bottom_rule {
        3
    } else if has_preview {
        2
    } else {
        0
    };
    let list_bottom = footer_row.saturating_sub(preview_reserve);
    render_candidate_rows(
        &mut grid,
        state,
        dw,
        list_top,
        list_bottom.saturating_sub(list_top),
        tokens,
    );

    if has_preview {
        paint_divider_row(&mut grid, list_bottom, dw, tokens);
        let prev_row = list_bottom.saturating_add(1);
        render_preview_row(&mut grid, state, dw, prev_row, tokens);
        if has_bottom_rule {
            paint_divider_row(&mut grid, prev_row.saturating_add(1), dw, tokens);
        }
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
        DrawerKind::History => "stride hist",
        DrawerKind::Jump => "stride jump",
        DrawerKind::Pick { multi: false } => "stride pick",
        DrawerKind::Pick { multi: true } => "stride pick*",
    };
    let mut col: u16 = 2;
    col = col.saturating_add(grid.put_str(col, 0, dw.saturating_sub(col), title, accent));
    let sep = if dw >= 60 { "  ❯  " } else { " ❯ " };
    col = col.saturating_add(grid.put_str(col, 0, dw.saturating_sub(col), sep, prompt_sep));

    let right_w = paint_header_pills_and_counts(grid, state, dw, col, tokens);
    let query_budget = dw
        .saturating_sub(col)
        .saturating_sub(right_w.saturating_add(2));
    let query_shown = cut::fit(CutMode::Back, usize::from(query_budget), &state.query);
    col.saturating_add(grid.put_str(col, 0, query_budget, &query_shown, hdr_style))
}

fn paint_header_pills_and_counts(
    grid: &mut CellGrid,
    state: &DrawerState,
    dw: u16,
    min_col: u16,
    tokens: &SemanticTokens,
) -> u16 {
    let bg = tokens.planes.raised;
    let pill_bg = tokens.planes.surface;
    let r_margin: u16 = if dw >= 60 { 2 } else { 1 };
    let count_txt = format!("{} / {}", state.items.len(), state.total_source);
    let count_w = u16::try_from(display_width_sanitized(&count_txt)).unwrap_or(0);
    let mut rx = dw.saturating_sub(r_margin);
    if rx <= min_col.saturating_add(count_w) {
        return 0;
    }
    rx = rx.saturating_sub(count_w);
    grid.put_str(
        rx,
        0,
        count_w,
        &count_txt,
        SgrStyle::fg(tokens.inks.muted).with_bg(bg),
    );
    let mut used = count_w.saturating_add(r_margin);

    if state.kind == DrawerKind::History {
        if state.exit_zero_only && rx > min_col.saturating_add(6) {
            rx = rx.saturating_sub(6);
            grid.put_str(
                rx,
                0,
                4,
                " ok ",
                SgrStyle::fg(tokens.accents.ok).with_bg(pill_bg).with_bold(),
            );
            used = used.saturating_add(6);
        }
        let scope_pill = format!(" {} ", state.scope.label());
        let sw = u16::try_from(display_width_sanitized(&scope_pill)).unwrap_or(0);
        if rx > min_col.saturating_add(sw).saturating_add(2) {
            rx = rx.saturating_sub(sw.saturating_add(2));
            grid.put_str(
                rx,
                0,
                sw,
                &scope_pill,
                SgrStyle::fg(tokens.accents.focus)
                    .with_bg(pill_bg)
                    .with_bold(),
            );
            used = used.saturating_add(sw).saturating_add(2);
        }
    }
    used
}

fn render_candidate_rows(
    grid: &mut CellGrid,
    state: &DrawerState,
    dw: u16,
    list_top: u16,
    list_rows: u16,
    tokens: &SemanticTokens,
) {
    let mut r: u16 = 0;
    while r < list_rows {
        let row = list_top.saturating_add(r);
        let item_idx = state.scroll.saturating_add(usize::from(r));
        if let Some(item) = state.items.get(item_idx) {
            let is_cur = item_idx == state.cursor;
            let is_marked = state.is_marked(item.id);
            render_one_candidate(grid, row, dw, item, is_cur, is_marked, tokens);
        }
        r = r.saturating_add(1);
    }
}

/// Split a meta string into `(optional semantic exit badge, remaining meta)`.
fn split_exit_badge(meta: &str) -> (Option<(&str, bool)>, &str) {
    let trimmed = meta.trim_start();
    let is_ok = trimmed.starts_with('✓');
    let is_err = trimmed.starts_with('✗');
    if !is_ok && !is_err {
        return (None, meta);
    }
    if let Some(idx) = trimmed.find("  ") {
        let badge = trimmed.get(..idx).unwrap_or(trimmed);
        let rest = trimmed.get(idx..).unwrap_or("");
        (Some((badge, is_ok)), rest)
    } else {
        (Some((trimmed, is_ok)), "")
    }
}

fn paint_semantic_meta(
    grid: &mut CellGrid,
    span: (u16, u16, u16),
    meta: &str,
    bg: TermColor,
    is_cur: bool,
    tokens: &SemanticTokens,
) {
    let (row, right_excl, max_w) = span;
    let fit = cut::fit(CutMode::Back, usize::from(max_w), meta);
    let mw = u16::try_from(display_width_sanitized(&fit)).unwrap_or(0);
    let start = right_excl.saturating_sub(mw);
    let rest_st = if is_cur {
        SgrStyle::fg(tokens.inks.secondary).with_bg(bg)
    } else {
        SgrStyle::fg(tokens.inks.muted).with_bg(bg)
    };
    let (badge_opt, rest) = split_exit_badge(&fit);
    if let Some((badge, is_ok)) = badge_opt {
        let raw_fg = if is_ok {
            tokens.accents.ok
        } else {
            tokens.accents.danger
        };
        let fg = safe_accent_fg(raw_fg, bg, tokens);
        let mut bst = SgrStyle::fg(fg).with_bg(bg);
        if is_cur || !is_ok {
            bst = bst.with_bold();
        }
        let bw = grid.put_str(start, row, mw, badge, bst);
        if !rest.is_empty() {
            grid.put_str(
                start.saturating_add(bw),
                row,
                mw.saturating_sub(bw),
                rest,
                rest_st,
            );
        }
    } else {
        grid.put_str(start, row, mw, &fit, rest_st);
    }
}

fn render_one_candidate(
    grid: &mut CellGrid,
    row: u16,
    dw: u16,
    item: &DrawerCandidate,
    is_cur: bool,
    is_marked: bool,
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
    let hi_style = if is_cur {
        SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold()
    } else {
        SgrStyle::fg(tokens.accents.focus).with_bg(bg).with_bold()
    };
    fill_row_width(grid, row, dw, text_style);

    if is_cur {
        grid.set(0, row, "▌", SgrStyle::fg(tokens.accents.focus).with_bg(bg));
    }
    if is_marked {
        grid.set(1, row, "*", hi_style);
    }
    let col: u16 = 3;
    let r_margin: u16 = if dw >= 60 { 2 } else { 1 };
    let meta_budget = if item.meta.is_empty() || dw < 36 {
        0
    } else {
        24u16.min(dw / 3)
    };
    let label_budget = dw.saturating_sub(col).saturating_sub(if meta_budget > 0 {
        meta_budget.saturating_add(r_margin).saturating_add(2)
    } else {
        r_margin
    });
    draw_highlighted_label(
        grid,
        col,
        row,
        label_budget,
        &item.label,
        &item.positions,
        text_style,
        hi_style,
    );

    if meta_budget > 0 {
        paint_semantic_meta(
            grid,
            (row, dw.saturating_sub(r_margin), meta_budget),
            &item.meta,
            bg,
            is_cur,
            tokens,
        );
    }
}

fn render_preview_row(
    grid: &mut CellGrid,
    state: &DrawerState,
    dw: u16,
    row: u16,
    tokens: &SemanticTokens,
) {
    let bg = tokens.planes.cursorline;
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg).with_bold();
    let ink_st = SgrStyle::fg(tokens.inks.ink).with_bg(bg);
    fill_row_width(grid, row, dw, ink_st);

    let Some(sel) = state.items.get(state.cursor) else {
        grid.put_str(2, row, dw.saturating_sub(4), "no matching entries", lbl_st);
        return;
    };
    grid.put_str(2, row, 8, "selected", lbl_st);
    let r_margin: u16 = if dw >= 60 { 2 } else { 1 };
    let meta_clean = sanitize(&sel.meta);
    let meta_w = u16::try_from(display_width_sanitized(&meta_clean)).unwrap_or(0);
    let show_meta = meta_w > 0 && dw >= meta_w.saturating_add(26);
    let cmd_avail = dw.saturating_sub(12).saturating_sub(if show_meta {
        meta_w.saturating_add(r_margin).saturating_add(3)
    } else {
        r_margin
    });
    if cmd_avail > 0 {
        let fitted = cut::fit_back(usize::from(cmd_avail), &sanitize(&sel.label));
        grid.put_str(12, row, cmd_avail, &fitted, ink_st);
    }
    if show_meta {
        paint_semantic_meta(
            grid,
            (row, dw.saturating_sub(r_margin), meta_w),
            &meta_clean,
            bg,
            false,
            tokens,
        );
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
    let (chords, right_text): (&[KeyChord<'static>], Option<&'static str>) = match state.kind {
        DrawerKind::History => (&HISTORY_CHORDS, Some("SQLite WAL · FTS5")),
        DrawerKind::Jump => (&JUMP_CHORDS, Some("frecency")),
        DrawerKind::Pick { multi: true } => (&PICK_MULTI_CHORDS, Some("multi")),
        DrawerKind::Pick { multi: false } => (&PICK_SINGLE_CHORDS, None),
    };
    let r_margin: u16 = if dw >= 60 { 2 } else { 1 };
    let right_w = right_text.map_or(0, |s| {
        u16::try_from(display_width_sanitized(s)).unwrap_or(0)
    });
    let usable = dw.saturating_sub(r_margin.saturating_add(2));
    let plan = fit_keycap_rail(usable, 0, chords, right_w);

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
