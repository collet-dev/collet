//! Logical row text per `DocumentKind`: what the cursor walks, what a yank copies, and which
//! file line a row stands for (RFC-0014 §2.1, Issues #49 & #51).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_schema::{ColletLocV1, LocSeverity, format_loc_text};
use collet_term::sanitize;

use crate::cursor::{DiffPane, Pos};
use crate::line_source::{LineSource, row_len};
use crate::model::{DiffLine, FileDiff, FilePayload, Hunk, LineOrigin};
use crate::reducer::SeamState;
use crate::render_banners::file_notice_text;
use crate::render_locations::format_msg_col;
use crate::virtual_index::{BlockKind, BlockSummary, DocumentKind, ViewMode};

/// Rows copied by one linewise or charwise yank at most.
pub(crate) const MAX_VISUAL_YANK_ROWS: u32 = 50_000;

/// What one virtual diff row shows.
#[derive(Clone, Copy)]
pub(crate) enum DiffRowKind<'a> {
    FileHeader,
    Notice,
    HunkHeader(&'a Hunk),
    Code(CodeRow<'a>),
    /// Collapsed gap whose first hidden new-file line is `first_new_line` (1-based).
    Gap {
        first_new_line: u32,
        line_count: u32,
    },
    /// Expanded unchanged line.
    GapLine {
        raw: &'a [u8],
        new_line: u32,
    },
}

/// Diff code row resolved for one pane.
#[derive(Clone, Copy)]
pub(crate) struct CodeRow<'a> {
    pub hunk: &'a Hunk,
    pub line_idx: usize,
    pub line: &'a DiffLine,
    /// Painted half in Split mode; `None` in Unified mode.
    pub half: Option<DiffPane>,
    /// The requested pane has only filler here, so `line` comes from the sibling pane.
    pub fell_back: bool,
}

/// One resolved virtual diff row.
#[derive(Clone, Copy)]
pub(crate) struct DiffRow<'a> {
    pub file: &'a FileDiff,
    pub kind: DiffRowKind<'a>,
}

fn text_of(raw: &[u8]) -> String {
    let lossy = String::from_utf8_lossy(raw);
    let body = lossy.strip_suffix('\r').unwrap_or(&lossy);
    if body.contains('\u{1b}') {
        sanitize(body)
    } else {
        body.to_string()
    }
}

fn change_line_idx(
    run: (u32, u32, u32, u32),
    inner: u32,
    half: Option<DiffPane>,
) -> Option<(u32, Option<DiffPane>, bool)> {
    let (del_start, del_count, add_start, add_count) = run;
    let Some(pane) = half else {
        let idx = if inner < del_count {
            del_start.saturating_add(inner)
        } else {
            add_start.saturating_add(inner.saturating_sub(del_count))
        };
        return Some((idx, None, false));
    };
    let left = (inner < del_count).then(|| del_start.saturating_add(inner));
    let right = (inner < add_count).then(|| add_start.saturating_add(inner));
    let (own, sibling) = match pane {
        DiffPane::Left => (left, right),
        DiffPane::Right => (right, left),
    };
    match own {
        Some(idx) => Some((idx, Some(pane), false)),
        None => sibling.map(|idx| (idx, Some(pane.other()), true)),
    }
}

fn block_row<'a>(
    file: &'a FileDiff,
    blk: BlockSummary,
    inner: u32,
    half: Option<DiffPane>,
) -> Option<DiffRowKind<'a>> {
    let code = |hunk_idx: u32, idx: u32, half, fell_back| {
        let hunk = file.hunks().get(hunk_idx as usize)?;
        let line = hunk.lines.get(idx as usize)?;
        Some(DiffRowKind::Code(CodeRow {
            hunk,
            line_idx: idx as usize,
            line,
            half,
            fell_back,
        }))
    };
    match blk.kind {
        BlockKind::FileHeader => Some(DiffRowKind::FileHeader),
        BlockKind::FileNotice => Some(DiffRowKind::Notice),
        BlockKind::HunkHeader { hunk_idx } => file
            .hunks()
            .get(hunk_idx as usize)
            .map(DiffRowKind::HunkHeader),
        BlockKind::HunkContextRun {
            hunk_idx,
            line_start,
            ..
        } => code(hunk_idx, line_start.saturating_add(inner), half, false),
        BlockKind::HunkChangeRun {
            hunk_idx,
            del_start,
            del_count,
            add_start,
            add_count,
        } => {
            let run = (del_start, del_count, add_start, add_count);
            let (idx, half, fell_back) = change_line_idx(run, inner, half)?;
            code(hunk_idx, idx, half, fell_back)
        }
        BlockKind::CollapsedGap {
            new_start,
            line_count,
            expanded,
            ..
        } => {
            let new_line = new_start.saturating_add(inner).saturating_add(1);
            if !expanded {
                return Some(DiffRowKind::Gap {
                    first_new_line: new_line,
                    line_count,
                });
            }
            let FilePayload::Text(ref txt) = file.payload else {
                return None;
            };
            let raw = txt
                .new_lines
                .get(new_start.saturating_add(inner) as usize)?;
            Some(DiffRowKind::GapLine { raw, new_line })
        }
        BlockKind::PlainLines { .. }
        | BlockKind::HexRows { .. }
        | BlockKind::JsonRows { .. }
        | BlockKind::LocationRows { .. } => None,
    }
}

/// Resolve virtual diff row `v_row` for `pane`, or `None` for other documents and past the end.
pub(crate) fn resolve_diff_row(
    state: &SeamState,
    mode: ViewMode,
    pane: DiffPane,
    v_row: u32,
) -> Option<DiffRow<'_>> {
    let DocumentKind::Diff(ref d) = state.doc else {
        return None;
    };
    let (b_idx, inner) = state.vidx.lookup_row(mode, v_row)?;
    let blk = *state.vidx.blocks.get(b_idx)?;
    let file = d.files.get(blk.file_idx as usize)?;
    let half = (mode == ViewMode::Split).then_some(pane);
    let kind = block_row(file, blk, inner, half)?;
    Some(DiffRow { file, kind })
}

fn hunk_header_text(h: &Hunk) -> String {
    let range = format!(
        "@@ -{},{} +{},{} @@",
        h.old_start, h.old_count, h.new_start, h.new_count
    );
    match h.header_context.as_deref() {
        Some(ctx) if !ctx.is_empty() => format!("{range} {}", sanitize(ctx)),
        _ => range,
    }
}

fn diff_row_text(row: &DiffRow<'_>) -> Option<String> {
    match row.kind {
        DiffRowKind::FileHeader => Some(sanitize(row.file.effective_path())),
        DiffRowKind::Notice => Some(file_notice_text(row.file)),
        DiffRowKind::HunkHeader(h) => Some(hunk_header_text(h)),
        DiffRowKind::Code(c) => Some(text_of(&c.line.content)),
        DiffRowKind::GapLine { raw, .. } => Some(text_of(raw)),
        DiffRowKind::Gap { .. } => None,
    }
}

/// Text of `v_row` under `mode`. `None` past the end and on collapsed gaps.
pub(crate) fn row_text(
    state: &SeamState,
    mode: ViewMode,
    pane: DiffPane,
    v_row: u32,
) -> Option<String> {
    let idx = v_row as usize;
    match &state.doc {
        DocumentKind::PlainText(p) => p.lines.get(idx).map(|raw| text_of(raw)),
        DocumentKind::Hex(h) => {
            (idx < h.visible_row_count()).then(|| h.format_visible_row_plain(idx))
        }
        DocumentKind::JsonStream(j) => {
            (idx < j.visible_row_count()).then(|| sanitize(&j.format_visible_row_plain(idx)))
        }
        DocumentKind::Locations(l) => l.get(idx).map(|item| {
            let loc = sanitize(&format_loc_text(item));
            let msg = format_msg_col(item);
            if msg.is_empty() {
                loc
            } else {
                format!("{loc}  {msg}")
            }
        }),
        DocumentKind::Diff(_) => diff_row_text(&resolve_diff_row(state, mode, pane, v_row)?),
    }
}

/// [`LineSource`] view of the open document as seen from the active pane.
pub(crate) struct DocLines<'a> {
    state: &'a SeamState,
    mode: ViewMode,
}

impl<'a> DocLines<'a> {
    pub(crate) const fn new(state: &'a SeamState) -> Self {
        Self {
            state,
            mode: state.effective_mode(),
        }
    }
}

impl LineSource for DocLines<'_> {
    fn rows(&self) -> u32 {
        self.state.vidx.total_rows(self.mode)
    }

    fn line(&self, row: u32) -> Vec<char> {
        row_text(self.state, self.mode, self.state.cursor.active_pane, row)
            .unwrap_or_default()
            .chars()
            .collect()
    }

    fn is_boundary(&self, row: u32) -> bool {
        let pane = self.state.cursor.active_pane;
        if let Some(r) = resolve_diff_row(self.state, self.mode, pane, row)
            && !matches!(r.kind, DiffRowKind::Code(_) | DiffRowKind::GapLine { .. })
        {
            return true;
        }
        self.line(row).iter().all(|c| c.is_whitespace())
    }
}

/// Text of `row` as part of a multi-row copy: sibling-pane lines never leak into the active pane.
fn copied_row_text(state: &SeamState, mode: ViewMode, row: u32, single: bool) -> Option<String> {
    let pane = state.cursor.active_pane;
    if !single
        && let Some(r) = resolve_diff_row(state, mode, pane, row)
        && let DiffRowKind::Code(c) = r.kind
        && c.fell_back
    {
        return None;
    }
    row_text(state, mode, pane, row)
}

fn slice_chars(text: &str, lo: u32, hi_inclusive: u32) -> String {
    let take = hi_inclusive.saturating_sub(lo).saturating_add(1) as usize;
    text.chars().skip(lo as usize).take(take).collect()
}

/// Copy the inclusive span `start..=end`, returning `(text, line count)`.
fn extract_span(state: &SeamState, start: Pos, end: Pos) -> (String, usize) {
    let mode = state.effective_mode();
    let last = end.row.min(
        start
            .row
            .saturating_add(MAX_VISUAL_YANK_ROWS.saturating_sub(1)),
    );
    let single = start.row == end.row;
    let mut out = Vec::new();
    for row in start.row..=last {
        let Some(line) = copied_row_text(state, mode, row, single) else {
            continue;
        };
        let lo = if row == start.row { start.col } else { 0 };
        let hi = if row == end.row { end.col } else { u32::MAX };
        out.push(slice_chars(&line, lo, hi));
    }
    let count = out.len();
    (out.join("\n"), count)
}

/// Extract clean, untruncated logical text for whole virtual rows `lo..=hi`.
#[must_use]
pub fn extract_visual_lines(state: &SeamState, lo: u32, hi: u32) -> (String, usize) {
    extract_span(state, Pos::new(lo, 0), Pos::new(hi, u32::MAX))
}

/// Extract clean logical text for the inclusive char span `start..=end`.
#[must_use]
pub fn extract_visual_chars(state: &SeamState, start: Pos, end: Pos) -> (String, usize) {
    extract_span(state, start, end)
}

/// New-file line a deleted row sits at: the next surviving line in its hunk.
fn next_new_line(c: &CodeRow<'_>) -> u32 {
    c.hunk
        .lines
        .iter()
        .skip(c.line_idx)
        .find_map(|l| l.new_lineno)
        .unwrap_or_else(|| {
            let end = c.hunk.new_start.saturating_add(c.hunk.new_count);
            end.saturating_sub(1).max(c.hunk.new_start)
        })
        .max(1)
}

/// `(line, column is meaningful)` in the new file for a resolved diff row.
fn diff_row_file_line(row: &DiffRow<'_>) -> (u32, bool) {
    match row.kind {
        DiffRowKind::FileHeader | DiffRowKind::Notice => {
            let first = row.file.hunks().first();
            (first.map_or(1, |h| h.new_start.max(1)), false)
        }
        DiffRowKind::HunkHeader(h) => (h.new_start.max(1), false),
        DiffRowKind::Gap { first_new_line, .. } => (first_new_line, false),
        DiffRowKind::GapLine { new_line, .. } => (new_line, true),
        DiffRowKind::Code(c) => match c.line.new_lineno {
            Some(n) => (n.max(1), true),
            None => (next_new_line(&c), false),
        },
    }
}

/// Exact 1-indexed `path:line:col` under the cursor for `Y`, editor handoff, and `--locate`.
///
/// Rows with no counterpart in the new file (headers, deletions) point at column 1.
pub(crate) fn cursor_location(state: &SeamState) -> Option<ColletLocV1> {
    let row = state.cursor.row;
    let col = state.cursor.col.saturating_add(1);
    let at = |path: &str, line: u32, col: u32| {
        Some(ColletLocV1::new(
            path,
            line,
            col,
            LocSeverity::Match,
            None,
            "",
        ))
    };
    match &state.doc {
        DocumentKind::Locations(l) => l.get(row as usize).cloned(),
        DocumentKind::Diff(_) => {
            let mode = state.effective_mode();
            let r = resolve_diff_row(state, mode, state.cursor.active_pane, row)?;
            let (line, exact) = diff_row_file_line(&r);
            at(r.file.effective_path(), line, if exact { col } else { 1 })
        }
        DocumentKind::PlainText(p) => at(&p.title, row.saturating_add(1), col),
        DocumentKind::Hex(h) => {
            let offset = u32::try_from(h.selected_offset(row as usize)).unwrap_or(u32::MAX);
            at(&h.title, offset.max(1), 1)
        }
        DocumentKind::JsonStream(j) => at(&j.title, row.saturating_add(1), 1),
    }
}

/// Line number shown for the cursor row by its own pane (`None` on headers and gaps).
pub(crate) fn cursor_line_number(state: &SeamState) -> Option<u32> {
    if !matches!(state.doc, DocumentKind::Diff(_)) {
        return Some(state.cursor.row.saturating_add(1));
    }
    let pane = state.cursor.active_pane;
    diff_line_number(&resolve_diff_row(
        state,
        state.effective_mode(),
        pane,
        state.cursor.row,
    )?)
}

fn diff_line_number(row: &DiffRow<'_>) -> Option<u32> {
    match row.kind {
        DiffRowKind::Code(c) if c.half == Some(DiffPane::Left) => c.line.old_lineno,
        DiffRowKind::Code(c) if c.line.origin == LineOrigin::Deletion => c.line.old_lineno,
        DiffRowKind::Code(c) => c.line.new_lineno,
        DiffRowKind::GapLine { new_line, .. } => Some(new_line),
        _ => None,
    }
}

/// Row reached by `<N>G`: line `N` of a pager document, or new-file line `N` of the current file
/// in a diff (landing on the collapsed gap that hides it when needed).
pub(crate) fn row_for_line(state: &SeamState, line: u32) -> u32 {
    let mode = state.effective_mode();
    if !matches!(state.doc, DocumentKind::Diff(_)) {
        return line.saturating_sub(1);
    }
    let file = state.nav.sidebar_cursor;
    let total = state.vidx.total_rows(mode);
    let start = state.vidx.file_top_row(mode, file).unwrap_or(0);
    let end = state
        .vidx
        .file_top_row(mode, file.saturating_add(1))
        .unwrap_or(total);
    let reaches = |row: &u32| match resolve_diff_row(state, mode, DiffPane::Right, *row) {
        Some(DiffRow {
            kind: DiffRowKind::Code(c),
            ..
        }) => c.line.new_lineno.is_some_and(|n| n >= line),
        Some(DiffRow {
            kind: DiffRowKind::GapLine { new_line, .. },
            ..
        }) => new_line >= line,
        Some(DiffRow {
            kind:
                DiffRowKind::Gap {
                    first_new_line,
                    line_count,
                },
            ..
        }) => first_new_line.saturating_add(line_count) > line,
        _ => false,
    };
    (start..end)
        .find(reaches)
        .unwrap_or_else(|| end.saturating_sub(1))
}

/// Char length of the row under the cursor.
pub(crate) fn cursor_row_len(state: &SeamState) -> u32 {
    row_len(&DocLines::new(state).line(state.cursor.row))
}
