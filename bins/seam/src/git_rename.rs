//! Bounded rename detection (`MAX_RENAME_MATRIX = 256`) and [`FileDiff`] materialization
//! for `bins/seam` (RFC-0003 §2.6, Issue #11).

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use collet_diff::{
    FileDiff, FileMeta, FilePayload, FileStatus, apply_intraline_to_hunk, diff_buffers, hash_bytes,
    is_binary_blob, similarity_bps, split_lines,
};
use gix_odb::Handle as OdbHandle;

use crate::git_tree::{DiffOpts, RawFileChange, read_blob};

/// Maximum `deleted x added` candidate matrix for content-similarity rename matching.
pub const MAX_RENAME_MATRIX: usize = 256;
/// Minimum rename similarity ratio (`5000 bps` = 50.00%).
pub const MIN_RENAME_SIMILARITY_BPS: u16 = 5_000;

/// Convert raw changes into final [`FileDiff`] records with bounded rename detection
/// and intraline emphasis computation.
pub fn materialize_changes(
    odb: &OdbHandle,
    mut raw: Vec<RawFileChange>,
    opts: DiffOpts,
) -> io::Result<Vec<FileDiff>> {
    for c in &mut raw {
        if c.old_bytes.is_none()
            && let Some(oid) = c.old_oid
        {
            c.old_bytes = Some(read_blob(odb, oid)?);
        }
        if c.new_bytes.is_none()
            && let Some(oid) = c.new_oid
        {
            c.new_bytes = Some(read_blob(odb, oid)?);
        }
    }

    let (renames, consumed) = detect_renames(&raw);
    let mut files = Vec::with_capacity(raw.len());
    for (di, ai, sim_bps) in renames {
        if let (Some(del), Some(add)) = (raw.get(di), raw.get(ai)) {
            files.push(build_renamed_file_diff(del, add, sim_bps, opts));
        }
    }
    for (idx, c) in raw.iter().enumerate() {
        if !consumed.contains(&idx) {
            files.push(build_single_file_diff(c, opts));
        }
    }
    files.sort_by(|a, b| {
        a.effective_path()
            .as_bytes()
            .cmp(b.effective_path().as_bytes())
    });
    Ok(files)
}

fn detect_renames(raw: &[RawFileChange]) -> (Vec<(usize, usize, u16)>, BTreeSet<usize>) {
    let mut dels = Vec::new();
    let mut adds = Vec::new();
    for (i, c) in raw.iter().enumerate() {
        if c.old_bytes.is_some() && c.new_bytes.is_none() {
            dels.push(i);
        } else if c.old_bytes.is_none() && c.new_bytes.is_some() {
            adds.push(i);
        }
    }
    let mut matched = Vec::new();
    let mut consumed = BTreeSet::new();
    match_exact_renames(raw, &dels, &adds, &mut matched, &mut consumed);
    match_similar_renames(raw, &dels, &adds, &mut matched, &mut consumed);
    (matched, consumed)
}

fn match_exact_renames(
    raw: &[RawFileChange],
    dels: &[usize],
    adds: &[usize],
    matched: &mut Vec<(usize, usize, u16)>,
    consumed: &mut BTreeSet<usize>,
) {
    let mut add_by_hash: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for &ai in adds {
        if let Some(bytes) = raw.get(ai).and_then(|c| c.new_bytes.as_deref()) {
            add_by_hash.entry(hash_bytes(bytes)).or_default().push(ai);
        }
    }
    for &di in dels {
        let Some(d_bytes) = raw.get(di).and_then(|c| c.old_bytes.as_deref()) else {
            continue;
        };
        if let Some(ai) = find_exact_add_match(raw, d_bytes, &add_by_hash, consumed) {
            consumed.insert(di);
            consumed.insert(ai);
            matched.push((di, ai, 10_000));
        }
    }
}

fn find_exact_add_match(
    raw: &[RawFileChange],
    d_bytes: &[u8],
    add_by_hash: &BTreeMap<u64, Vec<usize>>,
    consumed: &BTreeSet<usize>,
) -> Option<usize> {
    let cands = add_by_hash.get(&hash_bytes(d_bytes))?;
    cands.iter().copied().find(|&ai| {
        !consumed.contains(&ai) && raw.get(ai).and_then(|c| c.new_bytes.as_deref()) == Some(d_bytes)
    })
}

fn match_similar_renames(
    raw: &[RawFileChange],
    dels: &[usize],
    adds: &[usize],
    matched: &mut Vec<(usize, usize, u16)>,
    consumed: &mut BTreeSet<usize>,
) {
    let rem_d: Vec<usize> = dels
        .iter()
        .copied()
        .filter(|i| !consumed.contains(i))
        .collect();
    let rem_a: Vec<usize> = adds
        .iter()
        .copied()
        .filter(|i| !consumed.contains(i))
        .collect();
    if rem_d.len() > MAX_RENAME_MATRIX || rem_a.len() > MAX_RENAME_MATRIX {
        return;
    }
    for &di in &rem_d {
        let Some(db) = raw.get(di).and_then(|c| c.old_bytes.as_deref()) else {
            continue;
        };
        if is_binary_blob(db) {
            continue;
        }
        if let Some((ai, sim)) = best_similar_add(db, raw, &rem_a, consumed) {
            consumed.insert(di);
            consumed.insert(ai);
            matched.push((di, ai, sim));
        }
    }
}

fn best_similar_add(
    del_bytes: &[u8],
    raw: &[RawFileChange],
    adds: &[usize],
    consumed: &BTreeSet<usize>,
) -> Option<(usize, u16)> {
    let mut del_hashes: Vec<u64> = split_lines(del_bytes)
        .lines
        .iter()
        .map(|l| hash_bytes(l))
        .collect();
    del_hashes.sort_unstable();
    let mut best: Option<(usize, u16)> = None;
    for &ai in adds {
        if consumed.contains(&ai) {
            continue;
        }
        let Some(ab) = raw.get(ai).and_then(|c| c.new_bytes.as_deref()) else {
            continue;
        };
        if is_binary_blob(ab) {
            continue;
        }
        let mut add_hashes: Vec<u64> = split_lines(ab)
            .lines
            .iter()
            .map(|l| hash_bytes(l))
            .collect();
        add_hashes.sort_unstable();
        let sim = sorted_hash_similarity(&del_hashes, &add_hashes);
        if sim >= MIN_RENAME_SIMILARITY_BPS && best.is_none_or(|(_, bs)| sim > bs) {
            best = Some((ai, sim));
        }
    }
    best
}

fn sorted_hash_similarity(a: &[u64], b: &[u64]) -> u16 {
    let max_len = a.len().max(b.len());
    let (mut i, mut j, mut shared) = (0usize, 0usize, 0usize);
    while i < a.len() && j < b.len() {
        let va = a.get(i).copied().unwrap_or(0);
        let vb = b.get(j).copied().unwrap_or(0);
        if va == vb {
            shared = shared.saturating_add(1);
            i = i.saturating_add(1);
            j = j.saturating_add(1);
        } else if va < vb {
            i = i.saturating_add(1);
        } else {
            j = j.saturating_add(1);
        }
    }
    similarity_bps(shared, max_len).as_u16()
}

fn build_renamed_file_diff(
    del: &RawFileChange,
    add: &RawFileChange,
    sim_bps: u16,
    opts: DiffOpts,
) -> FileDiff {
    let old_b = del.old_bytes.as_deref().unwrap_or(&[]);
    let new_b = add.new_bytes.as_deref().unwrap_or(&[]);
    let (mut payload, algorithm, adds, dels) =
        diff_buffers(old_b, new_b, opts.whitespace, opts.context);
    if let FilePayload::Text(ref mut txt) = payload {
        for h in &mut txt.hunks {
            apply_intraline_to_hunk(h);
        }
    }
    FileDiff {
        status: FileStatus::Renamed,
        old_path: Some(del.path.clone()),
        new_path: Some(add.path.clone()),
        meta: FileMeta {
            old_mode_octal: del.old_mode,
            new_mode_octal: add.new_mode,
            similarity_bps: Some(sim_bps),
            old_size_bytes: Some(old_b.len() as u64),
            new_size_bytes: Some(new_b.len() as u64),
            external_filter_skipped: false,
        },
        algorithm,
        lines_added: adds,
        lines_deleted: dels,
        payload,
    }
}

/// Build a single [`FileDiff`] from raw old/new bytes with intraline spans populated.
#[must_use]
pub fn build_file_diff_from_bytes(
    old_path: Option<String>,
    new_path: Option<String>,
    old_bytes: Option<&[u8]>,
    new_bytes: Option<&[u8]>,
    opts: DiffOpts,
) -> FileDiff {
    let status = match (old_bytes, new_bytes) {
        (None, Some(_)) => FileStatus::Added,
        (Some(_), None) => FileStatus::Deleted,
        _ => FileStatus::Modified,
    };
    let ob = old_bytes.unwrap_or(&[]);
    let nb = new_bytes.unwrap_or(&[]);
    let (mut payload, algorithm, adds, dels) = diff_buffers(ob, nb, opts.whitespace, opts.context);
    if let FilePayload::Text(ref mut txt) = payload {
        for h in &mut txt.hunks {
            apply_intraline_to_hunk(h);
        }
    }
    FileDiff {
        status,
        old_path,
        new_path,
        meta: FileMeta {
            old_mode_octal: None,
            new_mode_octal: None,
            similarity_bps: None,
            old_size_bytes: old_bytes.map(|b| b.len() as u64),
            new_size_bytes: new_bytes.map(|b| b.len() as u64),
            external_filter_skipped: false,
        },
        algorithm,
        lines_added: adds,
        lines_deleted: dels,
        payload,
    }
}

fn build_single_file_diff(c: &RawFileChange, opts: DiffOpts) -> FileDiff {
    let mut fd = build_file_diff_from_bytes(
        c.old_bytes.as_ref().map(|_| c.path.clone()),
        c.new_bytes.as_ref().map(|_| c.path.clone()),
        c.old_bytes.as_deref(),
        c.new_bytes.as_deref(),
        opts,
    );
    fd.meta.old_mode_octal = c.old_mode;
    fd.meta.new_mode_octal = c.new_mode;
    fd
}
