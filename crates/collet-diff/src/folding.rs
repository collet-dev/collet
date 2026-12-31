//! Whole-file folds: generated lock files start closed in an interactive review, and `za`
//! opens or closes them (ADR-0006).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use std::collections::BTreeSet;

use crate::cursor::Pos;
use crate::cursor_nav::{cursor_file, place_cursor, rebuild_index, total_rows};
use crate::generated::is_generated_lockfile;
use crate::model::FileDiff;
use crate::reducer::SeamState;
use crate::virtual_index::{BlockKind, BlockSummary, DocumentKind, HunkEntry, VirtualDocIndex};

/// Fold state of the files in a diff. File indices are stable: files are only ever appended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileFolds {
    /// Files set aside as generated: listed apart and left out of the review counts,
    /// whether currently open or closed.
    pub generated: BTreeSet<usize>,
    /// Files whose body is hidden behind their header row.
    pub closed: BTreeSet<usize>,
}

/// How an interactive review treats generated files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReviewFolding {
    /// Set by [`SeamState::start_review`]; off for `--pick-hunk` and `--locate`.
    pub enabled: bool,
    /// The user has pressed a key or a mouse button, so the view must not move on its own.
    pub touched: bool,
}

fn is_foldable(file: &FileDiff) -> bool {
    !file.hunks().is_empty() && is_generated_lockfile(file.effective_path())
}

/// Lock files to set aside: none when every file is one.
fn generated_set(files: &[FileDiff]) -> BTreeSet<usize> {
    let lock = |f: &FileDiff| is_generated_lockfile(f.effective_path());
    if files.iter().all(lock) {
        return BTreeSet::new();
    }
    files
        .iter()
        .enumerate()
        .filter_map(|(i, f)| is_foldable(f).then_some(i))
        .collect()
}

/// File indices in rail order: files to review first, then the generated ones.
pub(crate) fn rail_order(count: usize, folds: &FileFolds) -> Vec<usize> {
    let review = (0..count).filter(|i| !folds.generated.contains(i));
    review.chain(folds.generated.iter().copied()).collect()
}

fn is_closed(state: &SeamState, file: usize) -> bool {
    matches!(&state.doc, DocumentKind::Diff(d) if d.folds.closed.contains(&file))
}

/// The closed file under the cursor, if the cursor is on a fold.
pub(crate) fn cursor_fold(state: &SeamState) -> Option<usize> {
    cursor_file(state).filter(|&f| is_closed(state, f))
}

/// Close every generated file and put the cursor on the first change left open.
fn fold_from_start(state: &mut SeamState) {
    let DocumentKind::Diff(ref mut d) = state.doc else {
        return;
    };
    let generated = generated_set(&d.files);
    if generated == d.folds.generated {
        return;
    }
    d.folds.closed.clone_from(&generated);
    d.folds.generated = generated;
    let first_open = rail_order(d.files.len(), &d.folds).first().copied();
    rebuild_index(state);
    let mode = state.effective_mode();
    let change = visible_hunks(&state.vidx).first().copied();
    let row = change
        .and_then(|pos| state.vidx.hunk_top_row(mode, pos))
        .or_else(|| first_open.and_then(|f| state.vidx.file_top_row(mode, f)))
        .unwrap_or(0);
    state.nav.scroll_top = 0;
    place_cursor(state, Pos::new(row, 0));
}

/// Fold files that just arrived on a streamed diff. An untouched view starts over, so a lock file
/// that came first folds once a file to review follows it; afterwards only new files fold.
pub(crate) fn fold_appended(state: &mut SeamState, first_new: usize) {
    if !state.folding.enabled {
        return;
    }
    if !state.folding.touched {
        fold_from_start(state);
        return;
    }
    let DocumentKind::Diff(ref mut d) = state.doc else {
        return;
    };
    let fresh: Vec<usize> = generated_set(&d.files)
        .into_iter()
        .filter(|&i| i >= first_new)
        .collect();
    if fresh.is_empty() {
        return;
    }
    d.folds.generated.extend(fresh.iter().copied());
    d.folds.closed.extend(fresh);
    rebuild_keeping_gaps(state);
}

/// Give the hunks of a closed file their `hunk_table` slots, pointing at its header block.
pub(crate) fn append_folded_hunks(idx: &mut VirtualDocIndex, file_idx: u32, file: &FileDiff) {
    let header = u32::try_from(idx.blocks.len().saturating_sub(1)).unwrap_or(u32::MAX);
    for (h_i, hunk) in file.hunks().iter().enumerate() {
        idx.hunk_table.push(HunkEntry {
            file_idx,
            hunk_idx: u32::try_from(h_i).unwrap_or(u32::MAX),
            block_idx: header,
        });
        let old_end = hunk.old_start.saturating_add(hunk.old_count);
        let new_end = hunk.new_start.saturating_add(hunk.new_count);
        idx.max_lineno = idx.max_lineno.max(old_end).max(new_end);
    }
}

/// Positions of the hunks on screen, that is, outside closed files, in order.
pub(crate) fn visible_hunks(idx: &VirtualDocIndex) -> Vec<usize> {
    let shown = |e: &HunkEntry| {
        idx.blocks
            .get(e.block_idx as usize)
            .is_some_and(|b| matches!(b.kind, BlockKind::HunkHeader { .. }))
    };
    idx.hunk_table
        .iter()
        .enumerate()
        .filter_map(|(pos, e)| shown(e).then_some(pos))
        .collect()
}

/// `(ordinal, total)` of hunk `hunk_pos` counting visible hunks only, ordinals from `1`.
pub(crate) fn hunk_ordinal(idx: &VirtualDocIndex, hunk_pos: usize) -> (usize, usize) {
    let visible = visible_hunks(idx);
    let ord = visible.partition_point(|&p| p <= hunk_pos);
    (ord.max(1).min(visible.len()), visible.len())
}

/// Rebuild the index after a fold changed, keeping expanded context gaps expanded.
fn rebuild_keeping_gaps(state: &mut SeamState) {
    let gap_of = |b: &BlockSummary| match b.kind {
        BlockKind::CollapsedGap {
            old_start,
            expanded,
            ..
        } => Some(((b.file_idx, old_start), expanded)),
        _ => None,
    };
    let open: BTreeSet<(u32, u32)> = state
        .vidx
        .blocks
        .iter()
        .filter_map(gap_of)
        .filter_map(|(gap, expanded)| expanded.then_some(gap))
        .collect();
    rebuild_index(state);
    let reopen: Vec<usize> = state
        .vidx
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| gap_of(b).is_some_and(|(gap, _)| open.contains(&gap)))
        .map(|(i, _)| i)
        .collect();
    for block in reopen {
        state.vidx.toggle_fold(block);
    }
}

/// Which file `za` folds or unfolds at the cursor, or `None` to leave it to the context gaps.
fn fold_target(state: &SeamState) -> Option<usize> {
    if !state.folding.enabled {
        return None;
    }
    let DocumentKind::Diff(ref d) = state.doc else {
        return None;
    };
    let file = cursor_file(state)?;
    if d.folds.closed.contains(&file) {
        return Some(file);
    }
    if !d.files.get(file).is_some_and(is_foldable) {
        return None;
    }
    let (block, _) = state
        .vidx
        .lookup_row(state.effective_mode(), state.cursor.row)?;
    let kind = state.vidx.blocks.get(block)?.kind;
    (!matches!(kind, BlockKind::CollapsedGap { .. })).then_some(file)
}

/// Open or close the file fold at the cursor. `false` when the cursor is not on one.
pub(crate) fn toggle_file_fold(state: &mut SeamState) -> bool {
    let Some(file) = fold_target(state) else {
        return false;
    };
    let offset = state.cursor.row.saturating_sub(state.nav.scroll_top);
    if let DocumentKind::Diff(ref mut d) = state.doc
        && !d.folds.closed.remove(&file)
    {
        d.folds.closed.insert(file);
    }
    state.selection.clear();
    rebuild_keeping_gaps(state);
    let mode = state.effective_mode();
    let row = state.vidx.file_top_row(mode, file).unwrap_or(0);
    state.nav.scroll_top = row.saturating_sub(offset);
    place_cursor(state, Pos::new(row.min(total_rows(state)), 0));
    true
}

impl SeamState {
    /// Fold generated lock files for an interactive review. Selection modes (`--pick-hunk`,
    /// `--locate`) are left alone so what they print does not change.
    pub fn start_review(&mut self) {
        if self.ui.pick_hunk || self.ui.locate.is_some() {
            return;
        }
        self.folding.enabled = true;
        fold_from_start(self);
    }
}

#[cfg(test)]
mod tests {
    use collet_tui::{InputEvent, KeyCode, Modifiers, Reducer};

    use super::*;
    use crate::patch::parse_unified_patch;
    use crate::reducer::{LocateFormat, SeamAction, SeamEvent, SeamReducer, SeamUiConfig};
    use crate::virtual_index::{DiffDocument, ViewMode};

    fn file_patch(path: &str, hunks: u32) -> String {
        let mut out = format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n");
        for h in 0..hunks {
            let at = h * 20 + 1;
            out.push_str(&format!(
                "@@ -{at},2 +{at},2 @@\n-old_{h}\n+new_{h}\n keep\n"
            ));
        }
        out
    }

    fn files(paths: &[(&str, u32)]) -> Vec<FileDiff> {
        let patch: String = paths.iter().map(|&(p, n)| file_patch(p, n)).collect();
        parse_unified_patch(patch.as_bytes())
    }

    fn state_with(paths: &[(&str, u32)], cfg: SeamUiConfig) -> SeamState {
        let doc = DocumentKind::Diff(DiffDocument::new("test", files(paths)));
        SeamState::new(doc, cfg, false)
    }

    fn review(paths: &[(&str, u32)]) -> SeamState {
        let mut state = state_with(paths, SeamUiConfig::default());
        state.start_review();
        state
    }

    fn press(state: SeamState, keys: &str) -> (SeamState, Vec<SeamAction>) {
        let mut state = state;
        let mut all = Vec::new();
        for c in keys.chars() {
            let code = match c {
                '\n' => KeyCode::Enter,
                '\t' => KeyCode::Tab,
                other => KeyCode::Char(other),
            };
            let ev = SeamEvent::Input(InputEvent::Key {
                code,
                mods: Modifiers::NONE,
            });
            let (next, actions) = SeamReducer::reduce(state, ev);
            state = next;
            all.extend(actions);
        }
        (state, all)
    }

    fn closed(state: &SeamState) -> Vec<usize> {
        match &state.doc {
            DocumentKind::Diff(d) => d.folds.closed.iter().copied().collect(),
            _ => Vec::new(),
        }
    }

    const MIXED: &[(&str, u32)] = &[("Cargo.lock", 2), ("src/a.rs", 2), ("src/b.rs", 1)];

    #[test]
    fn folding_a_file_keeps_an_expanded_gap_expanded() {
        let filler: String = (0..30).map(|i| format!("line {i}\n")).collect();
        let mut list = files(&[("Cargo.lock", 1)]);
        let (payload, algorithm, lines_added, lines_deleted) = crate::histogram::diff_buffers(
            format!("a\n{filler}b\n").as_bytes(),
            format!("A\n{filler}B\n").as_bytes(),
            crate::model::WhitespaceMode::Exact,
            crate::model::ContextRadius::DEFAULT,
        );
        list.push(FileDiff {
            status: crate::model::FileStatus::Modified,
            old_path: Some("a.rs".to_string()),
            new_path: Some("a.rs".to_string()),
            meta: crate::model::FileMeta::default(),
            algorithm,
            lines_added,
            lines_deleted,
            payload,
        });
        let doc = DocumentKind::Diff(DiffDocument::new("test", list));
        let mut state = SeamState::new(doc, SeamUiConfig::default(), false);
        state.start_review();
        let rows = |s: &SeamState| s.vidx.total_rows(s.effective_mode());
        let folded = rows(&state);
        let (state, _) = press(state, "za");
        let expanded = rows(&state);
        assert!(expanded > folded, "the gap opened");
        let (state, _) = press(state, "ggzaza");
        assert_eq!(rows(&state), expanded);
    }

    #[test]
    fn lock_files_start_folded_with_the_cursor_on_the_first_open_change() {
        let state = review(MIXED);
        assert_eq!(closed(&state), [0]);
        // Row 0 is the folded header, row 1 the next file's header, row 2 its first hunk.
        assert_eq!(state.cursor.row, 2);
        assert_eq!(state.nav.scroll_top, 0);
        assert_eq!(state.nav.sidebar_cursor, 1);
        assert_eq!((state.vidx.total_adds, state.vidx.total_dels), (3, 3));
        assert_eq!(hunk_ordinal(&state.vidx, state.nav.active_hunk), (1, 3));
        assert_eq!(state.vidx.hunk_table.len(), 5);
    }

    #[test]
    fn a_diff_of_only_lock_files_folds_nothing() {
        let state = review(&[("Cargo.lock", 1), ("web/yarn.lock", 1)]);
        assert!(closed(&state).is_empty());
        assert_eq!(state.cursor.row, 0);
    }

    #[test]
    fn pick_hunk_and_locate_never_fold() {
        for cfg in [
            SeamUiConfig {
                pick_hunk: true,
                ..SeamUiConfig::default()
            },
            SeamUiConfig {
                locate: Some(LocateFormat::Text),
                ..SeamUiConfig::default()
            },
        ] {
            let mut state = state_with(MIXED, cfg);
            state.start_review();
            assert!(closed(&state).is_empty());
            assert_eq!(state.cursor.row, 0);
            let (state, _) = press(state, "za");
            assert!(closed(&state).is_empty());
        }
    }

    #[test]
    fn za_opens_and_closes_a_folded_file() {
        let (state, _) = press(review(MIXED), "gg");
        let folded_rows = state.vidx.total_rows(state.effective_mode());
        let (state, _) = press(state, "za");
        assert!(closed(&state).is_empty());
        assert!(state.vidx.total_rows(state.effective_mode()) > folded_rows);
        assert_eq!(state.cursor.row, 0);
        // Closing works from inside the file too, and lands on its header.
        let (state, _) = press(state, "jjza");
        assert_eq!(closed(&state), [0]);
        assert_eq!(state.cursor.row, 0);
        assert_eq!(state.vidx.total_rows(state.effective_mode()), folded_rows);
        let (state, _) = press(state, "\n");
        assert!(closed(&state).is_empty(), "Enter opens folds too");
    }

    #[test]
    fn hunk_and_file_motions_skip_closed_folds() {
        let (state, _) = press(review(MIXED), "nnn");
        assert_eq!(
            hunk_ordinal(&state.vidx, state.nav.active_hunk),
            (1, 3),
            "wraps"
        );
        assert_eq!(state.nav.sidebar_cursor, 1);
        let (state, _) = press(state, "N");
        assert_eq!(state.nav.sidebar_cursor, 2);
        // From the folded header itself, `n` goes to the next open change and `N` to the last.
        let (state, _) = press(state, "ggn");
        assert_eq!(hunk_ordinal(&state.vidx, state.nav.active_hunk), (1, 3));
        let (state, _) = press(state, "ggN");
        assert_eq!(hunk_ordinal(&state.vidx, state.nav.active_hunk), (3, 3));
        let (state, _) = press(state, "]f");
        assert_eq!(state.nav.sidebar_cursor, 1, "]f wraps past the folded file");
        let (state, _) = press(state, "[f");
        assert_eq!(state.nav.sidebar_cursor, 2);
    }

    #[test]
    fn choosing_a_folded_file_in_the_rail_lands_on_it_ready_to_open() {
        let (state, _) = press(review(MIXED), "\tG\n");
        assert_eq!(state.nav.sidebar_cursor, 0);
        assert_eq!(state.cursor.row, 0);
        let (state, _) = press(state, "za");
        assert!(closed(&state).is_empty());
    }

    #[test]
    fn yanking_never_acts_on_a_folded_hunk() {
        let (state, actions) = press(review(MIXED), "ggyh");
        assert!(actions.is_empty(), "{actions:?}");
        assert_eq!(state.toast.as_deref(), Some("no hunk selected"));
        let (_, actions) = press(state, "zanyh");
        assert!(
            matches!(&actions[..], [SeamAction::YankOsc52(_)]),
            "{actions:?}"
        );
    }

    #[test]
    fn search_marks_the_folded_header_when_the_match_is_inside() {
        let mut list = vec![("Cargo.lock", 3), ("src/a.rs", 1)];
        let (state, _) = press(review(&list), "/new_2\n");
        assert_eq!(state.search.hits, [0]);
        assert_eq!(state.cursor.row, 0);
        let (state, _) = press(state, "za");
        assert!(state.search.hits.iter().all(|&row| row > 0));
        list.remove(0);
        let (state, _) = press(review(&list), "/new_2\n");
        assert!(state.search.hits.is_empty());
    }

    #[test]
    fn streamed_lock_file_folds_once_something_to_review_arrives() {
        let mut state = review(&[("Cargo.lock", 1)]);
        assert!(closed(&state).is_empty());
        let (next, _) =
            SeamReducer::reduce(state, SeamEvent::AppendFiles(files(&[("src/a.rs", 1)])));
        state = next;
        assert_eq!(closed(&state), [0]);
        assert_eq!(state.cursor.row, 2);
    }

    #[test]
    fn streamed_files_do_not_move_a_view_the_user_is_using() {
        let (state, _) = press(review(&[("Cargo.lock", 1)]), "jj");
        let more = files(&[("src/a.rs", 1), ("uv.lock", 1)]);
        let (state, _) = SeamReducer::reduce(state, SeamEvent::AppendFiles(more));
        assert_eq!(closed(&state), [2], "only the new lock file folds");
        assert_eq!(state.cursor.row, 2);
    }

    #[test]
    fn unified_view_keeps_the_same_fold_and_cursor_file() {
        let (state, _) = press(review(MIXED), "s");
        assert_eq!(state.ui.view_mode, ViewMode::Unified);
        assert_eq!(closed(&state), [0]);
        assert_eq!(state.nav.sidebar_cursor, 1);
    }
}
