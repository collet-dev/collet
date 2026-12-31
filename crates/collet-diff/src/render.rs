//! Top-level $O(H_{\text{viewport}})$ `CellGrid` frame projector for `seam` v0.2
//! (Studies `S1`, `S2`, `S3a`, `S3b`, RFC-0003 §2.4, RFC-0006 §3.2, Issue #34).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use core::ops::Range;

use collet_term::{
    ColorTier, MIN_MUTED_CONTRAST_X100, SemanticTokens, SgrStyle, display_width_sanitized,
};
use collet_tui::{CellGrid, ColSpan, ColumnAlign, CursorPlacement, DockLayout, ViewportGeom, cut};

use crate::cursor_render::paint_cursor_layer;
use crate::folding::hunk_ordinal;
use crate::hex_render::paint_hex_view;
use crate::json_doc::{JsonViewMode, build_json_aligned_columns};
use crate::json_render::paint_json_row;
use crate::model::{FileDiff, FilePayload, Hunk};
use crate::reducer::SeamState;
use crate::render_banners::{
    HunkHeaderState, paint_file_header, paint_file_notice, paint_hunk_header,
};
use crate::render_chrome::paint_top_bar;
use crate::render_footer::{paint_help_card, paint_pending_keys, paint_status_bar};
use crate::render_locations::paint_locations_body;
use crate::render_panes::{
    PaintCtx, fill_span, paint_plain_line, paint_split_diff_row, paint_unified_diff_line,
};
use crate::render_sidebar::paint_sidebar_dock;
use crate::render_styled::paint_styled_plain_line;
use crate::row_geom::body_window;
use crate::syntax_contrast::clamp_fg_for_bg;
use crate::syntax_tables::LangId;
use crate::virtual_index::{
    BlockKind, BlockSummary, DocumentKind, PlainStyleMode, SplitGeom, ViewMode, compute_split_geom,
};

/// Declared solid focus hanko span painted in a `seam` frame (audited by `FrameAuditor` `INV-ACCENT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeamHankoSpan {
    pub row: u16,
    pub start_col: u16,
    pub len: u16,
}

/// Declared aligned table region painted in a `seam` frame (audited by `FrameAuditor` `INV-ALIGN`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeamTableRegion {
    pub header_row: u16,
    pub data_rows: Range<u16>,
    pub spans: Vec<ColSpan>,
    pub aligns: Vec<ColumnAlign>,
    pub gutter: u16,
}

/// Structural layout metadata returned alongside a painted `seam` frame (`5` fields <= 12).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeamFrameMeta {
    pub cursor: CursorPlacement,
    pub hanko_spans: Vec<SeamHankoSpan>,
    pub keycap_rows: Vec<u16>,
    pub table_regions: Vec<SeamTableRegion>,
    pub docked_sidebar: bool,
}

fn paint_masthead_hairline(
    doc: &DocumentKind,
    cols: u16,
    rows: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    if rows < 3 {
        return;
    }
    let rule_bg = if matches!(doc, DocumentKind::Hex(_)) {
        tokens.planes.surface
    } else {
        tokens.planes.ground
    };
    let rule_st = SgrStyle::fg(tokens.inks.border).with_bg(rule_bg);
    for c in 0..cols {
        grid.set(c, 1, "─", rule_st);
    }
}

fn resolve_search_params(state: &SeamState) -> (&str, Option<u32>) {
    if state.search.active || state.search.editing {
        (
            state.search.query(),
            state.search.hits.get(state.search.hit_cursor).copied(),
        )
    } else {
        ("", None)
    }
}

fn resolve_primary_and_paint_sidebar(
    state: &SeamState,
    cols: u16,
    body_rows: u16,
    tokens: &SemanticTokens,
    meta: &mut SeamFrameMeta,
    grid: &mut CellGrid,
) -> ColSpan {
    match state.sidebar_dock_for(cols) {
        DockLayout::Split {
            primary,
            divider_col,
            dock,
        } if body_rows > 0 => {
            if let DocumentKind::Diff(ref d) = state.doc {
                let files = (d.files.as_slice(), &d.folds);
                paint_sidebar_dock(grid, state, files, dock, divider_col, body_rows, tokens);
                meta.docked_sidebar = true;
            }
            primary
        }
        DockLayout::Split { primary, .. } | DockLayout::Collapsed { primary } => primary,
    }
}

/// Paint one complete interactive `seam` frame into `grid`, returning structural [`SeamFrameMeta`]
/// for mechanical verification by `FrameAuditor`.
#[must_use]
pub fn paint_seam_frame_with_meta(
    state: &SeamState,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    tier: ColorTier,
    grid: &mut CellGrid,
) -> SeamFrameMeta {
    let cols = geom.cols.max(1);
    let rows = geom.rows.max(1);
    let ground_st = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.ground);
    if grid.cols() != cols || grid.rows() != rows {
        grid.resize(cols, rows, ground_st);
    } else {
        grid.clear(ground_st);
    }

    let mut meta = SeamFrameMeta::default();
    paint_top_bar(state, cols, tokens, &mut meta, grid);
    paint_masthead_hairline(&state.doc, cols, rows, tokens, grid);

    let body_rows = rows.saturating_sub(3);
    let primary =
        resolve_primary_and_paint_sidebar(state, cols, body_rows, tokens, &mut meta, grid);
    let (search_query, active_hit_row) = resolve_search_params(state);
    let ctx = PaintCtx {
        tokens,
        tier,
        h_scroll: state.nav.h_scroll,
        max_lineno: state.vidx.max_lineno,
        base_col: primary.start,
        pane_cols: primary.len,
        search_query,
        active_hit_row,
        v_row: 0,
    };

    match &state.doc {
        DocumentKind::Hex(h) => paint_hex_view(state, h, cols, rows, ctx, grid),
        DocumentKind::JsonStream(j) => {
            paint_json_body(state, j, cols, body_rows, ctx, &mut meta, grid);
        }
        DocumentKind::Locations(l) => {
            paint_locations_body(state, l, body_rows, ctx, grid);
        }
        _ => paint_document_body(state, cols, body_rows, ctx, grid),
    }

    paint_cursor_layer(state, geom, (tokens, tier), &mut meta, grid);

    if rows >= 2 {
        paint_status_bar(state, cols, rows.saturating_sub(1), tokens, &mut meta, grid);
    }
    paint_pending_keys(state, cols, tokens, &mut meta, grid);
    if state.ui.show_help && cols >= 30 && rows >= 10 {
        paint_help_card(tokens, grid);
    }

    meta.cursor = if state.search.editing && rows >= 2 {
        let q_w = u16::try_from(state.search.field.visual_col()).unwrap_or(0);
        let cur_col = 10u16.saturating_add(q_w).min(cols.saturating_sub(1));
        CursorPlacement::visible_at(cur_col, rows.saturating_sub(1))
    } else {
        CursorPlacement::HIDDEN
    };
    meta
}

/// Paint one complete interactive `seam` frame into `grid` in $O(\log B + H_{\text{viewport}})$ time.
#[must_use]
pub fn paint_seam_frame(
    state: &SeamState,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    tier: ColorTier,
    grid: &mut CellGrid,
) -> CursorPlacement {
    paint_seam_frame_with_meta(state, geom, tokens, tier, grid).cursor
}

fn paint_json_body(
    state: &SeamState,
    doc: &crate::json_doc::JsonStreamDoc,
    cols: u16,
    body_rows: u16,
    ctx: PaintCtx<'_>,
    meta: &mut SeamFrameMeta,
    grid: &mut CellGrid,
) {
    let data_rows = body_rows;
    let total = u32::try_from(doc.visible_row_count()).unwrap_or(0);
    if total == 0 || data_rows == 0 {
        return;
    }
    let cursor = state.cursor.row;
    let window = body_window(state, ViewportGeom::new(cols, body_rows.saturating_add(3)));

    for off in 0..data_rows {
        let Some(vis_row) = window.row_at(off) else {
            break;
        };
        let screen_y = 2u16.saturating_add(off);
        let is_selected = vis_row == cursor;
        let row_ctx = PaintCtx {
            v_row: vis_row,
            ..ctx
        };
        paint_json_row(grid, screen_y, doc, vis_row, is_selected, row_ctx);
    }

    if doc.view_mode == JsonViewMode::Table
        && let Some(ref tbl) = doc.table
        && data_rows >= 3
    {
        let left_pad = ctx.base_col.saturating_add(2);
        let (aligned, _) =
            build_json_aligned_columns(tbl, ctx.base_col.saturating_add(ctx.pane_cols), left_pad);
        let drawn_data = tbl.rows.len().min(usize::from(data_rows.saturating_sub(2)));
        let data_end = 4u16.saturating_add(u16::try_from(drawn_data).unwrap_or(0));
        meta.table_regions.push(SeamTableRegion {
            header_row: 2,
            data_rows: 4..data_end,
            spans: aligned.spans().to_vec(),
            aligns: aligned.aligns().to_vec(),
            gutter: aligned.gutter(),
        });
    }
}

fn paint_document_body(
    state: &SeamState,
    cols: u16,
    body_rows: u16,
    ctx: PaintCtx<'_>,
    grid: &mut CellGrid,
) {
    let mode = state.effective_mode_for(cols);
    let split_geom = if mode == ViewMode::Split {
        compute_split_geom(ctx.pane_cols, state.vidx.max_lineno)
    } else {
        None
    };
    let total = state.vidx.total_rows(mode);
    if total == 0 {
        let fg = clamp_fg_for_bg(
            ctx.tokens.inks.muted,
            ctx.tokens.planes.ground,
            ctx.tokens,
            MIN_MUTED_CONTRAST_X100,
        );
        grid.put_str(
            ctx.base_col.saturating_add(2),
            2,
            ctx.pane_cols.saturating_sub(3),
            "No differences.",
            SgrStyle::fg(fg).with_bg(ctx.tokens.planes.ground),
        );
        return;
    }

    let max_scroll = total.saturating_sub(u32::from(body_rows).max(1));
    let scroll_top = state.nav.scroll_top.min(max_scroll);

    for screen_off in 0..body_rows {
        let v_row = scroll_top.saturating_add(u32::from(screen_off));
        let Some((b_idx, inner)) = state.vidx.lookup_row(mode, v_row) else {
            break;
        };
        let Some(&blk) = state.vidx.blocks.get(b_idx) else {
            break;
        };
        let screen_row = screen_off.saturating_add(2);
        let row_ctx = PaintCtx { v_row, ..ctx };
        paint_virtual_block_row(
            state,
            RowTarget {
                blk,
                inner,
                row: screen_row,
                split_geom,
            },
            row_ctx,
            grid,
        );
    }
}

#[derive(Clone, Copy)]
struct RowTarget {
    blk: BlockSummary,
    inner: u32,
    row: u16,
    split_geom: Option<SplitGeom>,
}

fn paint_virtual_block_row(
    state: &SeamState,
    target: RowTarget,
    ctx: PaintCtx<'_>,
    grid: &mut CellGrid,
) {
    match &state.doc {
        DocumentKind::PlainText(p) => {
            if let BlockKind::PlainLines { line_start, .. } = target.blk.kind {
                let li = line_start.saturating_add(target.inner) as usize;
                let lineno = line_start.saturating_add(target.inner).saturating_add(1);
                if let Some(raw) = p.lines.get(li) {
                    if p.style_mode != PlainStyleMode::Syntax {
                        let runs = p
                            .styled_runs
                            .get(li)
                            .map_or(&[] as &[collet_term::StyleRun], Vec::as_slice);
                        paint_styled_plain_line(
                            grid,
                            target.row,
                            lineno,
                            raw,
                            runs,
                            p.style_mode,
                            ctx,
                        );
                    } else {
                        let refs: Vec<&[u8]> = p.lines.iter().map(Vec::as_slice).collect();
                        let st = p.checkpoints.state_at_line(&refs, li);
                        paint_plain_line(grid, target.row, lineno, raw, p.lang, st, ctx);
                    }
                }
            }
        }
        DocumentKind::Diff(d) => {
            let Some(file) = d.files.get(target.blk.file_idx as usize) else {
                return;
            };
            let lang = d
                .langs
                .get(target.blk.file_idx as usize)
                .copied()
                .unwrap_or(LangId::PLAIN);
            let closed = d.folds.closed.contains(&(target.blk.file_idx as usize));
            paint_diff_block_row(state, (file, closed), lang, target, ctx, grid);
        }
        DocumentKind::Hex(_) | DocumentKind::JsonStream(_) | DocumentKind::Locations(_) => {}
    }
}

fn paint_diff_block_row(
    state: &SeamState,
    (file, closed): (&FileDiff, bool),
    lang: LangId,
    t: RowTarget,
    ctx: PaintCtx<'_>,
    grid: &mut CellGrid,
) {
    match t.blk.kind {
        BlockKind::FileHeader => paint_file_header(grid, t.row, file, closed, ctx),
        BlockKind::FileNotice => paint_file_notice(grid, t.row, file, ctx),
        BlockKind::HunkHeader { hunk_idx } => {
            if let Some(hunk) = file.hunks().get(hunk_idx as usize) {
                let hunk_pos = state
                    .vidx
                    .hunk_table
                    .iter()
                    .position(|e| e.file_idx == t.blk.file_idx && e.hunk_idx == hunk_idx);
                let (hunk_ord, hunk_total) = hunk_ordinal(&state.vidx, hunk_pos.unwrap_or(0));
                let hstate = HunkHeaderState {
                    is_active: hunk_pos == Some(state.nav.active_hunk),
                    is_marked: hunk_pos.is_some_and(|p| state.marked_hunks.contains(&p)),
                    pick_hunk: state.ui.pick_hunk,
                    hunk_ord,
                    hunk_total,
                };
                paint_hunk_header(grid, t.row, hunk, hstate, ctx);
            }
        }
        BlockKind::HunkContextRun {
            hunk_idx,
            line_start,
            ..
        } => {
            if let Some(hunk) = file.hunks().get(hunk_idx as usize)
                && let Some(line) = hunk.lines.get(line_start.saturating_add(t.inner) as usize)
            {
                if let Some(sg) = t.split_geom {
                    paint_split_diff_row(grid, t.row, Some(line), Some(line), sg, lang, ctx);
                } else {
                    paint_unified_diff_line(grid, t.row, line, lang, ctx);
                }
            }
        }
        BlockKind::HunkChangeRun {
            hunk_idx,
            del_start,
            del_count,
            add_start,
            add_count,
        } => {
            if let Some(hunk) = file.hunks().get(hunk_idx as usize) {
                paint_change_run_row(
                    grid,
                    hunk,
                    (del_start, del_count, add_start, add_count),
                    t,
                    lang,
                    ctx,
                );
            }
        }
        BlockKind::CollapsedGap {
            old_start,
            line_count,
            expanded,
            ..
        } => paint_gap_row(grid, file, lang, (old_start, line_count, expanded), t, ctx),
        BlockKind::PlainLines { .. }
        | BlockKind::HexRows { .. }
        | BlockKind::JsonRows { .. }
        | BlockKind::LocationRows { .. } => {}
    }
}

fn paint_change_run_row(
    grid: &mut CellGrid,
    hunk: &Hunk,
    run: (u32, u32, u32, u32),
    t: RowTarget,
    lang: LangId,
    ctx: PaintCtx<'_>,
) {
    let (del_start, del_count, add_start, add_count) = run;
    if let Some(sg) = t.split_geom {
        let left = if t.inner < del_count {
            hunk.lines.get(del_start.saturating_add(t.inner) as usize)
        } else {
            None
        };
        let right = if t.inner < add_count {
            hunk.lines.get(add_start.saturating_add(t.inner) as usize)
        } else {
            None
        };
        paint_split_diff_row(grid, t.row, left, right, sg, lang, ctx);
    } else if t.inner < del_count {
        if let Some(line) = hunk.lines.get(del_start.saturating_add(t.inner) as usize) {
            paint_unified_diff_line(grid, t.row, line, lang, ctx);
        }
    } else {
        let add_off = t.inner.saturating_sub(del_count);
        if let Some(line) = hunk.lines.get(add_start.saturating_add(add_off) as usize) {
            paint_unified_diff_line(grid, t.row, line, lang, ctx);
        }
    }
}

fn paint_gap_row(
    grid: &mut CellGrid,
    file: &FileDiff,
    lang: LangId,
    gap: (u32, u32, bool),
    t: RowTarget,
    ctx: PaintCtx<'_>,
) {
    let (old_start, line_count, expanded) = gap;
    if expanded
        && let FilePayload::Text(ref txt) = file.payload
        && let Some(raw) = txt
            .old_lines
            .get(old_start.saturating_add(t.inner) as usize)
    {
        paint_plain_line(
            grid,
            t.row,
            old_start.saturating_add(t.inner).saturating_add(1),
            raw,
            lang,
            crate::syntax::LineLexState::NORMAL,
            ctx,
        );
        return;
    }
    let bg = ctx.tokens.planes.surface;
    fill_span(
        grid,
        ctx.base_col,
        t.row,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    let label = format!("  {line_count} unchanged lines  ·  za to expand  ");
    let fitted = cut::fit_back(usize::from(ctx.pane_cols.saturating_sub(4)), &label);
    let w = u16::try_from(display_width_sanitized(&fitted)).unwrap_or(0);
    let wing_end = ctx.pane_cols.saturating_sub(w) / 2;
    let start_x = ctx.base_col.saturating_add(wing_end);
    let rule_st = SgrStyle::fg(ctx.tokens.inks.border).with_bg(bg);
    if wing_end >= 4 {
        for c in ctx.base_col.saturating_add(2)..start_x {
            grid.set(c, t.row, "─", rule_st);
        }
        let after = start_x.saturating_add(w);
        let right_end = ctx.base_col.saturating_add(ctx.pane_cols).saturating_sub(2);
        for c in after..right_end {
            grid.set(c, t.row, "─", rule_st);
        }
    }
    let fg = clamp_fg_for_bg(
        ctx.tokens.inks.muted,
        bg,
        ctx.tokens,
        MIN_MUTED_CONTRAST_X100,
    );
    grid.put_str(start_x, t.row, w, &fitted, SgrStyle::fg(fg).with_bg(bg));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::histogram::diff_buffers;
    use crate::model::{ContextRadius, FileMeta, FileStatus, WhitespaceMode};
    use crate::reducer::SeamUiConfig;
    use crate::virtual_index::DiffDocument;
    use collet_term::PaletteId;

    #[test]
    fn renders_100k_line_diff_with_invariant_split_divider_under_cjk_and_no_color() {
        let mut old_buf = Vec::with_capacity(4_000_000);
        let mut new_buf = Vec::with_capacity(4_000_000);
        for i in 0..100_000u32 {
            if i % 2000 == 5 {
                old_buf.extend_from_slice(format!("let 漢字_{i} = old_val({i});\n").as_bytes());
                new_buf.extend_from_slice(
                    format!("let 漢字_{i} = 👩\u{200D}👩\u{200D}👧\u{200D}👦_new({i});\n")
                        .as_bytes(),
                );
            } else {
                let line = format!("fn item_{i}() -> usize {{ {i} }}\n");
                old_buf.extend_from_slice(line.as_bytes());
                new_buf.extend_from_slice(line.as_bytes());
            }
        }
        let (payload, algorithm, adds, dels) = diff_buffers(
            &old_buf,
            &new_buf,
            WhitespaceMode::Exact,
            ContextRadius::DEFAULT,
        );
        let file = FileDiff {
            status: FileStatus::Modified,
            old_path: Some("src/large.rs".to_string()),
            new_path: Some("src/large.rs".to_string()),
            meta: FileMeta::default(),
            algorithm,
            lines_added: adds,
            lines_deleted: dels,
            payload,
        };
        let doc = DocumentKind::Diff(DiffDocument::new("synthetic-100k", vec![file]));
        let mut state = SeamState::new(
            doc,
            SeamUiConfig {
                initial_mode: ViewMode::Split,
                hide_sidebar: true,
                pick_hunk: false,
                locate: None,
            },
            false,
        );
        state.nav.viewport_cols = 200;
        state.nav.viewport_rows = 60;

        let tokens = SemanticTokens::for_palette(PaletteId::ColletDark);
        let mut grid = CellGrid::new(200, 60);
        let t0 = std::time::Instant::now();
        let meta = paint_seam_frame_with_meta(
            &state,
            ViewportGeom::new(200, 60),
            &tokens,
            ColorTier::TrueColor,
            &mut grid,
        );
        let dt = t0.elapsed();
        assert!(grid.is_well_formed());
        assert!(!meta.hanko_spans.is_empty());
        assert!(!meta.keycap_rows.is_empty());
        let sg = compute_split_geom(200, state.vidx.max_lineno).expect("split geom");
        let div_col = sg.left_gutter + 1 + sg.left_code;
        assert_eq!(
            grid.cell_str(grid.get(div_col, 4).expect("divider cell")),
            "│"
        );
        assert!(dt.as_millis() < 50, "viewport paint too slow: {dt:?}");

        let _ = paint_seam_frame(
            &state,
            ViewportGeom::new(200, 60),
            &tokens,
            ColorTier::NoColor,
            &mut grid,
        );
        assert!(grid.is_well_formed());
    }
}
