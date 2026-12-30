//! Temporal-causality and 3-color cycle-safe process forest projection (RFC-0002 §2.6, Law Group IV).
//!
//! Zero recursion (explicit work-stack), zero slice indexing, zero panics.
//! Mirrors `lean/Collet/Proc.lean` and is differentially verified against `collet-calc proc tree`.

use std::collections::{BTreeMap, BTreeSet};

use crate::types::{ProcessRef, ValidPid};

/// Input node for process tree construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeNode {
    pub id: ProcessRef,
    pub ppid: Option<ValidPid>,
}

/// Resolved parent-child edge emitted by [`build_forest`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForestEdge {
    pub child: ProcessRef,
    pub parent: Option<ProcessRef>,
}

/// Flattened preorder display row with parent link, depth, and box-drawing prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub id: ProcessRef,
    pub parent: Option<ProcessRef>,
    pub depth: u16,
    pub prefix: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Color {
    Unvisited,
    Visiting,
    Visited,
}

fn find_causal_parent(
    child: TreeNode,
    pid_index: &BTreeMap<ValidPid, ProcessRef>,
) -> Option<ProcessRef> {
    let ppid = child.ppid?;
    let &par = pid_index.get(&ppid)?;
    if par.pid != child.id.pid && par.start_ticks <= child.id.start_ticks {
        Some(par)
    } else {
        None
    }
}

fn trace_and_sever_cycle(
    start_idx: usize,
    max_steps: usize,
    edges: &mut [ForestEdge],
    ref_to_idx: &BTreeMap<ProcessRef, usize>,
    colors: &mut [Color],
    path: &mut Vec<usize>,
) {
    path.clear();
    let mut cur_idx = start_idx;
    let mut steps: usize = 0;
    while steps <= max_steps {
        if let Some(slot) = colors.get_mut(cur_idx) {
            *slot = Color::Visiting;
        }
        path.push(cur_idx);
        let Some(par_ref) = edges.get(cur_idx).and_then(|e| e.parent) else {
            break;
        };
        let Some(&par_idx) = ref_to_idx.get(&par_ref) else {
            break;
        };
        match colors.get(par_idx).copied() {
            Some(Color::Visiting) => {
                if let Some(e) = edges.get_mut(cur_idx) {
                    e.parent = None;
                }
                break;
            }
            Some(Color::Unvisited) => {
                cur_idx = par_idx;
                steps += 1;
            }
            Some(Color::Visited) | None => break,
        }
    }
    for &idx in path.iter() {
        if let Some(slot) = colors.get_mut(idx) {
            *slot = Color::Visited;
        }
    }
}

/// Build the temporally causal, 3-color cycle-free parent table for `nodes`.
///
/// Matches `Collet.Proc.buildForest` edge-for-edge (including exact cycle-severing points).
#[must_use]
pub fn build_forest(nodes: &[TreeNode]) -> Vec<ForestEdge> {
    // First-match PID lookup mirrors Lean's `findNodeByPid`.
    let mut pid_index: BTreeMap<ValidPid, ProcessRef> = BTreeMap::new();
    for node in nodes {
        pid_index.entry(node.id.pid).or_insert(node.id);
    }

    let mut edges: Vec<ForestEdge> = nodes
        .iter()
        .map(|&n| ForestEdge {
            child: n.id,
            parent: find_causal_parent(n, &pid_index),
        })
        .collect();

    let mut ref_to_idx: BTreeMap<ProcessRef, usize> = BTreeMap::new();
    for (idx, edge) in edges.iter().enumerate() {
        ref_to_idx.entry(edge.child).or_insert(idx);
    }

    let mut colors = vec![Color::Unvisited; edges.len()];
    let mut path: Vec<usize> = Vec::new();
    let max_steps = edges.len().saturating_add(1);

    let mut start_idx: usize = 0;
    while start_idx < edges.len() {
        if colors.get(start_idx).copied() == Some(Color::Unvisited) {
            trace_and_sever_cycle(
                start_idx,
                max_steps,
                &mut edges,
                &ref_to_idx,
                &mut colors,
                &mut path,
            );
        }
        start_idx += 1;
    }

    edges
}

struct StackFrame {
    id: ProcessRef,
    parent: Option<ProcessRef>,
    depth: u16,
    is_last: bool,
    ancestors_continue: Vec<bool>,
}

fn build_connector(depth: u16, is_last: bool, ancestors_continue: &[bool]) -> String {
    if depth == 0 {
        return String::new();
    }
    let mut out = String::with_capacity(usize::from(depth).saturating_mul(3));
    for &cont in ancestors_continue {
        if cont {
            out.push_str("│  ");
        } else {
            out.push_str("   ");
        }
    }
    if is_last {
        out.push_str("└─ ");
    } else {
        out.push_str("├─ ");
    }
    out
}

fn push_subtree_iterative(
    root: ProcessRef,
    children_map: &BTreeMap<ProcessRef, Vec<ProcessRef>>,
    emitted: &mut BTreeSet<ProcessRef>,
    out: &mut Vec<TreeRow>,
) {
    let mut stack: Vec<StackFrame> = vec![StackFrame {
        id: root,
        parent: None,
        depth: 0,
        is_last: true,
        ancestors_continue: Vec::new(),
    }];

    while let Some(frame) = stack.pop() {
        if !emitted.insert(frame.id) {
            continue;
        }
        let prefix = build_connector(frame.depth, frame.is_last, &frame.ancestors_continue);
        out.push(TreeRow {
            id: frame.id,
            parent: frame.parent,
            depth: frame.depth,
            prefix,
        });
        let Some(kids) = children_map.get(&frame.id) else {
            continue;
        };
        let next_depth = frame.depth.saturating_add(1);
        let mut child_ancestors = frame.ancestors_continue;
        if frame.depth > 0 {
            child_ancestors.push(!frame.is_last);
        }
        let total = kids.len();
        for (pos, &kid) in kids.iter().enumerate().rev() {
            stack.push(StackFrame {
                id: kid,
                parent: Some(frame.id),
                depth: next_depth,
                is_last: pos + 1 == total,
                ancestors_continue: child_ancestors.clone(),
            });
        }
    }
}

/// Flatten `edges` iteratively in preorder into [`TreeRow`]s with box-drawing connectors.
///
/// Mirrors `Collet.Proc.flattenForest` exactly in `(id, parent, depth)` sequence.
#[must_use]
pub fn flatten_forest(edges: &[ForestEdge]) -> Vec<TreeRow> {
    let mut children_map: BTreeMap<ProcessRef, Vec<ProcessRef>> = BTreeMap::new();
    let mut roots: Vec<ProcessRef> = Vec::new();
    for edge in edges {
        match edge.parent {
            None => roots.push(edge.child),
            Some(p) => children_map.entry(p).or_default().push(edge.child),
        }
    }

    let mut emitted: BTreeSet<ProcessRef> = BTreeSet::new();
    let mut rows: Vec<TreeRow> = Vec::with_capacity(edges.len());

    for root in roots {
        if !emitted.contains(&root) {
            push_subtree_iterative(root, &children_map, &mut emitted, &mut rows);
        }
    }
    for edge in edges {
        if !emitted.contains(&edge.child) {
            push_subtree_iterative(edge.child, &children_map, &mut emitted, &mut rows);
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::StartTicks;

    #[test]
    fn severs_younger_imposter_parent_and_same_tick_cycles() {
        let a = ProcessRef::new(ValidPid::clamped(10), StartTicks(100));
        let b = ProcessRef::new(ValidPid::clamped(20), StartTicks(100));
        let c = ProcessRef::new(ValidPid::clamped(30), StartTicks(100));
        let imposter = ProcessRef::new(ValidPid::clamped(40), StartTicks(999));
        let old_child = ProcessRef::new(ValidPid::clamped(50), StartTicks(50));

        let nodes = vec![
            TreeNode {
                id: a,
                ppid: Some(b.pid),
            },
            TreeNode {
                id: b,
                ppid: Some(c.pid),
            },
            TreeNode {
                id: c,
                ppid: Some(a.pid),
            },
            TreeNode {
                id: imposter,
                ppid: Some(imposter.pid),
            },
            TreeNode {
                id: old_child,
                ppid: Some(imposter.pid),
            },
        ];

        let edges = build_forest(&nodes);
        let flat = flatten_forest(&edges);
        assert_eq!(flat.len(), 5);
        // `old_child` must NOT be parented under younger `imposter`.
        let old_row = flat.iter().find(|r| r.id == old_child).expect("old_child");
        assert_eq!(old_row.parent, None);
        assert_eq!(old_row.depth, 0);
        // Cycle A -> B -> C -> A is broken into root C -> B -> A.
        let c_row = flat.iter().find(|r| r.id == c).expect("c");
        let b_row = flat.iter().find(|r| r.id == b).expect("b");
        let a_row = flat.iter().find(|r| r.id == a).expect("a");
        assert_eq!(c_row.depth, 0);
        assert_eq!(b_row.depth, 1);
        assert_eq!(b_row.prefix, "└─ ");
        assert_eq!(a_row.depth, 2);
        assert_eq!(a_row.prefix, "   └─ ");
    }
}
