//! $O(1)$ virtualized 16-byte Hex inspector with automatic `>= 32`-byte zero-run folding
//! and cursor byte-decode helpers (`DocumentKind::Hex`, RFC-0005 §4, RFC-0006 §3.2, Issue #34).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero indexing.
//! Row/offset bijection mirrors `Collet.Diff.hex_row_offset_bijection` in `lean/Collet/Diff.lean`.

use core::fmt::Write as _;

use collet_term::{SemanticTokens, SgrStyle};

/// Fixed bytes per row in the virtualized hex grid.
pub const HEX_BYTES_PER_ROW: usize = 16;

/// Minimum contiguous all-zero full 16-byte rows collapsed into one summary band (`32` bytes).
pub const MIN_ZERO_FOLD_ROWS: usize = 2;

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

/// Single visible entry in a [`HexDocument`] display map (data row or folded zero-run band).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HexDisplayRow {
    Data {
        raw_row: usize,
    },
    ZeroRun {
        start_offset: usize,
        end_offset: usize,
        byte_len: usize,
    },
}

/// Decoded scalar interpretations at the active hex cursor offset (`7` fields <= 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HexByteDecode {
    pub offset: usize,
    pub u8_val: Option<u8>,
    pub i8_val: Option<i8>,
    pub u16_le: Option<u16>,
    pub u32_le: Option<u32>,
    pub ascii_preview: String,
    pub is_zero_run: bool,
}

/// Virtualized binary payload inspected as 16-byte hex + ASCII rows (`4` fields <= 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HexDocument {
    pub title: String,
    pub bytes: Vec<u8>,
    pub fold_zero_runs: bool,
    display_rows: Vec<HexDisplayRow>,
}

impl HexDocument {
    /// Construct a new hex document from `title` and raw `bytes` (zero-run folding enabled).
    #[must_use]
    pub fn new(title: impl Into<String>, bytes: Vec<u8>) -> Self {
        let display_rows = build_display_rows(&bytes, true);
        Self {
            title: title.into(),
            bytes,
            fold_zero_runs: true,
            display_rows,
        }
    }

    /// Total number of raw 16-byte rows (`O(1)`).
    #[must_use]
    pub const fn row_count(&self) -> usize {
        hex_row_count(self.bytes.len())
    }

    /// Total visible display rows accounting for zero-run folding (`O(1)`).
    #[must_use]
    pub fn visible_row_count(&self) -> usize {
        self.display_rows.len()
    }

    /// Lookup the [`HexDisplayRow`] at `vis_row` (`O(1)`).
    #[must_use]
    pub fn display_row(&self, vis_row: usize) -> Option<HexDisplayRow> {
        self.display_rows.get(vis_row).copied()
    }

    /// Toggle automatic `>= 32`-byte zero-run folding and rebuild the visible row map.
    pub fn toggle_zero_fold(&mut self) -> bool {
        self.fold_zero_runs = !self.fold_zero_runs;
        self.display_rows = build_display_rows(&self.bytes, self.fold_zero_runs);
        true
    }

    /// Starting byte offset corresponding to `vis_row`.
    #[must_use]
    pub fn selected_offset(&self, vis_row: usize) -> usize {
        match self.display_row(vis_row) {
            Some(HexDisplayRow::Data { raw_row }) => hex_row_offset(raw_row),
            Some(HexDisplayRow::ZeroRun { start_offset, .. }) => start_offset,
            None => 0,
        }
    }

    /// Borrow the slice of up to 16 bytes for raw `row` (`O(1)`).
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

    /// Format a plain single-line representation of raw `row`.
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

    /// Format a plain single-line representation of visible row `vis_row` (for OSC 52 yank).
    #[must_use]
    pub fn format_visible_row_plain(&self, vis_row: usize) -> String {
        match self.display_row(vis_row) {
            Some(HexDisplayRow::Data { raw_row }) => self.format_row_plain(raw_row),
            Some(HexDisplayRow::ZeroRun {
                start_offset,
                end_offset,
                byte_len,
            }) => format!(
                "··· {byte_len} zero bytes collapsed (0x{start_offset:08x} .. 0x{end_offset:08x}) ···"
            ),
            None => String::new(),
        }
    }

    /// Decode `u8`, `i8`, `u16le`, `u32le`, and 4-byte ASCII preview at `vis_row`.
    #[must_use]
    pub fn decode_at(&self, vis_row: usize) -> HexByteDecode {
        let is_zero_run = matches!(
            self.display_row(vis_row),
            Some(HexDisplayRow::ZeroRun { .. })
        );
        let offset = self.selected_offset(vis_row);
        let b0 = self.bytes.get(offset).copied();
        let b1 = self.bytes.get(offset.saturating_add(1)).copied();
        let b2 = self.bytes.get(offset.saturating_add(2)).copied();
        let b3 = self.bytes.get(offset.saturating_add(3)).copied();
        let u16_le = match (b0, b1) {
            (Some(lo), Some(hi)) => Some(u16::from_le_bytes([lo, hi])),
            _ => None,
        };
        let u32_le = match (b0, b1, b2, b3) {
            (Some(a), Some(b), Some(c), Some(d)) => Some(u32::from_le_bytes([a, b, c, d])),
            _ => None,
        };
        let mut ascii_preview = String::with_capacity(8);
        for b in [b0, b1, b2, b3].into_iter().flatten() {
            if (0x20..=0x7E).contains(&b) {
                ascii_preview.push(b as char);
            } else {
                let _ = write!(ascii_preview, "\\x{b:02x}");
            }
        }
        HexByteDecode {
            offset,
            u8_val: b0,
            i8_val: b0.map(|v| v as i8),
            u16_le,
            u32_le,
            ascii_preview,
            is_zero_run,
        }
    }

    /// Search for either a hex byte sequence (e.g. `"7f 45 4c 46"` or `"deadbeef"`)
    /// or a UTF-8/ASCII substring, returning sorted unique matching raw row indices.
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

    /// Search returning sorted unique matching visible row indices under current zero-run folding.
    #[must_use]
    pub fn search_visible_rows(&self, query: &str) -> Vec<u32> {
        let raw_hits = self.search(query);
        if raw_hits.is_empty() {
            return Vec::new();
        }
        let mut vis_hits = Vec::new();
        for (vis_idx, entry) in self.display_rows.iter().enumerate() {
            let matched = match *entry {
                HexDisplayRow::Data { raw_row } => {
                    let r32 = u32::try_from(raw_row).unwrap_or(u32::MAX);
                    raw_hits.binary_search(&r32).is_ok()
                }
                HexDisplayRow::ZeroRun {
                    start_offset,
                    end_offset,
                    ..
                } => {
                    let r_start = u32::try_from(start_offset / HEX_BYTES_PER_ROW).unwrap_or(0);
                    let r_end = u32::try_from(end_offset / HEX_BYTES_PER_ROW).unwrap_or(u32::MAX);
                    raw_hits.iter().any(|&r| r >= r_start && r <= r_end)
                }
            };
            if matched {
                vis_hits.push(u32::try_from(vis_idx).unwrap_or(u32::MAX));
            }
        }
        vis_hits
    }
}

fn is_all_zero_full_row(bytes: &[u8], raw_row: usize) -> bool {
    let start = hex_row_offset(raw_row);
    let end = start.saturating_add(HEX_BYTES_PER_ROW);
    let Some(sl) = bytes.get(start..end) else {
        return false;
    };
    sl.len() == HEX_BYTES_PER_ROW && sl.iter().all(|&b| b == 0)
}

fn build_display_rows(bytes: &[u8], fold_zero_runs: bool) -> Vec<HexDisplayRow> {
    let total = hex_row_count(bytes.len());
    let mut rows = Vec::with_capacity(total);
    let mut r = 0usize;
    while r < total {
        if fold_zero_runs && is_all_zero_full_row(bytes, r) {
            let run_start = r;
            while r < total && is_all_zero_full_row(bytes, r) {
                r = r.saturating_add(1);
            }
            let run_rows = r.saturating_sub(run_start);
            if run_rows >= MIN_ZERO_FOLD_ROWS {
                let start_offset = hex_row_offset(run_start);
                let byte_len = run_rows.saturating_mul(HEX_BYTES_PER_ROW);
                let end_offset = start_offset.saturating_add(byte_len).saturating_sub(1);
                rows.push(HexDisplayRow::ZeroRun {
                    start_offset,
                    end_offset,
                    byte_len,
                });
            } else {
                for raw_row in run_start..r {
                    rows.push(HexDisplayRow::Data { raw_row });
                }
            }
        } else {
            rows.push(HexDisplayRow::Data { raw_row: r });
            r = r.saturating_add(1);
        }
    }
    rows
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

/// Compute which byte indices (`0..16`) in `raw_row` overlap a search match for `query`.
pub(crate) fn hex_row_match_mask(doc: &HexDocument, raw_row: usize, query: &str) -> u16 {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return 0;
    }
    let row_start = hex_row_offset(raw_row);
    let row_end = row_start
        .saturating_add(HEX_BYTES_PER_ROW)
        .min(doc.bytes.len());
    let mut mask: u16 = 0;
    if let Some(hex_needle) = parse_hex_needle(trimmed) {
        mark_needle_overlap(&doc.bytes, &hex_needle, row_start, row_end, &mut mask);
    }
    mark_needle_overlap(
        &doc.bytes,
        trimmed.as_bytes(),
        row_start,
        row_end,
        &mut mask,
    );
    mask
}

fn mark_needle_overlap(
    haystack: &[u8],
    needle: &[u8],
    row_start: usize,
    row_end: usize,
    mask: &mut u16,
) {
    if needle.is_empty() || needle.len() > haystack.len() || row_start >= row_end {
        return;
    }
    let win_start = row_start.saturating_sub(needle.len().saturating_sub(1));
    let win_end = row_end
        .saturating_add(needle.len().saturating_sub(1))
        .min(haystack.len());
    let Some(window) = haystack.get(win_start..win_end) else {
        return;
    };
    let mut cursor = 0usize;
    while let Some(rel) = memchr::memmem::find(window.get(cursor..).unwrap_or(&[]), needle) {
        let abs_start = win_start.saturating_add(cursor).saturating_add(rel);
        let abs_end = abs_start.saturating_add(needle.len());
        let lo = abs_start.max(row_start);
        let hi = abs_end.min(row_end);
        for pos in lo..hi {
            let bit = pos.saturating_sub(row_start);
            if bit < HEX_BYTES_PER_ROW {
                *mask |= 1u16 << bit;
            }
        }
        cursor = cursor.saturating_add(rel).saturating_add(1);
        if cursor >= window.len() {
            break;
        }
    }
}

pub(crate) fn parse_hex_needle(query: &str) -> Option<Vec<u8>> {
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

/// Printable ASCII preview char (`.` for non-printable/control bytes).
#[must_use]
pub const fn ascii_preview_char(b: u8) -> char {
    if b >= 0x20 && b <= 0x7E {
        b as char
    } else {
        '.'
    }
}

/// Semantic style for a single hex byte (`0x00` dimmed to `faint`, printable `ink`,
/// `0xff` `warn`, control/high bytes `info`).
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_row_offset_bijection_zero_folding_and_decode_work() {
        for off in [0usize, 1, 15, 16, 17, 31, 32, 4095, 4096] {
            let (r, c) = hex_offset_to_row_col(off);
            assert!(c < HEX_BYTES_PER_ROW);
            assert_eq!(hex_row_col_to_offset(r, c), off);
        }
        let mut data = vec![0u8; 96];
        data[0] = 0x7f;
        data[1] = b'E';
        data[2] = b'L';
        data[3] = b'F';
        data[80] = 0xde;
        data[81] = 0xad;
        let mut doc = HexDocument::new("test.bin", data);
        assert_eq!(doc.row_count(), 6);
        // Rows 1..5 (64 bytes of 0x00) fold into 1 ZeroRun row => 3 visible rows total.
        assert_eq!(doc.visible_row_count(), 3);
        assert_eq!(
            doc.display_row(1),
            Some(HexDisplayRow::ZeroRun {
                start_offset: 16,
                end_offset: 79,
                byte_len: 64,
            })
        );
        let dec = doc.decode_at(0);
        assert_eq!(dec.u8_val, Some(0x7f));
        assert_eq!(dec.u16_le, Some(0x457f));
        assert_eq!(dec.u32_le, Some(0x464c_457f));

        assert_eq!(doc.search("7f 45 4c 46"), vec![0]);
        assert_eq!(doc.search("ELF"), vec![0]);
        assert_eq!(doc.search_visible_rows("0xdead"), vec![2]);

        doc.toggle_zero_fold();
        assert_eq!(doc.visible_row_count(), 6);
        let line0 = doc.format_row_plain(0);
        assert!(line0.contains("00000000 │ 7f 45 4c 46"));
        assert!(line0.contains("│ .ELF"));
    }
}
