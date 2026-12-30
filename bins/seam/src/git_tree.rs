//! Pure-Rust read-only git tree diffing (with subtree OID short-circuiting),
//! commit revspec / merge-base resolution, and bounded rename detection
//! (RFC-0003 §2.6, Issue #11).
//!
//! Zero subprocess forks (`0` `"process"` effects), `#![forbid(unsafe_code)]`,
//! zero panics, zero unchecked indexing.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;

use collet_diff::{ContextRadius, WhitespaceMode};
use gix_hash::ObjectId;
use gix_object::FindExt;
use gix_object::tree::EntryKind;
use gix_odb::Handle as OdbHandle;
use gix_ref::file::{ReferenceExt, Store as RefStore};

/// Single tracked blob entry extracted from a git tree or `.git/index`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobEntry {
    pub oid: ObjectId,
    pub mode_octal: u32,
}

/// Raw file-change record prior to diff computation and rename detection.
#[derive(Debug, Clone)]
pub struct RawFileChange {
    pub path: String,
    pub old_oid: Option<ObjectId>,
    pub new_oid: Option<ObjectId>,
    pub old_mode: Option<u32>,
    pub new_mode: Option<u32>,
    pub old_bytes: Option<Vec<u8>>,
    pub new_bytes: Option<Vec<u8>>,
}

/// Diff configuration passed into the git loader.
#[derive(Debug, Clone, Copy)]
pub struct DiffOpts {
    pub whitespace: WhitespaceMode,
    pub context: ContextRadius,
}

/// Check whether `rel_path` matches optional CLI pathspecs (exact match or directory prefix).
#[must_use]
pub fn matches_pathspecs(rel_path: &str, pathspecs: &[String]) -> bool {
    if pathspecs.is_empty() {
        return true;
    }
    pathspecs.iter().any(|spec| {
        let norm = spec.trim_start_matches("./").trim_end_matches('/');
        if norm.is_empty() || norm == "." {
            return true;
        }
        rel_path == norm
            || rel_path
                .strip_prefix(norm)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

/// Read raw blob bytes from the git object database.
pub fn read_blob(odb: &OdbHandle, oid: ObjectId) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    let blob = odb
        .find_blob(&oid, &mut buf)
        .map_err(|e| io::Error::other(format!("odb find_blob {oid}: {e}")))?;
    Ok(blob.data.to_vec())
}

/// Resolve a commit's root tree OID from any commit or tag OID.
pub fn commit_tree_oid(odb: &OdbHandle, oid: ObjectId) -> io::Result<ObjectId> {
    let mut buf = Vec::new();
    let mut cur = oid;
    for _ in 0..8 {
        let obj = odb
            .find(&cur, &mut buf)
            .map_err(|e| io::Error::other(format!("odb find {cur}: {e}")))?;
        match obj.kind {
            gix_object::Kind::Commit => {
                let mut commit = obj
                    .try_into_commit_iter()
                    .ok_or_else(|| io::Error::other("expected commit object"))?;
                return commit
                    .tree_id()
                    .map_err(|e| io::Error::other(format!("commit tree_id: {e}")));
            }
            gix_object::Kind::Tree => return Ok(cur),
            gix_object::Kind::Tag => {
                let tag = obj
                    .try_into_tag_iter()
                    .ok_or_else(|| io::Error::other("expected tag object"))?;
                cur = tag
                    .target_id()
                    .map_err(|e| io::Error::other(format!("tag target_id: {e}")))?;
            }
            gix_object::Kind::Blob => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "revspec resolved to a blob rather than a commit or tree",
                ));
            }
        }
    }
    Err(io::Error::other("tag peel depth exceeded"))
}

/// Resolve a single revspec (`HEAD`, `HEAD~N`, `HEAD^`, branch/tag, or hex OID/prefix).
pub fn resolve_rev(refs: &RefStore, odb: &OdbHandle, spec: &str) -> io::Result<ObjectId> {
    let (base_spec, ancestors) = split_ancestor_suffix(spec)?;
    let base_oid = resolve_base_ref_or_oid(refs, odb, base_spec)?;
    walk_first_parent(odb, base_oid, ancestors)
}

fn split_ancestor_suffix(spec: &str) -> io::Result<(&str, usize)> {
    if let Some((lhs, rhs)) = spec.rsplit_once('~') {
        let n = if rhs.is_empty() {
            1
        } else {
            rhs.parse::<usize>().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidInput, format!("invalid rev '{spec}'"))
            })?
        };
        return Ok((lhs, n));
    }
    let carets = spec.bytes().rev().take_while(|&b| b == b'^').count();
    if carets > 0 {
        let base = spec
            .get(..spec.len().saturating_sub(carets))
            .unwrap_or(spec);
        return Ok((base, carets));
    }
    Ok((spec, 0))
}

fn resolve_base_ref_or_oid(refs: &RefStore, odb: &OdbHandle, name: &str) -> io::Result<ObjectId> {
    let packed = refs.cached_packed_buffer().ok().flatten();
    if let Ok(mut r) = refs.find(name)
        && let Ok(id) = r.peel_to_id_packed(refs, odb, packed.as_deref().map(|b| &**b))
    {
        return Ok(id);
    }
    if let Ok(oid) = ObjectId::from_hex(name.as_bytes()) {
        return Ok(oid);
    }
    if name.len() >= 4
        && name.len() <= 40
        && name.bytes().all(|b| b.is_ascii_hexdigit())
        && let Ok(prefix) = gix_hash::Prefix::from_hex(name)
        && let Ok(Some(Ok(oid))) = odb.lookup_prefix(prefix, None)
    {
        return Ok(oid);
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!("unable to resolve git revision '{name}'"),
    ))
}

fn walk_first_parent(odb: &OdbHandle, mut oid: ObjectId, steps: usize) -> io::Result<ObjectId> {
    let mut buf = Vec::new();
    for _ in 0..steps {
        let commit = odb
            .find_commit_iter(&oid, &mut buf)
            .map_err(|e| io::Error::other(format!("commit {oid}: {e}")))?;
        let next = commit
            .parent_ids()
            .next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "commit has no parent"))?;
        oid = next;
    }
    Ok(oid)
}

/// Find a lowest-common-ancestor merge-base commit between `a` and `b` via bounded BFS.
pub fn find_merge_base(odb: &OdbHandle, a: ObjectId, b: ObjectId) -> io::Result<ObjectId> {
    let mut ancestors_a = BTreeSet::new();
    let mut q = VecDeque::new();
    q.push_back(a);
    let mut buf = Vec::new();
    let mut visited = 0usize;
    while let Some(cur) = q.pop_front() {
        if !ancestors_a.insert(cur) || visited > 4096 {
            continue;
        }
        visited = visited.saturating_add(1);
        if let Ok(c) = odb.find_commit_iter(&cur, &mut buf) {
            for p in c.parent_ids() {
                q.push_back(p);
            }
        }
    }
    let mut seen_b = BTreeSet::new();
    let mut qb = VecDeque::new();
    qb.push_back(b);
    let mut steps = 0usize;
    while let Some(cur) = qb.pop_front() {
        if ancestors_a.contains(&cur) {
            return Ok(cur);
        }
        if !seen_b.insert(cur) || steps > 4096 {
            continue;
        }
        steps = steps.saturating_add(1);
        if let Ok(c) = odb.find_commit_iter(&cur, &mut buf) {
            for p in c.parent_ids() {
                qb.push_back(p);
            }
        }
    }
    Ok(a)
}

fn entry_mode_octal(kind: EntryKind) -> u32 {
    match kind {
        EntryKind::Blob => 100_644,
        EntryKind::BlobExecutable => 100_755,
        EntryKind::Link => 120_000,
        EntryKind::Commit => 160_000,
        EntryKind::Tree => 40_000,
    }
}

/// Flatten a git tree OID recursively into `path -> BlobEntry` (used for index/worktree compares).
pub fn collect_tree_blobs(
    odb: &OdbHandle,
    tree_oid: ObjectId,
    pathspecs: &[String],
) -> io::Result<BTreeMap<String, BlobEntry>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![(String::new(), tree_oid)];
    let mut buf = Vec::new();
    while let Some((prefix, oid)) = stack.pop() {
        let tree = odb
            .find_tree_iter(&oid, &mut buf)
            .map_err(|e| io::Error::other(format!("tree {oid}: {e}")))?;
        let entries: Vec<(String, EntryKind, ObjectId)> = tree
            .filter_map(Result::ok)
            .map(|e| {
                let name = String::from_utf8_lossy(e.filename.as_ref()).into_owned();
                let full = if prefix.is_empty() {
                    name
                } else {
                    format!("{prefix}/{name}")
                };
                (full, e.mode.kind(), e.oid.to_owned())
            })
            .collect();
        for (full, kind, child_oid) in entries {
            if kind == EntryKind::Tree {
                stack.push((full, child_oid));
            } else if matches!(
                kind,
                EntryKind::Blob | EntryKind::BlobExecutable | EntryKind::Link
            ) && matches_pathspecs(&full, pathspecs)
            {
                out.insert(
                    full,
                    BlobEntry {
                        oid: child_oid,
                        mode_octal: entry_mode_octal(kind),
                    },
                );
            }
        }
    }
    Ok(out)
}

/// Diff two git tree OIDs with O(1) subtree OID short-circuiting.
pub fn diff_trees(
    odb: &OdbHandle,
    old_tree: Option<ObjectId>,
    new_tree: Option<ObjectId>,
    pathspecs: &[String],
) -> io::Result<Vec<RawFileChange>> {
    let mut changes = Vec::new();
    let mut stack = vec![(String::new(), old_tree, new_tree)];
    while let Some((prefix, old_opt, new_opt)) = stack.pop() {
        if old_opt == new_opt {
            continue;
        }
        let old_entries = read_tree_map(odb, old_opt)?;
        let new_entries = read_tree_map(odb, new_opt)?;
        let mut names = BTreeSet::new();
        for k in old_entries.keys().chain(new_entries.keys()) {
            names.insert(k.clone());
        }
        for name in names {
            let full = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            dispatch_tree_entry(
                full,
                old_entries.get(&name).copied(),
                new_entries.get(&name).copied(),
                pathspecs,
                &mut stack,
                &mut changes,
            );
        }
    }
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(changes)
}

fn dispatch_tree_entry(
    full: String,
    old_e: Option<(EntryKind, ObjectId)>,
    new_e: Option<(EntryKind, ObjectId)>,
    pathspecs: &[String],
    stack: &mut Vec<(String, Option<ObjectId>, Option<ObjectId>)>,
    changes: &mut Vec<RawFileChange>,
) {
    if old_e == new_e {
        return;
    }
    let old_is_tree = old_e.is_some_and(|(k, _)| k == EntryKind::Tree);
    let new_is_tree = new_e.is_some_and(|(k, _)| k == EntryKind::Tree);
    if old_is_tree || new_is_tree {
        let ot = old_e.and_then(|(k, id)| (k == EntryKind::Tree).then_some(id));
        let nt = new_e.and_then(|(k, id)| (k == EntryKind::Tree).then_some(id));
        stack.push((full, ot, nt));
        return;
    }
    if !matches_pathspecs(&full, pathspecs) {
        return;
    }
    changes.push(RawFileChange {
        path: full,
        old_oid: old_e.map(|(_, id)| id),
        new_oid: new_e.map(|(_, id)| id),
        old_mode: old_e.map(|(k, _)| entry_mode_octal(k)),
        new_mode: new_e.map(|(k, _)| entry_mode_octal(k)),
        old_bytes: None,
        new_bytes: None,
    });
}

fn read_tree_map(
    odb: &OdbHandle,
    tree_opt: Option<ObjectId>,
) -> io::Result<BTreeMap<String, (EntryKind, ObjectId)>> {
    let mut map = BTreeMap::new();
    let Some(oid) = tree_opt else {
        return Ok(map);
    };
    let mut buf = Vec::new();
    let tree = odb
        .find_tree_iter(&oid, &mut buf)
        .map_err(|e| io::Error::other(format!("tree {oid}: {e}")))?;
    for entry in tree.filter_map(Result::ok) {
        let name = String::from_utf8_lossy(entry.filename.as_ref()).into_owned();
        map.insert(name, (entry.mode.kind(), entry.oid.to_owned()));
    }
    Ok(map)
}
