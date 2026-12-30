//! Indentation-aware hunk slider canonicalization and 1-based git hunk coalescing
//! (RFC-0003 §2.2).

use crate::model::{ContextRadius, DiffLine, EditOp, Hunk, LineId, LineOrigin, git_hunk_start};
use crate::myers::push_op;

fn line_indent_score(line: &[u8]) -> (bool, usize) {
    let mut spaces = 0usize;
    for &b in line {
        match b {
            b' ' => spaces = spaces.saturating_add(1),
            b'\t' => spaces = spaces.saturating_add(4),
            b'\r' => {}
            _ => return (false, spaces),
        }
    }
    (true, 0)
}

fn boundary_score(lines: &[&[u8]], split_pos: usize) -> i32 {
    let prev = split_pos.checked_sub(1).and_then(|i| lines.get(i).copied());
    let next = lines.get(split_pos).copied();
    let (prev_blank, prev_ind) = prev.map_or((true, 0), line_indent_score);
    let (next_blank, next_ind) = next.map_or((true, 0), line_indent_score);
    let mut score: i32 = 0;
    if prev_blank {
        score = score.saturating_add(12);
    }
    if next_blank {
        score = score.saturating_add(6);
    }
    if prev_ind > next_ind {
        score = score.saturating_add(4);
    }
    score.saturating_sub(i32::try_from(next_ind.min(100)).unwrap_or(100))
}

fn cluster_slide_bounds(
    ids: &[LineId],
    flags: &[bool],
    start: usize,
    end: usize,
) -> (usize, usize) {
    let n = flags.len();
    let len = end.saturating_sub(start);
    let mut earliest = start;
    while earliest > 0 {
        let prev = earliest.saturating_sub(1);
        let mirror = end
            .saturating_sub(1)
            .saturating_sub(start.saturating_sub(earliest));
        if flags.get(prev).copied().unwrap_or(true) || ids.get(prev) != ids.get(mirror) {
            break;
        }
        earliest = prev;
    }
    let mut latest = start;
    while latest.saturating_add(len) < n {
        let next = latest.saturating_add(len);
        if flags.get(next).copied().unwrap_or(true) || ids.get(latest) != ids.get(next) {
            break;
        }
        latest = latest.saturating_add(1);
    }
    (earliest, latest)
}

fn best_cluster_position(raw_lines: &[&[u8]], earliest: usize, latest: usize, len: usize) -> usize {
    let mut best_pos = latest;
    let mut best_score = boundary_score(raw_lines, latest)
        .saturating_add(boundary_score(raw_lines, latest.saturating_add(len)));
    let mut cand = earliest;
    while cand <= latest {
        let sc = boundary_score(raw_lines, cand)
            .saturating_add(boundary_score(raw_lines, cand.saturating_add(len)));
        if sc >= best_score {
            best_score = sc;
            best_pos = cand;
        }
        cand = cand.saturating_add(1);
    }
    best_pos
}

fn set_flag_range(flags: &mut [bool], start: usize, end: usize, val: bool) {
    for idx in start..end {
        if let Some(slot) = flags.get_mut(idx) {
            *slot = val;
        }
    }
}

fn slide_flags(ids: &[LineId], raw_lines: &[&[u8]], flags: &mut [bool]) {
    let n = flags.len();
    let mut i = 0;
    while i < n {
        if !flags.get(i).copied().unwrap_or(false) {
            i = i.saturating_add(1);
            continue;
        }
        let start = i;
        let mut end = i;
        while end < n && flags.get(end).copied().unwrap_or(false) {
            end = end.saturating_add(1);
        }
        let (earliest, latest) = cluster_slide_bounds(ids, flags, start, end);
        let len = end.saturating_sub(start);
        if earliest < latest {
            let best_pos = best_cluster_position(raw_lines, earliest, latest, len);
            set_flag_range(flags, start, end, false);
            set_flag_range(flags, best_pos, best_pos.saturating_add(len), true);
            i = best_pos.saturating_add(len).max(start.saturating_add(1));
        } else {
            i = end;
        }
    }
}

fn rebuild_ops_from_flags(old_del: &[bool], new_add: &[bool]) -> Vec<EditOp> {
    let mut ops = Vec::new();
    let mut oi = 0usize;
    let mut ni = 0usize;
    while oi < old_del.len() || ni < new_add.len() {
        let ds = oi;
        while oi < old_del.len() && old_del.get(oi).copied().unwrap_or(false) {
            oi = oi.saturating_add(1);
        }
        if oi > ds {
            push_op(
                &mut ops,
                EditOp::Delete {
                    old_start: u32::try_from(ds).unwrap_or(u32::MAX),
                    len: u32::try_from(oi.saturating_sub(ds)).unwrap_or(u32::MAX),
                },
            );
        }
        let ns = ni;
        while ni < new_add.len() && new_add.get(ni).copied().unwrap_or(false) {
            ni = ni.saturating_add(1);
        }
        if ni > ns {
            push_op(
                &mut ops,
                EditOp::Insert {
                    new_start: u32::try_from(ns).unwrap_or(u32::MAX),
                    len: u32::try_from(ni.saturating_sub(ns)).unwrap_or(u32::MAX),
                },
            );
        }
        let (ks, kns) = (oi, ni);
        while oi < old_del.len()
            && ni < new_add.len()
            && !old_del.get(oi).copied().unwrap_or(true)
            && !new_add.get(ni).copied().unwrap_or(true)
        {
            oi = oi.saturating_add(1);
            ni = ni.saturating_add(1);
        }
        if oi > ks {
            push_op(
                &mut ops,
                EditOp::Keep {
                    old_start: u32::try_from(ks).unwrap_or(u32::MAX),
                    new_start: u32::try_from(kns).unwrap_or(u32::MAX),
                    len: u32::try_from(oi.saturating_sub(ks)).unwrap_or(u32::MAX),
                },
            );
        }
    }
    ops
}

/// Indentation-aware slider canonicalization over ambiguous pure insertion/deletion clusters.
#[must_use]
pub fn slide_ambiguous_clusters(
    old_ids: &[LineId],
    new_ids: &[LineId],
    old_lines: &[&[u8]],
    new_lines: &[&[u8]],
    ops: &[EditOp],
) -> Vec<EditOp> {
    let mut old_del = vec![false; old_ids.len()];
    let mut new_add = vec![false; new_ids.len()];
    for &op in ops {
        match op {
            EditOp::Keep { .. } => {}
            EditOp::Delete { old_start, len } => {
                let s = old_start as usize;
                set_flag_range(&mut old_del, s, s.saturating_add(len as usize), true);
            }
            EditOp::Insert { new_start, len } => {
                let s = new_start as usize;
                set_flag_range(&mut new_add, s, s.saturating_add(len as usize), true);
            }
        }
    }
    slide_flags(old_ids, old_lines, &mut old_del);
    slide_flags(new_ids, new_lines, &mut new_add);
    rebuild_ops_from_flags(&old_del, &new_add)
}

fn find_header_context(old_lines: &[&[u8]], before_idx: usize) -> Option<String> {
    let mut i = before_idx;
    let limit = before_idx.saturating_sub(200);
    while i > limit {
        i = i.saturating_sub(1);
        let Some(raw) = old_lines.get(i).copied() else {
            continue;
        };
        if matches!(raw.first().copied(), Some(b'A'..=b'Z' | b'a'..=b'z' | b'_')) {
            let text = String::from_utf8_lossy(raw);
            let clean = collet_term::sanitize(text.trim_end());
            if !clean.is_empty() {
                return Some(clean);
            }
        }
    }
    None
}

struct HunkBuilder<'a> {
    old_lines: &'a [&'a [u8]],
    new_lines: &'a [&'a [u8]],
    old_eof_nl: bool,
    new_eof_nl: bool,
    old_lo: usize,
    old_hi: usize,
    new_lo: usize,
    new_hi: usize,
    adds: u32,
    dels: u32,
    lines: Vec<DiffLine>,
}

impl<'a> HunkBuilder<'a> {
    fn new(
        old_lines: &'a [&'a [u8]],
        new_lines: &'a [&'a [u8]],
        old_eof_nl: bool,
        new_eof_nl: bool,
        old_lo: usize,
        new_lo: usize,
    ) -> Self {
        Self {
            old_lines,
            new_lines,
            old_eof_nl,
            new_eof_nl,
            old_lo,
            old_hi: old_lo,
            new_lo,
            new_hi: new_lo,
            adds: 0,
            dels: 0,
            lines: Vec::new(),
        }
    }

    fn push_context(&mut self, o_start: usize, n_start: usize, len: usize) {
        for k in 0..len {
            let oi = o_start.saturating_add(k);
            let ni = n_start.saturating_add(k);
            let content = self.new_lines.get(ni).copied().unwrap_or(&[]).to_vec();
            let eof_nl = (ni.saturating_add(1) < self.new_lines.len()) || self.new_eof_nl;
            self.lines.push(DiffLine {
                origin: LineOrigin::Context,
                old_lineno: Some(u32::try_from(oi.saturating_add(1)).unwrap_or(u32::MAX)),
                new_lineno: Some(u32::try_from(ni.saturating_add(1)).unwrap_or(u32::MAX)),
                content,
                eof_newline: eof_nl,
                emphasis: Vec::new(),
            });
        }
        self.old_hi = o_start.saturating_add(len);
        self.new_hi = n_start.saturating_add(len);
    }

    fn push_delete(&mut self, o_start: usize, len: usize) {
        for k in 0..len {
            let oi = o_start.saturating_add(k);
            let content = self.old_lines.get(oi).copied().unwrap_or(&[]).to_vec();
            let eof_nl = (oi.saturating_add(1) < self.old_lines.len()) || self.old_eof_nl;
            self.lines.push(DiffLine {
                origin: LineOrigin::Deletion,
                old_lineno: Some(u32::try_from(oi.saturating_add(1)).unwrap_or(u32::MAX)),
                new_lineno: None,
                content,
                eof_newline: eof_nl,
                emphasis: Vec::new(),
            });
        }
        self.old_hi = o_start.saturating_add(len);
        self.dels = self
            .dels
            .saturating_add(u32::try_from(len).unwrap_or(u32::MAX));
    }

    fn push_insert(&mut self, n_start: usize, len: usize) {
        for k in 0..len {
            let ni = n_start.saturating_add(k);
            let content = self.new_lines.get(ni).copied().unwrap_or(&[]).to_vec();
            let eof_nl = (ni.saturating_add(1) < self.new_lines.len()) || self.new_eof_nl;
            self.lines.push(DiffLine {
                origin: LineOrigin::Addition,
                old_lineno: None,
                new_lineno: Some(u32::try_from(ni.saturating_add(1)).unwrap_or(u32::MAX)),
                content,
                eof_newline: eof_nl,
                emphasis: Vec::new(),
            });
        }
        self.new_hi = n_start.saturating_add(len);
        self.adds = self
            .adds
            .saturating_add(u32::try_from(len).unwrap_or(u32::MAX));
    }

    fn finish(self) -> Hunk {
        let old_count = u32::try_from(self.old_hi.saturating_sub(self.old_lo)).unwrap_or(u32::MAX);
        let new_count = u32::try_from(self.new_hi.saturating_sub(self.new_lo)).unwrap_or(u32::MAX);
        let old_start = git_hunk_start(u32::try_from(self.old_lo).unwrap_or(u32::MAX), old_count);
        let new_start = git_hunk_start(u32::try_from(self.new_lo).unwrap_or(u32::MAX), new_count);
        Hunk {
            old_start,
            old_count,
            new_start,
            new_count,
            header_context: find_header_context(self.old_lines, self.old_lo),
            lines_added: self.adds,
            lines_deleted: self.dels,
            lines: self.lines,
        }
    }
}

struct Coalescer<'a> {
    old_lines: &'a [&'a [u8]],
    new_lines: &'a [&'a [u8]],
    old_eof_nl: bool,
    new_eof_nl: bool,
    ctx_n: usize,
    hunks: Vec<Hunk>,
    cur: Option<HunkBuilder<'a>>,
    pending_keep: Option<(usize, usize, usize)>,
    o_cursor: usize,
    n_cursor: usize,
}

impl<'a> Coalescer<'a> {
    fn set_leading_keep(&mut self, os: usize, ns: usize, len: usize) {
        let skip = len.saturating_sub(self.ctx_n);
        let kept = len.saturating_sub(skip);
        if kept > 0 {
            self.pending_keep = Some((os.saturating_add(skip), ns.saturating_add(skip), kept));
        } else {
            self.pending_keep = None;
        }
    }

    fn handle_keep(&mut self, os: usize, ns: usize, len: usize) {
        let merge_gap = self.ctx_n.saturating_mul(2);
        if self.cur.is_some() && len <= merge_gap {
            self.pending_keep = Some((os, ns, len));
        } else {
            if let Some(mut hb) = self.cur.take() {
                hb.push_context(os, ns, len.min(self.ctx_n));
                self.hunks.push(hb.finish());
            }
            self.set_leading_keep(os, ns, len);
        }
        self.o_cursor = os.saturating_add(len);
        self.n_cursor = ns.saturating_add(len);
    }

    fn ensure_builder(&mut self, fallback_o: usize, fallback_n: usize) -> &mut HunkBuilder<'a> {
        let pending = self.pending_keep.take();
        if self.cur.is_none() {
            let (lo_o, lo_n) = pending.map_or((fallback_o, fallback_n), |(ko, kn, _)| (ko, kn));
            self.cur = Some(HunkBuilder::new(
                self.old_lines,
                self.new_lines,
                self.old_eof_nl,
                self.new_eof_nl,
                lo_o,
                lo_n,
            ));
        }
        let hb = self.cur.get_or_insert_with(|| {
            HunkBuilder::new(
                self.old_lines,
                self.new_lines,
                self.old_eof_nl,
                self.new_eof_nl,
                fallback_o,
                fallback_n,
            )
        });
        if let Some((ko, kn, kl)) = pending {
            hb.push_context(ko, kn, kl);
        }
        hb
    }

    fn handle_delete(&mut self, os: usize, len: usize) {
        let n_cur = self.n_cursor;
        let hb = self.ensure_builder(os, n_cur);
        hb.push_delete(os, len);
        self.o_cursor = os.saturating_add(len);
    }

    fn handle_insert(&mut self, ns: usize, len: usize) {
        let o_cur = self.o_cursor;
        let hb = self.ensure_builder(o_cur, ns);
        hb.push_insert(ns, len);
        self.n_cursor = ns.saturating_add(len);
    }

    fn finish(mut self) -> Vec<Hunk> {
        if let Some(mut hb) = self.cur.take() {
            if let Some((ko, kn, kl)) = self.pending_keep.take() {
                hb.push_context(ko, kn, kl.min(self.ctx_n));
            }
            self.hunks.push(hb.finish());
        }
        self.hunks
    }
}

/// Coalesce an edit script into non-overlapping 1-based git hunks with `ctx` context lines.
#[must_use]
pub fn coalesce_hunks(
    old_lines: &[&[u8]],
    new_lines: &[&[u8]],
    old_eof_nl: bool,
    new_eof_nl: bool,
    ops: &[EditOp],
    ctx: ContextRadius,
) -> Vec<Hunk> {
    let mut c = Coalescer {
        old_lines,
        new_lines,
        old_eof_nl,
        new_eof_nl,
        ctx_n: ctx.as_usize(),
        hunks: Vec::new(),
        cur: None,
        pending_keep: None,
        o_cursor: 0,
        n_cursor: 0,
    };
    for &op in ops {
        match op {
            EditOp::Keep {
                old_start,
                new_start,
                len,
            } => c.handle_keep(old_start as usize, new_start as usize, len as usize),
            EditOp::Delete { old_start, len } => c.handle_delete(old_start as usize, len as usize),
            EditOp::Insert { new_start, len } => c.handle_insert(new_start as usize, len as usize),
        }
    }
    c.finish()
}
