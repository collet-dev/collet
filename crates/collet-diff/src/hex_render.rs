//! Study `S3a` (`seam --hex`) columnar `CellGrid` renderer: byte-column ruler, `0x00` dimming,
//! folded zero-run bands, search highlights, annotations, and live cursor byte-decode dock
//! (RFC-0006 §3.2, Issue #34).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use core::fmt::Write as _;

use collet_term::{MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle};
use collet_tui::{CellGrid, cut};

use crate::hex::{
    HEX_BYTES_PER_ROW, HexDisplayRow, HexDocument, hex_byte_style, hex_row_match_mask,
    hex_row_offset,
};
use crate::reducer::SeamState;
use crate::render_panes::{PaintCtx, fill_span};
use crate::syntax_contrast::clamp_fg_for_bg;

/// Number of bottom rows reserved for the live cursor byte-decode dock when viewport permits.
pub(crate) const fn hex_decode_dock_rows(total_rows: u16) -> u16 {
    if total_rows >= 10 { 3 } else { 0 }
}

/// Number of top rows reserved inside the hex body for the byte-column ruler + hairline.
pub(crate) const fn hex_ruler_rows(total_rows: u16) -> u16 {
    if total_rows >= 6 { 2 } else { 0 }
}

/// Format an integer with ASCII comma thousands separators (`1148928` -> `"1,148,928"`).
#[must_use]
pub(crate) fn format_usize_commas(n: usize) -> String {
    let raw = n.to_string();
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len().saturating_add(raw.len() / 3));
    for (idx, &b) in bytes.iter().enumerate() {
        let rem = bytes.len().saturating_sub(idx);
        if idx > 0 && rem.is_multiple_of(3) {
            out.push(',');
        }
        out.push(char::from(b));
    }
    out
}

/// Detect a concise binary format tag for the masthead (e.g. `"ELF64"`).
pub(crate) fn hex_format_tag(bytes: &[u8]) -> Option<&'static str> {
    let magic = bytes.get(0..4)?;
    if magic == b"\x7fELF" {
        return match bytes.get(4).copied() {
            Some(2) => Some("ELF64"),
            Some(1) => Some("ELF32"),
            _ => Some("ELF"),
        };
    }
    if magic == b"\x89PNG" {
        return Some("PNG");
    }
    if magic == b"PK\x03\x04" {
        return Some("ZIP");
    }
    if magic == b"\x00asm" {
        return Some("WASM");
    }
    None
}

/// Paint the complete `S3a` hex workspace between row `1` and `rows - 1`.
pub(crate) fn paint_hex_view(
    state: &SeamState,
    doc: &HexDocument,
    cols: u16,
    rows: u16,
    ctx: PaintCtx<'_>,
    grid: &mut CellGrid,
) {
    let ruler_h = hex_ruler_rows(rows);
    let dock_h = hex_decode_dock_rows(rows);
    let footer_y = rows.saturating_sub(1);
    let dock_top = footer_y.saturating_sub(dock_h);
    let data_top = 1u16.saturating_add(ruler_h);

    if ruler_h >= 2 {
        paint_hex_ruler(cols, ctx.tokens, grid);
    }

    let visible_rows = doc.visible_row_count();
    let body_h = dock_top.saturating_sub(data_top);
    let max_scroll = u32::try_from(visible_rows).unwrap_or(0).saturating_sub(1);
    let cursor_row = state.nav.scroll_top.min(max_scroll);

    for off in 0..body_h {
        let vis_row = cursor_row.saturating_add(u32::from(off));
        let screen_y = data_top.saturating_add(off);
        let Some(entry) = doc.display_row(vis_row as usize) else {
            break;
        };
        let is_selected = vis_row == cursor_row;
        let row_ctx = PaintCtx {
            v_row: vis_row,
            ..ctx
        };
        paint_hex_display_row(grid, screen_y, doc, entry, is_selected, row_ctx);
    }

    if dock_h >= 3 {
        paint_decode_dock(
            state,
            doc,
            cursor_row as usize,
            cols,
            dock_top,
            ctx.tokens,
            grid,
        );
    }
}

fn paint_hex_ruler(cols: u16, tokens: &SemanticTokens, grid: &mut CellGrid) {
    let surf = tokens.planes.surface;
    let hdr_fg = clamp_fg_for_bg(tokens.inks.muted, surf, tokens, MIN_MUTED_CONTRAST_X100);
    let hdr_st = SgrStyle::fg(hdr_fg).with_bg(surf).with_bold();
    let div_st = SgrStyle::fg(tokens.inks.border).with_bg(surf);

    grid.fill_row(1, SgrStyle::PLAIN.with_bg(surf));
    grid.put_str(2, 1, cols.saturating_sub(2), "OFFSET", hdr_st);
    if cols > 11 {
        grid.set(11, 1, "│", div_st);
        let hex_hdr = "00 01 02 03 04 05 06 07  08 09 0a 0b 0c 0d 0e 0f";
        grid.put_str(13, 1, cols.saturating_sub(13), hex_hdr, hdr_st);
    }
    if cols > 66 {
        grid.set(63, 1, "│", div_st);
        grid.put_str(65, 1, cols.saturating_sub(65), "0123456789abcdef", hdr_st);
    }
    if cols >= 96 {
        grid.set(84, 1, "│", div_st);
        grid.put_str(86, 1, cols.saturating_sub(86), "ANNOTATION", hdr_st);
    }

    let rule_st = SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.ground);
    for c in 0..cols {
        grid.set(c, 2, "─", rule_st);
    }
}

fn paint_hex_display_row(
    grid: &mut CellGrid,
    row_y: u16,
    doc: &HexDocument,
    entry: HexDisplayRow,
    is_selected: bool,
    ctx: PaintCtx<'_>,
) {
    match entry {
        HexDisplayRow::ZeroRun {
            start_offset,
            end_offset,
            byte_len,
        } => paint_zero_run_band(
            grid,
            row_y,
            (start_offset, end_offset, byte_len),
            is_selected,
            ctx,
        ),
        HexDisplayRow::Data { raw_row } => {
            paint_hex_data_row(grid, row_y, doc, raw_row, is_selected, ctx);
        }
    }
}

fn paint_zero_run_band(
    grid: &mut CellGrid,
    row_y: u16,
    span: (usize, usize, usize),
    is_selected: bool,
    ctx: PaintCtx<'_>,
) {
    let (start_offset, end_offset, byte_len) = span;
    let bg = if is_selected {
        ctx.tokens.planes.selection
    } else {
        ctx.tokens.planes.surface
    };
    fill_span(
        grid,
        ctx.base_col,
        row_y,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    if is_selected {
        grid.set(
            ctx.base_col,
            row_y,
            "▌",
            SgrStyle::fg(ctx.tokens.accents.focus).with_bg(bg),
        );
    }
    let text_fg = if is_selected {
        ctx.tokens.inks.ink
    } else {
        clamp_fg_for_bg(
            ctx.tokens.inks.muted,
            bg,
            ctx.tokens,
            MIN_MUTED_CONTRAST_X100,
        )
    };
    let label = format!(
        "···  {} zero bytes collapsed (0x{start_offset:08x} .. 0x{end_offset:08x})  ·  z to unfold  ···",
        format_usize_commas(byte_len)
    );
    let x = if ctx.pane_cols >= 84 {
        ctx.base_col.saturating_add(13)
    } else {
        ctx.base_col.saturating_add(2)
    };
    let avail = ctx.base_col.saturating_add(ctx.pane_cols).saturating_sub(x);
    let fitted = cut::fit_back(usize::from(avail), &label);
    grid.put_str(x, row_y, avail, &fitted, SgrStyle::fg(text_fg).with_bg(bg));
}

fn paint_hex_data_row(
    grid: &mut CellGrid,
    row_y: u16,
    doc: &HexDocument,
    raw_row: usize,
    is_selected: bool,
    ctx: PaintCtx<'_>,
) {
    let bg = if is_selected {
        ctx.tokens.planes.selection
    } else {
        ctx.tokens.planes.ground
    };
    fill_span(
        grid,
        ctx.base_col,
        row_y,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    if is_selected {
        grid.set(
            ctx.base_col,
            row_y,
            "▌",
            SgrStyle::fg(ctx.tokens.accents.focus).with_bg(bg),
        );
    }

    let slice = doc.row_slice(raw_row);
    let offset = hex_row_offset(raw_row);
    let limit = ctx.base_col.saturating_add(ctx.pane_cols);
    let div_st = SgrStyle::fg(ctx.tokens.inks.border).with_bg(bg);

    let off_raw_fg = if is_selected {
        ctx.tokens.accents.focus
    } else {
        ctx.tokens.inks.muted
    };
    let off_min = if is_selected {
        MIN_WCAG_CONTRAST_X100
    } else {
        MIN_MUTED_CONTRAST_X100
    };
    let off_fg = clamp_fg_for_bg(off_raw_fg, bg, ctx.tokens, off_min);
    let mut off_st = SgrStyle::fg(off_fg).with_bg(bg);
    if is_selected {
        off_st = off_st.with_bold();
    }
    let off_str = format!("{offset:08x}");
    grid.put_str(
        ctx.base_col.saturating_add(2),
        row_y,
        limit.saturating_sub(ctx.base_col.saturating_add(2)),
        &off_str,
        off_st,
    );

    if ctx.pane_cols <= 11 {
        return;
    }
    grid.set(ctx.base_col.saturating_add(11), row_y, "│", div_st);

    let match_mask = hex_row_match_mask(doc, raw_row, ctx.search_query);
    let is_active_hit = ctx.active_hit_row == Some(ctx.v_row);
    paint_hex_bytes_and_ascii(grid, row_y, slice, bg, match_mask, is_active_hit, ctx);

    if ctx.pane_cols >= 96 {
        grid.set(ctx.base_col.saturating_add(84), row_y, "│", div_st);
        let note = annotate_hex_row(offset, slice);
        let note_fg = if is_selected {
            ctx.tokens.inks.ink
        } else {
            clamp_fg_for_bg(
                ctx.tokens.inks.muted,
                bg,
                ctx.tokens,
                MIN_MUTED_CONTRAST_X100,
            )
        };
        let ax = ctx.base_col.saturating_add(86);
        let avail = limit.saturating_sub(ax);
        let fitted = cut::fit_back(usize::from(avail), note);
        grid.put_str(ax, row_y, avail, &fitted, SgrStyle::fg(note_fg).with_bg(bg));
    }
}

fn byte_cell_style(
    b: u8,
    matched: bool,
    is_active_hit: bool,
    bg: collet_term::TermColor,
    tokens: &SemanticTokens,
) -> SgrStyle {
    if matched {
        let hi_bg = if is_active_hit {
            tokens.planes.flash
        } else {
            tokens.planes.pair
        };
        let st = SgrStyle::fg(tokens.inks.ink).with_bg(hi_bg);
        return if is_active_hit { st.with_bold() } else { st };
    }
    let mut st = hex_byte_style(b, tokens, bg);
    if !st.dim {
        st.fg = clamp_fg_for_bg(st.fg, bg, tokens, MIN_WCAG_CONTRAST_X100);
    }
    st
}

fn paint_hex_bytes_and_ascii(
    grid: &mut CellGrid,
    row_y: u16,
    slice: &[u8],
    bg: collet_term::TermColor,
    match_mask: u16,
    is_active_hit: bool,
    ctx: PaintCtx<'_>,
) {
    let limit = ctx.base_col.saturating_add(ctx.pane_cols);
    let hex_limit = if ctx.pane_cols > 66 {
        ctx.base_col.saturating_add(63)
    } else {
        limit
    };
    let mut x = ctx.base_col.saturating_add(13);
    for i in 0..HEX_BYTES_PER_ROW {
        if i == 8 {
            x = x.saturating_add(1);
        }
        if x.saturating_add(2) > hex_limit {
            break;
        }
        if let Some(&b) = slice.get(i) {
            let matched = (match_mask & (1u16 << i)) != 0;
            let st = byte_cell_style(b, matched, is_active_hit, bg, ctx.tokens);
            let txt = format!("{b:02x}");
            grid.put_str(x, row_y, 2, &txt, st);
        }
        x = x.saturating_add(3);
    }

    if ctx.pane_cols <= 66 {
        return;
    }
    let div_st = SgrStyle::fg(ctx.tokens.inks.border).with_bg(bg);
    grid.set(ctx.base_col.saturating_add(63), row_y, "│", div_st);
    for (i, &b) in slice.iter().enumerate() {
        let ax = ctx
            .base_col
            .saturating_add(65)
            .saturating_add(u16::try_from(i).unwrap_or(0));
        if ax >= limit {
            break;
        }
        let matched = (match_mask & (1u16 << i)) != 0;
        let st = byte_cell_style(b, matched, is_active_hit, bg, ctx.tokens);
        let ch = if (0x20..=0x7E).contains(&b) {
            b as char
        } else {
            '·'
        };
        let mut buf = [0u8; 4];
        grid.set(ax, row_y, ch.encode_utf8(&mut buf), st);
    }
}

fn annotate_hex_row(offset: usize, slice: &[u8]) -> &'static str {
    if offset == 0 && slice.get(0..4) == Some(b"\x7fELF") {
        return match slice.get(4).copied() {
            Some(2) => "ELF64 LE magic",
            Some(1) => "ELF32 magic",
            _ => "ELF magic",
        };
    }
    if offset == 0x10 && slice.get(2..4) == Some(&[0x3e, 0x00]) {
        return "ET_DYN · EM_X86_64";
    }
    if slice.iter().all(|&b| b == 0) {
        return "zero padding";
    }
    if slice.get(0..4) == Some(&[0xff, 0xff, 0xff, 0xff]) {
        return "0xff sentinel";
    }
    let printable = slice
        .iter()
        .filter(|&&b| (0x20..=0x7E).contains(&b))
        .count();
    if printable >= 8 {
        return "ASCII string";
    }
    if printable >= 4 {
        return "mixed payload";
    }
    "binary data"
}

fn paint_decode_dock(
    state: &SeamState,
    doc: &HexDocument,
    cursor_row: usize,
    cols: u16,
    dock_top: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let surf = tokens.planes.surface;
    for off in 0..3u16 {
        grid.fill_row(dock_top.saturating_add(off), SgrStyle::PLAIN.with_bg(surf));
    }
    let rule_st = SgrStyle::fg(tokens.inks.border).with_bg(surf);
    for c in 0..cols {
        grid.set(c, dock_top, "─", rule_st);
    }

    let dec = doc.decode_at(cursor_row);
    let r1 = dock_top.saturating_add(1);
    let r2 = dock_top.saturating_add(2);

    let title_fg = clamp_fg_for_bg(tokens.accents.focus, surf, tokens, MIN_WCAG_CONTRAST_X100);
    let title = format!("DECODE @ 0x{:08x}", dec.offset);
    let title_w = grid.put_str(
        2,
        r1,
        cols.saturating_sub(2),
        &title,
        SgrStyle::fg(title_fg).with_bg(surf).with_bold(),
    );

    let mut details = String::new();
    if let Some(u8v) = dec.u8_val {
        let i8v = dec.i8_val.unwrap_or(0);
        let _ = write!(details, "u8: {u8v} (0x{u8v:02x})  i8: {i8v}");
    }
    if let Some(u16v) = dec.u16_le {
        let _ = write!(details, "  u16le: 0x{u16v:04x}");
    }
    if let Some(u32v) = dec.u32_le {
        let _ = write!(details, "  u32le: 0x{u32v:08x}");
    }
    if !dec.ascii_preview.is_empty() {
        let _ = write!(details, "  ASCII: \"{}\"", dec.ascii_preview);
    }
    if !state.search.query.is_empty() {
        let _ = write!(
            details,
            "  match: /{}",
            collet_term::sanitize(&state.search.query)
        );
    }

    let det_x = 2u16.saturating_add(title_w).saturating_add(3);
    if det_x < cols {
        let avail = cols.saturating_sub(det_x).saturating_sub(1);
        let fitted = cut::fit_back(usize::from(avail), &details);
        let sec_fg = clamp_fg_for_bg(tokens.inks.secondary, surf, tokens, MIN_WCAG_CONTRAST_X100);
        grid.put_str(
            det_x,
            r1,
            avail,
            &fitted,
            SgrStyle::fg(sec_fg).with_bg(surf),
        );
    }

    let muted_fg = clamp_fg_for_bg(tokens.inks.muted, surf, tokens, MIN_MUTED_CONTRAST_X100);
    let fold_lbl = "ZERO-RUN FOLDING";
    let lbl_w = grid.put_str(
        2,
        r2,
        cols.saturating_sub(2),
        fold_lbl,
        SgrStyle::fg(muted_fg).with_bg(surf),
    );
    let hint_x = 2u16.saturating_add(lbl_w).saturating_add(3).max(det_x);
    if hint_x < cols {
        let avail = cols.saturating_sub(hint_x).saturating_sub(1);
        let fold_msg = if doc.fold_zero_runs {
            "0x00 bytes dimmed · ≥32-byte zero spans folded automatically (z toggle)"
        } else {
            "0x00 bytes dimmed · zero-run folding expanded (press z to fold ≥32-byte runs)"
        };
        let fitted = cut::fit_back(usize::from(avail), fold_msg);
        grid.put_str(
            hint_x,
            r2,
            avail,
            &fitted,
            SgrStyle::fg(muted_fg).with_bg(surf),
        );
    }
}
