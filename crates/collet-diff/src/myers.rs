//! Bounded linear-space Myers middle-snake fallback and shared edit-script helpers
//! (RFC-0003 §2.2).
//!
//! Strictly iterative (explicit work stack), zero panics, zero unchecked indexing.

use crate::model::{EditOp, LineId};

/// Subproblem coordinate range `[o_start..o_end)` vs `[n_start..n_end)`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SubSlice {
    pub(crate) o_start: usize,
    pub(crate) o_end: usize,
    pub(crate) n_start: usize,
    pub(crate) n_end: usize,
    pub(crate) depth: u32,
}

/// Explicit iterative work-stack entry.
#[derive(Debug, Clone, Copy)]
pub(crate) enum WorkItem {
    Slice(SubSlice),
    Emit(EditOp),
}

/// Length of the longest matching prefix of `s`.
pub(crate) fn common_prefix_len(old: &[LineId], new: &[LineId], s: SubSlice) -> usize {
    let max_len = s
        .o_end
        .saturating_sub(s.o_start)
        .min(s.n_end.saturating_sub(s.n_start));
    let mut k = 0;
    while k < max_len {
        if old.get(s.o_start.saturating_add(k)) == new.get(s.n_start.saturating_add(k)) {
            k = k.saturating_add(1);
        } else {
            break;
        }
    }
    k
}

/// Length of the longest matching suffix of `s`.
pub(crate) fn common_suffix_len(old: &[LineId], new: &[LineId], s: SubSlice) -> usize {
    let max_len = s
        .o_end
        .saturating_sub(s.o_start)
        .min(s.n_end.saturating_sub(s.n_start));
    let mut k = 0;
    while k < max_len {
        let oi = s.o_end.saturating_sub(1).saturating_sub(k);
        let ni = s.n_end.saturating_sub(1).saturating_sub(k);
        if old.get(oi) == new.get(ni) {
            k = k.saturating_add(1);
        } else {
            break;
        }
    }
    k
}

/// Append `op` to `out`, coalescing contiguous runs of the same operation kind.
pub(crate) fn push_op(out: &mut Vec<EditOp>, op: EditOp) {
    match (out.last_mut(), op) {
        (
            Some(EditOp::Keep {
                old_start: os1,
                new_start: ns1,
                len: l1,
            }),
            EditOp::Keep {
                old_start: os2,
                new_start: ns2,
                len: l2,
            },
        ) if os1.saturating_add(*l1) == os2 && ns1.saturating_add(*l1) == ns2 => {
            *l1 = l1.saturating_add(l2);
        }
        (
            Some(EditOp::Delete {
                old_start: os1,
                len: l1,
            }),
            EditOp::Delete {
                old_start: os2,
                len: l2,
            },
        ) if os1.saturating_add(*l1) == os2 => {
            *l1 = l1.saturating_add(l2);
        }
        (
            Some(EditOp::Insert {
                new_start: ns1,
                len: l1,
            }),
            EditOp::Insert {
                new_start: ns2,
                len: l2,
            },
        ) if ns1.saturating_add(*l1) == ns2 => {
            *l1 = l1.saturating_add(l2);
        }
        (_, other) => out.push(other),
    }
}

/// Emit raw delete-then-insert operations for `s`.
pub(crate) fn emit_del_ins(out: &mut Vec<EditOp>, s: SubSlice) {
    let o_len = s.o_end.saturating_sub(s.o_start);
    let n_len = s.n_end.saturating_sub(s.n_start);
    if o_len > 0 {
        push_op(
            out,
            EditOp::Delete {
                old_start: u32::try_from(s.o_start).unwrap_or(u32::MAX),
                len: u32::try_from(o_len).unwrap_or(u32::MAX),
            },
        );
    }
    if n_len > 0 {
        push_op(
            out,
            EditOp::Insert {
                new_start: u32::try_from(s.n_start).unwrap_or(u32::MAX),
                len: u32::try_from(n_len).unwrap_or(u32::MAX),
            },
        );
    }
}

/// Strip matching prefix/suffix from `s`, pushing suffix keep onto `stack`.
pub(crate) fn trim_slice_edges(
    old: &[LineId],
    new: &[LineId],
    mut s: SubSlice,
    stack: &mut Vec<WorkItem>,
    out: &mut Vec<EditOp>,
) -> SubSlice {
    let pre = common_prefix_len(old, new, s);
    if pre > 0 {
        push_op(
            out,
            EditOp::Keep {
                old_start: u32::try_from(s.o_start).unwrap_or(u32::MAX),
                new_start: u32::try_from(s.n_start).unwrap_or(u32::MAX),
                len: u32::try_from(pre).unwrap_or(u32::MAX),
            },
        );
        s.o_start = s.o_start.saturating_add(pre);
        s.n_start = s.n_start.saturating_add(pre);
    }
    let suf = common_suffix_len(old, new, s);
    if suf > 0 {
        let os = s.o_end.saturating_sub(suf);
        let ns = s.n_end.saturating_sub(suf);
        stack.push(WorkItem::Emit(EditOp::Keep {
            old_start: u32::try_from(os).unwrap_or(u32::MAX),
            new_start: u32::try_from(ns).unwrap_or(u32::MAX),
            len: u32::try_from(suf).unwrap_or(u32::MAX),
        }));
        s.o_end = os;
        s.n_end = ns;
    }
    s
}

#[derive(Debug, Clone, Copy)]
struct MiddleSnake {
    x_start: usize,
    y_start: usize,
    x_end: usize,
    y_end: usize,
}

fn v_index(k: isize, offset: usize) -> usize {
    let shifted = (offset as isize).saturating_add(k);
    usize::try_from(shifted).unwrap_or(0)
}

fn v_get(v: &[isize], k: isize, offset: usize) -> isize {
    v.get(v_index(k, offset)).copied().unwrap_or(0)
}

fn choose_start_x(v: &[isize], k: isize, d: isize, offset: usize) -> isize {
    let down = k == -d || (k != d && v_get(v, k - 1, offset) < v_get(v, k + 1, offset));
    if down {
        v_get(v, k + 1, offset)
    } else {
        v_get(v, k - 1, offset).saturating_add(1)
    }
}

struct MyersStep<'a> {
    old: &'a [LineId],
    new: &'a [LineId],
    n: usize,
    m: usize,
    delta: isize,
    offset: usize,
    d: isize,
}

fn extend_forward_snake(st: &MyersStep<'_>, mut x: isize, mut y: isize) -> (isize, isize) {
    while x >= 0
        && y >= 0
        && (x as usize) < st.n
        && (y as usize) < st.m
        && st.old.get(x as usize) == st.new.get(y as usize)
    {
        x = x.saturating_add(1);
        y = y.saturating_add(1);
    }
    (x, y)
}

fn extend_reverse_snake(st: &MyersStep<'_>, mut x: isize, mut y: isize) -> (isize, isize) {
    while x >= 0
        && y >= 0
        && (x as usize) < st.n
        && (y as usize) < st.m
        && st
            .old
            .get(st.n.saturating_sub(1).saturating_sub(x as usize))
            == st
                .new
                .get(st.m.saturating_sub(1).saturating_sub(y as usize))
    {
        x = x.saturating_add(1);
        y = y.saturating_add(1);
    }
    (x, y)
}

fn myers_forward_pass(st: &MyersStep<'_>, vf: &mut [isize], vr: &[isize]) -> Option<MiddleSnake> {
    let odd = (st.delta & 1) != 0;
    let mut k = -st.d;
    while k <= st.d {
        let x0 = choose_start_x(vf, k, st.d, st.offset);
        let y0 = x0.saturating_sub(k);
        let (x, y) = extend_forward_snake(st, x0, y0);
        if let Some(slot) = vf.get_mut(v_index(k, st.offset)) {
            *slot = x;
        }
        let rk = k.saturating_sub(st.delta);
        if odd && rk >= -(st.d - 1) && rk <= (st.d - 1) {
            let rx = v_get(vr, rk, st.offset);
            if x.saturating_add(rx) >= st.n as isize {
                return Some(MiddleSnake {
                    x_start: usize::try_from(x0).unwrap_or(0),
                    y_start: usize::try_from(y0).unwrap_or(0),
                    x_end: usize::try_from(x).unwrap_or(0),
                    y_end: usize::try_from(y).unwrap_or(0),
                });
            }
        }
        k = k.saturating_add(2);
    }
    None
}

fn myers_reverse_pass(st: &MyersStep<'_>, vf: &[isize], vr: &mut [isize]) -> Option<MiddleSnake> {
    let even = (st.delta & 1) == 0;
    let mut k = -st.d;
    while k <= st.d {
        let x0 = choose_start_x(vr, k, st.d, st.offset);
        let y0 = x0.saturating_sub(k);
        let (x, y) = extend_reverse_snake(st, x0, y0);
        if let Some(slot) = vr.get_mut(v_index(k, st.offset)) {
            *slot = x;
        }
        let fk = k.saturating_add(st.delta);
        if even && fk >= -st.d && fk <= st.d {
            let fx = v_get(vf, fk, st.offset);
            if fx.saturating_add(x) >= st.n as isize {
                let n_i = st.n as isize;
                let m_i = st.m as isize;
                return Some(MiddleSnake {
                    x_start: usize::try_from(n_i.saturating_sub(x)).unwrap_or(0),
                    y_start: usize::try_from(m_i.saturating_sub(y)).unwrap_or(0),
                    x_end: usize::try_from(n_i.saturating_sub(x0)).unwrap_or(0),
                    y_end: usize::try_from(m_i.saturating_sub(y0)).unwrap_or(0),
                });
            }
        }
        k = k.saturating_add(2);
    }
    None
}

fn find_middle_snake(old: &[LineId], new: &[LineId], d_cap: usize) -> Option<MiddleSnake> {
    let n = old.len();
    let m = new.len();
    let max_d = n.saturating_add(m).saturating_add(1) / 2;
    let limit = max_d.min(d_cap);
    let offset = limit.saturating_add(1);
    let v_len = offset.saturating_mul(2).saturating_add(1);
    let mut vf = vec![0isize; v_len];
    let mut vr = vec![0isize; v_len];
    let delta = (n as isize).saturating_sub(m as isize);

    for d_u in 0..=limit {
        let st = MyersStep {
            old,
            new,
            n,
            m,
            delta,
            offset,
            d: d_u as isize,
        };
        if let Some(snake) = myers_forward_pass(&st, &mut vf, &vr) {
            return Some(snake);
        }
        if let Some(snake) = myers_reverse_pass(&st, &vf, &mut vr) {
            return Some(snake);
        }
    }
    None
}

/// Iterative linear-space Hirschberg/Myers solver bounded by `d_cap`.
pub(crate) fn bounded_linear_myers(
    old: &[LineId],
    new: &[LineId],
    root: SubSlice,
    d_cap: usize,
    out: &mut Vec<EditOp>,
) {
    let mut stack = vec![WorkItem::Slice(root)];
    while let Some(item) = stack.pop() {
        let WorkItem::Slice(raw) = item else {
            if let WorkItem::Emit(op) = item {
                push_op(out, op);
            }
            continue;
        };
        let s = trim_slice_edges(old, new, raw, &mut stack, out);
        if s.o_start >= s.o_end || s.n_start >= s.n_end {
            emit_del_ins(out, s);
            continue;
        }
        let o_slice = old.get(s.o_start..s.o_end).unwrap_or(&[]);
        let n_slice = new.get(s.n_start..s.n_end).unwrap_or(&[]);
        let Some(snake) = find_middle_snake(o_slice, n_slice, d_cap) else {
            emit_del_ins(out, s);
            continue;
        };
        push_myers_split(s, snake, &mut stack, out);
    }
}

fn push_myers_split(
    s: SubSlice,
    snake: MiddleSnake,
    stack: &mut Vec<WorkItem>,
    out: &mut Vec<EditOp>,
) {
    let o_mid_s = s.o_start.saturating_add(snake.x_start);
    let o_mid_e = s.o_start.saturating_add(snake.x_end);
    let n_mid_s = s.n_start.saturating_add(snake.y_start);
    let n_mid_e = s.n_start.saturating_add(snake.y_end);
    let made_progress = (o_mid_s > s.o_start || n_mid_s > s.n_start)
        && (o_mid_e < s.o_end || n_mid_e < s.n_end || o_mid_e > o_mid_s);
    if !made_progress {
        emit_del_ins(out, s);
        return;
    }
    stack.push(WorkItem::Slice(SubSlice {
        o_start: o_mid_e,
        o_end: s.o_end,
        n_start: n_mid_e,
        n_end: s.n_end,
        depth: s.depth.saturating_add(1),
    }));
    if o_mid_e > o_mid_s {
        stack.push(WorkItem::Emit(EditOp::Keep {
            old_start: u32::try_from(o_mid_s).unwrap_or(u32::MAX),
            new_start: u32::try_from(n_mid_s).unwrap_or(u32::MAX),
            len: u32::try_from(o_mid_e.saturating_sub(o_mid_s)).unwrap_or(u32::MAX),
        }));
    }
    stack.push(WorkItem::Slice(SubSlice {
        o_start: s.o_start,
        o_end: o_mid_s,
        n_start: s.n_start,
        n_end: n_mid_s,
        depth: s.depth.saturating_add(1),
    }));
}
