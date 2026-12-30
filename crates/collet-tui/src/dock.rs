//! Responsive horizontal split dock with 1-cell `│` divider and narrow collapse
//! mirroring `Collet.Draw` Law V (RFC-0006 §4.4).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::SgrStyle;

use crate::grid::CellGrid;

/// Horizontal column span `[start, start + len)` within a terminal viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColSpan {
    pub start: u16,
    pub len: u16,
}

impl ColSpan {
    /// Construct a column span.
    #[must_use]
    pub const fn new(start: u16, len: u16) -> Self {
        Self { start, len }
    }

    /// Exclusive right-edge column (`start + len`, saturating).
    #[must_use]
    pub const fn end(self) -> u16 {
        self.start.saturating_add(self.len)
    }
}

/// Which side of the viewport hosts the docked auxiliary pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockSide {
    /// Left file/navigation rail (e.g. `seam` S1 at `>= 88` cols).
    Left,
    /// Right inspector/dossier pane (e.g. `gauge` G2 at `>= 104` cols).
    Right,
}

/// Resolved responsive split dock geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockLayout {
    /// Viewport narrower than `min_total_cols` (or unable to fit dock + divider + primary).
    Collapsed { primary: ColSpan },
    /// Side-by-side split with exact 1-cell hairline divider at `divider_col`.
    Split {
        primary: ColSpan,
        divider_col: u16,
        dock: ColSpan,
    },
}

/// Resolve a responsive split dock layout matching `Collet.Draw.resolveSplitDock`.
///
/// Splits iff `cols >= min_total_cols && dock_cols >= 1 && dock_cols + 2 <= cols`,
/// partitioning `cols` exactly into `primary.len + 1 + dock.len == cols`.
#[must_use]
pub const fn resolve_split_dock(
    cols: u16,
    min_total_cols: u16,
    dock_cols: u16,
    side: DockSide,
) -> DockLayout {
    if cols < min_total_cols || dock_cols == 0 || dock_cols.saturating_add(2) > cols {
        return DockLayout::Collapsed {
            primary: ColSpan::new(0, cols),
        };
    }
    let primary_len = cols - dock_cols - 1;
    match side {
        DockSide::Right => DockLayout::Split {
            primary: ColSpan::new(0, primary_len),
            divider_col: primary_len,
            dock: ColSpan::new(primary_len + 1, dock_cols),
        },
        DockSide::Left => DockLayout::Split {
            dock: ColSpan::new(0, dock_cols),
            divider_col: dock_cols,
            primary: ColSpan::new(dock_cols + 1, primary_len),
        },
    }
}

/// Paint a vertical 1-cell `│` hairline divider from `top_row` to `bottom_row_excl`.
pub fn paint_divider(
    grid: &mut CellGrid,
    col: u16,
    top_row: u16,
    bottom_row_excl: u16,
    style: SgrStyle,
) {
    let limit = bottom_row_excl.min(grid.rows());
    let mut row = top_row;
    while row < limit {
        grid.set(col, row, "│", style);
        row = row.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_dock_partitions_exact_and_collapses_below_min() {
        assert_eq!(
            resolve_split_dock(120, 104, 46, DockSide::Right),
            DockLayout::Split {
                primary: ColSpan::new(0, 73),
                divider_col: 73,
                dock: ColSpan::new(74, 46),
            }
        );
        assert_eq!(
            resolve_split_dock(120, 88, 28, DockSide::Left),
            DockLayout::Split {
                dock: ColSpan::new(0, 28),
                divider_col: 28,
                primary: ColSpan::new(29, 91),
            }
        );
        assert_eq!(
            resolve_split_dock(103, 104, 46, DockSide::Right),
            DockLayout::Collapsed {
                primary: ColSpan::new(0, 103),
            }
        );
        assert_eq!(
            resolve_split_dock(40, 10, 0, DockSide::Left),
            DockLayout::Collapsed {
                primary: ColSpan::new(0, 40),
            }
        );
    }
}
