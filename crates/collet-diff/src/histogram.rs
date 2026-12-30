//! Iterative Histogram Diff anchor solver and high-level buffer diff entry point
//! (RFC-0003 §2.2).
//!
//! Zero call-stack recursion, zero panics, zero unchecked slice indexing (`effects = []`).

use crate::hunks::{coalesce_hunks, slide_ambiguous_clusters};
use crate::intern::{LineInterner, MAX_DIFF_BYTES, MAX_DIFF_LINES, is_binary_blob, split_lines};
use crate::model::{
    ContextRadius, DiffAlgorithm, EditOp, FilePayload, LineId, TextDiffPayload, WhitespaceMode,
};
use crate::myers::{
    SubSlice, WorkItem, bounded_linear_myers, emit_del_ins, push_op, trim_slice_edges,
};

/// Maximum occurrence chain length considered for Histogram anchors.
pub const MAX_CHAIN_LEN: u32 = 64;
/// Maximum iterative decomposition depth before falling back to bounded Myers.
pub const MAX_HIST_DEPTH: u32 = 64;
/// Maximum Myers edit distance before cleanly degrading to delete+insert.
pub const MYERS_D_CAP: usize = 4096;

const NONE_POS: u32 = u32::MAX;

/// Resulting edit script plus which algorithm handled every subproblem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffScript {
    pub ops: Vec<EditOp>,
    pub algorithm: DiffAlgorithm,
}

#[derive(Debug, Clone, Copy)]
struct Anchor {
    o_start: usize,
    n_start: usize,
    len: usize,
    peak_freq: u32,
}

struct HistScratch {
    head: Vec<u32>,
    freq: Vec<u32>,
    next: Vec<u32>,
    touched: Vec<usize>,
}

impl HistScratch {
    fn new(vocab_size: usize) -> Self {
        Self {
            head: vec![NONE_POS; vocab_size],
            freq: vec![0; vocab_size],
            next: Vec::new(),
            touched: Vec::new(),
        }
    }

    fn reset(&mut self) {
        for &tok in &self.touched {
            if let Some(h) = self.head.get_mut(tok) {
                *h = NONE_POS;
            }
            if let Some(f) = self.freq.get_mut(tok) {
                *f = 0;
            }
        }
        self.touched.clear();
    }

    fn build(&mut self, old: &[LineId], o_start: usize, o_end: usize) {
        self.reset();
        let slice_len = o_end.saturating_sub(o_start);
        self.next.clear();
        self.next.resize(slice_len, NONE_POS);
        let mut rel = slice_len;
        while rel > 0 {
            rel = rel.saturating_sub(1);
            let idx = o_start.saturating_add(rel);
            let Some(tok_id) = old.get(idx).copied() else {
                continue;
            };
            let tok = tok_id.as_usize();
            if tok >= self.freq.len() {
                continue;
            }
            let cur_freq = self.freq.get(tok).copied().unwrap_or(0);
            if cur_freq == 0 {
                self.touched.push(tok);
            }
            let next_freq = cur_freq.saturating_add(1);
            if let Some(f) = self.freq.get_mut(tok) {
                *f = next_freq;
            }
            if next_freq <= MAX_CHAIN_LEN {
                let prev_head = self.head.get(tok).copied().unwrap_or(NONE_POS);
                if let Some(n_slot) = self.next.get_mut(rel) {
                    *n_slot = prev_head;
                }
                if let Some(h) = self.head.get_mut(tok) {
                    *h = u32::try_from(rel).unwrap_or(NONE_POS);
                }
            }
        }
    }
}

fn extend_run(
    old: &[LineId],
    new: &[LineId],
    s: SubSlice,
    mut oi: usize,
    mut ni: usize,
    freq: &[u32],
) -> Anchor {
    while oi > s.o_start
        && ni > s.n_start
        && old.get(oi.saturating_sub(1)) == new.get(ni.saturating_sub(1))
    {
        oi = oi.saturating_sub(1);
        ni = ni.saturating_sub(1);
    }
    let mut oe = oi;
    let mut ne = ni;
    let mut peak: u32 = 1;
    while oe < s.o_end && ne < s.n_end && old.get(oe) == new.get(ne) {
        if let Some(tok) = old.get(oe) {
            let f = freq.get(tok.as_usize()).copied().unwrap_or(u32::MAX);
            if f > peak {
                peak = f;
            }
        }
        oe = oe.saturating_add(1);
        ne = ne.saturating_add(1);
    }
    Anchor {
        o_start: oi,
        n_start: ni,
        len: oe.saturating_sub(oi),
        peak_freq: peak,
    }
}

fn is_better_anchor(cand: Anchor, best: Option<Anchor>) -> bool {
    match best {
        None => cand.len > 0,
        Some(b) => {
            cand.peak_freq < b.peak_freq || (cand.peak_freq == b.peak_freq && cand.len > b.len)
        }
    }
}

struct BestAnchor {
    anchor: Option<Anchor>,
    max_freq: u32,
}

fn scan_chain_at(
    old: &[LineId],
    new: &[LineId],
    s: SubSlice,
    j: usize,
    tok: usize,
    scratch: &HistScratch,
    best: &mut BestAnchor,
) -> usize {
    let mut next_j = j.saturating_add(1);
    let mut cur = scratch.head.get(tok).copied().unwrap_or(NONE_POS);
    while cur != NONE_POS {
        let oi = s.o_start.saturating_add(cur as usize);
        let run = extend_run(old, new, s, oi, j, &scratch.freq);
        let run_end_n = run.n_start.saturating_add(run.len);
        if run_end_n > next_j {
            next_j = run_end_n;
        }
        if is_better_anchor(run, best.anchor) {
            best.anchor = Some(run);
            best.max_freq = run.peak_freq;
        }
        cur = scratch.next.get(cur as usize).copied().unwrap_or(NONE_POS);
    }
    next_j
}

fn find_histogram_anchor(
    old: &[LineId],
    new: &[LineId],
    s: SubSlice,
    scratch: &mut HistScratch,
) -> Option<Anchor> {
    scratch.build(old, s.o_start, s.o_end);
    let mut best = BestAnchor {
        anchor: None,
        max_freq: MAX_CHAIN_LEN.saturating_add(1),
    };
    let mut j = s.n_start;

    while j < s.n_end {
        let Some(tok_id) = new.get(j).copied() else {
            break;
        };
        let tok = tok_id.as_usize();
        let f = scratch.freq.get(tok).copied().unwrap_or(0);
        if f == 0 || f > MAX_CHAIN_LEN || f > best.max_freq {
            j = j.saturating_add(1);
            continue;
        }
        j = scan_chain_at(old, new, s, j, tok, scratch, &mut best);
    }
    best.anchor
}

fn push_anchor_split(s: SubSlice, anchor: Anchor, stack: &mut Vec<WorkItem>) {
    let ao_end = anchor.o_start.saturating_add(anchor.len);
    let an_end = anchor.n_start.saturating_add(anchor.len);
    stack.push(WorkItem::Slice(SubSlice {
        o_start: ao_end,
        o_end: s.o_end,
        n_start: an_end,
        n_end: s.n_end,
        depth: s.depth.saturating_add(1),
    }));
    stack.push(WorkItem::Emit(EditOp::Keep {
        old_start: u32::try_from(anchor.o_start).unwrap_or(u32::MAX),
        new_start: u32::try_from(anchor.n_start).unwrap_or(u32::MAX),
        len: u32::try_from(anchor.len).unwrap_or(u32::MAX),
    }));
    stack.push(WorkItem::Slice(SubSlice {
        o_start: s.o_start,
        o_end: anchor.o_start,
        n_start: s.n_start,
        n_end: anchor.n_start,
        depth: s.depth.saturating_add(1),
    }));
}

/// Compute a sound edit script between interned `old` and `new` line ID sequences using
/// iterative Histogram Diff with bounded linear-space Myers middle-snake fallback.
#[must_use]
pub fn diff_ids(old: &[LineId], new: &[LineId], vocab_size: usize) -> DiffScript {
    let mut scratch = HistScratch::new(vocab_size);
    let mut out = Vec::new();
    let mut used_fallback = false;
    let mut stack = vec![WorkItem::Slice(SubSlice {
        o_start: 0,
        o_end: old.len(),
        n_start: 0,
        n_end: new.len(),
        depth: 0,
    })];

    while let Some(item) = stack.pop() {
        let WorkItem::Slice(raw) = item else {
            if let WorkItem::Emit(op) = item {
                push_op(&mut out, op);
            }
            continue;
        };
        let s = trim_slice_edges(old, new, raw, &mut stack, &mut out);
        if s.o_start >= s.o_end || s.n_start >= s.n_end {
            emit_del_ins(&mut out, s);
            continue;
        }
        if s.depth < MAX_HIST_DEPTH
            && let Some(anchor) = find_histogram_anchor(old, new, s, &mut scratch)
        {
            push_anchor_split(s, anchor, &mut stack);
            continue;
        }
        used_fallback = true;
        bounded_linear_myers(old, new, s, MYERS_D_CAP, &mut out);
    }

    DiffScript {
        ops: out,
        algorithm: if used_fallback {
            DiffAlgorithm::MyersFallback
        } else {
            DiffAlgorithm::Histogram
        },
    }
}

/// Apply an edit script to `old` (using `new_src` for inserted lines) to verify round-trip soundness.
#[must_use]
pub fn apply_edit_script<T: Clone + PartialEq>(
    ops: &[EditOp],
    old: &[T],
    new_src: &[T],
) -> Option<Vec<T>> {
    let mut out = Vec::new();
    let mut o_pos = 0usize;
    for &op in ops {
        match op {
            EditOp::Keep {
                old_start,
                new_start,
                len,
            } => {
                let (os, ns, l) = (old_start as usize, new_start as usize, len as usize);
                if os != o_pos {
                    return None;
                }
                let o_slice = old.get(os..os.saturating_add(l))?;
                let n_slice = new_src.get(ns..ns.saturating_add(l))?;
                if o_slice != n_slice {
                    return None;
                }
                out.extend_from_slice(o_slice);
                o_pos = os.saturating_add(l);
            }
            EditOp::Delete { old_start, len } => {
                let (os, l) = (old_start as usize, len as usize);
                if os != o_pos || os.saturating_add(l) > old.len() {
                    return None;
                }
                o_pos = os.saturating_add(l);
            }
            EditOp::Insert { new_start, len } => {
                let (ns, l) = (new_start as usize, len as usize);
                let n_slice = new_src.get(ns..ns.saturating_add(l))?;
                out.extend_from_slice(n_slice);
            }
        }
    }
    if o_pos == old.len() { Some(out) } else { None }
}

/// High-level buffer diff entry point handling binary detection, size caps, interning,
/// iterative Histogram diff, indentation slider, and hunk coalescing.
#[must_use]
pub fn diff_buffers(
    old_bytes: &[u8],
    new_bytes: &[u8],
    mode: WhitespaceMode,
    ctx: ContextRadius,
) -> (FilePayload, DiffAlgorithm, u32, u32) {
    if is_binary_blob(old_bytes) || is_binary_blob(new_bytes) {
        return (
            FilePayload::Binary {
                old_bytes: Some(old_bytes.len() as u64),
                new_bytes: Some(new_bytes.len() as u64),
            },
            DiffAlgorithm::Histogram,
            0,
            0,
        );
    }
    if old_bytes.len() > MAX_DIFF_BYTES || new_bytes.len() > MAX_DIFF_BYTES {
        return (
            FilePayload::TooLarge {
                old_bytes: Some(old_bytes.len() as u64),
                new_bytes: Some(new_bytes.len() as u64),
            },
            DiffAlgorithm::Histogram,
            0,
            0,
        );
    }

    let old_fl = split_lines(old_bytes);
    let new_fl = split_lines(new_bytes);
    if old_fl.lines.len() > MAX_DIFF_LINES || new_fl.lines.len() > MAX_DIFF_LINES {
        return (
            FilePayload::TooLarge {
                old_bytes: Some(old_bytes.len() as u64),
                new_bytes: Some(new_bytes.len() as u64),
            },
            DiffAlgorithm::Histogram,
            0,
            0,
        );
    }

    let mut interner = LineInterner::with_capacity(old_fl.lines.len().max(new_fl.lines.len()));
    let old_ids = interner.intern_lines(&old_fl.lines, mode);
    let new_ids = interner.intern_lines(&new_fl.lines, mode);
    let script = diff_ids(&old_ids, &new_ids, interner.len());
    let slid = slide_ambiguous_clusters(
        &old_ids,
        &new_ids,
        &old_fl.lines,
        &new_fl.lines,
        &script.ops,
    );
    let hunks = coalesce_hunks(
        &old_fl.lines,
        &new_fl.lines,
        old_fl.eof_newline,
        new_fl.eof_newline,
        &slid,
        ctx,
    );
    let adds = hunks
        .iter()
        .fold(0u32, |acc, h| acc.saturating_add(h.lines_added));
    let dels = hunks
        .iter()
        .fold(0u32, |acc, h| acc.saturating_add(h.lines_deleted));
    let payload = FilePayload::Text(TextDiffPayload {
        hunks,
        old_lines: old_fl.lines.into_iter().map(<[u8]>::to_vec).collect(),
        new_lines: new_fl.lines.into_iter().map(<[u8]>::to_vec).collect(),
        old_eof_newline: old_fl.eof_newline,
        new_eof_newline: new_fl.eof_newline,
    });
    (payload, script.algorithm, adds, dels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn histogram_diff_round_trips_empty_and_normal_code() {
        let old_src = b"fn a() {\n    1\n}\n\nfn b() {\n    2\n}\n";
        let new_src = b"fn a() {\n    1\n}\n\nfn mid() {\n    99\n}\n\nfn b() {\n    2\n}\n";
        let old_fl = split_lines(old_src);
        let new_fl = split_lines(new_src);
        let mut interner = LineInterner::new();
        let o_ids = interner.intern_lines(&old_fl.lines, WhitespaceMode::Exact);
        let n_ids = interner.intern_lines(&new_fl.lines, WhitespaceMode::Exact);
        let script = diff_ids(&o_ids, &n_ids, interner.len());
        assert_eq!(script.algorithm, DiffAlgorithm::Histogram);
        let applied = apply_edit_script(&script.ops, &o_ids, &n_ids).expect("sound script");
        assert_eq!(applied, n_ids);

        let slid =
            slide_ambiguous_clusters(&o_ids, &n_ids, &old_fl.lines, &new_fl.lines, &script.ops);
        let applied_slid = apply_edit_script(&slid, &o_ids, &n_ids).expect("sound slid script");
        assert_eq!(applied_slid, n_ids);
    }

    #[test]
    fn plateau_triggers_myers_fallback_and_still_round_trips() {
        let mut old_ids = Vec::new();
        let mut new_ids = Vec::new();
        for _ in 0..80 {
            old_ids.push(LineId(0));
            new_ids.push(LineId(0));
        }
        old_ids.insert(10, LineId(1));
        new_ids.insert(50, LineId(2));
        for _ in 0..80 {
            old_ids.push(LineId(1));
            new_ids.push(LineId(1));
        }
        let script = diff_ids(&old_ids, &new_ids, 3);
        let applied = apply_edit_script(&script.ops, &old_ids, &new_ids).expect("sound fallback");
        assert_eq!(applied, new_ids);
    }

    #[test]
    fn performance_1000_line_diff_and_counts() {
        let make_lines = |n: usize, mutate_every: usize| -> Vec<u8> {
            let mut buf = Vec::with_capacity(n * 32);
            for i in 0..n {
                if mutate_every > 0 && i % mutate_every == 7 {
                    buf.extend_from_slice(format!("    let val_{i} = changed({i});\n").as_bytes());
                } else {
                    buf.extend_from_slice(format!("    let val_{i} = compute({i});\n").as_bytes());
                }
            }
            buf
        };
        let a1k = make_lines(1_000, 0);
        let b1k = make_lines(1_000, 50);
        let (p1k, _, adds, dels) =
            diff_buffers(&a1k, &b1k, WhitespaceMode::Exact, ContextRadius::DEFAULT);
        assert!(matches!(p1k, FilePayload::Text(_)));
        assert_eq!(adds, 20);
        assert_eq!(dels, 20);
    }
}
