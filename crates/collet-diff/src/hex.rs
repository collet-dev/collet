//! $O(1)$ virtualized 16-byte Hex inspector (`DocumentKind::Hex`, RFC-0005 §4, Issue #27).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero indexing.
//! Row/offset bijection mirrors `Collet.Diff.hex_row_offset_bijection` in `lean/Collet/Diff.lean`.

use core::fmt::Write as _;

use collet_term::{SemanticTokens, SgrStyle};
use collet_tui::CellGrid;

use crate::render_panes::{PaintCtx, fill_span};

/// Fixed bytes per row in the virtualized hex grid.
pub const HEX_BYTES_PER_ROW: usize = 16;

/// Compute total virtual rows required to display `byte_len` bytes (`ceil(byte_len / 16)`).
#[must_use]
pub const fn hex_row_count(byte_len: usize) -> usize {
    byte_len.div_ceil(HEX_BYTES_PER_ROW)
}

/// Compute starting byte offset for virtual `row` (`row * 16`).
#[must_use]
pub const fn hex_row_offset(row: usize) -> usize {
    row.saturating_mul(HEX_BYTES_PER_ROW)
}

/// Convert a byte offset into `(row, col)` with `col < 16`.
#[must_use]
pub const fn hex_offset_to_row_col(offset: usize) -> (usize, usize) {
    (offset / HEX_BYTES_PER_ROW, offset % HEX_BYTES_PER_ROW)
}

/// Reconstruct a byte offset from `(row, col)`.
#[must_use]
pub const fn hex_row_col_to_offset(row: usize, col: usize) -> usize {
    row.saturating_mul(HEX_BYTES_PER_ROW).saturating_add(col)
}

/// Virtualized binary payload inspected as 16-byte hex + ASCII rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HexDocument {
    pub title: String,
    pub bytes: Vec<u8>,
}

impl HexDocument {
    /// Construct a new hex document from `title` and raw `bytes`.
    #[must_use]
    pub fn new(title: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self {
            title: title.into(),
            bytes,
        }
    }

    /// Total number of 16-byte virtual rows (`O(1)`).
    #[must_use]
    pub const fn row_count(&self) -> usize {
        hex_row_count(self.bytes.len())
    }

    /// Borrow the slice of up to 16 bytes for `row` (`O(1)`).
    #[must_use]
    pub fn row_slice(&self, row: usize) -> &[u8] {
        let start = hex_row_offset(row);
        if start >= self.bytes.len() {
            return &[];
        }
        let end = start
            .saturating_add(HEX_BYTES_PER_ROW)
            .min(self.bytes.len());
        self.bytes.get(start..end).unwrap_or(&[])
    }

    /// Format a plain single-line representation of `row` (used for OSC 52 yank & plain output).
    #[must_use]
    pub fn format_row_plain(&self, row: usize) -> String {
        let slice = self.row_slice(row);
        let offset = hex_row_offset(row);
        let mut out = String::with_capacity(80);
        let _ = write!(out, "{offset:08x} │ ");
        for i in 0..HEX_BYTES_PER_ROW {
            if i == 8 {
                out.push(' ');
            }
            if let Some(&b) = slice.get(i) {
                let _ = write!(out, "{b:02x} ");
            } else {
                out.push_str("   ");
            }
        }
        out.push_str("│ ");
        for &b in slice {
            out.push(ascii_preview_char(b));
        }
        out
    }

    /// Search for either a hex byte sequence (e.g. `"7f 45 4c 46"` or `"deadbeef"`)
    /// or a UTF-8/ASCII substring, returning sorted unique matching row indices.
    #[must_use]
    pub fn search(&self, query: &str) -> Vec<u32> {
        let trimmed = query.trim();
        if trimmed.is_empty() || self.bytes.is_empty() {
            return Vec::new();
        }
        let mut rows = Vec::new();
        if let Some(hex_needle) = parse_hex_needle(trimmed) {
            collect_match_rows(&self.bytes, &hex_needle, &mut rows);
        }
        collect_match_rows(&self.bytes, trimmed.as_bytes(), &mut rows);
        rows.sort_unstable();
        rows.dedup();
        rows
    }
}

fn collect_match_rows(haystack: &[u8], needle: &[u8], out: &mut Vec<u32>) {
    if needle.is_empty() || needle.len() > haystack.len() {
        return;
    }
    let mut start = 0usize;
    while let Some(rel) = memchr::memmem::find(haystack.get(start..).unwrap_or(&[]), needle) {
        let pos = start.saturating_add(rel);
        let (row, _) = hex_offset_to_row_col(pos);
        out.push(u32::try_from(row).unwrap_or(u32::MAX));
        start = pos.saturating_add(1);
        if start >= haystack.len() {
            break;
        }
    }
}

fn parse_hex_needle(query: &str) -> Option<Vec<u8>> {
    let stripped = query
        .strip_prefix("0x")
        .or_else(|| query.strip_prefix("0X"))
        .unwrap_or(query);
    let hex_chars: String = stripped
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '_')
        .collect();
    if hex_chars.len() < 2 || !hex_chars.len().is_multiple_of(2) {
        return None;
    }
    if !hex_chars.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = Vec::with_capacity(hex_chars.len() / 2);
    let bytes = hex_chars.as_bytes();
    let mut i = 0usize;
    while i.saturating_add(1) < bytes.len() {
        let pair = core::str::from_utf8(bytes.get(i..i + 2).unwrap_or(&[])).ok()?;
        let val = u8::from_str_radix(pair, 16).ok()?;
        out.push(val);
        i = i.saturating_add(2);
    }
    Some(out)
}

/// Printable ASCII preview char (`. ` for non-printable/control bytes).
#[must_use]
pub const fn ascii_preview_char(b: u8) -> char {
    if b >= 0x20 && b <= 0x7E {
        b as char
    } else {
        '.'
    }
}

/// Semantic style for a single hex byte (`0x00` dimmed to `faint`, printable `ink`,
/// control/high bytes `info`).
#[must_use]
pub const fn hex_byte_style(
    b: u8,
    tokens: &SemanticTokens,
    bg: collet_term::TermColor,
) -> SgrStyle {
    let fg = if b == 0x00 {
        tokens.inks.faint
    } else if b >= 0x20 && b <= 0x7E {
        tokens.inks.ink
    } else if b == 0xFF {
        tokens.accents.warn
    } else {
        tokens.accents.info
    };
    SgrStyle {
        fg,
        bg,
        dim: b == 0x00,
        ..SgrStyle::PLAIN
    }
}

/// Paint one 16-byte hex row into `grid` with hairline `│` dividers and `0x00` silencing.
pub(crate) fn paint_hex_row(
    grid: &mut CellGrid,
    row_y: u16,
    doc: &HexDocument,
    hex_row: u32,
    ctx: PaintCtx<'_>,
) {
    let bg = ctx.tokens.planes.ground;
    fill_span(
        grid,
        ctx.base_col,
        row_y,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    let slice = doc.row_slice(hex_row as usize);
    let offset = hex_row_offset(hex_row as usize);
    let limit = ctx.base_col.saturating_add(ctx.pane_cols);

    let off_st = SgrStyle::fg(ctx.tokens.inks.muted).with_bg(bg);
    let div_st = SgrStyle::fg(ctx.tokens.inks.border).with_bg(bg);
    let mut x = ctx.base_col;

    let off_str = format!(" {offset:08x} ");
    let w = grid.put_str(x, row_y, limit.saturating_sub(x), &off_str, off_st);
    x = x.saturating_add(w);
    if x < limit {
        grid.set(x, row_y, "│", div_st);
        x = x.saturating_add(2);
    }

    for i in 0..HEX_BYTES_PER_ROW {
        if i == 8 {
            x = x.saturating_add(1);
        }
        if x >= limit {
            break;
        }
        if let Some(&b) = slice.get(i) {
            let st = hex_byte_style(b, ctx.tokens, bg);
            let txt = format!("{b:02x} ");
            grid.put_str(x, row_y, limit.saturating_sub(x), &txt, st);
        }
        x = x.saturating_add(3);
    }

    if x < limit {
        grid.set(x, row_y, "│", div_st);
        x = x.saturating_add(2);
    }

    for &b in slice {
        if x >= limit {
            break;
        }
        let st = hex_byte_style(b, ctx.tokens, bg);
        let ch = ascii_preview_char(b);
        let mut buf = [0u8; 4];
        grid.set(x, row_y, ch.encode_utf8(&mut buf), st);
        x = x.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_row_offset_bijection_and_search_work() {
        for off in [0usize, 1, 15, 16, 17, 31, 32, 4095, 4096] {
            let (r, c) = hex_offset_to_row_col(off);
            assert!(c < HEX_BYTES_PER_ROW);
            assert_eq!(hex_row_col_to_offset(r, c), off);
        }
        let mut data = vec![0u8; 32];
        data[0] = 0x7f;
        data[1] = b'E';
        data[2] = b'L';
        data[3] = b'F';
        data[20] = 0xde;
        data[21] = 0xad;
        let doc = HexDocument::new("test.bin", data);
        assert_eq!(doc.row_count(), 2);
        assert_eq!(doc.search("7f 45 4c 46"), vec![0]);
        assert_eq!(doc.search("ELF"), vec![0]);
        assert_eq!(doc.search("0xdead"), vec![1]);
        let line0 = doc.format_row_plain(0);
        assert!(line0.contains("00000000 │ 7f 45 4c 46"));
        assert!(line0.contains("│ .ELF"));
    }
}
