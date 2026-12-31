//! Pure-safe (`#![forbid(unsafe_code)]`) synchronized 2D multiline & modal Vi ANSI
//! renderer for `libstride.so` (RFC-0006 §3.3 Studies `R1b`/`R1c`, Issues #29 & #31).
//!
//! Renders line-2 mode pills (`▸ `, ` NOR  ◂ `, ` VIS  ◂ `, ` d·i  ◂ `), live Bash syntax
//! highlighting, Visual selection washes, matching delimiter pairs, 2D multiline `┆` gutters
//! with `planes.cursorline`, faint ghost text, transient 1-row Vi status strip, `DECSCUSR 2/6`,
//! and OSC 52 clipboard yank sequences — all inside `DECSET 2026` with zero stale tail cells.

#![forbid(unsafe_code)]

use core::fmt::Write as _;

use collet_index::{
    LineEditor, format_vi_status_text, highlight_role_style, mode_caret_spec, stride_measure_cols,
    tokenize_for_highlight, visual_selection_range,
};
use collet_term::{
    ColorTier, SemanticTokens, SgrStyle, TermColor, display_width_sanitized, sanitize,
};
use collet_tui::{CellGrid, SYNC_END, SYNC_START, cut};

use crate::complete_popup::emit_inline_popup_card;

/// Tracked 2D viewport cursor & height state across incremental redraws (`4` fields <= 12).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Frame2DState {
    pub prev_cursor_row: usize,
    pub prev_total_rows: usize,
    pub term_cols: u16,
    pub custom_prompt_width: usize,
}

impl Frame2DState {
    /// Create a fresh tracker for a new prompt line.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            prev_cursor_row: 0,
            prev_total_rows: 1,
            term_cols: 80,
            custom_prompt_width: 0,
        }
    }

    /// Reset row tracking when starting a new prompt or after command submission.
    pub fn reset(&mut self) {
        self.prev_cursor_row = 0;
        self.prev_total_rows = 1;
    }
}

/// Inputs to [`render_editor_frame`] (`11` fields <= 12).
pub struct EditorFrameArgs<'a> {
    pub editor: &'a LineEditor,
    pub ghost: Option<&'a str>,
    pub tokens: SemanticTokens,
    pub tier: ColorTier,
    pub last_exit_code: i32,
    pub custom_prompt_prefix: Option<&'a str>,
    pub submitting: bool,
    pub is_known_cmd: &'a dyn Fn(&str) -> bool,
    pub extra_tail_rows: usize,
    pub clear_below: bool,
    pub popup_card: Option<&'a CellGrid>,
}

/// Render the full 1D/2D live editor state into `out` wrapped in `DECSET 2026`.
///
/// Guarantees:
/// - Every row ends with `\x1b[0m\x1b[K`, eliminating Issue #31 stale ghost tails.
/// - Any shrunk continuation / Vi status rows below the current frame are erased via `\x1b[2K`.
/// - Hardware cursor lands on the exact `(row, col)` of `editor.cursor()` (or end of last line
///   when `args.submitting == true`) with the matching `DECSCUSR` (`2` block / `6` bar).
pub fn render_editor_frame(
    state: &mut Frame2DState,
    args: &EditorFrameArgs<'_>,
    out: &mut Vec<u8>,
) {
    out.clear();
    let cols = usize::from(state.term_cols).max(16);
    let caret = mode_caret_spec(args.editor, args.last_exit_code, &args.tokens);
    let use_custom = !args.editor.is_vi_normal_like() && args.custom_prompt_prefix.is_some();
    let caret_w = if use_custom {
        state.custom_prompt_width.max(1)
    } else {
        caret.width
    };

    out.extend_from_slice(SYNC_START);
    move_to_frame_origin(state.prev_cursor_row, out);

    let (row_heights, last_line_end_col) =
        paint_buffer_lines(args, caret, use_custom, caret_w, cols, out);

    let painted_rows = paint_status_and_clear_tail(state, args, caret, &row_heights, cols, out);
    let (target_row, target_col) = reposition_cursor_and_shape(
        args,
        caret,
        caret_w,
        cols,
        &row_heights,
        painted_rows,
        last_line_end_col,
        out,
    );
    if !args.submitting
        && let Some(card) = args.popup_card
    {
        let below = painted_rows.saturating_sub(1).saturating_sub(target_row);
        emit_inline_popup_card(card, state.term_cols, below, target_col, args.tier, out);
    }
    out.extend_from_slice(SYNC_END);

    if args.submitting {
        state.reset();
    } else {
        state.prev_cursor_row = target_row;
        state.prev_total_rows = painted_rows;
    }
}

fn paint_buffer_lines(
    args: &EditorFrameArgs<'_>,
    caret: collet_index::ModeCaretSpec,
    use_custom: bool,
    caret_w: usize,
    cols: usize,
    out: &mut Vec<u8>,
) -> (Vec<usize>, usize) {
    let buf = args.editor.buffer();
    let cur = args.editor.cursor();
    let line_count = args.editor.line_count();
    let vis_range = if args.submitting {
        None
    } else {
        visual_selection_range(args.editor)
    };
    let spans = tokenize_for_highlight(buf, cur.byte_pos, args.is_known_cmd);

    let mut row_heights = Vec::with_capacity(line_count);
    let mut byte_offset: usize = 0;
    let mut last_line_end_col: usize = caret_w;

    for (line_idx, raw_line) in buf.split('\n').enumerate() {
        if line_idx > 0 {
            out.extend_from_slice(b"\r\n");
        }
        let is_active_ml = !args.submitting && line_count > 1 && line_idx == usize::from(cur.row);
        let row_bg = if is_active_ml {
            args.tokens.planes.cursorline
        } else {
            TermColor::Default
        };
        paint_line_prefix(
            line_idx,
            use_custom,
            caret,
            caret_w,
            is_active_ml,
            row_bg,
            args,
            out,
        );
        let line_vis_w = emit_highlighted_line(
            raw_line,
            byte_offset,
            &spans,
            vis_range,
            row_bg,
            &args.tokens,
            args.tier,
            out,
        );
        let ghost_w = maybe_emit_ghost(line_idx, line_count, args, out);
        out.extend_from_slice(b"\x1b[0m\x1b[K");
        last_line_end_col = caret_w.saturating_add(line_vis_w);
        let total_w = last_line_end_col.saturating_add(ghost_w);
        row_heights.push(total_w.max(1).saturating_sub(1) / cols + 1);
        byte_offset = byte_offset.saturating_add(raw_line.len()).saturating_add(1);
    }
    (row_heights, last_line_end_col)
}

#[allow(clippy::too_many_arguments)]
fn paint_line_prefix(
    line_idx: usize,
    use_custom: bool,
    caret: collet_index::ModeCaretSpec,
    caret_w: usize,
    is_active_ml: bool,
    row_bg: TermColor,
    args: &EditorFrameArgs<'_>,
    out: &mut Vec<u8>,
) {
    if line_idx > 0 {
        emit_multiline_gutter(caret_w, is_active_ml, row_bg, &args.tokens, args.tier, out);
        return;
    }
    if use_custom && let Some(prefix) = args.custom_prompt_prefix {
        out.extend_from_slice(prefix.as_bytes());
    } else {
        emit_mode_caret(caret, row_bg, args.tier, out);
    }
}

fn maybe_emit_ghost(
    line_idx: usize,
    line_count: usize,
    args: &EditorFrameArgs<'_>,
    out: &mut Vec<u8>,
) -> usize {
    if line_idx != 0 || line_count != 1 || args.submitting || args.editor.is_vi_normal_like() {
        return 0;
    }
    let Some(ghost) = args.ghost else {
        return 0;
    };
    let clean = sanitize(ghost);
    if clean.is_empty() {
        return 0;
    }
    let gst = SgrStyle::fg(args.tokens.inks.faint).with_italic();
    emit_styled(&clean, gst, args.tier, out);
    display_width_sanitized(&clean)
}

fn paint_status_and_clear_tail(
    state: &Frame2DState,
    args: &EditorFrameArgs<'_>,
    caret: collet_index::ModeCaretSpec,
    row_heights: &[usize],
    cols: usize,
    out: &mut Vec<u8>,
) -> usize {
    let mut painted_rows: usize = row_heights.iter().copied().sum();
    if !args.submitting
        && let Some(label) = caret.status_label
    {
        out.extend_from_slice(b"\r\n\x1b[2K\r\n");
        emit_vi_status_strip(
            cols,
            label,
            caret.status_accent,
            args.editor,
            &args.tokens,
            args.tier,
            out,
        );
        out.extend_from_slice(b"\x1b[0m\x1b[K");
        painted_rows = painted_rows.saturating_add(2);
    }
    let prev_total = state.prev_total_rows.max(args.extra_tail_rows);
    let extra_rows = prev_total.saturating_sub(painted_rows);
    if extra_rows > 0 {
        for _ in 0..extra_rows {
            out.extend_from_slice(b"\r\n\x1b[2K");
        }
        emit_csi_num(extra_rows, 'A', out);
    }
    if args.clear_below {
        out.extend_from_slice(b"\x1b[J");
    }
    painted_rows
}

#[allow(clippy::too_many_arguments)]
fn reposition_cursor_and_shape(
    args: &EditorFrameArgs<'_>,
    caret: collet_index::ModeCaretSpec,
    caret_w: usize,
    cols: usize,
    row_heights: &[usize],
    painted_rows: usize,
    last_line_end_col: usize,
    out: &mut Vec<u8>,
) -> (usize, usize) {
    let (target_row, target_col) = if args.submitting {
        (painted_rows.saturating_sub(1), last_line_end_col % cols)
    } else {
        let cur = args.editor.cursor();
        let cur_line = usize::from(cur.row).min(row_heights.len().saturating_sub(1));
        let rows_before: usize = row_heights.iter().take(cur_line).copied().sum();
        let abs_col = caret_w.saturating_add(usize::from(cur.visual_col));
        (rows_before.saturating_add(abs_col / cols), abs_col % cols)
    };
    let rows_up = painted_rows.saturating_sub(1).saturating_sub(target_row);
    if rows_up > 0 {
        emit_csi_num(rows_up, 'A', out);
    }
    emit_csi_num(target_col.saturating_add(1), 'G', out);
    if args.submitting {
        out.extend_from_slice(collet_tui::DECSCUSR_STEADY_BAR);
    } else {
        out.extend_from_slice(caret.cursor_shape.sequence());
    }
    (target_row, target_col)
}

/// Clear any transient rows below row 0 (used before handing off to Readline `Ctrl-R`/`Ctrl-C`).
pub fn render_clear_transient(state: &mut Frame2DState, out: &mut Vec<u8>) {
    out.clear();
    if state.prev_total_rows <= 1 && state.prev_cursor_row == 0 {
        return;
    }
    out.extend_from_slice(SYNC_START);
    move_to_frame_origin(state.prev_cursor_row, out);
    let extra = state.prev_total_rows.saturating_sub(1);
    if extra > 0 {
        for _ in 0..extra {
            out.extend_from_slice(b"\r\n\x1b[2K");
        }
        emit_csi_num(extra, 'A', out);
    }
    out.extend_from_slice(collet_tui::DECSCUSR_STEADY_BAR);
    out.extend_from_slice(SYNC_END);
    state.reset();
}

/// Encode `text` into an OSC 52 system clipboard yank sequence (`\x1b]52;c;<b64>\x07`).
pub fn append_osc52_yank(text: &str, out: &mut Vec<u8>) {
    if text.is_empty() {
        return;
    }
    out.extend_from_slice(b"\x1b]52;c;");
    encode_base64(text.as_bytes(), out);
    out.push(0x07);
}

fn move_to_frame_origin(prev_cursor_row: usize, out: &mut Vec<u8>) {
    if prev_cursor_row > 0 {
        emit_csi_num(prev_cursor_row, 'A', out);
    }
    out.push(b'\r');
}

fn emit_mode_caret(
    caret: collet_index::ModeCaretSpec,
    row_bg: TermColor,
    tier: ColorTier,
    out: &mut Vec<u8>,
) {
    if let Some(pill) = caret.pill_text {
        emit_styled(pill, caret.pill_style, tier, out);
        out.push(b' ');
    }
    let mut st = caret.caret_style;
    st.bg = row_bg;
    emit_styled(caret.caret_text, st, tier, out);
}

fn emit_multiline_gutter(
    caret_w: usize,
    is_active: bool,
    row_bg: TermColor,
    tokens: &SemanticTokens,
    tier: ColorTier,
    out: &mut Vec<u8>,
) {
    let lead = caret_w.saturating_sub(2);
    if lead > 0 {
        let pad_st = SgrStyle::PLAIN.with_bg(row_bg);
        emit_styled(&" ".repeat(lead), pad_st, tier, out);
    }
    let (glyph, g_st) = if is_active {
        ("┃ ", SgrStyle::fg(tokens.accents.focus).with_bg(row_bg))
    } else {
        (
            "┆ ",
            SgrStyle::fg(tokens.inks.faint).with_bg(row_bg).with_dim(),
        )
    };
    emit_styled(glyph, g_st, tier, out);
}

#[allow(clippy::too_many_arguments)]
fn emit_highlighted_line(
    raw_line: &str,
    line_byte_offset: usize,
    spans: &[collet_index::HighlightSpan],
    vis_range: Option<(usize, usize)>,
    row_bg: TermColor,
    tokens: &SemanticTokens,
    tier: ColorTier,
    out: &mut Vec<u8>,
) -> usize {
    let mut vis_w: usize = 0;
    let mut active_style: Option<SgrStyle> = None;
    let mut run = String::new();

    for (rel_b, ch) in raw_line.char_indices() {
        let abs_b = line_byte_offset.saturating_add(rel_b);
        let role = spans
            .iter()
            .find(|s| abs_b >= s.start && abs_b < s.end)
            .map_or(collet_index::HighlightRole::Plain, |s| s.role);
        let mut st = highlight_role_style(role, row_bg, tokens);
        if let Some((vlo, vhi)) = vis_range
            && abs_b >= vlo
            && abs_b < vhi
        {
            st = SgrStyle::fg(tokens.inks.ink)
                .with_bg(tokens.planes.selection)
                .with_bold();
        }
        let clean = sanitize(&ch.to_string());
        if clean.is_empty() {
            continue;
        }
        vis_w = vis_w.saturating_add(display_width_sanitized(&clean));
        if active_style == Some(st) {
            run.push_str(&clean);
        } else {
            if let Some(prev) = active_style
                && !run.is_empty()
            {
                emit_styled(&run, prev, tier, out);
                run.clear();
            }
            active_style = Some(st);
            run.push_str(&clean);
        }
    }
    if let Some(prev) = active_style
        && !run.is_empty()
    {
        emit_styled(&run, prev, tier, out);
    }
    vis_w
}

fn emit_vi_status_strip(
    cols: usize,
    label: &str,
    accent: TermColor,
    editor: &LineEditor,
    tokens: &SemanticTokens,
    tier: ColorTier,
    out: &mut Vec<u8>,
) {
    let strip_w = usize::from(stride_measure_cols(u16::try_from(cols).unwrap_or(u16::MAX)))
        .max(16)
        .min(cols);
    let bg = tokens.planes.surface;
    emit_styled("▌ ", SgrStyle::fg(accent).with_bg(bg), tier, out);
    emit_styled(
        label,
        SgrStyle::fg(accent).with_bg(bg).with_bold(),
        tier,
        out,
    );
    let (detail, hints) = format_vi_status_text(editor);
    let prefix_w = 2usize
        .saturating_add(display_width_sanitized(label))
        .saturating_add(2);
    let hints_w = display_width_sanitized(hints);
    let detail_w = display_width_sanitized(&detail);
    let base_st = SgrStyle::fg(tokens.inks.ink).with_bg(bg);
    let hint_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);

    emit_styled("  ", base_st, tier, out);
    if prefix_w
        .saturating_add(detail_w)
        .saturating_add(hints_w)
        .saturating_add(3)
        <= strip_w
    {
        emit_styled(&detail, base_st, tier, out);
        let pad = strip_w
            .saturating_sub(prefix_w)
            .saturating_sub(detail_w)
            .saturating_sub(hints_w)
            .saturating_sub(1);
        if pad > 0 {
            emit_styled(&" ".repeat(pad), base_st, tier, out);
        }
        emit_styled(hints, hint_st, tier, out);
        emit_styled(" ", base_st, tier, out);
    } else {
        let avail = strip_w.saturating_sub(prefix_w).saturating_sub(1);
        let fitted = cut::fit_back(avail, &detail);
        emit_styled(&fitted, base_st, tier, out);
        let used = prefix_w.saturating_add(display_width_sanitized(&fitted));
        let pad = strip_w.saturating_sub(used);
        if pad > 0 {
            emit_styled(&" ".repeat(pad), base_st, tier, out);
        }
    }
}

fn emit_styled(text: &str, style: SgrStyle, tier: ColorTier, out: &mut Vec<u8>) {
    if text.is_empty() {
        return;
    }
    let mut sgr = String::new();
    style.write_sgr(tier, &mut sgr);
    out.extend_from_slice(sgr.as_bytes());
    out.extend_from_slice(text.as_bytes());
    out.extend_from_slice(b"\x1b[0m");
}

fn emit_csi_num(n: usize, final_byte: char, out: &mut Vec<u8>) {
    if n == 0 {
        return;
    }
    let mut seq = String::new();
    let _ = write!(seq, "\x1b[{n}{final_byte}");
    out.extend_from_slice(seq.as_bytes());
}

fn encode_base64(input: &[u8], out: &mut Vec<u8>) {
    const LUT: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut i: usize = 0;
    while i < input.len() {
        let b0 = input.get(i).copied().unwrap_or(0);
        let b1 = input.get(i.saturating_add(1)).copied().unwrap_or(0);
        let b2 = input.get(i.saturating_add(2)).copied().unwrap_or(0);
        let rem = input.len().saturating_sub(i);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        let c0 = usize::try_from((n >> 18) & 0x3F).unwrap_or(0);
        let c1 = usize::try_from((n >> 12) & 0x3F).unwrap_or(0);
        let c2 = usize::try_from((n >> 6) & 0x3F).unwrap_or(0);
        let c3 = usize::try_from(n & 0x3F).unwrap_or(0);
        out.push(LUT.get(c0).copied().unwrap_or(b'A'));
        out.push(LUT.get(c1).copied().unwrap_or(b'A'));
        out.push(if rem > 1 {
            LUT.get(c2).copied().unwrap_or(b'A')
        } else {
            b'='
        });
        out.push(if rem > 2 {
            LUT.get(c3).copied().unwrap_or(b'A')
        } else {
            b'='
        });
        i = i.saturating_add(3);
    }
}
