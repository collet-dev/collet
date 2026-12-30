//! Byte-exact line segmentation, 8 KiB NUL binary detection, and deterministic
//! fixed-seed arena line interning (RFC-0003 §2.1).
//!
//! Zero OS entropy (`effects = []`), zero unchecked indexing, zero panics.

use std::borrow::Cow;

use crate::model::{LineId, WhitespaceMode};

/// Number of leading bytes scanned for NUL bytes (matches git's `FIRST_FEW_BYTES = 8000` rule).
pub const BINARY_SNIFF_LEN: usize = 8192;
/// Hard per-side line cap for in-memory diffing (degrades to `FilePayload::TooLarge`).
pub const MAX_DIFF_LINES: usize = 500_000;
/// Hard per-blob byte cap for in-memory diffing (64 MiB).
pub const MAX_DIFF_BYTES: usize = 64 * 1024 * 1024;

const EMPTY_SLOT: u32 = u32::MAX;
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// Byte-exact lines sliced from a raw buffer with an explicit trailing-newline bit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileLines<'a> {
    pub lines: Vec<&'a [u8]>,
    pub eof_newline: bool,
}

/// Git-compatible O(1) binary blob detector scanning at most the first 8 KiB for `0x00`.
#[must_use]
pub fn is_binary_blob(bytes: &[u8]) -> bool {
    let prefix_len = bytes.len().min(BINARY_SNIFF_LEN);
    let prefix = bytes.get(..prefix_len).unwrap_or(&[]);
    memchr::memchr(0, prefix).is_some()
}

/// Segment raw bytes on `0x0A` (`\n`), preserving `\r` inside lines and recording `eof_newline`.
///
/// An empty buffer produces `lines = []` and `eof_newline = true`.
#[must_use]
pub fn split_lines(bytes: &[u8]) -> FileLines<'_> {
    if bytes.is_empty() {
        return FileLines {
            lines: Vec::new(),
            eof_newline: true,
        };
    }

    let mut lines = Vec::new();
    let mut start: usize = 0;
    for pos in memchr::memchr_iter(b'\n', bytes) {
        if let Some(slice) = bytes.get(start..pos) {
            lines.push(slice);
        }
        start = pos.saturating_add(1);
    }

    let eof_newline = start == bytes.len();
    if !eof_newline && let Some(tail) = bytes.get(start..) {
        lines.push(tail);
    }

    FileLines { lines, eof_newline }
}

/// Losslessly reconstruct raw file bytes from line slices and the explicit `eof_newline` bit.
#[must_use]
pub fn reconstruct_bytes(lines: &[&[u8]], eof_newline: bool) -> Vec<u8> {
    if lines.is_empty() {
        return Vec::new();
    }
    let total_bytes = lines.iter().fold(0usize, |acc, l| {
        acc.saturating_add(l.len()).saturating_add(1)
    });
    let mut out = Vec::with_capacity(total_bytes);
    for (idx, line) in lines.iter().enumerate() {
        out.extend_from_slice(line);
        let is_last = idx.saturating_add(1) == lines.len();
        if !is_last || eof_newline {
            out.push(b'\n');
        }
    }
    out
}

/// Normalize a single line slice according to `mode` prior to interning.
#[must_use]
pub fn normalize_line<'a>(line: &'a [u8], mode: WhitespaceMode) -> Cow<'a, [u8]> {
    match mode {
        WhitespaceMode::Exact => Cow::Borrowed(line),
        WhitespaceMode::IgnoreCr => match line.strip_suffix(b"\r") {
            Some(stripped) => Cow::Borrowed(stripped),
            None => Cow::Borrowed(line),
        },
        WhitespaceMode::IgnoreTrailing => {
            let mut end = line.len();
            while end > 0 {
                let prev = end.saturating_sub(1);
                if matches!(line.get(prev), Some(b' ' | b'\t' | b'\r')) {
                    end = prev;
                } else {
                    break;
                }
            }
            Cow::Borrowed(line.get(..end).unwrap_or(&[]))
        }
        WhitespaceMode::IgnoreAll => {
            let filtered: Vec<u8> = line
                .iter()
                .copied()
                .filter(|&b| !matches!(b, b' ' | b'\t' | b'\r'))
                .collect();
            Cow::Owned(filtered)
        }
    }
}

/// Deterministic fixed-seed 64-bit hash (FNV-1a mixed with SplitMix64 finalizer).
#[must_use]
pub fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h = FNV_OFFSET_BASIS ^ (bytes.len() as u64);
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(FNV_PRIME);
    }
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

#[derive(Debug, Clone)]
struct InternEntry {
    hash: u64,
    bytes: Vec<u8>,
}

/// Deterministic fixed-seed hash-consing table mapping unique lines to dense `LineId(u32)`.
#[derive(Debug, Clone)]
pub struct LineInterner {
    entries: Vec<InternEntry>,
    buckets: Vec<u32>,
}

impl Default for LineInterner {
    fn default() -> Self {
        Self::new()
    }
}

impl LineInterner {
    /// Construct an empty interner with deterministic capacity.
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            buckets: vec![EMPTY_SLOT; 64],
        }
    }

    /// Construct an interner pre-sized for approximately `estimated_unique` lines.
    #[must_use]
    pub fn with_capacity(estimated_unique: usize) -> Self {
        let cap = estimated_unique
            .saturating_mul(2)
            .max(64)
            .checked_next_power_of_two()
            .unwrap_or(64);
        Self {
            entries: Vec::with_capacity(estimated_unique),
            buckets: vec![EMPTY_SLOT; cap],
        }
    }

    /// Number of unique interned lines.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no lines have been interned.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Retrieve the stored normalized bytes for `id`.
    #[must_use]
    pub fn get(&self, id: LineId) -> Option<&[u8]> {
        self.entries.get(id.as_usize()).map(|e| e.bytes.as_slice())
    }

    /// Intern a normalized byte slice, returning its deterministic [`LineId`].
    pub fn intern(&mut self, bytes: &[u8]) -> LineId {
        if self.entries.len().saturating_mul(2) >= self.buckets.len() {
            self.grow();
        }
        let hash = hash_bytes(bytes);
        let mask = self.buckets.len().saturating_sub(1);
        let mut slot = (hash as usize) & mask;

        for _ in 0..self.buckets.len() {
            let existing = self.buckets.get(slot).copied().unwrap_or(EMPTY_SLOT);
            if existing == EMPTY_SLOT {
                let id_u32 = u32::try_from(self.entries.len()).unwrap_or(u32::MAX - 1);
                self.entries.push(InternEntry {
                    hash,
                    bytes: bytes.to_vec(),
                });
                if let Some(cell) = self.buckets.get_mut(slot) {
                    *cell = id_u32;
                }
                return LineId(id_u32);
            }
            if let Some(entry) = self.entries.get(existing as usize)
                && entry.hash == hash
                && entry.bytes.as_slice() == bytes
            {
                return LineId(existing);
            }
            slot = slot.wrapping_add(1) & mask;
        }
        LineId(0)
    }

    /// Intern an entire slice of raw lines under `mode`, returning dense `LineId`s.
    pub fn intern_lines(&mut self, lines: &[&[u8]], mode: WhitespaceMode) -> Vec<LineId> {
        let mut ids = Vec::with_capacity(lines.len());
        for line in lines {
            let norm = normalize_line(line, mode);
            ids.push(self.intern(norm.as_ref()));
        }
        ids
    }

    fn grow(&mut self) {
        let new_len = self.buckets.len().saturating_mul(2).max(64);
        let mut next = vec![EMPTY_SLOT; new_len];
        let mask = new_len.saturating_sub(1);
        for (idx, entry) in self.entries.iter().enumerate() {
            let id_u32 = u32::try_from(idx).unwrap_or(u32::MAX - 1);
            let mut slot = (entry.hash as usize) & mask;
            for _ in 0..new_len {
                if next.get(slot).copied() == Some(EMPTY_SLOT) {
                    if let Some(cell) = next.get_mut(slot) {
                        *cell = id_u32;
                    }
                    break;
                }
                slot = slot.wrapping_add(1) & mask;
            }
        }
        self.buckets = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_reconstruct_preserves_crlf_and_eof_newline() {
        let samples: &[&[u8]] = &[
            b"",
            b"\n",
            b"a",
            b"a\n",
            b"a\r\nb\r\n",
            b"a\r\nb",
            b"\xFF\xFE\nline2",
        ];
        for &raw in samples {
            let fl = split_lines(raw);
            let rebuilt = reconstruct_bytes(&fl.lines, fl.eof_newline);
            assert_eq!(rebuilt.as_slice(), raw, "round-trip failed for {raw:?}");
        }
        let crlf = split_lines(b"foo\r\nbar");
        assert_eq!(crlf.lines, vec![&b"foo\r"[..], &b"bar"[..]]);
        assert!(!crlf.eof_newline);
    }

    #[test]
    fn binary_guard_checks_first_8kib_only() {
        assert!(!is_binary_blob(b"plain utf8\nrust code\n"));
        assert!(is_binary_blob(b"ELF\x00binary"));
        let mut late_nul = vec![b'a'; BINARY_SNIFF_LEN + 16];
        late_nul[BINARY_SNIFF_LEN + 4] = 0;
        assert!(!is_binary_blob(&late_nul));
    }

    #[test]
    fn interner_is_deterministic_and_handles_whitespace_modes() {
        let mut a = LineInterner::new();
        let mut b = LineInterner::new();
        let lines: Vec<&[u8]> = vec![b"fn main() {", b"    let x = 1;  \r", b"fn main() {"];
        let ids_a = a.intern_lines(&lines, WhitespaceMode::Exact);
        let ids_b = b.intern_lines(&lines, WhitespaceMode::Exact);
        assert_eq!(ids_a, ids_b);
        assert_eq!(ids_a[0], ids_a[2]);
        assert_ne!(ids_a[0], ids_a[1]);

        let mut ws = LineInterner::new();
        let w_ids = ws.intern_lines(
            &[b"  let x = 1;\r", b"let x = 1;   "],
            WhitespaceMode::IgnoreAll,
        );
        assert_eq!(w_ids[0], w_ids[1]);
    }
}
