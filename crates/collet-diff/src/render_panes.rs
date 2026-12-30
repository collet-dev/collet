//! Pure $O(H_{\text{viewport}})$ diff & plain-text line painting helpers for `seam`
//! (RFC-0003 §2.4, §7.1, §7.2).
//!
//! Strictly enforces `collet_term::sanitize`, wide-glyph boundary clipping with `›` overflow
//! marker (invariant center `│` split divider), WCAG `>= 4.5:1` syntax clamping, and `NO_COLOR`
//! structural fallbacks.

use collet_term::{ColorTier, SemanticTokens, SgrStyle, TermColor, grapheme_width, sanitize};
use collet_tui::CellGrid;
use unicode_segmentation::UnicodeSegmentation;

use crate::model::{ByteSpan, DiffLine, FileDiff, LineOrigin};
use crate::syntax::{LineLexState, SyntaxRole, SyntaxSpan, highlight_line};
use crate::syntax_contrast::role_style;
use crate::syntax_tables::LangId;
use crate::virtual_index::{SplitGeom, lineno_gutter_width};

/// Render context bundled for pane painters (`6` fields <= 12).
#[derive(Clone, Copy)]
pub struct PaintCtx<'a> {
    pub tokens: &'a SemanticTokens,
    pub tier: ColorTier,
    pub h_scroll: u16,
    pub max_lineno: u32,
    pub base_col: u16,
    pub pane_cols: u16,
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

/// Styled code-slice painting parameters (keeps argument count <= 7).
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

/// Paint a syntax-highlighted + intraline-emphasized code slice starting at `(start_col, row)`
/// within `max_cols` columns, clipping wide glyphs cleanly with `›` so adjacent dividers never drift.
pub fn paint_code_slice(grid: &mut CellGrid, spec: CodeSliceSpec<'_>, ctx: PaintCtx<'_>) {
    if spec.max_cols == 0 {
        return;
    }
    let (syn_spans, _) = highlight_line(spec.lang, spec.raw_bytes, spec.lex_state);
    let lossy = String::from_utf8_lossy(spec.raw_bytes);
    let clean = sanitize(&lossy);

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
        let is_emph = is_emphasized_byte(spec.emphasis, byte_off);
        let bg = if is_emph { spec.word_bg } else { spec.line_bg };
        let role = role_at_byte(&syn_spans, byte_off);
        let mut style = role_style(role, ctx.tokens, bg, ctx.tier);
        if is_emph && ctx.tier == ColorTier::NoColor {
            style.reverse = true;
        }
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
        let marker_style = SgrStyle::fg(ctx.tokens.inks.faint).with_bg(spec.line_bg);
        grid.set(marker_col, spec.row, "›", marker_style);
    }
}

fn format_lineno(n: Option<u32>, width: u16) -> String {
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
            tokens.inks.faint,
        ),
        LineOrigin::Deletion => (
            tokens.planes.diff_del_bg,
            tokens.planes.diff_del_word_bg,
            "-",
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

/// Paint one Unified-mode diff line across `ctx.base_col..ctx.base_col + ctx.pane_cols`.
pub fn paint_unified_diff_line(
    grid: &mut CellGrid,
    row: u16,
    line: &DiffLine,
    lang: LangId,
    ctx: PaintCtx<'_>,
) {
    let (bg, word_bg, sigil, sigil_fg) = origin_planes(line.origin, ctx.tokens);
    let ln_w = lineno_gutter_width(ctx.max_lineno);
    fill_span(
        grid,
        ctx.base_col,
        row,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );

    let gutter_style = SgrStyle::fg(ctx.tokens.inks.faint).with_bg(bg);
    let mut col = ctx.base_col;
    let old_s = format_lineno(line.old_lineno, ln_w);
    grid.put_str(col, row, ln_w, &old_s, gutter_style);
    col = col.saturating_add(ln_w).saturating_add(1);

    let new_s = format_lineno(line.new_lineno, ln_w);
    grid.put_str(col, row, ln_w, &new_s, gutter_style);
    col = col.saturating_add(ln_w).saturating_add(1);

    let sigil_style = SgrStyle::fg(sigil_fg).with_bg(bg).with_bold();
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

/// Paint one Split-mode row (`left_line`, `right_line`) with exact invariant center `│` divider.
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
        let filler_bg = ctx.tokens.planes.surface;
        fill_span(
            grid,
            sp.start_col,
            sp.row,
            half_w,
            SgrStyle::PLAIN.with_bg(filler_bg),
        );
        let hatch_style = SgrStyle::fg(ctx.tokens.inks.border).with_bg(filler_bg);
        let code_start = sp.start_col.saturating_add(sp.gutter_w).saturating_add(1);
        for off in 0..sp.code_w {
            grid.set(code_start.saturating_add(off), sp.row, "░", hatch_style);
        }
        return;
    };

    let (bg, word_bg, sigil, sigil_fg) = origin_planes(line.origin, ctx.tokens);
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
    grid.put_str(
        sp.start_col,
        sp.row,
        sp.gutter_w,
        &ln_str,
        SgrStyle::fg(ctx.tokens.inks.faint).with_bg(bg),
    );
    grid.put_str(
        sp.start_col.saturating_add(sp.gutter_w),
        sp.row,
        1,
        sigil,
        SgrStyle::fg(sigil_fg).with_bg(bg).with_bold(),
    );
    paint_code_slice(
        grid,
        CodeSliceSpec {
            row: sp.row,
            start_col: sp.start_col.saturating_add(sp.gutter_w).saturating_add(1),
            max_cols: sp.code_w,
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
    grid.put_str(
        ctx.base_col,
        row,
        ln_w,
        &ln_str,
        SgrStyle::fg(ctx.tokens.inks.faint).with_bg(bg),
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

/// Paint the collapsible Changed Files sidebar (`0..sb_cols`).
pub fn paint_sidebar(
    grid: &mut CellGrid,
    files: &[FileDiff],
    active_file: usize,
    focused: bool,
    sb_cols: u16,
    body_rows: u16,
    tokens: &SemanticTokens,
) {
    let bg = tokens.planes.surface;
    for r in 1..=body_rows {
        fill_span(grid, 0, r, sb_cols, SgrStyle::PLAIN.with_bg(bg));
        grid.set(
            sb_cols,
            r,
            "│",
            SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.ground),
        );
    }
    let header = format!(" CHANGED FILES ({})", files.len());
    let hdr_fg = if focused {
        tokens.accents.focus
    } else {
        tokens.inks.muted
    };
    grid.put_str(
        0,
        1,
        sb_cols,
        &header,
        SgrStyle::fg(hdr_fg).with_bg(bg).with_bold(),
    );

    let avail = usize::from(body_rows.saturating_sub(1));
    let start_idx = active_file.saturating_sub(avail / 2);
    for slot in 0..avail {
        let f_idx = start_idx.saturating_add(slot);
        let Some(file) = files.get(f_idx) else {
            break;
        };
        let row = u16::try_from(slot.saturating_add(2)).unwrap_or(body_rows);
        paint_sidebar_entry(grid, row, sb_cols, file, f_idx == active_file, tokens);
    }
}

fn paint_sidebar_entry(
    grid: &mut CellGrid,
    row: u16,
    sb_cols: u16,
    file: &FileDiff,
    is_active: bool,
    tokens: &SemanticTokens,
) {
    let bg = if is_active {
        tokens.planes.selection
    } else {
        tokens.planes.surface
    };
    fill_span(grid, 0, row, sb_cols, SgrStyle::PLAIN.with_bg(bg));
    if is_active {
        grid.set(
            0,
            row,
            "▸",
            SgrStyle::fg(tokens.accents.focus).with_bg(bg).with_bold(),
        );
    }
    let path = sanitize(file.effective_path());
    let name = path.rsplit('/').next().unwrap_or(&path);
    let stats = format!("+{} -{}", file.lines_added, file.lines_deleted);
    let stats_w = u16::try_from(stats.len()).unwrap_or(0);
    let name_max = sb_cols.saturating_sub(stats_w.saturating_add(3));
    grid.put_str(
        2,
        row,
        name_max,
        name,
        SgrStyle::fg(tokens.inks.ink).with_bg(bg),
    );
    let stats_col = sb_cols.saturating_sub(stats_w.saturating_add(1));
    let add_s = format!("+{}", file.lines_added);
    let add_w = u16::try_from(add_s.len()).unwrap_or(0);
    grid.put_str(
        stats_col,
        row,
        add_w,
        &add_s,
        SgrStyle::fg(tokens.accents.ok).with_bg(bg),
    );
    let del_s = format!(" -{}", file.lines_deleted);
    grid.put_str(
        stats_col.saturating_add(add_w),
        row,
        stats_w.saturating_sub(add_w),
        &del_s,
        SgrStyle::fg(tokens.accents.danger).with_bg(bg),
    );
}

/// Fill a horizontal slice `(col..col+width)` on `row` with styled blanks.
pub fn fill_span(grid: &mut CellGrid, col: u16, row: u16, width: u16, style: SgrStyle) {
    for off in 0..width {
        grid.set(col.saturating_add(off), row, " ", style);
    }
}
