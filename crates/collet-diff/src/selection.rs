//! Visual selection state and pane-aware drag bounds for `seam` (`v` / `V` / mouse, RFC-0014 §3.2).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_tui::{DockLayout, ScreenSelection};

use crate::cursor::Pos;
use crate::reducer::SeamState;
use crate::virtual_index::{DocumentKind, ViewMode, compute_split_geom, lineno_gutter_width};

/// Granularity of a visual selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualKind {
    /// `v`: character-wise.
    Char,
    /// `V`: whole rows.
    Line,
}

/// Active visual selection; its other end is always the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisualSelection {
    pub anchor: Pos,
    pub kind: VisualKind,
}

/// Active mouse drag and/or keyboard visual selection (`2` fields <= 12).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SelectionState {
    pub mouse: Option<ScreenSelection>,
    pub visual: Option<VisualSelection>,
}

impl SelectionState {
    /// Clear both mouse drag and keyboard visual selection.
    pub fn clear(&mut self) {
        self.mouse = None;
        self.visual = None;
    }
}

/// Resolve the content-column `[start, end)` bounds for a mouse drag originating at `(col, row)`.
///
/// Clicking inside a split-diff half, unified-diff code column, or plain-text body clamps
/// multi-line drags to that pane's code columns (automatically excluding line numbers and
/// sibling panes). Clicking in chrome or gutters falls back to the full viewport width.
#[must_use]
pub fn pane_bounds_for_click(state: &SeamState, col: u16, row: u16) -> (u16, u16) {
    let cols = state.nav.viewport_cols.max(1);
    let rows = state.nav.viewport_rows.max(1);
    if row < 2 || row >= rows.saturating_sub(1) {
        return (0, cols);
    }
    let dock_layout = state.sidebar_dock_for(cols);
    let primary = match dock_layout {
        DockLayout::Split { primary, dock, .. } => {
            if col >= dock.start && col < dock.end() {
                return (dock.start, dock.end());
            }
            primary
        }
        DockLayout::Collapsed { primary } => primary,
    };
    let ln_w = lineno_gutter_width(state.vidx.max_lineno);
    match &state.doc {
        DocumentKind::Diff(_) => diff_pane_bounds(state, primary.start, primary.len, ln_w, col),
        DocumentKind::PlainText(_) => {
            let code_start = primary.start.saturating_add(ln_w).saturating_add(2);
            if col >= code_start && code_start < primary.end() {
                (code_start, primary.end())
            } else {
                (primary.start, primary.end())
            }
        }
        DocumentKind::Hex(_) | DocumentKind::JsonStream(_) | DocumentKind::Locations(_) => {
            (primary.start, primary.end())
        }
    }
}

fn diff_pane_bounds(
    state: &SeamState,
    base_col: u16,
    pane_cols: u16,
    ln_w: u16,
    col: u16,
) -> (u16, u16) {
    let pane_end = base_col.saturating_add(pane_cols);
    if state.effective_mode() == ViewMode::Split
        && let Some(geom) = compute_split_geom(pane_cols, state.vidx.max_lineno)
    {
        let left_code_start = base_col.saturating_add(geom.left_gutter).saturating_add(3);
        let divider_col = base_col
            .saturating_add(geom.left_gutter)
            .saturating_add(1)
            .saturating_add(geom.left_code);
        let left_code_end = divider_col.saturating_sub(1);
        let right_start = divider_col.saturating_add(1);
        let right_code_start = right_start
            .saturating_add(geom.right_gutter)
            .saturating_add(3);
        if col >= left_code_start && col < left_code_end {
            return (left_code_start, left_code_end);
        }
        if col >= right_code_start && col < pane_end {
            return (right_code_start, pane_end);
        }
        if col < divider_col {
            return (base_col, divider_col);
        }
        return (right_start, pane_end);
    }
    let unified_code_start = base_col
        .saturating_add(ln_w.saturating_mul(2))
        .saturating_add(8);
    if col >= unified_code_start && unified_code_start < pane_end {
        (unified_code_start, pane_end)
    } else {
        (base_col, pane_end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::parse_unified_patch;
    use crate::reducer::{SeamAction, SeamEvent, SeamReducer, SeamUiConfig};
    use crate::render::paint_seam_frame;
    use crate::virtual_index::{DiffDocument, PlainDocument};
    use collet_term::{ColorTier, PaletteId, SemanticTokens};
    use collet_tui::{
        CellGrid, InputEvent, KeyCode, Modifiers, MouseKind, Reducer, ViewportGeom,
        extract_grid_selection, osc52_sequence,
    };

    #[test]
    fn plain_mouse_drag_skips_line_numbers_and_copies_on_release() {
        let doc = DocumentKind::PlainText(PlainDocument::new(
            "demo.txt",
            vec![
                b"alpha line one".to_vec(),
                b"beta line two".to_vec(),
                b"gamma line three".to_vec(),
            ],
            false,
        ));
        let mut state = SeamState::new(doc, SeamUiConfig::default(), false);
        state.nav.viewport_cols = 80;
        state.nav.viewport_rows = 10;
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let mut grid = CellGrid::new(80, 10);
        let _ = paint_seam_frame(
            &state,
            ViewportGeom::new(80, 10),
            &tokens,
            ColorTier::TrueColor,
            &mut grid,
        );

        let code_col = lineno_gutter_width(state.vidx.max_lineno) + 2;
        let (s1, a1) = SeamReducer::reduce(
            state,
            SeamEvent::Input(InputEvent::Mouse {
                kind: MouseKind::LeftDown,
                col: code_col,
                row: 2,
                mods: Modifiers::NONE,
            }),
        );
        assert!(a1.is_empty());
        let (s2, a2) = SeamReducer::reduce(
            s1,
            SeamEvent::Input(InputEvent::Mouse {
                kind: MouseKind::LeftDrag,
                col: code_col + 8,
                row: 3,
                mods: Modifiers::NONE,
            }),
        );
        assert!(a2.is_empty());
        let (_, a3) = SeamReducer::reduce(
            s2,
            SeamEvent::Input(InputEvent::Mouse {
                kind: MouseKind::LeftUp,
                col: code_col + 8,
                row: 3,
                mods: Modifiers::NONE,
            }),
        );
        let sel = a3
            .into_iter()
            .find_map(|a| match a {
                SeamAction::CopyScreenSelection(sel) => Some(sel),
                _ => None,
            })
            .expect("LeftUp after drag must emit CopyScreenSelection");
        assert_eq!(
            extract_grid_selection(&grid, sel),
            "alpha line one\nbeta line"
        );
    }

    #[test]
    fn split_diff_right_pane_drag_never_bleeds_into_left_pane() {
        let patch = "\
diff --git a/src/lib.rs b/src/lib.rs
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1,2 +1,2 @@
-let old_alpha = 1;
-let old_beta = 2;
+let new_alpha = 10;
+let new_beta = 20;
";
        let files = parse_unified_patch(patch.as_bytes());
        let doc = DocumentKind::Diff(DiffDocument::new("test", files));
        let mut state = SeamState::new(
            doc,
            SeamUiConfig {
                initial_mode: ViewMode::Split,
                hide_sidebar: true,
                pick_hunk: false,
                locate: None,
            },
            false,
        );
        state.nav.viewport_cols = 100;
        state.nav.viewport_rows = 12;
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let mut grid = CellGrid::new(100, 12);
        let _ = paint_seam_frame(
            &state,
            ViewportGeom::new(100, 12),
            &tokens,
            ColorTier::TrueColor,
            &mut grid,
        );

        let sg = compute_split_geom(100, state.vidx.max_lineno).expect("split geom");
        let divider = sg.left_gutter + 1 + sg.left_code;
        let right_code_col = divider + 1 + sg.right_gutter + 3;
        let (p0, p1) = pane_bounds_for_click(&state, right_code_col, 4);
        assert_eq!(p0, right_code_col);
        assert_eq!(p1, 100);
        let sel = ScreenSelection {
            anchor_col: right_code_col,
            anchor_row: 4,
            focus_col: right_code_col + 18,
            focus_row: 5,
            pane_start_col: p0,
            pane_end_col: p1,
        };
        let extracted = extract_grid_selection(&grid, sel);
        assert!(
            extracted.contains("let new_alpha = 10;"),
            "got: {extracted}"
        );
        assert!(extracted.contains("let new_beta = 20;"), "got: {extracted}");
        assert!(!extracted.contains("old_alpha"), "bled left: {extracted}");
    }

    #[test]
    fn visual_line_select_yanks_full_range_and_esc_cancels() {
        let doc = DocumentKind::PlainText(PlainDocument::new(
            "notes.txt",
            vec![
                b"line zero".to_vec(),
                b"line one".to_vec(),
                b"line two".to_vec(),
                b"line three".to_vec(),
            ],
            false,
        ));
        let mut state = SeamState::new(doc, SeamUiConfig::default(), false);
        state.nav.viewport_cols = 80;
        state.nav.viewport_rows = 4;

        let (s, _) = SeamReducer::reduce(
            state,
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Char('V'),
                mods: Modifiers::NONE,
            }),
        );
        let rows = |s: &SeamState| s.visual_span().map(|(lo, hi, _)| (lo.row, hi.row));
        assert_eq!(rows(&s), Some((0, 0)));

        let (s, _) = SeamReducer::reduce(
            s,
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Char('j'),
                mods: Modifiers::NONE,
            }),
        );
        let (s, _) = SeamReducer::reduce(
            s,
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Char('j'),
                mods: Modifiers::NONE,
            }),
        );
        assert_eq!(rows(&s), Some((0, 2)));
        let (s, actions) = SeamReducer::reduce(
            s,
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Char('y'),
                mods: Modifiers::NONE,
            }),
        );
        assert_eq!(s.selection.visual, None);
        assert_eq!(
            actions,
            vec![SeamAction::YankOsc52(osc52_sequence(
                "line zero\nline one\nline two"
            ))]
        );
        assert_eq!(s.toast.as_deref(), Some("copied 3 lines (27 chars)"));

        // Enter visual mode again and cancel with Esc without quitting
        let (s, _) = SeamReducer::reduce(
            s,
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Char('V'),
                mods: Modifiers::NONE,
            }),
        );
        assert!(s.selection.visual.is_some());
        let (s, esc_actions) = SeamReducer::reduce(
            s,
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Escape,
                mods: Modifiers::NONE,
            }),
        );
        assert!(esc_actions.is_empty());
        assert_eq!(s.selection.visual, None);
    }
}
