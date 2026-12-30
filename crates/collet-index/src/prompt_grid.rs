//! Pure `CellGrid` renderer for `stride` prompts (`R1` Kiln Stamp & `R2` Hairline)
//! sharing the exact span solver from [`crate::prompt`] for `.plate` & `FrameAuditor` parity
//! (RFC-0006 §3.3, Issue #28).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, TermColor};
use collet_tui::CellGrid;

use crate::prompt::{PromptInputs, solve_prompt_lines};
use crate::prompt_spans::StyledSpan;

/// Structural metadata emitted alongside a rendered prompt [`CellGrid`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptGridMeta {
    /// `(row, start_col, len)` spans carrying `bg == accents.focus` (for `INV-ACCENT`).
    pub hanko_spans: Vec<(u16, u16, u16)>,
    /// Row index where the line-2 command caret starts.
    pub caret_row: u16,
    /// Column immediately following the line-2 caret.
    pub caret_end_col: u16,
}

/// Paint a `PromptInputs` turn (optional hairline + metadata row + caret row + optional
/// command preview text) onto a `cols × rows` [`CellGrid`] over `planes.ground`.
#[must_use]
pub fn render_prompt_grid(
    cols: u16,
    rows: u16,
    inp: &PromptInputs,
    tokens: &SemanticTokens,
    cmd_preview: Option<&str>,
) -> (CellGrid, PromptGridMeta) {
    let width = cols.max(16);
    let height = rows.max(2);
    let ground = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.ground);
    let mut grid = CellGrid::new(width, height);
    grid.clear(ground);

    let mut meta = PromptGridMeta::default();
    let solved = solve_prompt_lines(usize::from(width), inp, *tokens);

    let mut row: u16 = 0;
    if let Some(hl) = &solved.hairline
        && row < height
    {
        paint_spans(&mut grid, row, hl, tokens.planes.ground, &mut meta);
        row = row.saturating_add(1);
    }
    if row < height {
        paint_spans(
            &mut grid,
            row,
            &solved.line1,
            tokens.planes.ground,
            &mut meta,
        );
        row = row.saturating_add(1);
    }
    if row < height {
        meta.caret_row = row;
        let caret_end = paint_spans(
            &mut grid,
            row,
            &solved.line2,
            tokens.planes.ground,
            &mut meta,
        );
        meta.caret_end_col = caret_end;
        if let Some(cmd) = cmd_preview
            && caret_end < width
        {
            let rem = width.saturating_sub(caret_end);
            grid.put_str(caret_end, row, rem, cmd, ground);
        }
    }

    (grid, meta)
}

fn paint_spans(
    grid: &mut CellGrid,
    row: u16,
    spans: &[StyledSpan],
    ground_bg: TermColor,
    meta: &mut PromptGridMeta,
) -> u16 {
    let cols = grid.cols();
    let mut x: u16 = 0;
    for sp in spans {
        if x >= cols {
            break;
        }
        let mut st = sp.style;
        if st.bg == TermColor::Default {
            st.bg = ground_bg;
        }
        let avail = cols.saturating_sub(x);
        let painted = grid.put_str(x, row, avail, &sp.text, st);
        if sp.is_focus_hanko && painted > 0 {
            meta.hanko_spans.push((row, x, painted));
        }
        x = x.saturating_add(painted);
    }
    x
}
