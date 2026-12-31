//! Bottom live-cursor byte-decode dock (`DECODE @ 0x...` + `ZERO-RUN FOLDING`)
//! for `seam --hex` (`S3a`, RFC-0006 §3.2, Issue #36).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use collet_term::{MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle};
use collet_tui::{CellGrid, cut};

use crate::hex::{HexByteDecode, HexDocument};
use crate::reducer::SeamState;
use crate::syntax_contrast::clamp_fg_for_bg;

/// Number of bottom rows reserved for the live cursor byte-decode dock (top rule + 2 rows + bottom rule).
pub(crate) const fn hex_decode_dock_rows(total_rows: u16) -> u16 {
    if total_rows >= 12 { 4 } else { 0 }
}

fn build_decode_fields(
    dec: &HexByteDecode,
    query: &str,
    tokens: &SemanticTokens,
) -> Vec<(&'static str, String, SgrStyle)> {
    let surf = tokens.planes.surface;
    let val_st = SgrStyle::fg(tokens.inks.ink).with_bg(surf).with_bold();
    let info_st = SgrStyle::fg(clamp_fg_for_bg(
        tokens.accents.info,
        surf,
        tokens,
        MIN_WCAG_CONTRAST_X100,
    ))
    .with_bg(surf)
    .with_bold();
    let ok_st = SgrStyle::fg(clamp_fg_for_bg(
        tokens.accents.ok,
        surf,
        tokens,
        MIN_WCAG_CONTRAST_X100,
    ))
    .with_bg(surf)
    .with_bold();

    let mut fields: Vec<(&'static str, String, SgrStyle)> = Vec::with_capacity(6);
    if let Some(u8v) = dec.u8_val {
        fields.push(("u8 ", format!("{u8v} (0x{u8v:02x})"), val_st));
        fields.push(("i8 ", format!("{}", dec.i8_val.unwrap_or(0)), val_st));
    }
    if let Some(u16v) = dec.u16_le {
        fields.push(("u16le ", format!("0x{u16v:04x}"), info_st));
    }
    if let Some(u32v) = dec.u32_le {
        fields.push(("u32le ", format!("0x{u32v:08x}"), info_st));
    }
    if !dec.ascii_preview.is_empty() {
        fields.push(("ASCII ", format!("\"{}\"", dec.ascii_preview), ok_st));
    }
    if !query.is_empty() {
        let q = collet_term::sanitize(query);
        fields.push(("match ", format!("/{q}"), val_st));
    }
    fields
}

fn paint_decode_fields(
    grid: &mut CellGrid,
    row_y: u16,
    det_x: u16,
    max_x: u16,
    fields: &[(&str, String, SgrStyle)],
    styles: (SgrStyle, SgrStyle),
) {
    let (muted_st, rule_st) = styles;
    let mut dx = det_x;
    for (idx, (lbl, val, vst)) in fields.iter().enumerate() {
        if idx > 0 {
            if dx.saturating_add(5) >= max_x {
                break;
            }
            grid.set(dx.saturating_add(2), row_y, "│", rule_st);
            dx = dx.saturating_add(5);
        }
        if dx >= max_x {
            break;
        }
        dx = dx.saturating_add(grid.put_str(dx, row_y, max_x.saturating_sub(dx), lbl, muted_st));
        if dx < max_x {
            dx = dx.saturating_add(grid.put_str(dx, row_y, max_x.saturating_sub(dx), val, *vst));
        }
    }
}

/// Paint the hairline-framed bottom `DECODE` dock (4 rows: top rule, decode fields, fold note, bottom rule).
pub(crate) fn paint_decode_dock(
    state: &SeamState,
    doc: &HexDocument,
    cursor_row: usize,
    cols: u16,
    dock_top: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let surf = tokens.planes.surface;
    for off in 0..4u16 {
        grid.fill_row(dock_top.saturating_add(off), SgrStyle::PLAIN.with_bg(surf));
    }
    let rule_st = SgrStyle::fg(tokens.inks.border).with_bg(surf);
    let r1 = dock_top.saturating_add(1);
    let r2 = dock_top.saturating_add(2);
    let r3 = dock_top.saturating_add(3);
    for c in 0..cols {
        grid.set(c, dock_top, "─", rule_st);
        grid.set(c, r3, "─", rule_st);
    }

    let dec = doc.decode_at(cursor_row);
    let title_fg = clamp_fg_for_bg(tokens.accents.focus, surf, tokens, MIN_WCAG_CONTRAST_X100);
    let title = format!("DECODE @ 0x{:08x}", dec.offset);
    let title_w = grid.put_str(
        2,
        r1,
        cols.saturating_sub(2),
        &title,
        SgrStyle::fg(title_fg).with_bg(surf).with_bold(),
    );

    let muted_fg = clamp_fg_for_bg(tokens.inks.muted, surf, tokens, MIN_MUTED_CONTRAST_X100);
    let muted_st = SgrStyle::fg(muted_fg).with_bg(surf);
    let fields = build_decode_fields(&dec, state.search.query(), tokens);
    let det_x = 2u16.saturating_add(title_w).saturating_add(3);
    paint_decode_fields(
        grid,
        r1,
        det_x,
        cols.saturating_sub(2),
        &fields,
        (muted_st, rule_st),
    );

    let fold_lbl = "ZERO-RUN FOLDING";
    let lbl_w = grid.put_str(2, r2, cols.saturating_sub(2), fold_lbl, muted_st);
    let hint_x = 2u16.saturating_add(lbl_w).saturating_add(3).max(det_x);
    if hint_x < cols {
        let avail = cols.saturating_sub(hint_x).saturating_sub(2);
        let fold_msg = if doc.fold_zero_runs {
            "0x00 bytes dimmed  ·  ≥32-byte zero runs auto-folded (press za to toggle)"
        } else {
            "0x00 bytes dimmed  ·  zero-run folding expanded (press za to fold ≥32-byte runs)"
        };
        let sec_fg = clamp_fg_for_bg(tokens.inks.secondary, surf, tokens, MIN_WCAG_CONTRAST_X100);
        let fitted = cut::fit_back(usize::from(avail), fold_msg);
        grid.put_str(
            hint_x,
            r2,
            avail,
            &fitted,
            SgrStyle::fg(sec_fg).with_bg(surf),
        );
    }
}
