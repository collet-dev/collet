//! Pure-safe (`#![forbid(unsafe_code)]`) interactive `R1a` rounded `CellGrid`
//! `Tab` completion popup controller and inline ANSI drawer serializer for `libstride.so`
//! (RFC-0006 §3.3 Study `R1a`, Issue #30).

#![forbid(unsafe_code)]

use core::fmt::Write as _;

use collet_index::{
    CompletionCardOpts, CompletionContext, CompletionItem, parse_completion_context,
    render_completion_card,
};
use collet_term::{ColorTier, SemanticTokens, SgrStyle};
use collet_tui::{CellGrid, CellWidth};

pub use crate::complete_fs::{Tier2Query, resolve_completions, should_query_compreply};

const MAX_VISIBLE_ROWS: u16 = 8;

/// Interactive inline Tab completion popup state (`7` fields <= 12).
#[derive(Debug, Clone)]
pub struct CompletionPopup {
    pub active: bool,
    pub ctx: CompletionContext,
    pub items: Vec<CompletionItem>,
    pub selected: usize,
    pub source_label: &'static str,
    pub elapsed_us: u64,
    pub card_rows: usize,
}

impl Default for CompletionPopup {
    fn default() -> Self {
        Self {
            active: false,
            ctx: parse_completion_context("", 0),
            items: Vec::new(),
            selected: 0,
            source_label: "native",
            elapsed_us: 0,
            card_rows: 0,
        }
    }
}

impl CompletionPopup {
    /// Dismiss the popup and clear its candidate list.
    pub fn close(&mut self) {
        self.active = false;
        self.items.clear();
        self.selected = 0;
        self.card_rows = 0;
    }

    /// Move selection forward with wrap-around.
    pub fn select_next(&mut self) {
        if !self.items.is_empty() {
            self.selected = (self.selected.saturating_add(1)) % self.items.len();
        }
    }

    /// Move selection backward with wrap-around.
    pub fn select_prev(&mut self) {
        if !self.items.is_empty() {
            self.selected = if self.selected == 0 {
                self.items.len().saturating_sub(1)
            } else {
                self.selected.saturating_sub(1)
            };
        }
    }

    /// Borrow the currently highlighted candidate, if any.
    #[must_use]
    pub fn current_item(&self) -> Option<&CompletionItem> {
        self.items.get(self.selected)
    }

    /// Build the `R1a` rounded `CellGrid` card for the current popup state.
    #[must_use]
    pub fn build_card(&self, term_cols: u16, tokens: &SemanticTokens) -> CellGrid {
        let ms_tenths = (self.elapsed_us / 100).max(1);
        let hint = format!(
            "{} · {}.{} ms",
            self.source_label,
            ms_tenths / 10,
            ms_tenths % 10
        );
        let cmd_label = if self.ctx.word_index == 0 {
            "command"
        } else {
            self.ctx.cmd_name.as_str()
        };
        let opts = CompletionCardOpts {
            cmd_label,
            matched_prefix: &self.ctx.prefix,
            items: &self.items,
            selected: self.selected,
            source_hint: &hint,
            max_cols: term_cols,
            max_visible: MAX_VISIBLE_ROWS,
        };
        render_completion_card(&opts, tokens).0
    }
}

/// Serialize `card` as an inline non-alt-screen popup drawer directly below the active
/// command line (`1`-row breathing gap), then restore the cursor back to `(cur_row, cur_col)`.
pub fn emit_inline_popup_card(
    card: &CellGrid,
    term_cols: u16,
    rows_below_cursor: usize,
    cur_col: usize,
    tier: ColorTier,
    out: &mut Vec<u8>,
) {
    let indent: usize = if term_cols >= 54 { 2 } else { 1 };
    if rows_below_cursor > 0 {
        emit_csi_num(rows_below_cursor, 'B', out);
    }
    out.extend_from_slice(b"\r\n\x1b[2K");

    let rows = card.rows();
    for r in 0..rows {
        out.extend_from_slice(b"\r\n\x1b[2K");
        for _ in 0..indent {
            out.push(b' ');
        }
        emit_grid_row(card, r, tier, out);
        out.extend_from_slice(b"\x1b[0m");
    }
    out.extend_from_slice(b"\x1b[J");

    let up = rows_below_cursor
        .saturating_add(1)
        .saturating_add(usize::from(rows));
    emit_csi_num(up, 'A', out);
    emit_csi_num(cur_col.saturating_add(1), 'G', out);
}

fn emit_grid_row(grid: &CellGrid, row: u16, tier: ColorTier, out: &mut Vec<u8>) {
    let mut active: Option<SgrStyle> = None;
    let mut col: u16 = 0;
    while col < grid.cols() {
        let Some(cell) = grid.get(col, row) else {
            break;
        };
        if cell.width == CellWidth::WideContinuation {
            col = col.saturating_add(1);
            continue;
        }
        if active != Some(cell.style) {
            out.extend_from_slice(b"\x1b[0m");
            let mut sgr = String::new();
            cell.style.write_sgr(tier, &mut sgr);
            out.extend_from_slice(sgr.as_bytes());
            active = Some(cell.style);
        }
        out.extend_from_slice(grid.cell_str(cell).as_bytes());
        let step: u16 = if cell.width == CellWidth::WideLead {
            2
        } else {
            1
        };
        col = col.saturating_add(step);
    }
}

fn emit_csi_num(n: usize, final_byte: char, out: &mut Vec<u8>) {
    if n == 0 {
        return;
    }
    let mut seq = String::new();
    let _ = write!(seq, "\x1b[{n}{final_byte}");
    out.extend_from_slice(seq.as_bytes());
}
