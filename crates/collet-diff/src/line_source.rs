//! Abstract text rows and Vim character classes walked by motions and text objects (RFC-0014 §3.2).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_term::char_cell_width;

/// Random-access logical text rows walked by motions and text objects.
pub trait LineSource {
    /// Total rows.
    fn rows(&self) -> u32;
    /// Logical text of `row` (empty when out of range).
    fn line(&self, row: u32) -> Vec<char>;
    /// Whether `row` ends a paragraph: blank lines, and diff headers / gaps.
    fn is_boundary(&self, row: u32) -> bool {
        self.line(row).iter().all(|c| c.is_whitespace())
    }
}

/// Vim word class: `0` whitespace, `1` word char, `2` punctuation. `big` merges `1` and `2`.
#[must_use]
pub fn char_class(c: char, big: bool) -> u8 {
    if c.is_whitespace() {
        0
    } else if big || c.is_alphanumeric() || c == '_' || char_cell_width(c) == 0 {
        1
    } else {
        2
    }
}

/// Number of chars in `line` as a row length.
#[must_use]
pub fn row_len(line: &[char]) -> u32 {
    u32::try_from(line.len()).unwrap_or(u32::MAX)
}

/// First index `>= from` whose class differs from `class`, or `line.len()`.
pub(crate) fn run_end(line: &[char], from: usize, class: u8, big: bool) -> usize {
    line.get(from..)
        .unwrap_or(&[])
        .iter()
        .position(|&c| char_class(c, big) != class)
        .map_or(line.len(), |off| from.saturating_add(off))
}

/// First index of the run of `class` that ends just before `to`.
pub(crate) fn run_start(line: &[char], to: usize, class: u8, big: bool) -> usize {
    line.get(..to)
        .unwrap_or(line)
        .iter()
        .rposition(|&c| char_class(c, big) != class)
        .map_or(0, |idx| idx.saturating_add(1))
}
