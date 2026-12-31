//! Study `S3c` (`--inline` / `--paging=never`) Auto-Table renderer built on `AlignedColumns`
//! (`gutter >= 2`, right-aligned numeric headers/values), relative `FractionalBar` columns,
//! and `ok`-badged fastest speedup (`1.00× fastest`), with `SGR 39/49` inline ground inheritance
//! and zero ANSI under `ColorTier::NoColor` (RFC-0006 §3.2, Issue #34).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use collet_term::{
    ColorTier, MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle,
    display_width,
};
use collet_tui::{
    AlignedColumns, CellGrid, ColSpan, ColumnAlign, FractionalBar, ViewportGeom, cut,
    place_aligned_cell,
};

use crate::json_doc::{JsonTable, build_json_aligned_columns};
use crate::json_render::{JsonTableRowCtx, paint_json_table_data_cells};
use crate::render::{SeamFrameMeta, SeamTableRegion};
use crate::syntax_contrast::clamp_fg_for_bg;

pub(crate) fn push_styled(out: &mut String, text: &str, style: SgrStyle, tier: ColorTier) {
    if tier == ColorTier::NoColor {
        out.push_str(text);
        return;
    }
    let mut seq = String::new();
    style.write_sgr(tier, &mut seq);
    if seq.is_empty() {
        out.push_str(text);
    } else {
        out.push_str(&seq);
        out.push_str(text);
        out.push_str("\x1b[0m");
    }
}

/// Render a [`JsonTable`] as a non-AltScreen inline string (`SGR 39/49` ground inheritance,
/// zero ANSI escapes under `ColorTier::NoColor`) using `AlignedColumns` + `FractionalBar`.
#[must_use]
pub fn render_json_table_inline(
    tbl: &JsonTable,
    width: u16,
    tokens: &SemanticTokens,
    tier: ColorTier,
) -> String {
    let cols = width.max(40);
    let left_pad: u16 = 2;
    let (aligned, show_bar) = build_json_aligned_columns(tbl, cols, left_pad);

    let mut out = String::new();
    let hdr_st = SgrStyle::fg(tokens.accents.focus).with_bold();
    let rule_st = SgrStyle::fg(tokens.inks.border);

    write_aligned_header_inline(&mut out, tbl, &aligned, show_bar, hdr_st, tier);
    out.push('\n');

    let rule_w = aligned
        .spans()
        .last()
        .map_or(usize::from(cols.saturating_sub(left_pad)), |s| {
            usize::from(s.end().saturating_sub(left_pad))
        });
    out.push_str(&" ".repeat(usize::from(left_pad)));
    push_styled(&mut out, &"─".repeat(rule_w), rule_st, tier);
    out.push('\n');

    for (row_i, row) in tbl.rows.iter().enumerate() {
        write_aligned_data_inline(&mut out, tbl, row, row_i, &aligned, show_bar, tokens, tier);
        out.push('\n');
    }
    out
}

fn write_aligned_header_inline(
    out: &mut String,
    tbl: &JsonTable,
    aligned: &AlignedColumns,
    show_bar: bool,
    hdr_st: SgrStyle,
    tier: ColorTier,
) {
    let mut cur_col: u16 = 0;
    for (idx, h) in tbl.headers.iter().enumerate() {
        let Some(span) = aligned.span(idx) else {
            continue;
        };
        let align = aligned
            .aligns()
            .get(idx)
            .copied()
            .unwrap_or(ColumnAlign::Left);
        write_aligned_cell_inline(out, &mut cur_col, span, align, h, hdr_st, tier);
    }
    if show_bar
        && let Some(ref title) = tbl.bar_col_title
        && let Some(span) = aligned.span(tbl.headers.len())
    {
        write_aligned_cell_inline(
            out,
            &mut cur_col,
            span,
            ColumnAlign::Left,
            title,
            hdr_st,
            tier,
        );
    }
}

fn inline_data_cell_style(
    idx: usize,
    is_hyperfine: bool,
    is_best: bool,
    tokens: &SemanticTokens,
) -> SgrStyle {
    if idx == 0 && is_best {
        return SgrStyle::fg(tokens.accents.ok).with_bold();
    }
    if is_hyperfine && idx == 4 {
        return if is_best {
            SgrStyle::fg(tokens.accents.ok).with_bold()
        } else {
            SgrStyle::fg(tokens.accents.warn)
        };
    }
    if idx == 0 || is_best {
        SgrStyle::fg(tokens.inks.ink)
    } else {
        SgrStyle::fg(tokens.inks.secondary)
    }
}

#[allow(clippy::too_many_arguments)]
fn write_aligned_data_inline(
    out: &mut String,
    tbl: &JsonTable,
    row: &[String],
    row_i: usize,
    aligned: &AlignedColumns,
    show_bar: bool,
    tokens: &SemanticTokens,
    tier: ColorTier,
) {
    let is_best = tbl.best_row == Some(row_i);
    let mut cur_col: u16 = 0;

    for (idx, cell) in row.iter().enumerate() {
        let Some(span) = aligned.span(idx) else {
            continue;
        };
        let align = aligned
            .aligns()
            .get(idx)
            .copied()
            .unwrap_or(ColumnAlign::Left);
        let st = inline_data_cell_style(idx, tbl.is_hyperfine, is_best, tokens);
        write_aligned_cell_inline(out, &mut cur_col, span, align, cell, st, tier);
    }

    if show_bar
        && let Some(span) = aligned.span(tbl.headers.len())
        && let Some(&bps) = tbl.rel_bps.get(row_i)
    {
        write_inline_bar_col(
            out,
            cur_col,
            span,
            bps,
            tbl.is_hyperfine,
            is_best,
            tokens,
            tier,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn write_inline_bar_col(
    out: &mut String,
    cur_col: u16,
    span: ColSpan,
    bps: u64,
    is_hyperfine: bool,
    is_best: bool,
    tokens: &SemanticTokens,
    tier: ColorTier,
) {
    let pad = span.start.saturating_sub(cur_col);
    out.push_str(&" ".repeat(usize::from(pad)));
    let suffix = if is_hyperfine && is_best {
        " fastest".to_string()
    } else if !is_hyperfine {
        format!(" {:>2}%", bps.saturating_add(50) / 100)
    } else {
        String::new()
    };
    let suffix_reserve: u16 = if is_hyperfine { 8 } else { 4 };
    let bar_w = span.len.saturating_sub(suffix_reserve).max(4).min(span.len);
    let fill_fg = if is_best {
        tokens.accents.ok
    } else {
        tokens.accents.info
    };
    let bar = FractionalBar::new(
        bar_w,
        bps,
        SgrStyle::fg(fill_fg),
        SgrStyle::fg(tokens.inks.border),
    )
    .with_track(if is_hyperfine { "·" } else { "─" });
    bar.render_inline(tier, out);
    if !suffix.is_empty() {
        let suf_st = if is_hyperfine && is_best {
            SgrStyle::fg(tokens.accents.ok).with_bold()
        } else {
            SgrStyle::fg(tokens.inks.muted)
        };
        push_styled(out, &suffix, suf_st, tier);
    }
}

fn write_aligned_cell_inline(
    out: &mut String,
    cur_col: &mut u16,
    span: ColSpan,
    align: ColumnAlign,
    text: &str,
    style: SgrStyle,
    tier: ColorTier,
) {
    if span.len == 0 {
        return;
    }
    let fitted = cut::fit_back(usize::from(span.len), text);
    let fitted_w = u16::try_from(display_width(&fitted)).unwrap_or(span.len);
    let place = place_aligned_cell(span, align, fitted_w);
    let lead = place.start.saturating_sub(*cur_col);
    if lead > 0 {
        out.push_str(&" ".repeat(usize::from(lead)));
    }
    push_styled(out, &fitted, style, tier);
    *cur_col = place.start.saturating_add(place.len);
}

/// Paint one [`JsonTable`] into a `CellGrid` starting at `start_row` on `planes.ground`,
/// returning the next free row and registering its [`SeamTableRegion`] for `FrameAuditor`.
pub fn paint_inline_table_section(
    grid: &mut CellGrid,
    start_row: u16,
    tbl: &JsonTable,
    tokens: &SemanticTokens,
    meta: &mut SeamFrameMeta,
) -> u16 {
    let cols = grid.cols();
    let rows = grid.rows();
    if start_row >= rows {
        return rows;
    }
    let left_pad: u16 = 2;
    let bg = tokens.planes.ground;
    let (aligned, show_bar) = build_json_aligned_columns(tbl, cols, left_pad);

    let hdr_fg = clamp_fg_for_bg(tokens.accents.focus, bg, tokens, MIN_WCAG_CONTRAST_X100);
    let hdr_st = SgrStyle::fg(hdr_fg).with_bg(bg).with_bold();
    for (idx, h) in tbl.headers.iter().enumerate() {
        aligned.paint_cell(grid, start_row, idx, h, hdr_st);
    }
    if show_bar && let Some(ref title) = tbl.bar_col_title {
        aligned.paint_cell(grid, start_row, tbl.headers.len(), title, hdr_st);
    }

    let rule_row = start_row.saturating_add(1);
    if rule_row < rows {
        let rule_st = SgrStyle::fg(tokens.inks.border).with_bg(bg);
        let rule_end = aligned
            .spans()
            .last()
            .map_or(cols.saturating_sub(1), |s| s.end().min(cols));
        for c in left_pad..rule_end {
            grid.set(c, rule_row, "─", rule_st);
        }
    }

    let data_start = start_row.saturating_add(2);
    let mut cur_row = data_start;
    for (row_i, row) in tbl.rows.iter().enumerate() {
        if cur_row >= rows {
            break;
        }
        let rctx = JsonTableRowCtx {
            tbl,
            aligned: &aligned,
            tokens,
            bg,
            show_bar,
            is_best: tbl.best_row == Some(row_i),
        };
        paint_json_table_data_cells(grid, cur_row, row, row_i, &rctx);
        cur_row = cur_row.saturating_add(1);
    }

    meta.table_regions.push(SeamTableRegion {
        header_row: start_row,
        data_rows: data_start..cur_row,
        spans: aligned.spans().to_vec(),
        aligns: aligned.aligns().to_vec(),
        gutter: aligned.gutter(),
    });
    cur_row
}

/// Paint one or more inline specimen [`JsonTable`]s onto a `CellGrid` (for Study `S3c` `.plate`
/// goldens and `FrameAuditor` multi-palette / multi-width verification).
#[must_use]
pub fn render_inline_tables_grid(
    tables: &[(&str, &JsonTable)],
    geom: ViewportGeom,
    tokens: &SemanticTokens,
) -> (CellGrid, SeamFrameMeta) {
    let cols = geom.cols.max(1);
    let rows = geom.rows.max(1);
    let bg = tokens.planes.ground;
    let mut grid = CellGrid::new(cols, rows);
    grid.clear(SgrStyle::fg(tokens.inks.ink).with_bg(bg));
    let mut meta = SeamFrameMeta::default();
    let muted_fg = clamp_fg_for_bg(tokens.inks.muted, bg, tokens, MIN_MUTED_CONTRAST_X100);
    let focus_fg = clamp_fg_for_bg(tokens.accents.focus, bg, tokens, MIN_WCAG_CONTRAST_X100);
    let lbl_st = SgrStyle::fg(muted_fg).with_bg(bg);
    let mark_st = SgrStyle::fg(focus_fg).with_bg(bg);
    let spacious = rows >= 18;

    let mut y: u16 = if spacious { 1 } else { 0 };
    for (idx, &(caption, tbl)) in tables.iter().enumerate() {
        if idx > 0 {
            y = y.saturating_add(if spacious { 2 } else { 1 });
        }
        if y >= rows {
            break;
        }
        if !caption.is_empty() {
            grid.put_str(2, y, 2, "▸ ", mark_st);
            let fit = cut::fit_back(usize::from(cols.saturating_sub(6)), caption);
            grid.put_str(4, y, cols.saturating_sub(6), &fit, lbl_st);
            y = y.saturating_add(if spacious { 2 } else { 1 });
        }
        y = paint_inline_table_section(&mut grid, y, tbl, tokens, &mut meta);
    }
    (grid, meta)
}
