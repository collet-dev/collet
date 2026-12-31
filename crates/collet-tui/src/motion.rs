//! Shared count-prefix and list/viewport motion helpers so `seam` and `gauge` never diverge
//! (RFC-0014 §6, Issue #53). Mirrors `Collet.Motion` (`pushDigit`, `screenAnchorRow`, `alignScroll`).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use crate::keys::KeyCode;

/// Upper clamp for every numeric count prefix.
pub const MAX_COUNT: u32 = 99_999;

/// Pending Vim count prefix (`0` = none). Digits accumulate as `1..=9` then `0..=9`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct CountPrefix(u32);

impl CountPrefix {
    /// No pending count.
    pub const NONE: Self = Self(0);

    /// Append one decimal digit, clamping to [`MAX_COUNT`]. A leading `0` leaves no count pending.
    #[must_use]
    pub const fn push_digit(self, digit: u32) -> Self {
        let next = self.0.saturating_mul(10).saturating_add(digit);
        Self(if next > MAX_COUNT { MAX_COUNT } else { next })
    }

    /// Digit consumed by this prefix for `code`: `1..=9` always, `0` only while a count is pending.
    #[must_use]
    pub const fn accepts(self, code: KeyCode) -> Option<u32> {
        match code {
            KeyCode::Char('0') if self.0 == 0 => None,
            KeyCode::Char(c) => c.to_digit(10),
            _ => None,
        }
    }

    /// Whether a count is pending.
    #[must_use]
    pub const fn is_pending(self) -> bool {
        self.0 > 0
    }

    /// Explicit count, if any was typed.
    #[must_use]
    pub const fn get(self) -> Option<u32> {
        if self.0 == 0 { None } else { Some(self.0) }
    }

    /// Effective repeat count (`1` when none was typed).
    #[must_use]
    pub const fn or_one(self) -> u32 {
        if self.0 == 0 { 1 } else { self.0 }
    }

    /// Combine an operator count with a motion count (`2y3w` = `6w`), staying `NONE` if both are.
    #[must_use]
    pub const fn combine(self, inner: Self) -> Self {
        if self.0 == 0 {
            return inner;
        }
        let product = self.0.saturating_mul(inner.or_one());
        Self(if product > MAX_COUNT {
            MAX_COUNT
        } else {
            product
        })
    }
}

/// Screen anchor targeted by `H` / `M` / `L`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenAnchor {
    Top,
    Middle,
    Bottom,
}

/// Row selected by `H` / `M` / `L` in a viewport showing `[top, top + height)` of `total` rows.
///
/// `count` offsets `H` downward and `L` upward (`3H` = third visible row), clamped to the viewport.
#[must_use]
pub const fn screen_anchor_row(
    anchor: ScreenAnchor,
    top: usize,
    height: usize,
    total: usize,
    count: u32,
) -> usize {
    if total == 0 || height == 0 {
        return 0;
    }
    let last_row = total - 1;
    let first = if top > last_row { last_row } else { top };
    let raw_last = first.saturating_add(height - 1);
    let last = if raw_last > last_row {
        last_row
    } else {
        raw_last
    };
    let step = (if count == 0 { 0 } else { count - 1 }) as usize;
    match anchor {
        ScreenAnchor::Top => {
            let row = first.saturating_add(step);
            if row > last { last } else { row }
        }
        ScreenAnchor::Middle => first + (last - first) / 2,
        ScreenAnchor::Bottom => {
            let row = last.saturating_sub(step);
            if row < first { first } else { row }
        }
    }
}

/// Scroll offset placing `cursor` at the top, middle, or bottom of the viewport (`zt` / `zz` / `zb`).
#[must_use]
pub const fn align_scroll(
    anchor: ScreenAnchor,
    total: usize,
    height: usize,
    cursor: usize,
) -> usize {
    if total == 0 || height == 0 {
        return 0;
    }
    let raw = match anchor {
        ScreenAnchor::Top => cursor,
        ScreenAnchor::Middle => cursor.saturating_sub(height / 2),
        ScreenAnchor::Bottom => cursor.saturating_sub(height - 1),
    };
    let max = total.saturating_sub(height);
    if raw > max { max } else { raw }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_prefix_accumulates_clamps_and_leaves_leading_zero_to_the_keymap() {
        let c = CountPrefix::NONE;
        assert_eq!(c.accepts(KeyCode::Char('0')), None);
        assert_eq!(c.or_one(), 1);
        let c = c.push_digit(1);
        assert_eq!(c.accepts(KeyCode::Char('0')), Some(0));
        assert_eq!(c.push_digit(0).get(), Some(10));
        let mut big = CountPrefix::NONE;
        for _ in 0..12 {
            big = big.push_digit(9);
        }
        assert_eq!(big.get(), Some(MAX_COUNT));
        let two = CountPrefix::NONE.push_digit(2);
        let three = CountPrefix::NONE.push_digit(3);
        assert_eq!(two.combine(three).get(), Some(6));
        assert_eq!(CountPrefix::NONE.combine(CountPrefix::NONE).get(), None);
    }

    #[test]
    fn screen_anchors_and_alignment_stay_in_bounds() {
        assert_eq!(screen_anchor_row(ScreenAnchor::Top, 10, 5, 100, 1), 10);
        assert_eq!(screen_anchor_row(ScreenAnchor::Middle, 10, 5, 100, 1), 12);
        assert_eq!(screen_anchor_row(ScreenAnchor::Bottom, 10, 5, 100, 1), 14);
        assert_eq!(screen_anchor_row(ScreenAnchor::Top, 10, 5, 100, 99), 14);
        assert_eq!(screen_anchor_row(ScreenAnchor::Bottom, 0, 50, 3, 1), 2);
        assert_eq!(screen_anchor_row(ScreenAnchor::Bottom, 0, 5, 0, 1), 0);
        assert_eq!(align_scroll(ScreenAnchor::Middle, 100, 10, 50), 45);
        assert_eq!(align_scroll(ScreenAnchor::Top, 100, 10, 99), 90);
        assert_eq!(align_scroll(ScreenAnchor::Bottom, 100, 10, 3), 0);
    }
}
