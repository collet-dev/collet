//! Proved layout primitives: `cut`, `columns::apportion_table`, and `viewport::clamp_scroll`
//! (RFC-0001 §3.3, §4.4).
//!
//! Every algorithm mirrors `lean/Collet/Tui.lean` and is differentially verified
//! against `collet-calc tui`.

use collet_term::{grapheme_width, sanitize};
use unicode_segmentation::UnicodeSegmentation;

use crate::surface::ViewportHeight;

/// Ellipsis glyph (`…`, 1 display column).
pub const ELLIPSIS: &str = "…";

/// Truncation direction for [`cut::fit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutMode {
    Front,
    Middle,
    Back,
}

/// Pure width-selection plan returned by [`cut::cut_widths`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutPlan {
    pub left_count: usize,
    pub right_count: usize,
    pub ellipsis: bool,
}

/// Grapheme-safe display-width truncation (`Collet.Tui.cutWidths`).
pub mod cut {
    use super::*;

    fn take_prefix_count(widths: &[usize], budget: usize) -> usize {
        let mut used: usize = 0;
        let mut count: usize = 0;
        for &w in widths {
            let next = used.saturating_add(w);
            if next > budget {
                break;
            }
            used = next;
            count += 1;
        }
        count
    }

    fn take_suffix_count(widths: &[usize], budget: usize) -> usize {
        let mut used: usize = 0;
        let mut count: usize = 0;
        for &w in widths.iter().rev() {
            let next = used.saturating_add(w);
            if next > budget {
                break;
            }
            used = next;
            count += 1;
        }
        count
    }

    /// Compute the exact number of prefix/suffix graphemes to keep for `mode` and `max_cols`.
    #[must_use]
    pub fn cut_widths(mode: CutMode, max_cols: usize, widths: &[usize]) -> CutPlan {
        let total: usize = widths.iter().copied().fold(0usize, usize::saturating_add);
        if total <= max_cols {
            return CutPlan {
                left_count: widths.len(),
                right_count: 0,
                ellipsis: false,
            };
        }
        if max_cols == 0 {
            return CutPlan {
                left_count: 0,
                right_count: 0,
                ellipsis: false,
            };
        }
        let budget = max_cols - 1;
        match mode {
            CutMode::Back => CutPlan {
                left_count: take_prefix_count(widths, budget),
                right_count: 0,
                ellipsis: true,
            },
            CutMode::Front => CutPlan {
                left_count: 0,
                right_count: take_suffix_count(widths, budget),
                ellipsis: true,
            },
            CutMode::Middle => {
                let left_budget = budget / 2;
                let right_budget = budget - left_budget;
                let left = take_prefix_count(widths, left_budget);
                let tail = widths.get(left..).unwrap_or(&[]);
                let right = take_suffix_count(tail, right_budget);
                CutPlan {
                    left_count: left,
                    right_count: right,
                    ellipsis: true,
                }
            }
        }
    }

    /// Truncate `text` (sanitized first) into at most `max_cols` terminal columns.
    #[must_use]
    pub fn fit(mode: CutMode, max_cols: usize, text: &str) -> String {
        let clean = sanitize(text);
        let graphemes: Vec<&str> = clean.graphemes(true).collect();
        let widths: Vec<usize> = graphemes.iter().map(|g| grapheme_width(g)).collect();
        let plan = cut_widths(mode, max_cols, &widths);
        let mut out = String::with_capacity(clean.len());
        if let Some(left_slice) = graphemes.get(..plan.left_count) {
            for g in left_slice {
                out.push_str(g);
            }
        }
        if plan.ellipsis {
            out.push_str(ELLIPSIS);
        }
        let right_start = graphemes.len().saturating_sub(plan.right_count);
        if let Some(right_slice) = graphemes.get(right_start..) {
            for g in right_slice {
                out.push_str(g);
            }
        }
        out
    }

    /// Truncate from the front (`…tail`).
    #[must_use]
    pub fn fit_front(max_cols: usize, text: &str) -> String {
        fit(CutMode::Front, max_cols, text)
    }

    /// Truncate from the middle (`head…tail`).
    #[must_use]
    pub fn fit_middle(max_cols: usize, text: &str) -> String {
        fit(CutMode::Middle, max_cols, text)
    }

    /// Truncate from the back (`head…`).
    #[must_use]
    pub fn fit_back(max_cols: usize, text: &str) -> String {
        fit(CutMode::Back, max_cols, text)
    }
}

/// Deterministic table column width solver (`Collet.Tui.apportionTable`).
pub mod columns {
    /// Column sizing specification.
    ///
    /// `max_width == 0` means unbounded; `weight == 0` means fixed at `min_width`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ColumnSpec {
        pub min_width: u16,
        pub max_width: u16,
        pub weight: u16,
    }

    impl ColumnSpec {
        /// Fixed-width column.
        #[must_use]
        pub const fn fixed(width: u16) -> Self {
            Self {
                min_width: width,
                max_width: width,
                weight: 0,
            }
        }

        /// Flexible column with minimum width, optional max (`0` = unbounded), and flex weight.
        #[must_use]
        pub const fn flex(min_width: u16, max_width: u16, weight: u16) -> Self {
            Self {
                min_width,
                max_width,
                weight,
            }
        }
    }

    fn effective_cap(spec: ColumnSpec, avail: usize) -> usize {
        let min_w = usize::from(spec.min_width);
        let max_w = usize::from(spec.max_width);
        if max_w == 0 {
            avail
        } else {
            max_w.max(min_w).min(avail)
        }
    }

    fn distribute_round_robin(allocs: &mut [usize], caps: &[usize], mut rem: usize) {
        let mut progressed = true;
        while rem > 0 && progressed {
            progressed = false;
            for (slot, &cap) in allocs.iter_mut().zip(caps.iter()) {
                if rem == 0 {
                    break;
                }
                if *slot < cap {
                    *slot += 1;
                    rem -= 1;
                    progressed = true;
                }
            }
        }
    }

    fn apportion_expand(specs: &[ColumnSpec], avail: usize) -> Vec<usize> {
        let mut allocs: Vec<usize> = specs.iter().map(|s| usize::from(s.min_width)).collect();
        let sum_mins: usize = allocs.iter().copied().sum();
        let mut rem = avail.saturating_sub(sum_mins);
        let total_weight: usize = specs
            .iter()
            .filter(|s| s.weight > 0)
            .map(|s| usize::from(s.weight))
            .sum();
        if rem == 0 || total_weight == 0 {
            return allocs;
        }
        let caps: Vec<usize> = specs
            .iter()
            .map(|&s| {
                if s.weight > 0 {
                    effective_cap(s, avail)
                } else {
                    usize::from(s.min_width)
                }
            })
            .collect();
        let base_rem = rem;
        for ((slot, &spec), &cap) in allocs.iter_mut().zip(specs.iter()).zip(caps.iter()) {
            if spec.weight == 0 {
                continue;
            }
            let share = base_rem.saturating_mul(usize::from(spec.weight)) / total_weight;
            let room = cap.saturating_sub(*slot);
            let add = share.min(room).min(rem);
            *slot += add;
            rem -= add;
        }
        distribute_round_robin(&mut allocs, &caps, rem);
        allocs
    }

    fn apportion_shrink(specs: &[ColumnSpec], avail: usize, sum_mins: usize) -> Vec<usize> {
        if sum_mins == 0 || avail == 0 {
            return vec![0; specs.len()];
        }
        let mut allocs: Vec<usize> = specs
            .iter()
            .map(|s| usize::from(s.min_width).saturating_mul(avail) / sum_mins)
            .collect();
        let used: usize = allocs.iter().copied().sum();
        let rem = avail.saturating_sub(used);
        let caps: Vec<usize> = specs.iter().map(|s| usize::from(s.min_width)).collect();
        distribute_round_robin(&mut allocs, &caps, rem);
        allocs
    }

    /// Apportion `viewport_cols` across `specs` with `gutter` columns between adjacent columns.
    ///
    /// Proved invariants (`Collet.Tui`):
    /// - `result.len() == specs.len()`
    /// - `sum(result) <= viewport_cols.saturating_sub(gutters)`
    /// - Whenever `sum(mins) <= viewport_cols.saturating_sub(gutters)`, every column `i`
    ///   receives at least `specs[i].min_width`.
    #[must_use]
    pub fn apportion_table(specs: &[ColumnSpec], viewport_cols: u16, gutter: u16) -> Vec<u16> {
        if specs.is_empty() {
            return Vec::new();
        }
        let gutters = specs
            .len()
            .saturating_sub(1)
            .saturating_mul(usize::from(gutter));
        let avail = usize::from(viewport_cols).saturating_sub(gutters);
        let sum_mins: usize = specs
            .iter()
            .map(|s| usize::from(s.min_width))
            .fold(0usize, usize::saturating_add);
        let allocs = if sum_mins <= avail {
            apportion_expand(specs, avail)
        } else {
            apportion_shrink(specs, avail, sum_mins)
        };
        allocs
            .into_iter()
            .map(|w| u16::try_from(w).unwrap_or(u16::MAX))
            .collect()
    }
}

/// Total viewport scroll and cursor clamping (`Collet.Tui.clampScroll`).
pub mod viewport {
    use super::ViewportHeight;

    /// Scroll offset and cursor row index for a virtualized list or pager.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct ScrollState {
        pub offset: usize,
        pub cursor: usize,
    }

    /// Clamp `state` to `[0, total_rows)` and keep `cursor` inside `[offset, offset + height)`.
    #[must_use]
    pub const fn clamp_scroll(
        state: ScrollState,
        total_rows: usize,
        height: ViewportHeight,
    ) -> ScrollState {
        if total_rows == 0 {
            return ScrollState {
                offset: 0,
                cursor: 0,
            };
        }
        let h = height.as_u16() as usize;
        let last = total_rows - 1;
        let cursor = if state.cursor > last {
            last
        } else {
            state.cursor
        };
        let max_offset = total_rows.saturating_sub(h);
        let mut offset = if state.offset > max_offset {
            max_offset
        } else {
            state.offset
        };
        if cursor < offset {
            offset = cursor;
        } else if cursor >= offset.saturating_add(h) {
            offset = cursor + 1 - h;
        }
        ScrollState { offset, cursor }
    }
}

#[cfg(test)]
mod tests {
    use collet_term::display_width;

    use super::columns::{ColumnSpec, apportion_table};
    use super::cut::{fit_back, fit_front, fit_middle};
    use super::viewport::{ScrollState, clamp_scroll};
    use super::*;

    #[test]
    fn cut_modes_respect_budget_and_identity() {
        assert_eq!(fit_back(10, "collet"), "collet");
        assert_eq!(fit_back(4, "collet"), "col…");
        assert_eq!(fit_front(4, "collet"), "…let");
        assert_eq!(fit_middle(5, "abcdefg"), "ab…fg");
        assert_eq!(fit_back(0, "collet"), "");
        assert!(display_width(&fit_back(3, "漢字テスト")) <= 3);
        assert!(display_width(&fit_middle(5, "漢字テスト")) <= 5);
    }

    #[test]
    fn apportion_table_preserves_mins_and_shrinks_under_pressure() {
        let specs = [
            ColumnSpec::fixed(6),
            ColumnSpec::flex(8, 20, 1),
            ColumnSpec::flex(10, 0, 2),
        ];
        let wide = apportion_table(&specs, 80, 1);
        assert_eq!(wide.len(), 3);
        assert!(wide[0] >= 6 && wide[1] >= 8 && wide[2] >= 10);
        assert!(wide.iter().map(|&w| usize::from(w)).sum::<usize>() + 2 <= 80);

        let tight = apportion_table(&specs, 14, 1);
        assert!(tight.iter().map(|&w| usize::from(w)).sum::<usize>() + 2 <= 14);
    }

    #[test]
    fn clamp_scroll_keeps_cursor_visible_and_is_idempotent() {
        let h = ViewportHeight::clamped(5);
        let s = clamp_scroll(
            ScrollState {
                offset: 20,
                cursor: 12,
            },
            30,
            h,
        );
        assert!(s.offset <= s.cursor && s.cursor < s.offset + 5);
        assert_eq!(clamp_scroll(s, 30, h), s);

        let empty = clamp_scroll(
            ScrollState {
                offset: 3,
                cursor: 4,
            },
            0,
            h,
        );
        assert_eq!(
            empty,
            ScrollState {
                offset: 0,
                cursor: 0
            }
        );
    }
}
