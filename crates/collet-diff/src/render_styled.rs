//! Pure interactive & inline renderers for `PlainDocument` `styled_runs`
//! (`StreamKind::Styled` and `seam --man`, RFC-0010 §3.1, Issue #45).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use collet_term::{
    ColorTier, MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle, StyleRun,
    TermColor, grapheme_width,
};
use collet_tui::CellGrid;
use unicode_segmentation::UnicodeSegmentation;

use crate::render_inline_table::push_styled;
use crate::render_panes::{
    PaintCtx, fill_span, find_search_ranges, format_lineno, search_match_index,
};
use crate::syntax_contrast::clamp_fg_for_bg;
use crate::virtual_index::{PlainStyleMode, lineno_gutter_width};

fn style_at_byte(runs: &[StyleRun], byte_pos: u32) -> SgrStyle {
    let idx = runs.partition_point(|r| r.end <= byte_pos);
    match runs.get(idx) {
        Some(r) if byte_pos >= r.start && byte_pos < r.end => r.style,
        _ => SgrStyle::PLAIN,
    }
}

/// Resolve a parsed `StyleRun`'s [`SgrStyle`] for either interactive `CellGrid` or inline `stdout`.
#[must_use]
pub(crate) fn resolve_styled_run(
    mut st: SgrStyle,
    style_mode: PlainStyleMode,
    tokens: &SemanticTokens,
    tier: ColorTier,
    is_inline: bool,
) -> SgrStyle {
    if tier == ColorTier::NoColor {
        return SgrStyle {
            fg: TermColor::Default,
            bg: TermColor::Default,
            ..st
        };
    }
    if style_mode == PlainStyleMode::Man && st.fg == TermColor::Default {
        if st.underline {
            st.fg = tokens.accents.info;
        } else if st.bold {
            st.fg = tokens.inks.ink;
        }
    }
    if is_inline {
        let fg = match st.fg {
            TermColor::Rgb(_) => {
                clamp_fg_for_bg(st.fg, tokens.planes.ground, tokens, MIN_WCAG_CONTRAST_X100)
            }
            other => other,
        };
        return SgrStyle { fg, ..st };
    }
    let bg = match st.bg {
        TermColor::Default => tokens.planes.ground,
        other => other,
    };
    let fg = match st.fg {
        TermColor::Default => tokens.inks.ink,
        other => clamp_fg_for_bg(other, bg, tokens, MIN_WCAG_CONTRAST_X100),
    };
    SgrStyle { fg, bg, ..st }
}

fn search_cell_style(is_active: bool, ctx: PaintCtx<'_>) -> SgrStyle {
    if ctx.tier == ColorTier::NoColor {
        return SgrStyle {
            bold: is_active,
            reverse: true,
            ..SgrStyle::PLAIN
        };
    }
    let bg = if is_active {
        ctx.tokens.planes.flash
    } else {
        ctx.tokens.planes.pair
    };
    let fg = clamp_fg_for_bg(ctx.tokens.inks.ink, bg, ctx.tokens, MIN_WCAG_CONTRAST_X100);
    let st = SgrStyle::fg(fg).with_bg(bg);
    if is_active { st.with_bold() } else { st }
}

/// Paint one pre-styled (`Styled` / `Man`) line into `grid` with contrast clamping and `/` search.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_styled_plain_line(
    grid: &mut CellGrid,
    row: u16,
    lineno: u32,
    content: &[u8],
    runs: &[StyleRun],
    style_mode: PlainStyleMode,
    ctx: PaintCtx<'_>,
) {
    let bg = ctx.tokens.planes.ground;
    let ln_w = lineno_gutter_width(ctx.max_lineno);
    fill_span(
        grid,
        ctx.base_col,
        row,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    let ln_str = format_lineno(Some(lineno), ln_w);
    let ln_fg = clamp_fg_for_bg(
        ctx.tokens.inks.muted,
        bg,
        ctx.tokens,
        MIN_MUTED_CONTRAST_X100,
    );
    grid.put_str(
        ctx.base_col,
        row,
        ln_w,
        &ln_str,
        SgrStyle::fg(ln_fg).with_bg(bg),
    );
    let start_col = ctx.base_col.saturating_add(ln_w).saturating_add(2);
    let max_cols = ctx.pane_cols.saturating_sub(ln_w.saturating_add(2));
    if max_cols == 0 {
        return;
    }

    let text = String::from_utf8_lossy(content);
    let search_ranges = find_search_ranges(&text, ctx.search_query);
    let row_is_active_hit = ctx.active_hit_row == Some(ctx.v_row);

    let mut skipped_cols: u16 = 0;
    let mut drawn_cols: u16 = 0;
    let mut overflowed = false;
    let mut byte_off: u32 = 0;

    for g in text.graphemes(true) {
        let g_bytes = u32::try_from(g.len()).unwrap_or(0);
        let w = u16::try_from(grapheme_width(g)).unwrap_or(1);
        if w == 0 {
            byte_off = byte_off.saturating_add(g_bytes);
            continue;
        }
        if skipped_cols < ctx.h_scroll {
            skipped_cols = skipped_cols.saturating_add(w);
            byte_off = byte_off.saturating_add(g_bytes);
            continue;
        }
        if drawn_cols.saturating_add(w) > max_cols {
            overflowed = true;
            break;
        }
        let style = if let Some(hit_idx) = search_match_index(&search_ranges, byte_off as usize) {
            search_cell_style(row_is_active_hit && hit_idx == 0, ctx)
        } else {
            let base = style_at_byte(runs, byte_off);
            resolve_styled_run(base, style_mode, ctx.tokens, ctx.tier, false)
        };
        grid.set(start_col.saturating_add(drawn_cols), row, g, style);
        drawn_cols = drawn_cols.saturating_add(w);
        byte_off = byte_off.saturating_add(g_bytes);
    }

    if overflowed {
        let marker_col = start_col.saturating_add(max_cols.saturating_sub(1));
        let m_fg = clamp_fg_for_bg(
            ctx.tokens.inks.muted,
            bg,
            ctx.tokens,
            MIN_MUTED_CONTRAST_X100,
        );
        grid.set(marker_col, row, "›", SgrStyle::fg(m_fg).with_bg(bg));
    }
}

/// Render one pre-styled (`Styled` / `Man`) line inline to `out` (`--inline` / `-F`).
pub(crate) fn render_styled_line_inline(
    out: &mut String,
    content: &[u8],
    runs: &[StyleRun],
    style_mode: PlainStyleMode,
    tokens: &SemanticTokens,
    tier: ColorTier,
) {
    let text = String::from_utf8_lossy(content);
    let len = text.len();
    let mut cursor = 0usize;
    for run in runs {
        let s = (run.start as usize).min(len);
        let e = (run.end as usize).min(len);
        if s > cursor
            && let Some(gap) = text.get(cursor..s)
        {
            out.push_str(gap);
        }
        if e > s
            && let Some(seg) = text.get(s..e)
        {
            let st = resolve_styled_run(run.style, style_mode, tokens, tier, true);
            push_styled(out, seg, st, tier);
            cursor = e;
        }
    }
    if cursor < len
        && let Some(tail) = text.get(cursor..)
    {
        out.push_str(tail);
    }
}
