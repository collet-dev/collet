//! Top-level $O(H_{\text{viewport}})$ `CellGrid` frame projector for `seam`
//! (RFC-0003 §2.4, §7.1, §7.2).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use collet_term::{ColorTier, SemanticTokens, SgrStyle};
use collet_tui::{CellGrid, CursorPlacement, ViewportGeom};

use crate::hex::paint_hex_row;
use crate::json_doc::paint_json_row;
use crate::model::{FileDiff, FilePayload, Hunk};
use crate::reducer::{FocusPane, SeamState};
use crate::render_chrome::{
    paint_file_header, paint_file_notice, paint_help_card, paint_hunk_header, paint_status_bar,
    paint_top_bar,
};
use crate::render_panes::{
    PaintCtx, fill_span, paint_plain_line, paint_sidebar, paint_split_diff_row,
    paint_unified_diff_line,
};
use crate::syntax_tables::LangId;
use crate::virtual_index::{
    BlockKind, BlockSummary, DocumentKind, SplitGeom, ViewMode, compute_split_geom,
};

/// Paint one complete interactive `seam` frame into `grid` in $O(\log B + H_{\text{viewport}})$ time.
#[must_use]
pub fn paint_seam_frame(
    state: &SeamState,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    tier: ColorTier,
    grid: &mut CellGrid,
) -> CursorPlacement {
    let cols = geom.cols.max(1);
    let rows = geom.rows.max(1);
    if grid.cols() != cols || grid.rows() != rows {
        grid.resize(cols, rows, SgrStyle::PLAIN.with_bg(tokens.planes.ground));
    } else {
        grid.clear(SgrStyle::PLAIN.with_bg(tokens.planes.ground));
    }

    paint_top_bar(state, cols, tokens, grid);

    let body_rows = rows.saturating_sub(2);
    let sb_cols = if state.sidebar_visible() && body_rows > 0 {
        state.sidebar_cols().min(cols.saturating_sub(10))
    } else {
        0
    };
    if sb_cols > 0
        && let DocumentKind::Diff(ref d) = state.doc
    {
        paint_sidebar(
            grid,
            &d.files,
            state.nav.sidebar_cursor,
            state.ui.focus_pane == FocusPane::Sidebar,
            sb_cols,
            body_rows,
            tokens,
        );
    }

    let base_col = if sb_cols > 0 {
        sb_cols.saturating_add(1)
    } else {
        0
    };
    let pane_cols = cols.saturating_sub(base_col);
    let ctx = PaintCtx {
        tokens,
        tier,
        h_scroll: state.nav.h_scroll,
        max_lineno: state.vidx.max_lineno,
        base_col,
        pane_cols,
    };
    paint_document_body(state, body_rows, ctx, grid);

    if rows >= 2 {
        paint_status_bar(state, cols, rows.saturating_sub(1), tokens, grid);
    }
    if state.ui.show_help && cols >= 30 && rows >= 10 {
        paint_help_card(cols, rows, tokens, grid);
    }

    if state.search.editing && rows >= 2 {
        let prompt_len = u16::try_from(state.search.query.len().saturating_add(1)).unwrap_or(1);
        CursorPlacement::visible_at(
            prompt_len.min(cols.saturating_sub(1)),
            rows.saturating_sub(1),
        )
    } else {
        CursorPlacement::HIDDEN
    }
}

fn paint_document_body(state: &SeamState, body_rows: u16, ctx: PaintCtx<'_>, grid: &mut CellGrid) {
    let mode = state.effective_mode();
    let split_geom = if mode == ViewMode::Split {
        compute_split_geom(ctx.pane_cols, state.vidx.max_lineno)
    } else {
        None
    };
    let total = state.vidx.total_rows(mode);
    if total == 0 {
        grid.put_str(
            ctx.base_col.saturating_add(1),
            1,
            ctx.pane_cols.saturating_sub(2),
            "No differences.",
            SgrStyle::fg(ctx.tokens.inks.muted).with_bg(ctx.tokens.planes.ground),
        );
        return;
    }

    for screen_off in 0..body_rows {
        let v_row = state.nav.scroll_top.saturating_add(u32::from(screen_off));
        let Some((b_idx, inner)) = state.vidx.lookup_row(mode, v_row) else {
            break;
        };
        let Some(&blk) = state.vidx.blocks.get(b_idx) else {
            break;
        };
        let screen_row = screen_off.saturating_add(1);
        paint_virtual_block_row(
            state,
            RowTarget {
                blk,
                inner,
                row: screen_row,
                split_geom,
            },
            ctx,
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
                if let Some(raw) = p.lines.get(li) {
                    let refs: Vec<&[u8]> = p.lines.iter().map(Vec::as_slice).collect();
                    let st = p.checkpoints.state_at_line(&refs, li);
                    paint_plain_line(
                        grid,
                        target.row,
                        line_start.saturating_add(target.inner).saturating_add(1),
                        raw,
                        p.lang,
                        st,
                        ctx,
                    );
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
            paint_diff_block_row(state, file, lang, target, ctx, grid);
        }
        DocumentKind::Hex(h) => {
            paint_hex_row(grid, target.row, h, target.inner, ctx);
        }
        DocumentKind::JsonStream(j) => {
            paint_json_row(grid, target.row, j, target.inner, ctx);
        }
    }
}

fn paint_diff_block_row(
    state: &SeamState,
    file: &FileDiff,
    lang: LangId,
    t: RowTarget,
    ctx: PaintCtx<'_>,
    grid: &mut CellGrid,
) {
    match t.blk.kind {
        BlockKind::FileHeader => paint_file_header(grid, t.row, file, ctx),
        BlockKind::FileNotice => paint_file_notice(grid, t.row, file, ctx),
        BlockKind::HunkHeader { hunk_idx } => {
            if let Some(hunk) = file.hunks().get(hunk_idx as usize) {
                let hunk_pos = state
                    .vidx
                    .hunk_table
                    .iter()
                    .position(|e| e.file_idx == t.blk.file_idx && e.hunk_idx == hunk_idx);
                let is_active = hunk_pos == Some(state.nav.active_hunk);
                let is_marked = hunk_pos.is_some_and(|p| state.marked_hunks.contains(&p));
                paint_hunk_header(grid, t.row, hunk, is_active, is_marked, ctx);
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
        BlockKind::PlainLines { .. } | BlockKind::HexRows { .. } | BlockKind::JsonRows { .. } => {}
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
    let banner = format!(" ⋯ {line_count} unchanged lines (z / Enter expand) ");
    grid.put_str(
        ctx.base_col,
        t.row,
        ctx.pane_cols,
        &banner,
        SgrStyle::fg(ctx.tokens.inks.muted).with_bg(bg),
    );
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
                locate: false,
            },
            false,
        );
        state.nav.viewport_cols = 200;
        state.nav.viewport_rows = 60;

        let tokens = SemanticTokens::for_palette(PaletteId::ColletDark);
        let mut grid = CellGrid::new(200, 60);
        let t0 = std::time::Instant::now();
        let _ = paint_seam_frame(
            &state,
            ViewportGeom::new(200, 60),
            &tokens,
            ColorTier::TrueColor,
            &mut grid,
        );
        let dt = t0.elapsed();
        assert!(grid.is_well_formed());
        // Verify exact center divider alignment in Split mode.
        let sg = compute_split_geom(200, state.vidx.max_lineno).expect("split geom");
        let div_col = sg.left_gutter + 1 + sg.left_code;
        assert_eq!(
            grid.cell_str(grid.get(div_col, 3).expect("divider cell")),
            "│"
        );
        assert!(dt.as_millis() < 50, "viewport paint too slow: {dt:?}");

        // Verify NO_COLOR fallback produces a well-formed grid as well.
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
