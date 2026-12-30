//! Sanzo Wada `R1d` `CellGrid` renderer for [`DrawerState`] (RFC-0006 §3.3, Issue #30).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics or slice indexing.

use collet_term::{SemanticTokens, SgrStyle, display_width_sanitized, grapheme_width, sanitize};
use collet_tui::{CellGrid, CursorPlacement, CutMode, KeyChord, KeycapRail, cut};
use unicode_segmentation::UnicodeSegmentation;

use crate::drawer::{DrawerCandidate, DrawerKind, DrawerState};

const HISTORY_CHORDS: [KeyChord<'static>; 6] = [
    KeyChord {
        key: "↵",
        label: "insert",
        short_label: Some("ok"),
        rank: 0,
    },
    KeyChord {
        key: "Alt+↵",
        label: "run",
        short_label: None,
        rank: 1,
    },
    KeyChord {
        key: "^S",
        label: "scope",
        short_label: Some("scp"),
        rank: 1,
    },
    KeyChord {
        key: "^O",
        label: "ok-only",
        short_label: Some("ok"),
        rank: 2,
    },
    KeyChord {
        key: "^W",
        label: "del word",
        short_label: Some("del"),
        rank: 2,
    },
    KeyChord {
        key: "Esc",
        label: "cancel",
        short_label: Some("esc"),
        rank: 0,
    },
];

const JUMP_CHORDS: [KeyChord<'static>; 2] = [
    KeyChord {
        key: "↵",
        label: "cd",
        short_label: None,
        rank: 0,
    },
    KeyChord {
        key: "Esc",
        label: "cancel",
        short_label: Some("esc"),
        rank: 0,
    },
];

const PICK_MULTI_CHORDS: [KeyChord<'static>; 4] = [
    KeyChord {
        key: "Tab",
        label: "mark",
        short_label: None,
        rank: 0,
    },
    KeyChord {
        key: "^A",
        label: "all",
        short_label: None,
        rank: 1,
    },
    KeyChord {
        key: "↵",
        label: "confirm",
        short_label: Some("ok"),
        rank: 0,
    },
    KeyChord {
        key: "Esc",
        label: "cancel",
        short_label: Some("esc"),
        rank: 0,
    },
];

const PICK_SINGLE_CHORDS: [KeyChord<'static>; 2] = [
    KeyChord {
        key: "↵",
        label: "select",
        short_label: Some("ok"),
        rank: 0,
    },
    KeyChord {
        key: "Esc",
        label: "cancel",
        short_label: Some("esc"),
        rank: 0,
    },
];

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
    let base_style = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.surface);
    let mut grid = CellGrid::new(width, height);
    grid.clear(base_style);

    let header_cursor_col = render_header_row(&mut grid, state, width, tokens);
    let has_div = height >= 5;
    let has_preview = height >= 7;
    if has_div {
        paint_divider_row(&mut grid, 1, width, tokens);
    }
    let list_top: u16 = if has_div { 2 } else { 1 };
    let footer_row = height.saturating_sub(1);
    let list_bottom = if has_preview {
        footer_row.saturating_sub(2)
    } else {
        footer_row
    };
    render_candidate_rows(
        &mut grid,
        state,
        width,
        list_top,
        list_bottom.saturating_sub(list_top),
        tokens,
    );

    if has_preview {
        paint_divider_row(&mut grid, footer_row.saturating_sub(2), width, tokens);
        render_preview_row(
            &mut grid,
            state,
            width,
            footer_row.saturating_sub(1),
            tokens,
        );
    }
    render_footer_row(&mut grid, state, footer_row, tokens);

    let cursor = CursorPlacement {
        col: header_cursor_col.min(width.saturating_sub(1)),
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
    cols: u16,
    tokens: &SemanticTokens,
) -> u16 {
    let bg = tokens.planes.raised;
    let hdr_style = SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold();
    let accent = SgrStyle::fg(tokens.accents.focus).with_bg(bg).with_bold();
    let prompt_sep = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    grid.fill_row(0, hdr_style);
    grid.set(0, 0, "▌", SgrStyle::fg(tokens.accents.focus).with_bg(bg));

    let title = match state.kind {
        DrawerKind::History => "stride hist",
        DrawerKind::Jump => "stride jump",
        DrawerKind::Pick { multi: false } => "stride pick",
        DrawerKind::Pick { multi: true } => "stride pick*",
    };
    let mut col: u16 = 2;
    col = col.saturating_add(grid.put_str(col, 0, cols.saturating_sub(col), title, accent));
    col = col.saturating_add(grid.put_str(col, 0, cols.saturating_sub(col), " ❯ ", prompt_sep));

    let right_w = paint_header_pills_and_counts(grid, state, cols, col, tokens);
    let query_budget = cols
        .saturating_sub(col)
        .saturating_sub(right_w.saturating_add(2));
    let query_shown = cut::fit(CutMode::Back, usize::from(query_budget), &state.query);
    col.saturating_add(grid.put_str(col, 0, query_budget, &query_shown, hdr_style))
}

fn paint_header_pills_and_counts(
    grid: &mut CellGrid,
    state: &DrawerState,
    cols: u16,
    min_col: u16,
    tokens: &SemanticTokens,
) -> u16 {
    let bg = tokens.planes.raised;
    let pill_bg = tokens.planes.surface;
    let count_txt = format!("{} / {}", state.items.len(), state.total_source);
    let count_w = u16::try_from(display_width_sanitized(&count_txt)).unwrap_or(0);
    let mut rx = cols.saturating_sub(1);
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
    let mut used = count_w.saturating_add(1);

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
            rx = rx.saturating_sub(sw.saturating_add(1));
            grid.put_str(
                rx,
                0,
                sw,
                &scope_pill,
                SgrStyle::fg(tokens.accents.focus)
                    .with_bg(pill_bg)
                    .with_bold(),
            );
            used = used.saturating_add(sw).saturating_add(1);
        }
    }
    used
}

fn render_candidate_rows(
    grid: &mut CellGrid,
    state: &DrawerState,
    cols: u16,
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
            render_one_candidate(grid, row, cols, item, is_cur, is_marked, tokens);
        }
        r = r.saturating_add(1);
    }
}

fn render_one_candidate(
    grid: &mut CellGrid,
    row: u16,
    cols: u16,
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
    let meta_style = if is_cur {
        SgrStyle::fg(tokens.inks.ink).with_bg(bg)
    } else {
        SgrStyle::fg(tokens.inks.muted).with_bg(bg)
    };
    grid.fill_row(row, text_style);

    if is_cur {
        grid.set(0, row, "▌", SgrStyle::fg(tokens.accents.focus).with_bg(bg));
    }
    if is_marked {
        grid.set(1, row, "*", hi_style);
    }
    let col: u16 = 3;
    let meta_budget = if item.meta.is_empty() || cols < 36 {
        0
    } else {
        22u16.min(cols / 3)
    };
    let label_budget = cols.saturating_sub(col).saturating_sub(if meta_budget > 0 {
        meta_budget.saturating_add(2)
    } else {
        1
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
        let meta_fit = cut::fit(CutMode::Back, usize::from(meta_budget), &item.meta);
        let mw = u16::try_from(display_width_sanitized(&meta_fit)).unwrap_or(0);
        let start = cols.saturating_sub(1).saturating_sub(mw);
        grid.put_str(start, row, mw, &meta_fit, meta_style);
    }
}

fn render_preview_row(
    grid: &mut CellGrid,
    state: &DrawerState,
    cols: u16,
    row: u16,
    tokens: &SemanticTokens,
) {
    let st = SgrStyle::fg(tokens.inks.muted).with_bg(tokens.planes.surface);
    grid.fill_row(row, st);
    let summary = state.items.get(state.cursor).map_or_else(
        || "no matching entries".to_string(),
        |sel| {
            format!(
                "selected  {}  ·  {}",
                sanitize(&sel.label),
                sanitize(&sel.meta)
            )
        },
    );
    let fitted = cut::fit_back(usize::from(cols.saturating_sub(3)), &summary);
    grid.put_str(2, row, cols.saturating_sub(3), &fitted, st);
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

fn render_footer_row(grid: &mut CellGrid, state: &DrawerState, row: u16, tokens: &SemanticTokens) {
    let (chords, right_text): (&[KeyChord<'static>], Option<&'static str>) = match state.kind {
        DrawerKind::History => (&HISTORY_CHORDS, Some("SQLite WAL · FTS5")),
        DrawerKind::Jump => (&JUMP_CHORDS, Some("frecency")),
        DrawerKind::Pick { multi: true } => (&PICK_MULTI_CHORDS, Some("multi")),
        DrawerKind::Pick { multi: false } => (&PICK_SINGLE_CHORDS, None),
    };
    KeycapRail {
        stamp: None,
        chords,
        right_text,
    }
    .paint(grid, row, tokens, tokens.planes.surface);
}
