//! Study `S3b` `CellGrid` tree & interactive table painters for [`crate::json_doc::JsonStreamDoc`]
//! (RFC-0006 §3.2, Issue #34).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use collet_term::{
    MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle, TermColor,
};
use collet_tui::{AlignedColumns, CellGrid, ColSpan, FractionalBar, cut};

use crate::json_doc::{
    JsonNodeKind, JsonStreamDoc, JsonTable, JsonTreeNode, JsonViewMode, build_json_aligned_columns,
    format_iec_byte_hint,
};
use crate::render_panes::{PaintCtx, fill_span};
use crate::syntax_contrast::clamp_fg_for_bg;

/// Bundled rendering parameters for one `JsonTable` data row (`6` fields <= 12).
pub(crate) struct JsonTableRowCtx<'a> {
    pub tbl: &'a JsonTable,
    pub aligned: &'a AlignedColumns,
    pub tokens: &'a SemanticTokens,
    pub bg: TermColor,
    pub show_bar: bool,
    pub is_best: bool,
}

/// Paint one visible row of a [`JsonStreamDoc`] into `grid`.
pub(crate) fn paint_json_row(
    grid: &mut CellGrid,
    row_y: u16,
    doc: &JsonStreamDoc,
    vis_row: u32,
    is_selected: bool,
    ctx: PaintCtx<'_>,
) {
    match doc.view_mode {
        JsonViewMode::Tree => {
            paint_json_tree_row(grid, row_y, doc, vis_row as usize, is_selected, ctx);
        }
        JsonViewMode::Table => {
            if let Some(ref tbl) = doc.table {
                paint_json_table_row(grid, row_y, tbl, vis_row as usize, is_selected, ctx);
            } else {
                paint_json_tree_row(grid, row_y, doc, vis_row as usize, is_selected, ctx);
            }
        }
    }
}

fn node_display_value(node: &JsonTreeNode) -> String {
    if !node.collapsed && !node.children.is_empty() {
        return match node.kind {
            JsonNodeKind::Object => format!("{{{} keys}}", node.children.len()),
            JsonNodeKind::Array => format!("[{} items]", node.children.len()),
            _ => node.summary.clone(),
        };
    }
    node.summary.clone()
}

fn paint_json_tree_row(
    grid: &mut CellGrid,
    row_y: u16,
    doc: &JsonStreamDoc,
    vis_row: usize,
    is_selected: bool,
    ctx: PaintCtx<'_>,
) {
    let bg = if is_selected {
        ctx.tokens.planes.cursorline
    } else {
        ctx.tokens.planes.ground
    };
    fill_span(
        grid,
        ctx.base_col,
        row_y,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    let Some(&nid) = doc.visible_tree_nodes.get(vis_row) else {
        return;
    };
    let Some(node) = doc.nodes.get(nid) else {
        return;
    };
    if is_selected {
        grid.set(
            ctx.base_col,
            row_y,
            "▌",
            SgrStyle::fg(ctx.tokens.accents.focus).with_bg(bg),
        );
    }

    let limit = ctx.base_col.saturating_add(ctx.pane_cols);
    paint_indent_guides(grid, row_y, ctx.base_col, node.depth, limit, bg, ctx.tokens);
    let mut x = ctx
        .base_col
        .saturating_add(2)
        .saturating_add(node.depth.saturating_mul(2))
        .min(limit);

    x = paint_tree_glyph_and_key(grid, row_y, x, limit, node, is_selected, bg, ctx.tokens);
    paint_tree_value_and_hint(grid, row_y, x, limit, node, bg, ctx.tokens);
}

fn paint_indent_guides(
    grid: &mut CellGrid,
    row_y: u16,
    base_col: u16,
    depth: u16,
    limit: u16,
    bg: TermColor,
    tokens: &SemanticTokens,
) {
    let guide_st = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    for d in 0..depth {
        let gx = base_col
            .saturating_add(2)
            .saturating_add(d.saturating_mul(2));
        if gx < limit {
            grid.set(gx, row_y, "│", guide_st);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_tree_glyph_and_key(
    grid: &mut CellGrid,
    row_y: u16,
    mut x: u16,
    limit: u16,
    node: &JsonTreeNode,
    is_selected: bool,
    bg: TermColor,
    tokens: &SemanticTokens,
) -> u16 {
    let is_container = !node.children.is_empty();
    let glyph = if !is_container {
        "· "
    } else if node.collapsed {
        "▸ "
    } else {
        "▾ "
    };
    let glyph_fg = if is_selected && is_container {
        clamp_fg_for_bg(tokens.accents.focus, bg, tokens, MIN_WCAG_CONTRAST_X100)
    } else {
        clamp_fg_for_bg(tokens.inks.muted, bg, tokens, MIN_MUTED_CONTRAST_X100)
    };
    x = x.saturating_add(grid.put_str(
        x,
        row_y,
        limit.saturating_sub(x),
        glyph,
        SgrStyle::fg(glyph_fg).with_bg(bg),
    ));

    let Some(ref k) = node.key else {
        return x;
    };
    let raw_k_fg = if k.starts_with('[') {
        tokens.inks.secondary
    } else {
        tokens.syntax.keyword
    };
    let key_fg = clamp_fg_for_bg(raw_k_fg, bg, tokens, MIN_WCAG_CONTRAST_X100);
    let mut key_st = SgrStyle::fg(key_fg).with_bg(bg);
    if is_selected || is_container {
        key_st = key_st.with_bold();
    }
    x = x.saturating_add(grid.put_str(x, row_y, limit.saturating_sub(x), k, key_st));
    let sep_fg = clamp_fg_for_bg(tokens.inks.muted, bg, tokens, MIN_MUTED_CONTRAST_X100);
    x.saturating_add(grid.put_str(
        x,
        row_y,
        limit.saturating_sub(x),
        ": ",
        SgrStyle::fg(sep_fg).with_bg(bg),
    ))
}

fn tree_value_raw_fg(kind: JsonNodeKind, folded: bool, tokens: &SemanticTokens) -> TermColor {
    if folded {
        return tokens.inks.muted;
    }
    match kind {
        JsonNodeKind::String => tokens.syntax.string,
        JsonNodeKind::Number => tokens.syntax.constant,
        JsonNodeKind::Bool => tokens.accents.ok,
        JsonNodeKind::Null => tokens.inks.muted,
        JsonNodeKind::Object | JsonNodeKind::Array => tokens.inks.secondary,
    }
}

fn paint_tree_value_and_hint(
    grid: &mut CellGrid,
    row_y: u16,
    mut x: u16,
    limit: u16,
    node: &JsonTreeNode,
    bg: TermColor,
    tokens: &SemanticTokens,
) {
    let val_text = node_display_value(node);
    let folded_container = !node.children.is_empty() && node.collapsed;
    let raw_val_fg = tree_value_raw_fg(node.kind, folded_container, tokens);
    let min_val = if raw_val_fg == tokens.inks.muted {
        MIN_MUTED_CONTRAST_X100
    } else {
        MIN_WCAG_CONTRAST_X100
    };
    let val_fg = clamp_fg_for_bg(raw_val_fg, bg, tokens, min_val);
    let mut val_st = SgrStyle::fg(val_fg).with_bg(bg);
    if folded_container {
        val_st = val_st.with_italic();
    }
    let avail = limit.saturating_sub(x);
    let fitted = cut::fit_back(usize::from(avail), &val_text);
    x = x.saturating_add(grid.put_str(x, row_y, avail, &fitted, val_st));

    let Some(hint) = format_iec_byte_hint(node.key.as_deref(), node.kind, &node.summary) else {
        return;
    };
    let hint_text = format!("  // {hint}");
    let hint_avail = limit.saturating_sub(x);
    if hint_avail >= 6 {
        let hint_fg = clamp_fg_for_bg(tokens.inks.muted, bg, tokens, MIN_MUTED_CONTRAST_X100);
        let fit_h = cut::fit_back(usize::from(hint_avail), &hint_text);
        grid.put_str(
            x,
            row_y,
            hint_avail,
            &fit_h,
            SgrStyle::fg(hint_fg).with_bg(bg).with_italic(),
        );
    }
}

fn paint_json_table_row(
    grid: &mut CellGrid,
    row_y: u16,
    tbl: &JsonTable,
    vis_row: usize,
    is_selected: bool,
    ctx: PaintCtx<'_>,
) {
    let left_pad = ctx.base_col.saturating_add(2);
    let (aligned, show_bar) =
        build_json_aligned_columns(tbl, ctx.base_col.saturating_add(ctx.pane_cols), left_pad);

    let bg = if vis_row == 0 {
        ctx.tokens.planes.surface
    } else if vis_row >= 2 && is_selected {
        ctx.tokens.planes.cursorline
    } else {
        ctx.tokens.planes.ground
    };
    fill_span(
        grid,
        ctx.base_col,
        row_y,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    if vis_row == 1 {
        let rule_st = SgrStyle::fg(ctx.tokens.inks.border).with_bg(bg);
        for off in 0..ctx.pane_cols {
            grid.set(ctx.base_col.saturating_add(off), row_y, "─", rule_st);
        }
        return;
    }

    if vis_row == 0 {
        let hdr_fg = clamp_fg_for_bg(
            ctx.tokens.accents.focus,
            bg,
            ctx.tokens,
            MIN_WCAG_CONTRAST_X100,
        );
        let hdr_st = SgrStyle::fg(hdr_fg).with_bg(bg).with_bold();
        for (idx, h) in tbl.headers.iter().enumerate() {
            aligned.paint_cell(grid, row_y, idx, h, hdr_st);
        }
        if show_bar && let Some(ref title) = tbl.bar_col_title {
            aligned.paint_cell(grid, row_y, tbl.headers.len(), title, hdr_st);
        }
        return;
    }

    let data_idx = vis_row.saturating_sub(2);
    let Some(row) = tbl.rows.get(data_idx) else {
        return;
    };
    if is_selected {
        grid.set(
            ctx.base_col,
            row_y,
            "▌",
            SgrStyle::fg(ctx.tokens.accents.focus).with_bg(bg),
        );
    }
    let row_ctx = JsonTableRowCtx {
        tbl,
        aligned: &aligned,
        tokens: ctx.tokens,
        bg,
        show_bar,
        is_best: tbl.best_row == Some(data_idx),
    };
    paint_json_table_data_cells(grid, row_y, row, data_idx, &row_ctx);
}

pub(crate) fn paint_json_table_data_cells(
    grid: &mut CellGrid,
    row_y: u16,
    row: &[String],
    data_idx: usize,
    rctx: &JsonTableRowCtx<'_>,
) {
    let ok_fg = clamp_fg_for_bg(
        rctx.tokens.accents.ok,
        rctx.bg,
        rctx.tokens,
        MIN_WCAG_CONTRAST_X100,
    );
    let warn_fg = clamp_fg_for_bg(
        rctx.tokens.accents.warn,
        rctx.bg,
        rctx.tokens,
        MIN_WCAG_CONTRAST_X100,
    );
    let ink_fg = clamp_fg_for_bg(
        rctx.tokens.inks.ink,
        rctx.bg,
        rctx.tokens,
        MIN_WCAG_CONTRAST_X100,
    );
    let sec_fg = clamp_fg_for_bg(
        rctx.tokens.inks.secondary,
        rctx.bg,
        rctx.tokens,
        MIN_WCAG_CONTRAST_X100,
    );

    for (idx, cell) in row.iter().enumerate() {
        let st = if idx == 0 && rctx.is_best {
            SgrStyle::fg(ok_fg).with_bg(rctx.bg).with_bold()
        } else if rctx.tbl.is_hyperfine && idx == 4 {
            if rctx.is_best {
                SgrStyle::fg(ok_fg).with_bg(rctx.bg).with_bold()
            } else {
                SgrStyle::fg(warn_fg).with_bg(rctx.bg)
            }
        } else if idx == 0 || rctx.is_best {
            SgrStyle::fg(ink_fg).with_bg(rctx.bg)
        } else {
            SgrStyle::fg(sec_fg).with_bg(rctx.bg)
        };
        rctx.aligned.paint_cell(grid, row_y, idx, cell, st);
    }

    if rctx.show_bar
        && let Some(bar_span) = rctx.aligned.span(rctx.tbl.headers.len())
        && let Some(&bps) = rctx.tbl.rel_bps.get(data_idx)
    {
        paint_table_bar_cell(grid, row_y, bar_span, bps, rctx);
    }
}

fn paint_table_bar_cell(
    grid: &mut CellGrid,
    row_y: u16,
    span: ColSpan,
    bps: u64,
    rctx: &JsonTableRowCtx<'_>,
) {
    let suffix = if rctx.tbl.is_hyperfine && rctx.is_best {
        " fastest".to_string()
    } else if !rctx.tbl.is_hyperfine {
        format!(" {:>2}%", bps.saturating_add(50) / 100)
    } else {
        String::new()
    };
    let suffix_reserve: u16 = if rctx.tbl.is_hyperfine { 8 } else { 4 };
    let bar_w = span.len.saturating_sub(suffix_reserve).max(4).min(span.len);
    let bar_fg = if rctx.is_best {
        rctx.tokens.accents.ok
    } else {
        rctx.tokens.accents.info
    };
    let bar = FractionalBar::new(
        bar_w,
        bps,
        SgrStyle::fg(bar_fg).with_bg(rctx.bg),
        SgrStyle::fg(rctx.tokens.inks.border).with_bg(rctx.bg),
    )
    .with_track(if rctx.tbl.is_hyperfine { "·" } else { "─" });
    bar.paint(grid, span.start, row_y);

    let suf_w = u16::try_from(suffix.len()).unwrap_or(0);
    if suf_w > 0 && span.start.saturating_add(bar_w) < span.end() {
        let sx = span.start.saturating_add(bar_w);
        let avail = span.end().saturating_sub(sx);
        let suf_fg = if rctx.tbl.is_hyperfine && rctx.is_best {
            clamp_fg_for_bg(
                rctx.tokens.accents.ok,
                rctx.bg,
                rctx.tokens,
                MIN_WCAG_CONTRAST_X100,
            )
        } else {
            clamp_fg_for_bg(
                rctx.tokens.inks.muted,
                rctx.bg,
                rctx.tokens,
                MIN_MUTED_CONTRAST_X100,
            )
        };
        let mut st = SgrStyle::fg(suf_fg).with_bg(rctx.bg);
        if rctx.tbl.is_hyperfine && rctx.is_best {
            st = st.with_bold();
        }
        grid.put_str(sx, row_y, avail, &suffix, st);
    }
}
