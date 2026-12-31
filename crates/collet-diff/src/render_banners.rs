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

/// Paint a two-ink file path banner on `planes.surface` (`dir/` muted, `basename` bold ink,
/// 2-col left padding matching hunk headers, and semantic `ok`/`danger` `+A` `−D` stats).
pub(crate) fn paint_file_header(
    grid: &mut CellGrid,
    row: u16,
    file: &FileDiff,
    closed: bool,
    ctx: PaintCtx<'_>,
) {
    let bg = ctx.tokens.planes.surface;
    fill_span(
        grid,
        ctx.base_col,
        row,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    let add_s = format!("+{}", file.lines_added);
    let del_s = format!("−{}", file.lines_deleted);
    let add_w = u16::try_from(display_width_sanitized(&add_s)).unwrap_or(0);
    let del_w = u16::try_from(display_width_sanitized(&del_s)).unwrap_or(0);
    let stats_w = add_w.saturating_add(2).saturating_add(del_w);
    let r_pad: u16 = if ctx.pane_cols >= 60 { 2 } else { 1 };
    let path_avail = ctx
        .pane_cols
        .saturating_sub(stats_w.saturating_add(r_pad).saturating_add(4));
    let clean = sanitize(file.effective_path());
    let fitted = cut::fit_front(usize::from(path_avail), &clean);

    let mut x = ctx.base_col.saturating_add(2);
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

    if closed {
        // The mark sits left of the path, so the path keeps its column for the cursor.
        paint_fold_mark(grid, row, path_avail, &clean, ctx);
    }

    if stats_w.saturating_add(r_pad).saturating_add(2) < ctx.pane_cols {
        let right_excl = ctx
            .base_col
            .saturating_add(ctx.pane_cols)
            .saturating_sub(r_pad);
        let del_x = right_excl.saturating_sub(del_w);
        let add_x = del_x.saturating_sub(2).saturating_sub(add_w);
        let ok_fg = clamp_fg_for_bg(
            ctx.tokens.accents.ok,
            bg,
            ctx.tokens,
            MIN_WCAG_CONTRAST_X100,
        );
        let del_raw = if file.lines_deleted > 0 {
            ctx.tokens.accents.danger
        } else {
            ctx.tokens.inks.muted
        };
        let del_min = if file.lines_deleted > 0 {
            MIN_WCAG_CONTRAST_X100
        } else {
            MIN_MUTED_CONTRAST_X100
        };
        let del_fg = clamp_fg_for_bg(del_raw, bg, ctx.tokens, del_min);
        grid.put_str(
            add_x,
            row,
            add_w,
            &add_s,
            SgrStyle::fg(ok_fg).with_bg(bg).with_bold(),
        );
        grid.put_str(
            del_x,
            row,
            del_w,
            &del_s,
            SgrStyle::fg(del_fg).with_bg(bg).with_bold(),
        );
    }
}

/// `▸` before a closed file's path, and how to open it when there is room after the path.
fn paint_fold_mark(grid: &mut CellGrid, row: u16, path_avail: u16, path: &str, ctx: PaintCtx<'_>) {
    let bg = ctx.tokens.planes.surface;
    let fg = clamp_fg_for_bg(
        ctx.tokens.inks.muted,
        bg,
        ctx.tokens,
        MIN_MUTED_CONTRAST_X100,
    );
    let st = SgrStyle::fg(fg).with_bg(bg);
    grid.set(ctx.base_col, row, "▸", st);
    let used = u16::try_from(display_width_sanitized(path)).unwrap_or(u16::MAX);
    let note = "folded · za to open";
    let note_w = u16::try_from(display_width_sanitized(note)).unwrap_or(u16::MAX);
    if used.saturating_add(note_w).saturating_add(3) <= path_avail {
        let x = ctx.base_col.saturating_add(used).saturating_add(5);
        grid.put_str(x, row, note_w, note, st);
    }
}

/// Notice shown for files without text hunks.
pub(crate) fn file_notice_text(file: &FileDiff) -> String {
    let size = |n: Option<u64>| n.map_or_else(|| "none".to_string(), |b| format!("{b} bytes"));
    match file.payload {
        FilePayload::Binary {
            old_bytes,
            new_bytes,
        } => format!("[binary file: {} -> {}]", size(old_bytes), size(new_bytes)),
        FilePayload::TooLarge {
            old_bytes,
            new_bytes,
        } => format!(
            "[file exceeds diff size cap: {} -> {}]",
            size(old_bytes),
            size(new_bytes)
        ),
        _ => "[mode or rename change; no text hunks]".to_string(),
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
    let msg = format!("  {}", file_notice_text(file));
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
    let r_pad: u16 = if ctx.pane_cols >= 60 { 2 } else { 1 };
    let rx = ctx
        .base_col
        .saturating_add(ctx.pane_cols)
        .saturating_sub(rw.saturating_add(r_pad));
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
