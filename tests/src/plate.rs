//! Semantic `.plate` golden snapshot serializer and surgical `(row, col)` differ
//! (RFC-0006 §6.1).
//!
//! Encodes **semantic token role names** (`7:on_focus/focus+b`) instead of raw hex so a single
//! `.plate` file governs visual structure across all 7 compiled palettes. Any unmapped raw RGB
//! formats as `!#rrggbb` and is reported as an error.
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use core::fmt::Write as _;

use collet_term::{SemanticTokens, SgrStyle, TermColor, format_hex};
use collet_tui::{CellGrid, CellWidth};

fn unmapped_color(color: TermColor) -> String {
    match color {
        TermColor::Rgb(rgb) => format!("!{}", format_hex(rgb)),
        TermColor::Ansi256(idx) => format!("!a256:{idx}"),
        TermColor::Ansi16(idx) => format!("!a16:{idx}"),
        TermColor::Default => "default".to_string(),
    }
}

/// Resolve a foreground [`TermColor`] to its canonical semantic role name under `tokens`.
pub fn resolve_fg_role(color: TermColor, tokens: &SemanticTokens) -> Result<&'static str, String> {
    if color == TermColor::Default {
        return Ok("default");
    }
    let table: [(TermColor, &'static str); 23] = [
        (tokens.inks.ink, "ink"),
        (tokens.inks.secondary, "secondary"),
        (tokens.inks.muted, "muted"),
        (tokens.inks.faint, "faint"),
        (tokens.inks.border, "border"),
        (tokens.accents.focus, "focus"),
        (tokens.accents.ok, "ok"),
        (tokens.accents.info, "info"),
        (tokens.accents.warn, "warn"),
        (tokens.accents.danger, "danger"),
        (tokens.modes.on_focus, "on_focus"),
        (tokens.modes.on_danger, "on_danger"),
        (tokens.modes.insert, "mode_insert"),
        (tokens.modes.visual, "mode_visual"),
        (tokens.modes.pending, "mode_pending"),
        (tokens.syntax.keyword, "syn_keyword"),
        (tokens.syntax.string, "syn_string"),
        (tokens.syntax.type_name, "syn_type"),
        (tokens.syntax.function, "syn_func"),
        (tokens.syntax.constant, "syn_const"),
        (tokens.syntax.comment, "syn_comment"),
        (tokens.syntax.operator, "syn_op"),
        (tokens.planes.ground, "ground"),
    ];
    for (tok, name) in table {
        if color == tok {
            return Ok(name);
        }
    }
    Err(unmapped_color(color))
}

/// Resolve a background [`TermColor`] to its canonical semantic role name under `tokens`.
pub fn resolve_bg_role(color: TermColor, tokens: &SemanticTokens) -> Result<&'static str, String> {
    if color == TermColor::Default {
        return Ok("default");
    }
    let table: [(TermColor, &'static str); 20] = [
        (tokens.planes.ground, "ground"),
        (tokens.planes.surface, "surface"),
        (tokens.planes.raised, "raised"),
        (tokens.planes.cursorline, "cursorline"),
        (tokens.planes.selection, "selection"),
        (tokens.planes.pair, "pair"),
        (tokens.planes.flash, "flash"),
        (tokens.planes.diff_add_bg, "diff_add_bg"),
        (tokens.planes.diff_del_bg, "diff_del_bg"),
        (tokens.planes.diff_add_word_bg, "diff_add_word_bg"),
        (tokens.planes.diff_del_word_bg, "diff_del_word_bg"),
        (tokens.planes.hunk_bg, "hunk_bg"),
        (tokens.accents.focus, "focus"),
        (tokens.accents.danger, "danger"),
        (tokens.accents.ok, "ok"),
        (tokens.accents.info, "info"),
        (tokens.accents.warn, "warn"),
        (tokens.modes.insert, "mode_insert"),
        (tokens.modes.visual, "mode_visual"),
        (tokens.modes.pending, "mode_pending"),
    ];
    for (tok, name) in table {
        if color == tok {
            return Ok(name);
        }
    }
    Err(unmapped_color(color))
}

fn format_mods(style: SgrStyle) -> String {
    let mut mods = String::new();
    if style.bold {
        mods.push_str("+b");
    }
    if style.dim {
        mods.push_str("+d");
    }
    if style.italic {
        mods.push_str("+i");
    }
    if style.underline {
        mods.push_str("+u");
    }
    if style.reverse {
        mods.push_str("+r");
    }
    mods
}

fn format_cell_token_key(
    is_blank: bool,
    style: SgrStyle,
    tokens: &SemanticTokens,
    unmapped: &mut Vec<String>,
    row: u16,
    col: u16,
) -> String {
    let fg = if is_blank {
        "-".to_string()
    } else {
        match resolve_fg_role(style.fg, tokens) {
            Ok(name) => name.to_string(),
            Err(raw) => {
                unmapped.push(format!("({row},{col}) fg={raw}"));
                raw
            }
        }
    };
    let bg = match resolve_bg_role(style.bg, tokens) {
        Ok(name) => name.to_string(),
        Err(raw) => {
            unmapped.push(format!("({row},{col}) bg={raw}"));
            raw
        }
    };
    let mods = if is_blank && !style.reverse && !style.underline {
        String::new()
    } else {
        format_mods(style)
    };
    format!("{fg}/{bg}{mods}")
}

fn serialize_row_runs(
    grid: &CellGrid,
    row: u16,
    tokens: &SemanticTokens,
    unmapped: &mut Vec<String>,
) -> String {
    let mut runs: Vec<(usize, String)> = Vec::new();
    let mut col: u16 = 0;
    while col < grid.cols() {
        let Some(cell) = grid.get(col, row) else {
            break;
        };
        let is_blank = cell.width == CellWidth::Narrow && grid.cell_str(cell) == " ";
        let key = format_cell_token_key(is_blank, cell.style, tokens, unmapped, row, col);
        if let Some(last) = runs.last_mut()
            && last.1 == key
        {
            last.0 = last.0.saturating_add(1);
        } else {
            runs.push((1, key));
        }
        col = col.saturating_add(1);
    }
    let mut out = format!("{row:02}:");
    for (len, key) in runs {
        let _ = write!(out, " {len}:{key}");
    }
    out
}

/// Serialize `grid` into the canonical two-block `.plate` golden format.
///
/// Returns `Err(unmapped_coords)` if any cell contains a raw color absent from `tokens`.
pub fn serialize_plate(
    plate_id: &str,
    grid: &CellGrid,
    tokens: &SemanticTokens,
) -> Result<String, Vec<String>> {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# plate: {plate_id} · size: {}x{} · palette: {}",
        grid.cols(),
        grid.rows(),
        tokens.id.canonical_name()
    );
    let mut row: u16 = 0;
    while row < grid.rows() {
        out.push('|');
        let mut col: u16 = 0;
        while col < grid.cols() {
            let Some(cell) = grid.get(col, row) else {
                break;
            };
            if cell.width != CellWidth::WideContinuation {
                out.push_str(grid.cell_str(cell));
            }
            col = col.saturating_add(1);
        }
        out.push_str("|\n");
        row = row.saturating_add(1);
    }
    out.push('\n');

    let mut unmapped = Vec::new();
    let mut srow: u16 = 0;
    while srow < grid.rows() {
        out.push_str(&serialize_row_runs(grid, srow, tokens, &mut unmapped));
        out.push('\n');
        srow = srow.saturating_add(1);
    }

    if unmapped.is_empty() {
        Ok(out)
    } else {
        Err(unmapped)
    }
}

/// Compare two `.plate` snapshots, returning a surgical `(row, col)` mismatch report if they differ.
#[must_use]
pub fn diff_plates(expected: &str, actual: &str) -> Option<String> {
    if expected == actual {
        return None;
    }
    let exp_lines: Vec<&str> = expected.lines().collect();
    let act_lines: Vec<&str> = actual.lines().collect();
    let max_len = exp_lines.len().max(act_lines.len());
    let mut report = String::new();
    let mut shown: usize = 0;
    for idx in 0..max_len {
        let e = exp_lines.get(idx).copied().unwrap_or("<EOF>");
        let a = act_lines.get(idx).copied().unwrap_or("<EOF>");
        if e != a {
            let col = e
                .chars()
                .zip(a.chars())
                .position(|(ce, ca)| ce != ca)
                .unwrap_or_else(|| e.chars().count().min(a.chars().count()));
            let _ = writeln!(report, "line {} (col {}):", idx.saturating_add(1), col);
            let _ = writeln!(report, "  expected: {e}");
            let _ = writeln!(report, "  actual:   {a}");
            shown = shown.saturating_add(1);
            if shown >= 8 {
                let _ = writeln!(report, "... (further diffs truncated)");
                break;
            }
        }
    }
    Some(report)
}
