//! Two-ink file banners, non-text file notices, and `S1`/`S2` hunk headers for `seam` v0.2
//! (RFC-0006 §3.2, Issue #34).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use collet_term::{
    MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle, TermColor,
    display_width_sanitized, sanitize,
};
use collet_tui::{CellGrid, cut};

use crate::model::{FileDiff, FilePayload, Hunk};
use crate::render_panes::{PaintCtx, fill_span};
use crate::syntax_contrast::clamp_fg_for_bg;

/// Paint a two-ink file path banner on `planes.surface` (`dir/` muted, `basename` bold ink).
pub(crate) fn paint_file_header(grid: &mut CellGrid, row: u16, file: &FileDiff, ctx: PaintCtx<'_>) {
    let bg = ctx.tokens.planes.surface;
    fill_span(
        grid,
        ctx.base_col,
        row,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    let stats = format!("+{}  −{}", file.lines_added, file.lines_deleted);
    let sw = u16::try_from(display_width_sanitized(&stats)).unwrap_or(0);
    let path_avail = ctx.pane_cols.saturating_sub(sw.saturating_add(4));
    let clean = sanitize(file.effective_path());
    let fitted = cut::fit_front(usize::from(path_avail), &clean);

    let mut x = ctx.base_col.saturating_add(1);
    if let Some((dir, base)) = fitted.rsplit_once('/') {
        let dir_part = format!("{dir}/");
        let dir_fg = clamp_fg_for_bg(
            ctx.tokens.inks.muted,
            bg,
            ctx.tokens,
            MIN_MUTED_CONTRAST_X100,
        );
        let dw = grid.put_str(
            x,
            row,
            path_avail,
            &dir_part,
            SgrStyle::fg(dir_fg).with_bg(bg),
        );
        x = x.saturating_add(dw);
        let rem = path_avail.saturating_sub(dw);
        grid.put_str(
            x,
            row,
            rem,
            base,
            SgrStyle::fg(ctx.tokens.inks.ink).with_bg(bg).with_bold(),
        );
    } else {
        grid.put_str(
            x,
            row,
            path_avail,
            &fitted,
            SgrStyle::fg(ctx.tokens.inks.ink).with_bg(bg).with_bold(),
        );
    }

    if sw.saturating_add(2) < ctx.pane_cols {
        let sx = ctx
            .base_col
            .saturating_add(ctx.pane_cols)
            .saturating_sub(sw.saturating_add(1));
        let sec_fg = clamp_fg_for_bg(
            ctx.tokens.inks.secondary,
            bg,
            ctx.tokens,
            MIN_WCAG_CONTRAST_X100,
        );
        grid.put_str(sx, row, sw, &stats, SgrStyle::fg(sec_fg).with_bg(bg));
    }
}

pub(crate) fn paint_file_notice(grid: &mut CellGrid, row: u16, file: &FileDiff, ctx: PaintCtx<'_>) {
    let bg = ctx.tokens.planes.ground;
    fill_span(
        grid,
        ctx.base_col,
        row,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    let msg = match file.payload {
        FilePayload::Binary {
            old_bytes,
            new_bytes,
        } => format!("  [binary file: {old_bytes:?} -> {new_bytes:?} bytes]"),
        FilePayload::TooLarge {
            old_bytes,
            new_bytes,
        } => format!("  [file exceeds diff size cap: {old_bytes:?} -> {new_bytes:?} bytes]"),
        _ => "  [mode or rename change; no text hunks]".to_string(),
    };
    let fg = clamp_fg_for_bg(
        ctx.tokens.inks.muted,
        bg,
        ctx.tokens,
        MIN_MUTED_CONTRAST_X100,
    );
    grid.put_str(
        ctx.base_col,
        row,
        ctx.pane_cols,
        &cut::fit_back(usize::from(ctx.pane_cols), &msg),
        SgrStyle::fg(fg).with_bg(bg),
    );
}

/// Bundled hunk header display metadata (`5` fields <= 12).
#[derive(Clone, Copy)]
pub(crate) struct HunkHeaderState {
    pub is_active: bool,
    pub is_marked: bool,
    pub pick_hunk: bool,
    pub hunk_ord: usize,
    pub hunk_total: usize,
}

fn clamped_hunk_style(
    raw_fg: TermColor,
    bg: TermColor,
    bold: bool,
    tokens: &SemanticTokens,
) -> SgrStyle {
    let min_c = if raw_fg == tokens.inks.muted {
        MIN_MUTED_CONTRAST_X100
    } else {
        MIN_WCAG_CONTRAST_X100
    };
    let fg = clamp_fg_for_bg(raw_fg, bg, tokens, min_c);
    let st = SgrStyle::fg(fg).with_bg(bg);
    if bold { st.with_bold() } else { st }
}

fn paint_hunk_right_badge(
    grid: &mut CellGrid,
    row: u16,
    hstate: HunkHeaderState,
    ctx: PaintCtx<'_>,
) -> u16 {
    let bg = ctx.tokens.planes.hunk_bg;
    let (text, raw_fg, bold) = if hstate.pick_hunk && hstate.is_marked {
        ("STAGED (Space)".to_string(), ctx.tokens.accents.ok, true)
    } else if hstate.pick_hunk {
        ("skipped".to_string(), ctx.tokens.inks.muted, false)
    } else {
        (
            format!("hunk {}/{}", hstate.hunk_ord, hstate.hunk_total.max(1)),
            ctx.tokens.inks.muted,
            false,
        )
    };
    let rw = u16::try_from(display_width_sanitized(&text)).unwrap_or(0);
    if rw.saturating_add(16) >= ctx.pane_cols {
        return ctx.base_col.saturating_add(ctx.pane_cols);
    }
    let rx = ctx
        .base_col
        .saturating_add(ctx.pane_cols)
        .saturating_sub(rw.saturating_add(1));
    let rst = clamped_hunk_style(raw_fg, bg, bold, ctx.tokens);
    grid.put_str(rx, row, rw, &text, rst);
    rx.saturating_sub(2)
}

/// Paint a `planes.hunk_bg` hunk header band (`S1` normal or `S2` `--pick-hunk` checkbox + badge).
pub(crate) fn paint_hunk_header(
    grid: &mut CellGrid,
    row: u16,
    hunk: &Hunk,
    hstate: HunkHeaderState,
    ctx: PaintCtx<'_>,
) {
    let bg = ctx.tokens.planes.hunk_bg;
    fill_span(
        grid,
        ctx.base_col,
        row,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    if hstate.is_active {
        grid.set(
            ctx.base_col,
            row,
            "▌",
            SgrStyle::fg(ctx.tokens.accents.focus).with_bg(bg),
        );
    }

    let left_limit = paint_hunk_right_badge(grid, row, hstate, ctx);
    let mut x = ctx.base_col.saturating_add(2);
    if hstate.pick_hunk && x.saturating_add(2) <= left_limit {
        let (glyph, raw_fg) = if hstate.is_marked {
            ("● ", ctx.tokens.accents.focus)
        } else {
            ("○ ", ctx.tokens.inks.muted)
        };
        let st = clamped_hunk_style(raw_fg, bg, hstate.is_marked, ctx.tokens);
        x = x.saturating_add(grid.put_str(x, row, left_limit.saturating_sub(x), glyph, st));
    }

    let range_str = format!(
        "@@ -{},{} +{},{} @@",
        hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count
    );
    let range_fg = if hstate.is_active {
        ctx.tokens.accents.focus
    } else if hstate.pick_hunk && !hstate.is_marked {
        ctx.tokens.inks.muted
    } else {
        ctx.tokens.accents.info
    };
    let range_st = clamped_hunk_style(
        range_fg,
        bg,
        hstate.is_active || hstate.is_marked,
        ctx.tokens,
    );
    let avail = left_limit.saturating_sub(x);
    let fit_r = cut::fit_back(usize::from(avail), &range_str);
    x = x
        .saturating_add(grid.put_str(x, row, avail, &fit_r, range_st))
        .saturating_add(2);

    if let Some(ref ctx_str) = hunk.header_context
        && x < left_limit
    {
        let rem = left_limit.saturating_sub(x);
        let fit_c = cut::fit_back(usize::from(rem), &sanitize(ctx_str));
        let c_raw = if hstate.pick_hunk && !hstate.is_marked {
            ctx.tokens.inks.muted
        } else {
            ctx.tokens.inks.secondary
        };
        let cst = clamped_hunk_style(c_raw, bg, false, ctx.tokens);
        grid.put_str(x, row, rem, &fit_c, cst);
    }
}
