//! Zero-fork read-only `gix-*` repository discovery, `.git/index` `statat` stat-cache
//! worktree fast path, staged diff, and revspec range loader (RFC-0003 §2.6, Issue #11).
//!
//! Strictly `0` `"process"` effects (`#![forbid(unsafe_code)]`, zero panics, zero indexing).

use std::collections::BTreeMap;
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};

use collet_diff::{DiffSourceV1, FileDiff};
use gix_hash::ObjectId;
use gix_index::entry::Mode as IndexMode;
use gix_odb::Handle as OdbHandle;
use gix_ref::file::Store as RefStore;
use rustix::fs::{AtFlags, Mode, OFlags, open, openat, statat};
use rustix::io::read;

use crate::git_rename::materialize_changes;
use crate::git_tree::{
    BlobEntry, DiffOpts, RawFileChange, collect_tree_blobs, commit_tree_oid, diff_trees,
    find_merge_base, matches_pathspecs, read_blob, resolve_rev,
};

const MAX_WORKTREE_READ_BYTES: usize = 64 * 1024 * 1024 + 1024;

/// Loaded git diff result ready for interactive TUI or `--json`/`--jsonl` emission.
pub struct LoadedGitDiff {
    pub source_label: String,
    pub source: DiffSourceV1,
    pub files: Vec<FileDiff>,
}

struct OpenedRepo {
    git_dir: PathBuf,
    worktree_dir: Option<PathBuf>,
    worktree_fd: Option<OwnedFd>,
    odb: OdbHandle,
    refs: RefStore,
}

fn open_dir_ro(path: &Path) -> io::Result<OwnedFd> {
    open(
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(io::Error::from)
}

/// Read a file relative to a capability directory fd (zero ambient `std::fs`).
pub fn read_file_at(dir: BorrowedFd<'_>, rel_path: &str, max_bytes: usize) -> io::Result<Vec<u8>> {
    let fd = openat(
        dir,
        rel_path,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
    )
    .map_err(io::Error::from)?;
    let mut out = Vec::new();
    let mut chunk = [0u8; 32 * 1024];
    loop {
        let n = read(&fd, &mut chunk).map_err(io::Error::from)?;
        if n == 0 {
            break;
        }
        let take = n.min(max_bytes.saturating_sub(out.len()));
        if let Some(slice) = chunk.get(..take) {
            out.extend_from_slice(slice);
        }
        if out.len() >= max_bytes {
            break;
        }
    }
    Ok(out)
}

fn resolve_common_dir(git_dir: &Path) -> PathBuf {
    let Ok(dir_fd) = open_dir_ro(git_dir) else {
        return git_dir.to_path_buf();
    };
    let Ok(bytes) = read_file_at(dir_fd.as_fd(), "commondir", 4096) else {
        return git_dir.to_path_buf();
    };
    let Ok(text) = core::str::from_utf8(&bytes) else {
        return git_dir.to_path_buf();
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return git_dir.to_path_buf();
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute() {
        rel.to_path_buf()
    } else {
        git_dir.join(rel)
    }
}

fn open_repo(start_dir: &Path) -> io::Result<OpenedRepo> {
    let (repo_path, _) = gix_discover::upwards(start_dir).map_err(|e| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("not a git repository: {e}"),
        )
    })?;
    let (git_dir, worktree_dir) = repo_path.into_repository_and_work_tree_directories();
    let common_dir = resolve_common_dir(&git_dir);
    let odb = gix_odb::at(common_dir.join("objects"), gix_hash::Kind::Sha1)?;
    let refs = RefStore::at_opts(git_dir.clone(), gix_hash::Kind::Sha1, Default::default());
    let worktree_fd = worktree_dir.as_deref().and_then(|w| open_dir_ro(w).ok());
    Ok(OpenedRepo {
        git_dir,
        worktree_dir,
        worktree_fd,
        odb,
        refs,
    })
}

fn load_index_file(git_dir: &Path) -> io::Result<Option<gix_index::File>> {
    let index_path = git_dir.join("index");
    match gix_index::File::at(
        index_path,
        gix_hash::Kind::Sha1,
        true,
        gix_index::decode::Options::default(),
    ) {
        Ok(idx) => Ok(Some(idx)),
        Err(_) => Ok(None),
    }
}

fn index_mode_octal(mode: IndexMode) -> u32 {
    if mode.contains(IndexMode::FILE_EXECUTABLE) {
        100_755
    } else if mode.contains(IndexMode::SYMLINK) {
        120_000
    } else if mode.contains(IndexMode::COMMIT) {
        160_000
    } else {
        100_644
    }
}

fn head_oid_opt(repo: &OpenedRepo) -> Option<ObjectId> {
    resolve_rev(&repo.refs, &repo.odb, "HEAD").ok()
}

/// Check whether a target string resolves as a git revspec or range in `start_dir`.
#[must_use]
pub fn looks_like_git_revspec(start_dir: &Path, spec: &str) -> bool {
    let Ok(repo) = open_repo(start_dir) else {
        return false;
    };
    if let Some((a, b)) = spec.split_once("...") {
        let ra = if a.is_empty() { "HEAD" } else { a };
        let rb = if b.is_empty() { "HEAD" } else { b };
        return resolve_rev(&repo.refs, &repo.odb, ra).is_ok()
            && resolve_rev(&repo.refs, &repo.odb, rb).is_ok();
    }
    if let Some((a, b)) = spec.split_once("..") {
        let ra = if a.is_empty() { "HEAD" } else { a };
        let rb = if b.is_empty() { "HEAD" } else { b };
        return resolve_rev(&repo.refs, &repo.odb, ra).is_ok()
            && resolve_rev(&repo.refs, &repo.odb, rb).is_ok();
    }
    resolve_rev(&repo.refs, &repo.odb, spec).is_ok()
}

/// Load a git diff completely in-process (`0` subprocess forks).
pub fn load_git_diff(
    start_dir: &Path,
    staged: bool,
    revspec: Option<&str>,
    pathspecs: &[String],
    opts: DiffOpts,
) -> io::Result<LoadedGitDiff> {
    let repo = open_repo(start_dir)?;
    if staged {
        return load_staged_diff(&repo, pathspecs, opts);
    }
    if let Some(spec) = revspec {
        return load_revspec_diff(&repo, spec, pathspecs, opts);
    }
    load_worktree_vs_index(&repo, pathspecs, opts)
}

fn load_worktree_vs_index(
    repo: &OpenedRepo,
    pathspecs: &[String],
    opts: DiffOpts,
) -> io::Result<LoadedGitDiff> {
    let wt_fd = repo
        .worktree_fd
        .as_ref()
        .ok_or_else(|| io::Error::other("bare repository has no worktree"))?;
    let head = head_oid_opt(repo).map(|id| id.to_string());
    let Some(index) = load_index_file(&repo.git_dir)? else {
        return Ok(LoadedGitDiff {
            source_label: "git diff (worktree)".to_string(),
            source: DiffSourceV1::GitWorktree { head_oid: head },
            files: Vec::new(),
        });
    };

    let written = index.timestamp().unix_seconds();
    let mut raw = Vec::new();
    for entry in index.entries() {
        if entry.mode == IndexMode::COMMIT || entry.mode == IndexMode::DIR {
            continue;
        }
        let path_bytes: &[u8] = entry.path(&index).as_ref();
        let rel_path = String::from_utf8_lossy(path_bytes).into_owned();
        if !matches_pathspecs(&rel_path, pathspecs) {
            continue;
        }
        if let Some(change) =
            check_worktree_entry(wt_fd.as_fd(), &repo.odb, entry, written, rel_path)?
        {
            raw.push(change);
        }
    }
    let files = materialize_changes(&repo.odb, raw, opts)?;
    Ok(LoadedGitDiff {
        source_label: "git diff (worktree)".to_string(),
        source: DiffSourceV1::GitWorktree { head_oid: head },
        files,
    })
}

fn check_worktree_entry(
    wt_fd: BorrowedFd<'_>,
    odb: &OdbHandle,
    entry: &gix_index::Entry,
    index_written_secs: i64,
    rel_path: String,
) -> io::Result<Option<RawFileChange>> {
    let idx_mode = index_mode_octal(entry.mode);
    let stat_res = statat(wt_fd, rel_path.as_str(), AtFlags::SYMLINK_NOFOLLOW);
    let Ok(st) = stat_res else {
        return Ok(Some(RawFileChange {
            path: rel_path,
            old_oid: Some(entry.id),
            new_oid: None,
            old_mode: Some(idx_mode),
            new_mode: None,
            old_bytes: None,
            new_bytes: None,
        }));
    };
    let disk_exec = (st.st_mode & 0o111) != 0;
    let disk_mode = if (st.st_mode & 0o170_000) == 0o120_000 {
        120_000
    } else if disk_exec {
        100_755
    } else {
        100_644
    };
    // Skip reading files whose size, mtime, and mode match the index. An mtime in or after the
    // second the index was written proves nothing: the file may have changed since ("racy git").
    let stat_clean = st.st_size >= 0
        && u32::try_from(st.st_size).ok() == Some(entry.stat.size)
        && u32::try_from(st.st_mtime).ok() == Some(entry.stat.mtime.secs)
        && i64::from(entry.stat.mtime.secs) < index_written_secs
        && disk_mode == idx_mode;
    if stat_clean {
        return Ok(None);
    }
    let disk_bytes = read_file_at(wt_fd, &rel_path, MAX_WORKTREE_READ_BYTES)?;
    let idx_bytes = read_blob(odb, entry.id)?;
    if disk_bytes == idx_bytes && disk_mode == idx_mode {
        return Ok(None);
    }
    Ok(Some(RawFileChange {
        path: rel_path,
        old_oid: Some(entry.id),
        new_oid: None,
        old_mode: Some(idx_mode),
        new_mode: Some(disk_mode),
        old_bytes: Some(idx_bytes),
        new_bytes: Some(disk_bytes),
    }))
}

fn load_staged_diff(
    repo: &OpenedRepo,
    pathspecs: &[String],
    opts: DiffOpts,
) -> io::Result<LoadedGitDiff> {
    let head = head_oid_opt(repo);
    let head_tree = match head {
        Some(h) => Some(commit_tree_oid(&repo.odb, h)?),
        None => None,
    };
    let old_map = match head_tree {
        Some(t) => collect_tree_blobs(&repo.odb, t, pathspecs)?,
        None => BTreeMap::new(),
    };
    let mut new_map: BTreeMap<String, BlobEntry> = BTreeMap::new();
    if let Some(index) = load_index_file(&repo.git_dir)? {
        for entry in index.entries() {
            if entry.mode == IndexMode::COMMIT || entry.mode == IndexMode::DIR {
                continue;
            }
            let path_bytes: &[u8] = entry.path(&index).as_ref();
            let rel_path = String::from_utf8_lossy(path_bytes).into_owned();
            if matches_pathspecs(&rel_path, pathspecs) {
                new_map.insert(
                    rel_path,
                    BlobEntry {
                        oid: entry.id,
                        mode_octal: index_mode_octal(entry.mode),
                    },
                );
            }
        }
    }
    let raw = diff_blob_maps(&old_map, &new_map);
    let files = materialize_changes(&repo.odb, raw, opts)?;
    Ok(LoadedGitDiff {
        source_label: "git diff --staged".to_string(),
        source: DiffSourceV1::GitStaged {
            head_oid: head.map(|id| id.to_string()),
        },
        files,
    })
}

fn diff_blob_maps(
    old_map: &BTreeMap<String, BlobEntry>,
    new_map: &BTreeMap<String, BlobEntry>,
) -> Vec<RawFileChange> {
    let mut raw = Vec::new();
    for (path, old_e) in old_map {
        match new_map.get(path) {
            Some(new_e) if new_e == old_e => {}
            Some(new_e) => raw.push(RawFileChange {
                path: path.clone(),
                old_oid: Some(old_e.oid),
                new_oid: Some(new_e.oid),
                old_mode: Some(old_e.mode_octal),
                new_mode: Some(new_e.mode_octal),
                old_bytes: None,
                new_bytes: None,
            }),
            None => raw.push(RawFileChange {
                path: path.clone(),
                old_oid: Some(old_e.oid),
                new_oid: None,
                old_mode: Some(old_e.mode_octal),
                new_mode: None,
                old_bytes: None,
                new_bytes: None,
            }),
        }
    }
    for (path, new_e) in new_map {
        if !old_map.contains_key(path) {
            raw.push(RawFileChange {
                path: path.clone(),
                old_oid: None,
                new_oid: Some(new_e.oid),
                old_mode: None,
                new_mode: Some(new_e.mode_octal),
                old_bytes: None,
                new_bytes: None,
            });
        }
    }
    raw
}

fn load_revspec_diff(
    repo: &OpenedRepo,
    spec: &str,
    pathspecs: &[String],
    opts: DiffOpts,
) -> io::Result<LoadedGitDiff> {
    if let Some((lhs, rhs)) = spec.split_once("...") {
        let a_oid = resolve_rev(
            &repo.refs,
            &repo.odb,
            if lhs.is_empty() { "HEAD" } else { lhs },
        )?;
        let b_oid = resolve_rev(
            &repo.refs,
            &repo.odb,
            if rhs.is_empty() { "HEAD" } else { rhs },
        )?;
        let base_oid = find_merge_base(&repo.odb, a_oid, b_oid)?;
        return diff_two_commits(repo, base_oid, b_oid, spec, pathspecs, opts);
    }
    if let Some((lhs, rhs)) = spec.split_once("..") {
        let a_oid = resolve_rev(
            &repo.refs,
            &repo.odb,
            if lhs.is_empty() { "HEAD" } else { lhs },
        )?;
        let b_oid = resolve_rev(
            &repo.refs,
            &repo.odb,
            if rhs.is_empty() { "HEAD" } else { rhs },
        )?;
        return diff_two_commits(repo, a_oid, b_oid, spec, pathspecs, opts);
    }
    // Single rev: diff tree(rev) against live worktree (or HEAD tree if bare).
    let base_oid = resolve_rev(&repo.refs, &repo.odb, spec)?;
    let base_tree = commit_tree_oid(&repo.odb, base_oid)?;
    if let Some(ref wt_fd) = repo.worktree_fd
        && repo.worktree_dir.is_some()
    {
        return diff_tree_vs_worktree(
            repo,
            wt_fd.as_fd(),
            base_oid,
            base_tree,
            spec,
            pathspecs,
            opts,
        );
    }
    let head_oid = head_oid_opt(repo).unwrap_or(base_oid);
    diff_two_commits(repo, base_oid, head_oid, spec, pathspecs, opts)
}

fn diff_two_commits(
    repo: &OpenedRepo,
    base_oid: ObjectId,
    head_oid: ObjectId,
    spec: &str,
    pathspecs: &[String],
    opts: DiffOpts,
) -> io::Result<LoadedGitDiff> {
    let base_tree = commit_tree_oid(&repo.odb, base_oid)?;
    let head_tree = commit_tree_oid(&repo.odb, head_oid)?;
    let raw = diff_trees(&repo.odb, Some(base_tree), Some(head_tree), pathspecs)?;
    let files = materialize_changes(&repo.odb, raw, opts)?;
    Ok(LoadedGitDiff {
        source_label: format!("git diff {spec}"),
        source: DiffSourceV1::GitRange {
            base_oid: base_oid.to_string(),
            head_oid: head_oid.to_string(),
            spec: spec.to_string(),
        },
        files,
    })
}

fn diff_tree_vs_worktree(
    repo: &OpenedRepo,
    wt_fd: BorrowedFd<'_>,
    base_oid: ObjectId,
    base_tree: ObjectId,
    spec: &str,
    pathspecs: &[String],
    opts: DiffOpts,
) -> io::Result<LoadedGitDiff> {
    let old_map = collect_tree_blobs(&repo.odb, base_tree, pathspecs)?;
    let mut tracked_paths = BTreeMap::new();
    for (p, e) in &old_map {
        tracked_paths.insert(p.clone(), Some(e.clone()));
    }
    if let Some(index) = load_index_file(&repo.git_dir)? {
        for entry in index.entries() {
            if entry.mode == IndexMode::COMMIT || entry.mode == IndexMode::DIR {
                continue;
            }
            let rel = String::from_utf8_lossy(entry.path(&index).as_ref()).into_owned();
            if matches_pathspecs(&rel, pathspecs) {
                tracked_paths.entry(rel).or_insert(None);
            }
        }
    }
    let mut raw = Vec::new();
    for (path, old_opt) in tracked_paths {
        let disk_opt = read_file_at(wt_fd, &path, MAX_WORKTREE_READ_BYTES).ok();
        match (old_opt, disk_opt) {
            (Some(old_e), Some(disk_b)) => {
                let old_b = read_blob(&repo.odb, old_e.oid)?;
                if old_b != disk_b {
                    raw.push(RawFileChange {
                        path,
                        old_oid: Some(old_e.oid),
                        new_oid: None,
                        old_mode: Some(old_e.mode_octal),
                        new_mode: Some(old_e.mode_octal),
                        old_bytes: Some(old_b),
                        new_bytes: Some(disk_b),
                    });
                }
            }
            (Some(old_e), None) => raw.push(RawFileChange {
                path,
                old_oid: Some(old_e.oid),
                new_oid: None,
                old_mode: Some(old_e.mode_octal),
                new_mode: None,
                old_bytes: None,
                new_bytes: None,
            }),
            (None, Some(disk_b)) => raw.push(RawFileChange {
                path,
                old_oid: None,
                new_oid: None,
                old_mode: None,
                new_mode: Some(100_644),
                old_bytes: None,
                new_bytes: Some(disk_b),
            }),
            (None, None) => {}
        }
    }
    let files = materialize_changes(&repo.odb, raw, opts)?;
    let head_s = head_oid_opt(repo).map_or_else(|| "WORKTREE".to_string(), |id| id.to_string());
    Ok(LoadedGitDiff {
        source_label: format!("git diff {spec}"),
        source: DiffSourceV1::GitRange {
            base_oid: base_oid.to_string(),
            head_oid: head_s,
            spec: spec.to_string(),
        },
        files,
    })
}
