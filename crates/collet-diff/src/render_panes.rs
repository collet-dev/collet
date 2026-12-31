//! Pure $O(H_{\text{viewport}})$ diff & plain-text line painting helpers for `seam`
//! (RFC-0003 §2.4, RFC-0006 §3.2, Issue #34).
//!
//! Strictly enforces `collet_term::sanitize`, wide-glyph boundary clipping with `›` overflow
//! marker (invariant center `│` split divider), WCAG `>= 4.5:1` syntax clamping, `planes.cursorline`
//! empty paired rows (`·`), Unified col-0 `┃` change rail, live `/` search `flash`/`pair` washes,
//! and `NO_COLOR` structural fallbacks.

use collet_term::{
    ColorTier, MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle,
    TermColor, grapheme_width, sanitize,
};
use collet_tui::CellGrid;
use unicode_segmentation::UnicodeSegmentation;

use crate::model::{ByteSpan, DiffLine, LineOrigin};
use crate::syntax::{LineLexState, SyntaxRole, SyntaxSpan, highlight_line};
use crate::syntax_contrast::{clamp_fg_for_bg, role_style};
use crate::syntax_tables::LangId;
use crate::virtual_index::{SplitGeom, lineno_gutter_width};

/// Render context bundled for pane painters (`9` fields <= 12).
#[derive(Clone, Copy)]
pub struct PaintCtx<'a> {
    pub tokens: &'a SemanticTokens,
    pub tier: ColorTier,
    pub h_scroll: u16,
    pub max_lineno: u32,
    pub base_col: u16,
    pub pane_cols: u16,
    pub search_query: &'a str,
    pub active_hit_row: Option<u32>,
    pub v_row: u32,
}

fn role_at_byte(spans: &[SyntaxSpan], byte_pos: u32) -> SyntaxRole {
    let idx = spans.partition_point(|s| s.end <= byte_pos);
    match spans.get(idx) {
        Some(s) if byte_pos >= s.start && byte_pos < s.end => s.role,
        _ => SyntaxRole::Plain,
    }
}

fn is_emphasized_byte(spans: &[ByteSpan], byte_pos: u32) -> bool {
    spans
        .iter()
        .any(|s| byte_pos >= s.start && byte_pos < s.end)
}

pub(crate) fn find_search_ranges(clean: &str, query: &str) -> Vec<(usize, usize)> {
    if query.is_empty() || clean.is_empty() {
        return Vec::new();
    }
    let case_sensitive = query.bytes().any(|b| b.is_ascii_uppercase());
    let mut ranges = Vec::new();
    if case_sensitive {
        let hay = clean.as_bytes();
        let needle = query.as_bytes();
        collect_needle_ranges(hay, needle, &mut ranges);
    } else {
        let hay: Vec<u8> = clean.bytes().map(|b| b.to_ascii_lowercase()).collect();
        let needle: Vec<u8> = query.bytes().map(|b| b.to_ascii_lowercase()).collect();
        collect_needle_ranges(&hay, &needle, &mut ranges);
    }
    ranges
}

fn collect_needle_ranges(hay: &[u8], needle: &[u8], out: &mut Vec<(usize, usize)>) {
    if needle.is_empty() || needle.len() > hay.len() {
        return;
    }
    let mut start = 0usize;
    while let Some(rel) = memchr::memmem::find(hay.get(start..).unwrap_or(&[]), needle) {
        let lo = start.saturating_add(rel);
        let hi = lo.saturating_add(needle.len());
        out.push((lo, hi));
        start = hi;
        if start >= hay.len() {
            break;
        }
    }
}

pub(crate) fn search_match_index(ranges: &[(usize, usize)], byte_pos: usize) -> Option<usize> {
    ranges
        .iter()
        .position(|&(s, e)| byte_pos >= s && byte_pos < e)
}

/// Styled code-slice painting parameters (`9` fields <= 12).
#[derive(Clone, Copy)]
pub struct CodeSliceSpec<'a> {
    pub row: u16,
    pub start_col: u16,
    pub max_cols: u16,
    pub raw_bytes: &'a [u8],
    pub lang: LangId,
    pub lex_state: LineLexState,
    pub emphasis: &'a [ByteSpan],
    pub line_bg: TermColor,
    pub word_bg: TermColor,
}

/// Paint a syntax-highlighted + intraline-emphasized + search-highlighted code slice starting
/// at `(start_col, row)` within `max_cols`, clipping wide glyphs cleanly with `›`.
pub fn paint_code_slice(grid: &mut CellGrid, spec: CodeSliceSpec<'_>, ctx: PaintCtx<'_>) {
    if spec.max_cols == 0 {
        return;
    }
    let (syn_spans, _) = highlight_line(spec.lang, spec.raw_bytes, spec.lex_state);
    let lossy = String::from_utf8_lossy(spec.raw_bytes);
    let clean = sanitize(&lossy);
    let search_ranges = find_search_ranges(&clean, ctx.search_query);
    let row_is_active_hit = ctx.active_hit_row == Some(ctx.v_row);

    let mut skipped_cols: u16 = 0;
    let mut drawn_cols: u16 = 0;
    let mut overflowed = false;
    let mut byte_off: u32 = 0;

    for g in clean.graphemes(true) {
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
        if drawn_cols.saturating_add(w) > spec.max_cols {
            overflowed = true;
            break;
        }
        let style = resolve_code_cell_style(
            &syn_spans,
            spec,
            &search_ranges,
            row_is_active_hit,
            byte_off,
            ctx,
        );
        grid.set(
            spec.start_col.saturating_add(drawn_cols),
            spec.row,
            g,
            style,
        );
        drawn_cols = drawn_cols.saturating_add(w);
        byte_off = byte_off.saturating_add(g_bytes);
    }

    if overflowed {
        let marker_col = spec
            .start_col
            .saturating_add(spec.max_cols.saturating_sub(1));
        let m_fg = clamp_fg_for_bg(
            ctx.tokens.inks.muted,
            spec.line_bg,
            ctx.tokens,
            MIN_MUTED_CONTRAST_X100,
        );
        let marker_style = SgrStyle::fg(m_fg).with_bg(spec.line_bg);
        grid.set(marker_col, spec.row, "›", marker_style);
    }
}

fn resolve_code_cell_style(
    syn_spans: &[SyntaxSpan],
    spec: CodeSliceSpec<'_>,
    search_ranges: &[(usize, usize)],
    row_is_active_hit: bool,
    byte_off: u32,
    ctx: PaintCtx<'_>,
) -> SgrStyle {
    if let Some(hit_idx) = search_match_index(search_ranges, byte_off as usize) {
        let is_active = row_is_active_hit && hit_idx == 0;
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
        return if is_active { st.with_bold() } else { st };
    }

    let is_emph = is_emphasized_byte(spec.emphasis, byte_off);
    let bg = if is_emph { spec.word_bg } else { spec.line_bg };
    let role = role_at_byte(syn_spans, byte_off);
    let mut style = role_style(role, ctx.tokens, bg, ctx.tier);
    if is_emph && ctx.tier == ColorTier::NoColor {
        style.reverse = true;
    }
    style
}

pub(crate) fn format_lineno(n: Option<u32>, width: u16) -> String {
    let w = usize::from(width);
    match n {
        Some(v) => format!("{v:>w$}"),
        None => " ".repeat(w),
    }
}

fn origin_planes(
    origin: LineOrigin,
    tokens: &SemanticTokens,
) -> (TermColor, TermColor, &'static str, TermColor) {
    match origin {
        LineOrigin::Context => (
            tokens.planes.ground,
            tokens.planes.ground,
            " ",
            tokens.inks.muted,
        ),
        LineOrigin::Deletion => (
            tokens.planes.diff_del_bg,
            tokens.planes.diff_del_word_bg,
            "−",
            tokens.accents.danger,
        ),
        LineOrigin::Addition => (
            tokens.planes.diff_add_bg,
            tokens.planes.diff_add_word_bg,
            "+",
            tokens.accents.ok,
        ),
    }
}

/// Paint one Unified-mode diff line with col-0 `┃` change rail and dual line numbers.
pub fn paint_unified_diff_line(
    grid: &mut CellGrid,
    row: u16,
    line: &DiffLine,
    lang: LangId,
    ctx: PaintCtx<'_>,
) {
    let (bg, word_bg, sigil, raw_sigil_fg) = origin_planes(line.origin, ctx.tokens);
    let ln_w = lineno_gutter_width(ctx.max_lineno);
    fill_span(
        grid,
        ctx.base_col,
        row,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );

    let sigil_fg = clamp_fg_for_bg(raw_sigil_fg, bg, ctx.tokens, MIN_WCAG_CONTRAST_X100);
    if line.origin != LineOrigin::Context {
        grid.set(
            ctx.base_col,
            row,
            "┃",
            SgrStyle::fg(raw_sigil_fg).with_bg(bg),
        );
    }

    let muted_fg = clamp_fg_for_bg(
        ctx.tokens.inks.muted,
        bg,
        ctx.tokens,
        MIN_MUTED_CONTRAST_X100,
    );
    let old_fg = if line.origin == LineOrigin::Deletion {
        sigil_fg
    } else {
        muted_fg
    };
    let new_fg = if line.origin == LineOrigin::Addition {
        sigil_fg
    } else {
        muted_fg
    };

    let mut col = ctx.base_col.saturating_add(2);
    let old_s = format_lineno(line.old_lineno, ln_w);
    grid.put_str(col, row, ln_w, &old_s, SgrStyle::fg(old_fg).with_bg(bg));
    col = col.saturating_add(ln_w).saturating_add(1);

    let new_s = format_lineno(line.new_lineno, ln_w);
    grid.put_str(col, row, ln_w, &new_s, SgrStyle::fg(new_fg).with_bg(bg));
    col = col.saturating_add(ln_w).saturating_add(1);

    // Subtle vertical gutter hairline anchoring line numbers from diff content.
    grid.set(
        col,
        row,
        "│",
        SgrStyle::fg(ctx.tokens.inks.border).with_bg(bg),
    );
    col = col.saturating_add(2);

    let mut sigil_style = SgrStyle::fg(sigil_fg).with_bg(bg);
    if line.origin != LineOrigin::Context {
        sigil_style = sigil_style.with_bold();
    }
    grid.put_str(col, row, 1, sigil, sigil_style);
    col = col.saturating_add(2);

    let used = col.saturating_sub(ctx.base_col);
    let code_cols = ctx.pane_cols.saturating_sub(used);
    paint_code_slice(
        grid,
        CodeSliceSpec {
            row,
            start_col: col,
            max_cols: code_cols,
            raw_bytes: &line.content,
            lang,
            lex_state: LineLexState::NORMAL,
            emphasis: &line.emphasis,
            line_bg: bg,
            word_bg,
        },
        ctx,
    );
}

#[derive(Clone, Copy)]
struct SplitHalfSpec<'a> {
    row: u16,
    start_col: u16,
    gutter_w: u16,
    code_w: u16,
    line_opt: Option<&'a DiffLine>,
    is_left: bool,
    lang: LangId,
}

/// Paint one Split-mode row (`left`, `right`) with exact invariant center `│` divider.
pub fn paint_split_diff_row(
    grid: &mut CellGrid,
    row: u16,
    left: Option<&DiffLine>,
    right: Option<&DiffLine>,
    geom: SplitGeom,
    lang: LangId,
    ctx: PaintCtx<'_>,
) {
    let left_start = ctx.base_col;
    paint_split_half(
        grid,
        SplitHalfSpec {
            row,
            start_col: left_start,
            gutter_w: geom.left_gutter,
            code_w: geom.left_code,
            line_opt: left,
            is_left: true,
            lang,
        },
        ctx,
    );

    let divider_col = left_start
        .saturating_add(geom.left_gutter)
        .saturating_add(1)
        .saturating_add(geom.left_code);
    let div_style = SgrStyle::fg(ctx.tokens.inks.border).with_bg(ctx.tokens.planes.ground);
    grid.set(divider_col, row, "│", div_style);

    let right_start = divider_col.saturating_add(1);
    paint_split_half(
        grid,
        SplitHalfSpec {
            row,
            start_col: right_start,
            gutter_w: geom.right_gutter,
            code_w: geom.right_code,
            line_opt: right,
            is_left: false,
            lang,
        },
        ctx,
    );
}

fn paint_split_half(grid: &mut CellGrid, sp: SplitHalfSpec<'_>, ctx: PaintCtx<'_>) {
    let half_w = sp.gutter_w.saturating_add(1).saturating_add(sp.code_w);
    let Some(line) = sp.line_opt else {
        let filler_bg = ctx.tokens.planes.cursorline;
        fill_span(
            grid,
            sp.start_col,
            sp.row,
            half_w,
            SgrStyle::PLAIN.with_bg(filler_bg),
        );
        let dot_col = sp.start_col.saturating_add(sp.gutter_w.saturating_sub(1));
        grid.set(
            dot_col,
            sp.row,
            "·",
            SgrStyle::fg(ctx.tokens.inks.border).with_bg(filler_bg),
        );
        return;
    };

    let (bg, word_bg, sigil, raw_sigil_fg) = origin_planes(line.origin, ctx.tokens);
    fill_span(
        grid,
        sp.start_col,
        sp.row,
        half_w,
        SgrStyle::PLAIN.with_bg(bg),
    );
    let lineno = if sp.is_left {
        line.old_lineno
    } else {
        line.new_lineno
    };
    let ln_str = format_lineno(lineno, sp.gutter_w);
    let sigil_fg = clamp_fg_for_bg(raw_sigil_fg, bg, ctx.tokens, MIN_WCAG_CONTRAST_X100);
    let ln_fg = if line.origin == LineOrigin::Context {
        clamp_fg_for_bg(
            ctx.tokens.inks.muted,
            bg,
            ctx.tokens,
            MIN_MUTED_CONTRAST_X100,
        )
    } else {
        sigil_fg
    };
    grid.put_str(
        sp.start_col,
        sp.row,
        sp.gutter_w,
        &ln_str,
        SgrStyle::fg(ln_fg).with_bg(bg),
    );
    let mut sig_st = SgrStyle::fg(sigil_fg).with_bg(bg);
    if line.origin != LineOrigin::Context {
        sig_st = sig_st.with_bold();
    }
    // 1-space breathing between line number and sign ("   3 − "), plus 1-col right cushion before │.
    grid.put_str(
        sp.start_col.saturating_add(sp.gutter_w).saturating_add(1),
        sp.row,
        1,
        sigil,
        sig_st,
    );
    let code_start = sp.start_col.saturating_add(sp.gutter_w).saturating_add(3);
    let code_cols = half_w
        .saturating_sub(sp.gutter_w.saturating_add(3))
        .saturating_sub(1);
    paint_code_slice(
        grid,
        CodeSliceSpec {
            row: sp.row,
            start_col: code_start,
            max_cols: code_cols,
            raw_bytes: &line.content,
            lang: sp.lang,
            lex_state: LineLexState::NORMAL,
            emphasis: &line.emphasis,
            line_bg: bg,
            word_bg,
        },
        ctx,
    );
}

/// Paint a single expanded unchanged-context line (or plain-text line).
pub fn paint_plain_line(
    grid: &mut CellGrid,
    row: u16,
    lineno: u32,
    content: &[u8],
    lang: LangId,
    lex_state: LineLexState,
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
    let code_col = ctx.base_col.saturating_add(ln_w).saturating_add(2);
    let code_w = ctx.pane_cols.saturating_sub(ln_w.saturating_add(2));
    paint_code_slice(
        grid,
        CodeSliceSpec {
            row,
            start_col: code_col,
            max_cols: code_w,
            raw_bytes: content,
            lang,
            lex_state,
            emphasis: &[],
            line_bg: bg,
            word_bg: bg,
        },
        ctx,
    );
}

/// Fill a horizontal slice `(col..col+width)` on `row` with styled blanks.
pub fn fill_span(grid: &mut CellGrid, col: u16, row: u16, width: u16, style: SgrStyle) {
    for off in 0..width {
        grid.set(col.saturating_add(off), row, " ", style);
    }
}
