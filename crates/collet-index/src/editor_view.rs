//! Pure Sanzo Wada 2D multiline Vi/Emacs presentation helpers & `CellGrid` renderer
//! (RFC-0006 §3.3 Studies `R1b`/`R1c`, Issue #29).
//!
//! Shared by `bins/libstride` (live `DECSET 2026` ANSI rendering) and `tests/look_plates`
//! (`.plate` + `FrameAuditor` verification). Locked at `effects = []`, `#![forbid(unsafe_code)]`.

use collet_term::{SemanticTokens, SgrStyle, TermColor, display_width_sanitized, sanitize};
use collet_tui::{CellGrid, CursorPlacement, CursorShape, cut};

use crate::bash_highlight::{HighlightRole, tokenize_for_highlight};
use crate::editor::{KeymapMode, LineEditor, ViOp, ViSubmode};
use crate::editor_ops::{next_grapheme_pos, row_bounds};
use crate::prompt::{PromptInputs, stride_measure_cols};
use crate::prompt_grid::{PromptGridMeta, render_prompt_grid};

/// Mode indicator pill + caret geometry for line 2 of the prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeCaretSpec {
    /// Optional solid mode pill (`Some(" NOR ")`, `Some(" VIS ")`, `Some(" d·i ")`, or `None` in Insert).
    pub pill_text: Option<&'static str>,
    /// Foreground/background for the mode pill (`on_focus` bold on `modes.{insert,visual,pending}`).
    pub pill_style: SgrStyle,
    /// Caret glyph string (`"▸ "` or `"◂ "`).
    pub caret_text: &'static str,
    /// Caret glyph style.
    pub caret_style: SgrStyle,
    /// Total display column width occupied before column 0 of buffer text (`2` in Insert, `8` in Vi).
    pub width: usize,
    /// Hardware `DECSCUSR` cursor shape (`SteadyBar` = 6, `SteadyBlock` = 2).
    pub cursor_shape: CursorShape,
    /// Human-readable mode title for the transient 1-row Vi status strip (`None` in Insert).
    pub status_label: Option<&'static str>,
    /// Accent color for the status strip `▌` rail and mode label.
    pub status_accent: TermColor,
}

/// Resolve the closed 4-mode Wada caret & `DECSCUSR` grammar from `editor` state.
#[must_use]
pub fn mode_caret_spec(
    editor: &LineEditor,
    last_exit_code: i32,
    tokens: &SemanticTokens,
) -> ModeCaretSpec {
    if !editor.is_vi_normal_like() {
        let caret_fg = if last_exit_code != 0 {
            tokens.accents.danger
        } else {
            tokens.accents.focus
        };
        return ModeCaretSpec {
            pill_text: None,
            pill_style: SgrStyle::PLAIN,
            caret_text: "▸ ",
            caret_style: SgrStyle::fg(caret_fg).with_bold(),
            width: 2,
            cursor_shape: CursorShape::SteadyBar,
            status_label: None,
            status_accent: caret_fg,
        };
    }

    match editor.vi_mode() {
        ViSubmode::VisualChar(_) => ModeCaretSpec {
            pill_text: Some(" VIS "),
            pill_style: SgrStyle::fg(tokens.modes.on_focus)
                .with_bg(tokens.modes.visual)
                .with_bold(),
            caret_text: "◂ ",
            caret_style: SgrStyle::fg(tokens.modes.visual).with_bold(),
            width: 8,
            cursor_shape: CursorShape::SteadyBlock,
            status_label: Some("VISUAL CHAR"),
            status_accent: tokens.modes.visual,
        },
        ViSubmode::VisualLine(_) => ModeCaretSpec {
            pill_text: Some(" VIS "),
            pill_style: SgrStyle::fg(tokens.modes.on_focus)
                .with_bg(tokens.modes.visual)
                .with_bold(),
            caret_text: "◂ ",
            caret_style: SgrStyle::fg(tokens.modes.visual).with_bold(),
            width: 8,
            cursor_shape: CursorShape::SteadyBlock,
            status_label: Some("VISUAL LINE"),
            status_accent: tokens.modes.visual,
        },
        ViSubmode::OperatorPending(op, _) => op_pend_spec(op_pending_label(op), tokens),
        ViSubmode::OperatorTextObj { op, around, .. } => {
            op_pend_spec(op_textobj_label(op, around), tokens)
        }
        ViSubmode::FindChar { op: Some(op), .. } => op_pend_spec(op_find_label(op), tokens),
        _ => ModeCaretSpec {
            pill_text: Some(" NOR "),
            pill_style: SgrStyle::fg(tokens.modes.on_focus)
                .with_bg(tokens.modes.insert)
                .with_bold(),
            caret_text: "◂ ",
            caret_style: SgrStyle::fg(tokens.modes.insert).with_bold(),
            width: 8,
            cursor_shape: CursorShape::SteadyBlock,
            status_label: Some("NORMAL"),
            status_accent: tokens.modes.insert,
        },
    }
}

fn op_pend_spec(pill: &'static str, tokens: &SemanticTokens) -> ModeCaretSpec {
    ModeCaretSpec {
        pill_text: Some(pill),
        pill_style: SgrStyle::fg(tokens.modes.on_focus)
            .with_bg(tokens.modes.pending)
            .with_bold(),
        caret_text: "◂ ",
        caret_style: SgrStyle::fg(tokens.modes.pending).with_bold(),
        width: 8,
        cursor_shape: CursorShape::SteadyBlock,
        status_label: Some("OP-PEND"),
        status_accent: tokens.modes.pending,
    }
}

const fn op_pending_label(op: ViOp) -> &'static str {
    match op {
        ViOp::Delete => " d.. ",
        ViOp::Change => " c.. ",
        ViOp::Yank => " y.. ",
    }
}

const fn op_textobj_label(op: ViOp, around: bool) -> &'static str {
    match (op, around) {
        (ViOp::Delete, false) => " d·i ",
        (ViOp::Delete, true) => " d·a ",
        (ViOp::Change, false) => " c·i ",
        (ViOp::Change, true) => " c·a ",
        (ViOp::Yank, false) => " y·i ",
        (ViOp::Yank, true) => " y·a ",
    }
}

const fn op_find_label(op: ViOp) -> &'static str {
    match op {
        ViOp::Delete => " d·f ",
        ViOp::Change => " c·f ",
        ViOp::Yank => " y·f ",
    }
}

/// Active Visual selection byte range `(lo, hi)` when in `VisualChar` or `VisualLine`.
#[must_use]
pub fn visual_selection_range(editor: &LineEditor) -> Option<(usize, usize)> {
    let buf = editor.buffer();
    let cur = editor.cursor();
    match editor.vi_mode() {
        ViSubmode::VisualChar(anchor) => {
            let (lo, hi_start) = if anchor <= cur.byte_pos {
                (anchor, cur.byte_pos)
            } else {
                (cur.byte_pos, anchor)
            };
            let hi = next_grapheme_pos(buf, hi_start).min(buf.len());
            Some((lo.min(hi), hi))
        }
        ViSubmode::VisualLine(anchor_row) => {
            let (r_lo, r_hi) = if anchor_row <= cur.row {
                (anchor_row, cur.row)
            } else {
                (cur.row, anchor_row)
            };
            let lo = row_bounds(buf, r_lo).0;
            let hi = row_bounds(buf, r_hi).1;
            Some((lo.min(hi), hi))
        }
        _ => None,
    }
}

/// Format the left-side and optional right-side text for the transient 1-row Vi status strip.
#[must_use]
pub fn format_vi_status_text(editor: &LineEditor) -> (String, &'static str) {
    let cur = editor.cursor();
    let lines = editor.line_count();
    let r1 = usize::from(cur.row).saturating_add(1);
    let c1 = usize::from(cur.visual_col).saturating_add(1);
    match editor.vi_mode() {
        ViSubmode::VisualChar(_) | ViSubmode::VisualLine(_) => {
            let chars = visual_selection_range(editor)
                .and_then(|(lo, hi)| editor.buffer().get(lo..hi))
                .map_or(0, |s| s.chars().count());
            (
                format!("{chars} chars selected"),
                "c change · d delete · y yank OSC 52 · Esc normal",
            )
        }
        ViSubmode::OperatorPending(_, _) | ViSubmode::OperatorTextObj { .. } => (
            format!("row {r1}/{lines} · col {c1}"),
            "motion or text-object (w / \" / ' / ()) · Esc cancel",
        ),
        _ => {
            let detail = if lines > 1 {
                format!("row {r1}/{lines} · col {c1} · 2D buffer (no PS2 lock-in)")
            } else {
                format!("col {c1}")
            };
            (detail, "h/j/k/l move · ci' inner · u undo · i insert")
        }
    }
}

/// Map a Bash syntax [`HighlightRole`] onto Wada [`SgrStyle`] over `row_bg`.
#[must_use]
pub fn highlight_role_style(
    role: HighlightRole,
    row_bg: TermColor,
    tokens: &SemanticTokens,
) -> SgrStyle {
    match role {
        HighlightRole::RecognisedCommand => SgrStyle::fg(tokens.accents.ok).with_bg(row_bg),
        HighlightRole::UnrecognisedCommand => SgrStyle::fg(tokens.accents.danger).with_bg(row_bg),
        HighlightRole::BashReserved => SgrStyle::fg(tokens.accents.focus)
            .with_bg(row_bg)
            .with_bold(),
        HighlightRole::Flag => SgrStyle::fg(tokens.accents.info).with_bg(row_bg),
        HighlightRole::StringLiteral => SgrStyle::fg(tokens.syntax.string).with_bg(row_bg),
        HighlightRole::Variable => SgrStyle::fg(tokens.accents.focus).with_bg(row_bg),
        HighlightRole::Operator => SgrStyle::fg(tokens.syntax.operator).with_bg(row_bg),
        HighlightRole::Comment => SgrStyle::fg(tokens.inks.muted).with_bg(row_bg),
        HighlightRole::BracketMatch => SgrStyle::fg(tokens.inks.ink)
            .with_bg(tokens.planes.pair)
            .with_bold(),
        HighlightRole::Plain => SgrStyle::fg(tokens.inks.ink).with_bg(row_bg),
    }
}

/// Metadata returned alongside [`render_editor_plate_grid`] for `FrameAuditor`.
#[derive(Debug, Clone, Default)]
pub struct EditorPlateMeta {
    pub prompt: PromptGridMeta,
    pub cursor: CursorPlacement,
}

/// Render a full `stride` prompt + 2D multiline Vi/Emacs editor state onto a `CellGrid`
/// for `.plate` golden snapshots and `FrameAuditor` verification (`R1b`, `R1c`).
#[must_use]
pub fn render_editor_plate_grid(
    cols: u16,
    rows: u16,
    prompt_inp: &PromptInputs,
    editor: &LineEditor,
    tokens: &SemanticTokens,
    is_known_cmd: &dyn Fn(&str) -> bool,
) -> (CellGrid, EditorPlateMeta) {
    let width = cols.max(16);
    let height = rows.max(4);
    let (mut grid, pmeta) = render_prompt_grid(width, height, prompt_inp, tokens, None);

    let caret = mode_caret_spec(editor, prompt_inp.exit_code, tokens);
    let base_row = pmeta.caret_row;
    let buf = editor.buffer();
    let cur = editor.cursor();
    let line_count = editor.line_count();
    let vis_range = visual_selection_range(editor);
    let spans = tokenize_for_highlight(buf, cur.byte_pos, is_known_cmd);

    let mut line_idx: usize = 0;
    let mut byte_offset: usize = 0;
    for raw_line in buf.split('\n') {
        let grid_row = base_row.saturating_add(u16::try_from(line_idx).unwrap_or(0));
        if grid_row >= height {
            break;
        }
        let is_active_ml = line_count > 1 && line_idx == usize::from(cur.row);
        let row_bg = if is_active_ml {
            tokens.planes.cursorline
        } else {
            tokens.planes.ground
        };
        let measure = stride_measure_cols(width).max(
            u16::try_from(caret.width)
                .unwrap_or(2)
                .saturating_add(u16::try_from(display_width_sanitized(raw_line)).unwrap_or(0)),
        );
        let fill_w = if is_active_ml {
            measure.min(width)
        } else {
            width
        };
        let row_fill_st = SgrStyle::fg(tokens.inks.ink).with_bg(row_bg);
        for c in 0..fill_w {
            grid.set(c, grid_row, " ", row_fill_st);
        }

        if line_idx == 0 {
            paint_mode_caret(&mut grid, grid_row, row_bg, caret);
        } else {
            paint_gutter(
                &mut grid,
                grid_row,
                caret.width,
                is_active_ml,
                row_bg,
                tokens,
            );
        }

        let text_start = u16::try_from(caret.width).unwrap_or(2);
        paint_highlighted_line(
            &mut grid,
            grid_row,
            text_start,
            raw_line,
            byte_offset,
            &spans,
            vis_range,
            row_bg,
            tokens,
        );
        byte_offset = byte_offset.saturating_add(raw_line.len()).saturating_add(1);
        line_idx = line_idx.saturating_add(1);
    }

    if let Some(label) = caret.status_label {
        let status_row = base_row
            .saturating_add(u16::try_from(line_count).unwrap_or(1))
            .saturating_add(1);
        if status_row < height {
            paint_vi_status_strip(
                &mut grid,
                status_row,
                label,
                caret.status_accent,
                editor,
                tokens,
            );
        }
    }

    let cur_col = u16::try_from(caret.width)
        .unwrap_or(2)
        .saturating_add(cur.visual_col)
        .min(width.saturating_sub(1));
    let cur_row = base_row
        .saturating_add(cur.row)
        .min(height.saturating_sub(1));

    (
        grid,
        EditorPlateMeta {
            prompt: pmeta,
            cursor: CursorPlacement::visible_at(cur_col, cur_row),
        },
    )
}

fn paint_mode_caret(grid: &mut CellGrid, row: u16, row_bg: TermColor, caret: ModeCaretSpec) {
    let cols = grid.cols();
    let mut x: u16 = 0;
    if let Some(pill) = caret.pill_text {
        let w = u16::try_from(display_width_sanitized(pill)).unwrap_or(0);
        x = x.saturating_add(grid.put_str(x, row, w.min(cols), pill, caret.pill_style));
        x = x.saturating_add(1);
    }
    if x < cols {
        let mut st = caret.caret_style;
        st.bg = row_bg;
        grid.put_str(x, row, cols.saturating_sub(x), caret.caret_text, st);
    }
}

fn paint_gutter(
    grid: &mut CellGrid,
    row: u16,
    caret_w: usize,
    is_active: bool,
    row_bg: TermColor,
    tokens: &SemanticTokens,
) {
    let gutter_col = u16::try_from(caret_w.saturating_sub(2)).unwrap_or(0);
    if gutter_col < grid.cols() {
        let (glyph, st) = if is_active {
            ("┃", SgrStyle::fg(tokens.accents.focus).with_bg(row_bg))
        } else {
            (
                "┆",
                SgrStyle::fg(tokens.inks.faint).with_bg(row_bg).with_dim(),
            )
        };
        grid.set(gutter_col, row, glyph, st);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_highlighted_line(
    grid: &mut CellGrid,
    row: u16,
    start_col: u16,
    raw_line: &str,
    line_byte_offset: usize,
    spans: &[crate::bash_highlight::HighlightSpan],
    vis_range: Option<(usize, usize)>,
    row_bg: TermColor,
    tokens: &SemanticTokens,
) {
    let cols = grid.cols();
    let mut x = start_col;
    for (rel_b, ch) in raw_line.char_indices() {
        if x >= cols {
            break;
        }
        let abs_b = line_byte_offset.saturating_add(rel_b);
        let role = spans
            .iter()
            .find(|s| abs_b >= s.start && abs_b < s.end)
            .map_or(HighlightRole::Plain, |s| s.role);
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
        if !clean.is_empty() {
            let painted = grid.put_str(x, row, cols.saturating_sub(x), &clean, st);
            x = x.saturating_add(painted);
        }
    }
}

fn paint_vi_status_strip(
    grid: &mut CellGrid,
    row: u16,
    label: &str,
    accent: TermColor,
    editor: &LineEditor,
    tokens: &SemanticTokens,
) {
    let cols = grid.cols();
    let strip_w = stride_measure_cols(cols).max(16).min(cols);
    let bg = tokens.planes.surface;
    let base = SgrStyle::fg(tokens.inks.ink).with_bg(bg);
    for c in 0..strip_w {
        grid.set(c, row, " ", base);
    }
    grid.set(0, row, "▌", SgrStyle::fg(accent).with_bg(bg));
    let mut x: u16 = 2;
    let lbl_st = SgrStyle::fg(accent).with_bg(bg).with_bold();
    x = x.saturating_add(grid.put_str(x, row, strip_w.saturating_sub(x), label, lbl_st));
    x = x.saturating_add(2);

    let (detail, hints) = format_vi_status_text(editor);
    let hints_w = u16::try_from(display_width_sanitized(hints)).unwrap_or(0);
    let show_hints = x
        .saturating_add(detail.len() as u16)
        .saturating_add(hints_w)
        .saturating_add(4)
        <= strip_w;
    let detail_avail = if show_hints {
        strip_w
            .saturating_sub(x)
            .saturating_sub(hints_w)
            .saturating_sub(3)
    } else {
        strip_w.saturating_sub(x).saturating_sub(1)
    };
    if detail_avail > 0 {
        let fitted = cut::fit_back(usize::from(detail_avail), &detail);
        grid.put_str(x, row, detail_avail, &fitted, base);
    }
    if show_hints {
        let hx = strip_w.saturating_sub(hints_w).saturating_sub(1);
        let hint_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
        grid.put_str(hx, row, hints_w, hints, hint_st);
    }
}

/// Parse `STRIDE_KEYMAP` (`"emacs"` vs default `"vi"`).
#[must_use]
pub fn parse_keymap_mode(val: &str) -> KeymapMode {
    match val.trim().to_ascii_lowercase().as_str() {
        "emacs" => KeymapMode::Emacs,
        _ => KeymapMode::Vi,
    }
}
