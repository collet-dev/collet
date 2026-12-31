//! Universal multi-palette / multi-width `FrameAuditor` enforcing all 6 RFC-0006 §6.2
//! invariants (`INV-GRID`, `INV-KEYCAP`, `INV-ALIGN`, `INV-CONTRAST`, `INV-ACCENT`, `INV-NO-COLOR`).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use core::ops::Range;

use collet_term::{
    ColorTier, MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, PaletteId, SemanticTokens,
    TermColor, is_forbidden_control, wcag_contrast_x100,
};
use collet_tui::{
    CellGrid, CellWidth, ColSpan, ColumnAlign, CursorPlacement, SurfaceMode, ViewportGeom,
    diff_frames,
};

use crate::plate::{resolve_bg_role, resolve_fg_role};

/// Canonical 8 responsive terminal widths swept by [`audit_plate_matrix`].
pub const AUDIT_WIDTHS: [u16; 8] = [48, 60, 80, 100, 104, 120, 140, 180];

/// Declared hanko/kiln stamp span allowed to paint `bg == accents.focus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HankoSpan {
    pub row: u16,
    pub start_col: u16,
    pub len: u16,
}

impl HankoSpan {
    /// Whether `(col, row)` falls inside this declared hanko span.
    #[must_use]
    pub const fn contains(self, col: u16, row: u16) -> bool {
        row == self.row && col >= self.start_col && col < self.start_col.saturating_add(self.len)
    }
}

/// Declared table region checked by `INV-ALIGN`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlignedTableRegion {
    pub header_row: u16,
    pub data_rows: Range<u16>,
    pub spans: Vec<ColSpan>,
    pub aligns: Vec<ColumnAlign>,
    pub gutter: u16,
}

/// Structural metadata returned alongside a rendered [`CellGrid`] for frame auditing.
#[derive(Debug, Clone, Default)]
pub struct PlateMeta {
    pub cursor: Option<CursorPlacement>,
    pub keycap_rows: Vec<u16>,
    pub table_regions: Vec<AlignedTableRegion>,
    pub hanko_spans: Vec<HankoSpan>,
}

/// Single invariant violation reported by [`audit_frame`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditViolation {
    pub invariant: &'static str,
    pub palette: &'static str,
    pub cols: u16,
    pub row: u16,
    pub col: u16,
    pub detail: String,
}

fn is_decorative_glyph(s: &str) -> bool {
    matches!(
        s,
        "─" | "━"
            | "│"
            | "┃"
            | "╭"
            | "╮"
            | "╰"
            | "╯"
            | "├"
            | "┤"
            | "┬"
            | "┴"
            | "┼"
            | "└"
            | "┆"
            | "·"
            | "░"
            | "█"
            | "▉"
            | "▊"
            | "▋"
            | "▌"
            | "▍"
            | "▎"
            | "▏"
            | "▁"
            | "▂"
            | "▃"
            | "▄"
            | "▅"
            | "▆"
            | "▇"
    )
}

fn push_violation(
    out: &mut Vec<AuditViolation>,
    inv: &'static str,
    tokens: &SemanticTokens,
    grid: &CellGrid,
    row: u16,
    col: u16,
    detail: String,
) {
    out.push(AuditViolation {
        invariant: inv,
        palette: tokens.id.canonical_name(),
        cols: grid.cols(),
        row,
        col,
        detail,
    });
}

fn check_inv_grid(
    grid: &CellGrid,
    tokens: &SemanticTokens,
    tier: ColorTier,
    meta: &PlateMeta,
    out: &mut Vec<AuditViolation>,
) {
    if !grid.is_well_formed() {
        push_violation(
            out,
            "INV-GRID",
            tokens,
            grid,
            0,
            0,
            "grid failed wide-character continuation invariant".to_string(),
        );
    }
    if let Some(cur) = meta.cursor
        && cur.visible
        && (cur.col >= grid.cols() || cur.row >= grid.rows())
    {
        push_violation(
            out,
            "INV-GRID",
            tokens,
            grid,
            cur.row,
            cur.col,
            format!("cursor ({},{}) out of bounds", cur.col, cur.row),
        );
    }
    for row in 0..grid.rows() {
        for col in 0..grid.cols() {
            let Some(cell) = grid.get(col, row) else {
                continue;
            };
            let s = grid.cell_str(cell);
            if s.chars().any(|c| is_forbidden_control(c) || c == '\t') {
                push_violation(
                    out,
                    "INV-GRID",
                    tokens,
                    grid,
                    row,
                    col,
                    format!("forbidden control glyph in cell: {s:?}"),
                );
            }
            if tier == ColorTier::TrueColor {
                if s != " "
                    && cell.width != CellWidth::WideContinuation
                    && let Err(raw) = resolve_fg_role(cell.style.fg, tokens)
                {
                    push_violation(
                        out,
                        "INV-GRID",
                        tokens,
                        grid,
                        row,
                        col,
                        format!("unmapped fg color {raw}"),
                    );
                }
                if let Err(raw) = resolve_bg_role(cell.style.bg, tokens) {
                    push_violation(
                        out,
                        "INV-GRID",
                        tokens,
                        grid,
                        row,
                        col,
                        format!("unmapped bg color {raw}"),
                    );
                }
            }
        }
    }
}

fn check_inv_keycap(
    grid: &CellGrid,
    tokens: &SemanticTokens,
    meta: &PlateMeta,
    out: &mut Vec<AuditViolation>,
) {
    if tokens.id == PaletteId::AnsiInherited {
        return;
    }
    for &row in &meta.keycap_rows {
        let mut col: u16 = 0;
        while col < grid.cols() {
            let Some(cell) = grid.get(col, row) else {
                break;
            };
            if cell.style.bg != tokens.planes.raised {
                col = col.saturating_add(1);
                continue;
            }
            let start = col;
            let mut chip = String::new();
            while col < grid.cols() {
                let Some(c) = grid.get(col, row) else {
                    break;
                };
                if c.style.bg != tokens.planes.raised {
                    break;
                }
                if c.width != CellWidth::WideContinuation {
                    chip.push_str(grid.cell_str(c));
                }
                col = col.saturating_add(1);
            }
            let framed = chip.starts_with(' ') && chip.ends_with(' ') && !chip.trim().is_empty();
            if !framed {
                push_violation(
                    out,
                    "INV-KEYCAP",
                    tokens,
                    grid,
                    row,
                    start,
                    format!("malformed keycap chip {chip:?}"),
                );
            }
            let has_label = grid.get(col, row).is_some_and(|c| grid.cell_str(c) == " ")
                && grid
                    .get(col.saturating_add(1), row)
                    .is_some_and(|c| !grid.cell_str(c).trim().is_empty());
            if !has_label {
                push_violation(
                    out,
                    "INV-KEYCAP",
                    tokens,
                    grid,
                    row,
                    start,
                    format!("keycap chip {chip:?} missing non-empty label"),
                );
            }
        }
    }
}

fn check_inv_align(
    grid: &CellGrid,
    tokens: &SemanticTokens,
    meta: &PlateMeta,
    out: &mut Vec<AuditViolation>,
) {
    for region in &meta.table_regions {
        if region.gutter < 2 {
            push_violation(
                out,
                "INV-ALIGN",
                tokens,
                grid,
                region.header_row,
                0,
                format!("table gutter {} < 2", region.gutter),
            );
        }
        let mut rows: Vec<u16> = vec![region.header_row];
        for r in region.data_rows.clone() {
            rows.push(r);
        }
        for row in rows {
            check_table_row(grid, tokens, region, row, out);
        }
    }
}

fn check_table_row(
    grid: &CellGrid,
    tokens: &SemanticTokens,
    region: &AlignedTableRegion,
    row: u16,
    out: &mut Vec<AuditViolation>,
) {
    for (idx, (&span, &align)) in region.spans.iter().zip(region.aligns.iter()).enumerate() {
        if span.len == 0 {
            continue;
        }
        if align == ColumnAlign::Right {
            let mut has_text = false;
            let mut last_non_blank: Option<u16> = None;
            for c in span.start..span.end() {
                if let Some(cell) = grid.get(c, row)
                    && grid.cell_str(cell) != " "
                {
                    has_text = true;
                    last_non_blank = Some(c);
                }
            }
            let expected_right = span.end().saturating_sub(1);
            if has_text && last_non_blank != Some(expected_right) {
                push_violation(
                    out,
                    "INV-ALIGN",
                    tokens,
                    grid,
                    row,
                    span.start,
                    format!(
                        "right-aligned col {idx} ends at {last_non_blank:?}, expected {expected_right}"
                    ),
                );
            }
        }
        if let Some(&next_span) = region.spans.get(idx.saturating_add(1)) {
            for gcol in span.end()..next_span.start {
                if let Some(cell) = grid.get(gcol, row)
                    && grid.cell_str(cell) != " "
                {
                    push_violation(
                        out,
                        "INV-ALIGN",
                        tokens,
                        grid,
                        row,
                        gcol,
                        format!("non-blank gutter glyph {:?}", grid.cell_str(cell)),
                    );
                }
            }
        }
    }
}

fn check_inv_contrast(
    grid: &CellGrid,
    tokens: &SemanticTokens,
    tier: ColorTier,
    out: &mut Vec<AuditViolation>,
) {
    if tier != ColorTier::TrueColor || tokens.id == PaletteId::AnsiInherited {
        return;
    }
    let TermColor::Rgb(default_bg) = tokens.planes.ground else {
        return;
    };
    let TermColor::Rgb(default_fg) = tokens.inks.ink else {
        return;
    };
    for row in 0..grid.rows() {
        for col in 0..grid.cols() {
            let Some(cell) = grid.get(col, row) else {
                continue;
            };
            if cell.width == CellWidth::WideContinuation || cell.style.dim {
                continue;
            }
            let s = grid.cell_str(cell);
            if s.trim().is_empty() || is_decorative_glyph(s) {
                continue;
            }
            let fg = cell.style.fg.as_rgb().unwrap_or(default_fg);
            let bg = cell.style.bg.as_rgb().unwrap_or(default_bg);
            let min_req =
                if cell.style.fg == tokens.inks.muted || cell.style.fg == tokens.syntax.comment {
                    MIN_MUTED_CONTRAST_X100
                } else {
                    MIN_WCAG_CONTRAST_X100
                };
            let ratio = wcag_contrast_x100(fg, bg);
            if ratio < min_req {
                push_violation(
                    out,
                    "INV-CONTRAST",
                    tokens,
                    grid,
                    row,
                    col,
                    format!("glyph {s:?} contrast {ratio} < {min_req}"),
                );
            }
        }
    }
}

fn check_inv_accent(
    grid: &CellGrid,
    tokens: &SemanticTokens,
    meta: &PlateMeta,
    out: &mut Vec<AuditViolation>,
) {
    if tokens.syntax.type_name == tokens.accents.focus {
        push_violation(
            out,
            "INV-ACCENT",
            tokens,
            grid,
            0,
            0,
            "syntax.type_name aliases accents.focus".to_string(),
        );
    }
    if tokens.id == PaletteId::AnsiInherited {
        return;
    }
    for row in 0..grid.rows() {
        for col in 0..grid.cols() {
            let Some(cell) = grid.get(col, row) else {
                continue;
            };
            if cell.style.bg == tokens.accents.focus
                && !meta.hanko_spans.iter().any(|h| h.contains(col, row))
            {
                push_violation(
                    out,
                    "INV-ACCENT",
                    tokens,
                    grid,
                    row,
                    col,
                    "accents.focus background painted outside declared HankoSpan".to_string(),
                );
            }
        }
    }
}

fn contains_ansi_color_sgr(ansi: &str) -> bool {
    let mut rest = ansi;
    while let Some(idx) = rest.find("\x1b[") {
        let after = rest.get(idx.saturating_add(2)..).unwrap_or("");
        let Some(end) = after.find('m') else {
            break;
        };
        let params = after.get(..end).unwrap_or("");
        if params.chars().all(|c| c.is_ascii_digit() || c == ';') {
            for tok in params.split(';') {
                if let Ok(code) = tok.parse::<u16>()
                    && (code == 38
                        || code == 48
                        || (30..=37).contains(&code)
                        || (40..=47).contains(&code)
                        || (90..=107).contains(&code))
                {
                    return true;
                }
            }
        }
        rest = after.get(end.saturating_add(1)..).unwrap_or("");
    }
    false
}

fn check_inv_no_color(
    grid: &CellGrid,
    tokens: &SemanticTokens,
    tier: ColorTier,
    meta: &PlateMeta,
    out: &mut Vec<AuditViolation>,
) {
    if tier != ColorTier::NoColor {
        return;
    }
    let mut bytes = Vec::new();
    let cursor = meta.cursor.unwrap_or(CursorPlacement::HIDDEN);
    diff_frames(
        None,
        grid,
        SurfaceMode::AltScreen,
        ColorTier::NoColor,
        cursor,
        &mut bytes,
    );
    let rendered = String::from_utf8_lossy(&bytes);
    if contains_ansi_color_sgr(&rendered) {
        push_violation(
            out,
            "INV-NO-COLOR",
            tokens,
            grid,
            0,
            0,
            "ColorTier::NoColor emitted ANSI color SGR parameters".to_string(),
        );
    }
}

/// Audit a single rendered frame against all 6 RFC-0006 §6.2 invariants.
#[must_use]
pub fn audit_frame(
    grid: &CellGrid,
    tokens: &SemanticTokens,
    tier: ColorTier,
    meta: &PlateMeta,
) -> Vec<AuditViolation> {
    let mut violations = Vec::new();
    check_inv_grid(grid, tokens, tier, meta, &mut violations);
    check_inv_keycap(grid, tokens, meta, &mut violations);
    check_inv_align(grid, tokens, meta, &mut violations);
    check_inv_contrast(grid, tokens, tier, &mut violations);
    check_inv_accent(grid, tokens, meta, &mut violations);
    check_inv_no_color(grid, tokens, tier, meta, &mut violations);
    violations
}

/// Sweep `render_fn` across all 7 [`PaletteId::ALL`] palettes (TrueColor) plus `ColorTier::NoColor`
/// at every width in [`AUDIT_WIDTHS`] (`64` rendered frames per plate).
#[must_use]
pub fn audit_plate_matrix<F>(rows: u16, render_fn: F) -> Vec<AuditViolation>
where
    F: Fn(ViewportGeom, &SemanticTokens, ColorTier) -> (CellGrid, PlateMeta),
{
    let mut all = Vec::new();
    for &cols in &AUDIT_WIDTHS {
        let geom = ViewportGeom { cols, rows };
        for id in PaletteId::ALL {
            let tokens = SemanticTokens::for_palette(id);
            let tier = if id == PaletteId::AnsiInherited {
                ColorTier::Ansi16
            } else {
                ColorTier::TrueColor
            };
            let (grid, meta) = render_fn(geom, &tokens, tier);
            all.extend(audit_frame(&grid, &tokens, tier, &meta));
        }
        let nc_tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let (nc_grid, nc_meta) = render_fn(geom, &nc_tokens, ColorTier::NoColor);
        all.extend(audit_frame(
            &nc_grid,
            &nc_tokens,
            ColorTier::NoColor,
            &nc_meta,
        ));
    }
    all
}

/// Verify two semantic states differ by raw character grid alone (without colors/fills).
#[must_use]
pub fn grids_text_differ(a: &CellGrid, b: &CellGrid) -> bool {
    if a.cols() != b.cols() || a.rows() != b.rows() {
        return true;
    }
    for row in 0..a.rows() {
        for col in 0..a.cols() {
            let sa = a.get(col, row).map_or("", |c| a.cell_str(c));
            let sb = b.get(col, row).map_or("", |c| b.cell_str(c));
            if sa != sb {
                return true;
            }
        }
    }
    false
}
