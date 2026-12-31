//! Two-level prefix-sum virtualized document index, Split/Unified row pairing,
//! hunk navigation, and scroll clamping (RFC-0003 §2.4, §2.7, Laws III, V, VI).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use collet_term::{StyleRun, has_man_overstrike, parse_man_overstrike, parse_safe_sgr};

use crate::folding::{FileFolds, append_folded_hunks};
use crate::hex::HexDocument;
use crate::json_doc::JsonStreamDoc;
use crate::locations::LocationDoc;
use crate::model::{DiffLine, FileDiff, FilePayload, Hunk, LineOrigin};
use crate::syntax::LexCheckpoints;
use crate::syntax_tables::{LangId, detect_language};
pub use crate::virtual_nav::{
    MIN_SPLIT_COLS, SplitGeom, SplitRow, ViewMode, clamp_viewport_scroll, compute_split_geom,
    lineno_gutter_width, next_hunk_index, prev_hunk_index, split_pair_hunk,
};

/// Logical block type inside [`VirtualDocIndex`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    FileHeader,
    FileNotice,
    HunkHeader {
        hunk_idx: u32,
    },
    HunkContextRun {
        hunk_idx: u32,
        line_start: u32,
        line_count: u32,
    },
    HunkChangeRun {
        hunk_idx: u32,
        del_start: u32,
        del_count: u32,
        add_start: u32,
        add_count: u32,
    },
    CollapsedGap {
        old_start: u32,
        new_start: u32,
        line_count: u32,
        expanded: bool,
    },
    PlainLines {
        line_start: u32,
        line_count: u32,
    },
    HexRows {
        row_count: u32,
    },
    JsonRows {
        row_count: u32,
    },
    LocationRows {
        row_count: u32,
    },
}

/// Compact prefix-sum block record enabling $O(\log B)$ row lookup in both Unified and Split modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockSummary {
    pub file_idx: u32,
    pub kind: BlockKind,
    pub unified_rows: u32,
    pub split_rows: u32,
    pub cum_unified_top: u32,
    pub cum_split_top: u32,
}

impl BlockSummary {
    /// Row count of this block under `mode`.
    #[must_use]
    pub const fn rows(self, mode: ViewMode) -> u32 {
        match mode {
            ViewMode::Split => self.split_rows,
            ViewMode::Unified => self.unified_rows,
        }
    }

    /// Exclusive prefix-sum top row of this block under `mode`.
    #[must_use]
    pub const fn cum_top(self, mode: ViewMode) -> u32 {
        match mode {
            ViewMode::Split => self.cum_split_top,
            ViewMode::Unified => self.cum_unified_top,
        }
    }
}

/// Global hunk coordinate linking `(file_idx, hunk_idx)` to its header block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HunkEntry {
    pub file_idx: u32,
    pub hunk_idx: u32,
    pub block_idx: u32,
}

/// Multi-file diff payload for `DocumentKind::Diff`.
#[derive(Debug, Clone)]
pub struct DiffDocument {
    pub source_label: String,
    pub files: Vec<FileDiff>,
    pub langs: Vec<LangId>,
    pub folds: FileFolds,
}

impl DiffDocument {
    /// Construct a diff document, detecting each file's lexical language once.
    #[must_use]
    pub fn new(source_label: impl Into<String>, files: Vec<FileDiff>) -> Self {
        let langs = files.iter().map(detect_file_lang).collect();
        Self {
            source_label: source_label.into(),
            files,
            langs,
            folds: FileFolds::default(),
        }
    }

    /// Append newly streamed files while keeping language table synchronized.
    pub fn push_files(&mut self, more: Vec<FileDiff>) {
        for f in more {
            self.langs.push(detect_file_lang(&f));
            self.files.push(f);
        }
    }
}

fn detect_file_lang(f: &FileDiff) -> LangId {
    let first_line = match &f.payload {
        FilePayload::Text(t) => t
            .new_lines
            .first()
            .or_else(|| t.old_lines.first())
            .or_else(|| {
                t.hunks
                    .first()
                    .and_then(|h| h.lines.first())
                    .map(|l| &l.content)
            })
            .map(Vec::as_slice),
        _ => None,
    };
    detect_language(Some(f.effective_path()), first_line)
}

/// Presentation profile for [`PlainDocument`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlainStyleMode {
    /// Source code / plain text using lexical syntax highlighting (`styled_runs` empty).
    #[default]
    Syntax,
    /// Pre-styled ANSI SGR stream (`git log --graph --stat --color=always`, `--help`, etc.).
    Styled,
    /// Manual page profile (`seam --man` / groff overstrike + SGR).
    Man,
}

/// Flat byte-arena plain-text / code / styled pager payload for `DocumentKind::PlainText` (`7` fields <= 12).
#[derive(Debug, Clone)]
pub struct PlainDocument {
    pub title: String,
    pub lines: Vec<Vec<u8>>,
    pub lang: LangId,
    pub checkpoints: LexCheckpoints,
    pub eof_newline: bool,
    pub styled_runs: Vec<Vec<StyleRun>>,
    pub style_mode: PlainStyleMode,
}

fn parse_styled_line_pair(raw: &[u8], style_mode: PlainStyleMode) -> (Vec<u8>, Vec<StyleRun>) {
    let no_cr = raw.strip_suffix(b"\r").unwrap_or(raw);
    let (plain, runs) = if style_mode == PlainStyleMode::Man || has_man_overstrike(no_cr) {
        parse_man_overstrike(no_cr)
    } else {
        parse_safe_sgr(no_cr)
    };
    (plain.into_bytes(), runs)
}

impl PlainDocument {
    /// Construct a plain-text pager document with 64-line syntax checkpoints.
    #[must_use]
    pub fn new(title: impl Into<String>, lines: Vec<Vec<u8>>, eof_newline: bool) -> Self {
        let title_str = title.into();
        let first = lines.first().map(Vec::as_slice);
        let lang = detect_language(Some(&title_str), first);
        let refs: Vec<&[u8]> = lines.iter().map(Vec::as_slice).collect();
        let checkpoints = LexCheckpoints::build(lang, &refs);
        Self {
            title: title_str,
            lines,
            lang,
            checkpoints,
            eof_newline,
            styled_runs: Vec::new(),
            style_mode: PlainStyleMode::Syntax,
        }
    }

    /// Construct a styled (`Styled` or `Man`) pager document parsing safe SGR & overstrike
    /// into stripped searchable `lines` plus parallel `styled_runs` (RFC-0010 §3.1).
    #[must_use]
    pub fn from_styled_lines(
        title: impl Into<String>,
        raw_lines: Vec<Vec<u8>>,
        eof_newline: bool,
        style_mode: PlainStyleMode,
    ) -> Self {
        let mut lines = Vec::with_capacity(raw_lines.len());
        let mut styled_runs = Vec::with_capacity(raw_lines.len());
        for raw in raw_lines {
            let (plain, runs) = parse_styled_line_pair(&raw, style_mode);
            lines.push(plain);
            styled_runs.push(runs);
        }
        Self {
            title: title.into(),
            lines,
            lang: LangId::PLAIN,
            checkpoints: LexCheckpoints::build(LangId::PLAIN, &[]),
            eof_newline,
            styled_runs,
            style_mode,
        }
    }

    /// Append streamed plain-text or styled lines and refresh checkpoints incrementally.
    pub fn push_lines(&mut self, more: Vec<Vec<u8>>) {
        if more.is_empty() {
            return;
        }
        if self.style_mode != PlainStyleMode::Syntax {
            for raw in more {
                let (plain, runs) = parse_styled_line_pair(&raw, self.style_mode);
                self.lines.push(plain);
                self.styled_runs.push(runs);
            }
            return;
        }
        self.lines.extend(more);
        let refs: Vec<&[u8]> = self.lines.iter().map(Vec::as_slice).collect();
        self.checkpoints = LexCheckpoints::build(self.lang, &refs);
    }
}

/// Closed sum type unifying diff, plain-text, hex, JSON/JSONL, and location lenses (RFC-0010 §2.1).
#[derive(Debug, Clone)]
pub enum DocumentKind {
    Diff(DiffDocument),
    PlainText(PlainDocument),
    Hex(HexDocument),
    JsonStream(JsonStreamDoc),
    Locations(LocationDoc),
}

/// Prefix-sum virtualized row index over a [`DocumentKind`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VirtualDocIndex {
    pub blocks: Vec<BlockSummary>,
    pub total_unified_rows: u32,
    pub total_split_rows: u32,
    pub hunk_table: Vec<HunkEntry>,
    pub file_start_blocks: Vec<u32>,
    pub total_adds: u64,
    pub total_dels: u64,
    pub max_lineno: u32,
}

impl VirtualDocIndex {
    /// Build a prefix-sum virtual index for `doc`.
    #[must_use]
    pub fn build(doc: &DocumentKind) -> Self {
        match doc {
            DocumentKind::Diff(d) => Self::build_diff(&d.files, &d.folds),
            DocumentKind::PlainText(p) => Self::build_plain(p.lines.len()),
            DocumentKind::Hex(h) => Self::build_hex(h.visible_row_count()),
            DocumentKind::JsonStream(j) => Self::build_json(j.visible_row_count()),
            DocumentKind::Locations(l) => Self::build_locations(l.len()),
        }
    }

    /// Build a prefix-sum virtual index for a unified `Locations` document.
    #[must_use]
    pub fn build_locations(row_count: usize) -> Self {
        let mut idx = Self::default();
        let n = u32::try_from(row_count).unwrap_or(u32::MAX);
        idx.max_lineno = n;
        if n > 0 {
            idx.push_block(0, BlockKind::LocationRows { row_count: n }, n, n);
        }
        idx
    }

    /// Build a prefix-sum virtual index for a virtualized Hex document.
    #[must_use]
    pub fn build_hex(row_count: usize) -> Self {
        let mut idx = Self::default();
        let n = u32::try_from(row_count).unwrap_or(u32::MAX);
        idx.max_lineno = n;
        if n > 0 {
            idx.push_block(0, BlockKind::HexRows { row_count: n }, n, n);
        }
        idx
    }

    /// Build a prefix-sum virtual index for a foldable JSON / JSONL document.
    #[must_use]
    pub fn build_json(row_count: usize) -> Self {
        let mut idx = Self::default();
        let n = u32::try_from(row_count).unwrap_or(u32::MAX);
        idx.max_lineno = n;
        if n > 0 {
            idx.push_block(0, BlockKind::JsonRows { row_count: n }, n, n);
        }
        idx
    }

    /// Build a prefix-sum virtual index over multi-file diffs. A closed file is its header row
    /// alone; its hunks keep their `hunk_table` slots, pointing at that header, so hunk
    /// positions (and marks) survive folding.
    #[must_use]
    pub fn build_diff(files: &[FileDiff], folds: &FileFolds) -> Self {
        let mut idx = Self::default();
        for (f_i, file) in files.iter().enumerate() {
            let file_idx = u32::try_from(f_i).unwrap_or(u32::MAX);
            idx.file_start_blocks
                .push(u32::try_from(idx.blocks.len()).unwrap_or(u32::MAX));
            if !folds.generated.contains(&f_i) {
                idx.total_adds = idx.total_adds.saturating_add(u64::from(file.lines_added));
                idx.total_dels = idx.total_dels.saturating_add(u64::from(file.lines_deleted));
            }
            idx.push_block(file_idx, BlockKind::FileHeader, 1, 1);
            if folds.closed.contains(&f_i) {
                append_folded_hunks(&mut idx, file_idx, file);
            } else {
                idx.append_file_blocks(file_idx, file);
            }
        }
        idx
    }

    /// Build a prefix-sum virtual index for a plain-text pager document.
    #[must_use]
    pub fn build_plain(line_count: usize) -> Self {
        let mut idx = Self::default();
        let n = u32::try_from(line_count).unwrap_or(u32::MAX);
        idx.max_lineno = n;
        if n > 0 {
            idx.push_block(
                0,
                BlockKind::PlainLines {
                    line_start: 0,
                    line_count: n,
                },
                n,
                n,
            );
        }
        idx
    }

    /// Total virtual rows under `mode`.
    #[must_use]
    pub const fn total_rows(&self, mode: ViewMode) -> u32 {
        match mode {
            ViewMode::Split => self.total_split_rows,
            ViewMode::Unified => self.total_unified_rows,
        }
    }

    /// $O(\log B)$ lookup resolving `v_row` into `(block_idx, inner_row_offset)` (Law V).
    #[must_use]
    pub fn lookup_row(&self, mode: ViewMode, v_row: u32) -> Option<(usize, u32)> {
        if v_row >= self.total_rows(mode) {
            return None;
        }
        let b_idx = self
            .blocks
            .partition_point(|b| b.cum_top(mode).saturating_add(b.rows(mode)) <= v_row);
        let blk = self.blocks.get(b_idx)?;
        let inner = v_row.saturating_sub(blk.cum_top(mode));
        if inner < blk.rows(mode) {
            Some((b_idx, inner))
        } else {
            None
        }
    }

    /// Toggle expansion of a `CollapsedGap` block and recompute prefix sums in $O(B)$ (Law V).
    pub fn toggle_fold(&mut self, block_idx: usize) -> bool {
        let Some(blk) = self.blocks.get_mut(block_idx) else {
            return false;
        };
        let BlockKind::CollapsedGap {
            line_count,
            ref mut expanded,
            ..
        } = blk.kind
        else {
            return false;
        };
        *expanded = !*expanded;
        let rows = if *expanded { line_count.max(1) } else { 1 };
        blk.unified_rows = rows;
        blk.split_rows = rows;
        self.recompute_prefix_sums();
        true
    }

    /// Top virtual row of hunk `hunk_pos` under `mode`.
    #[must_use]
    pub fn hunk_top_row(&self, mode: ViewMode, hunk_pos: usize) -> Option<u32> {
        let entry = self.hunk_table.get(hunk_pos)?;
        let blk = self.blocks.get(entry.block_idx as usize)?;
        Some(blk.cum_top(mode))
    }

    /// Top virtual row of file `file_idx` under `mode`.
    #[must_use]
    pub fn file_top_row(&self, mode: ViewMode, file_idx: usize) -> Option<u32> {
        let b_idx = self.file_start_blocks.get(file_idx).copied()?;
        let blk = self.blocks.get(b_idx as usize)?;
        Some(blk.cum_top(mode))
    }

    fn push_block(&mut self, file_idx: u32, kind: BlockKind, u_rows: u32, s_rows: u32) {
        let blk = BlockSummary {
            file_idx,
            kind,
            unified_rows: u_rows,
            split_rows: s_rows,
            cum_unified_top: self.total_unified_rows,
            cum_split_top: self.total_split_rows,
        };
        self.total_unified_rows = self.total_unified_rows.saturating_add(u_rows);
        self.total_split_rows = self.total_split_rows.saturating_add(s_rows);
        self.blocks.push(blk);
    }

    fn recompute_prefix_sums(&mut self) {
        let mut u_sum = 0u32;
        let mut s_sum = 0u32;
        for blk in &mut self.blocks {
            blk.cum_unified_top = u_sum;
            blk.cum_split_top = s_sum;
            u_sum = u_sum.saturating_add(blk.unified_rows);
            s_sum = s_sum.saturating_add(blk.split_rows);
        }
        self.total_unified_rows = u_sum;
        self.total_split_rows = s_sum;
    }

    fn append_file_blocks(&mut self, file_idx: u32, file: &FileDiff) {
        let FilePayload::Text(ref txt) = file.payload else {
            self.push_block(file_idx, BlockKind::FileNotice, 1, 1);
            return;
        };
        if txt.hunks.is_empty() {
            self.push_block(file_idx, BlockKind::FileNotice, 1, 1);
            return;
        }
        let has_full = !txt.old_lines.is_empty() && !txt.new_lines.is_empty();
        let mut prev_old_end = 0u32;
        let mut prev_new_end = 0u32;
        for (h_i, hunk) in txt.hunks.iter().enumerate() {
            let h_old_lo = hunk.old_start.saturating_sub(1);
            let h_new_lo = hunk.new_start.saturating_sub(1);
            if has_full && h_i > 0 && h_old_lo > prev_old_end && h_new_lo > prev_new_end {
                let gap = h_old_lo.saturating_sub(prev_old_end);
                self.push_block(
                    file_idx,
                    BlockKind::CollapsedGap {
                        old_start: prev_old_end,
                        new_start: prev_new_end,
                        line_count: gap,
                        expanded: false,
                    },
                    1,
                    1,
                );
            }
            let hunk_idx = u32::try_from(h_i).unwrap_or(u32::MAX);
            let block_idx = u32::try_from(self.blocks.len()).unwrap_or(u32::MAX);
            self.hunk_table.push(HunkEntry {
                file_idx,
                hunk_idx,
                block_idx,
            });
            self.push_block(file_idx, BlockKind::HunkHeader { hunk_idx }, 1, 1);
            self.append_hunk_line_blocks(file_idx, hunk_idx, hunk);
            prev_old_end = h_old_lo.saturating_add(hunk.old_count);
            prev_new_end = h_new_lo.saturating_add(hunk.new_count);
            self.max_lineno = self.max_lineno.max(prev_old_end).max(prev_new_end);
        }
    }

    fn append_hunk_line_blocks(&mut self, file_idx: u32, hunk_idx: u32, hunk: &Hunk) {
        let lines = &hunk.lines;
        let mut i = 0usize;
        while i < lines.len() {
            let ctx_n = count_origin_run(lines, i, LineOrigin::Context);
            if ctx_n > 0 {
                let cnt = u32::try_from(ctx_n).unwrap_or(u32::MAX);
                let kind = BlockKind::HunkContextRun {
                    hunk_idx,
                    line_start: u32::try_from(i).unwrap_or(u32::MAX),
                    line_count: cnt,
                };
                self.push_block(file_idx, kind, cnt, cnt);
                i = i.saturating_add(ctx_n);
                continue;
            }
            let del_start = i;
            let del_n = count_origin_run(lines, i, LineOrigin::Deletion);
            i = i.saturating_add(del_n);
            let add_start = i;
            let add_n = count_origin_run(lines, i, LineOrigin::Addition);
            i = i.saturating_add(add_n);
            let del_count = u32::try_from(del_n).unwrap_or(u32::MAX);
            let add_count = u32::try_from(add_n).unwrap_or(u32::MAX);
            let u_rows = del_count.saturating_add(add_count);
            if u_rows > 0 {
                let kind = BlockKind::HunkChangeRun {
                    hunk_idx,
                    del_start: u32::try_from(del_start).unwrap_or(u32::MAX),
                    del_count,
                    add_start: u32::try_from(add_start).unwrap_or(u32::MAX),
                    add_count,
                };
                self.push_block(file_idx, kind, u_rows, del_count.max(add_count));
            }
        }
    }
}

fn count_origin_run(lines: &[DiffLine], start: usize, origin: LineOrigin) -> usize {
    let mut n = 0usize;
    while lines
        .get(start.saturating_add(n))
        .is_some_and(|l| l.origin == origin)
    {
        n = n.saturating_add(1);
    }
    n
}
