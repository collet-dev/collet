//! Compact terminal cell and inline grapheme representation (RFC-0001 §3.3).

use collet_term::SgrStyle;

/// Inline UTF-8 capacity in bytes (covers ASCII, Latin, CJK, and standard emoji inline).
pub const INLINE_GRAPHEME_CAP: usize = 12;

/// Display-width role of a cell within a 2D [`crate::CellGrid`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellWidth {
    /// Single-column glyph (width 1).
    Narrow,
    /// Left half of a 2-column wide glyph (CJK / emoji).
    WideLead,
    /// Right continuation placeholder owned by the preceding `WideLead` cell.
    WideContinuation,
}

/// Grapheme payload stored inline up to 12 UTF-8 bytes or spilled into `CellGrid`'s arena.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineGrapheme {
    /// UTF-8 bytes stored directly inside the cell without heap allocation.
    Inline {
        bytes: [u8; INLINE_GRAPHEME_CAP],
        len: u8,
    },
    /// Index into `CellGrid`'s spill arena for long ZWJ grapheme clusters.
    Spill(u32),
}

impl InlineGrapheme {
    /// Single ASCII space `' '`.
    pub const SPACE: Self = Self::Inline {
        bytes: [b' ', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        len: 1,
    };

    /// Empty grapheme (used for `WideContinuation` cells).
    pub const EMPTY: Self = Self::Inline {
        bytes: [0; INLINE_GRAPHEME_CAP],
        len: 0,
    };

    /// Attempt to store `s` inline without touching the spill arena.
    #[must_use]
    pub fn try_inline(s: &str) -> Option<Self> {
        let src = s.as_bytes();
        if src.len() > INLINE_GRAPHEME_CAP {
            return None;
        }
        let mut bytes = [0u8; INLINE_GRAPHEME_CAP];
        for (dst, &b) in bytes.iter_mut().zip(src.iter()) {
            *dst = b;
        }
        Some(Self::Inline {
            bytes,
            len: src.len() as u8,
        })
    }

    /// Borrow inline UTF-8 bytes if stored inline.
    #[must_use]
    pub fn as_inline_str(&self) -> Option<&str> {
        match self {
            Self::Inline { bytes, len } => {
                let slice = bytes.get(..usize::from(*len))?;
                core::str::from_utf8(slice).ok()
            }
            Self::Spill(_) => None,
        }
    }
}

/// Single terminal cell in a [`crate::CellGrid`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub grapheme: InlineGrapheme,
    pub style: SgrStyle,
    pub width: CellWidth,
}

impl Cell {
    /// Narrow blank space cell with `style`.
    #[must_use]
    pub const fn blank(style: SgrStyle) -> Self {
        Self {
            grapheme: InlineGrapheme::SPACE,
            style,
            width: CellWidth::Narrow,
        }
    }

    /// Right-half continuation placeholder for a 2-column glyph.
    #[must_use]
    pub const fn continuation(style: SgrStyle) -> Self {
        Self {
            grapheme: InlineGrapheme::EMPTY,
            style,
            width: CellWidth::WideContinuation,
        }
    }
}

impl Default for Cell {
    fn default() -> Self {
        Self::blank(SgrStyle::PLAIN)
    }
}
