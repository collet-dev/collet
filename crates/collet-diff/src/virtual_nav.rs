//! Split-pane geometry, row pairing, cyclic hunk navigation, and scroll clamping
//! helpers extracted from [`crate::virtual_index`] (Laws III & VI).

use crate::model::{DiffLine, LineOrigin};

/// Minimum diff pane columns required for Split projection (below this, auto-Unified).
pub const MIN_SPLIT_COLS: u16 = 80;

/// Diff layout projection mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ViewMode {
    #[default]
    Split,
    Unified,
}

/// Exact column allocation for Split projection (`left_gutter + 1 + left_code + 1 + right_gutter + 1 + right_code == cols`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitGeom {
    pub left_gutter: u16,
    pub left_code: u16,
    pub right_gutter: u16,
    pub right_code: u16,
}

/// Compute exact Split-pane geometry for `cols` and `max_lineno`, returning `None` when `< 80` cols.
#[must_use]
pub const fn compute_split_geom(cols: u16, max_lineno: u32) -> Option<SplitGeom> {
    if cols < MIN_SPLIT_COLS {
        return None;
    }
    let ln_w = lineno_gutter_width(max_lineno);
    let overhead = ln_w.saturating_mul(2).saturating_add(3);
    let rem = cols.saturating_sub(overhead);
    let left_code = rem / 2;
    let right_code = rem.saturating_sub(left_code);
    Some(SplitGeom {
        left_gutter: ln_w,
        left_code,
        right_gutter: ln_w,
        right_code,
    })
}

/// Compute gutter width in columns (`4..=7`) for `max_lineno`.
#[must_use]
pub const fn lineno_gutter_width(max_lineno: u32) -> u16 {
    if max_lineno >= 1_000_000 {
        7
    } else if max_lineno >= 100_000 {
        6
    } else if max_lineno >= 10_000 {
        5
    } else {
        4
    }
}

/// Synchronized left/right indices into `hunk.lines` for one Split-view row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitRow {
    pub left: Option<u32>,
    pub right: Option<u32>,
}

/// Pair lines of a hunk into Split rows preserving exact ordered old & new sequences (Law III).
#[must_use]
pub fn split_pair_hunk(lines: &[DiffLine]) -> Vec<SplitRow> {
    let mut rows = Vec::with_capacity(lines.len());
    let mut dels: Vec<u32> = Vec::new();
    let mut adds: Vec<u32> = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let idx32 = u32::try_from(idx).unwrap_or(u32::MAX);
        match line.origin {
            LineOrigin::Context => {
                flush_split_run(&mut dels, &mut adds, &mut rows);
                rows.push(SplitRow {
                    left: Some(idx32),
                    right: Some(idx32),
                });
            }
            LineOrigin::Deletion => dels.push(idx32),
            LineOrigin::Addition => adds.push(idx32),
        }
    }
    flush_split_run(&mut dels, &mut adds, &mut rows);
    rows
}

fn flush_split_run(dels: &mut Vec<u32>, adds: &mut Vec<u32>, out: &mut Vec<SplitRow>) {
    let count = dels.len().max(adds.len());
    for k in 0..count {
        out.push(SplitRow {
            left: dels.get(k).copied(),
            right: adds.get(k).copied(),
        });
    }
    dels.clear();
    adds.clear();
}

/// Cyclic next-hunk cursor step returning `None` when `total_hunks == 0` (Law VI).
#[must_use]
pub const fn next_hunk_index(total_hunks: usize, cur: usize) -> Option<usize> {
    if total_hunks == 0 {
        None
    } else {
        let norm = cur % total_hunks;
        Some((norm + 1) % total_hunks)
    }
}

/// Cyclic previous-hunk cursor step returning `None` when `total_hunks == 0` (Law VI).
#[must_use]
pub const fn prev_hunk_index(total_hunks: usize, cur: usize) -> Option<usize> {
    if total_hunks == 0 {
        None
    } else {
        let norm = cur % total_hunks;
        if norm == 0 {
            Some(total_hunks - 1)
        } else {
            Some(norm - 1)
        }
    }
}

/// Clamp viewport scroll offset so `scroll' + min(height, total) <= total` and
/// `focus` stays inside `[scroll', scroll' + height)` (Law VI).
#[must_use]
pub const fn clamp_viewport_scroll(total: u32, height: u32, focus: u32, scroll: u32) -> u32 {
    if total == 0 || height == 0 {
        return 0;
    }
    let max_scroll = total.saturating_sub(height);
    let mut s = if scroll > max_scroll {
        max_scroll
    } else {
        scroll
    };
    let clamped_focus = if focus >= total { total - 1 } else { focus };
    if clamped_focus < s {
        s = clamped_focus;
    } else if clamped_focus >= s.saturating_add(height) {
        s = clamped_focus.saturating_add(1).saturating_sub(height);
    }
    if s > max_scroll { max_scroll } else { s }
}
