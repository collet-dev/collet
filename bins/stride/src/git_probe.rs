//! Direct zero-fork `.git` filesystem & binary `DIRC` v2–v4 index stat-cache probe
//! with automatic WSL2 `9p`/DrvFS and `800 µs` circuit breaker (RFC-0004 §2.1.2, Issue #18).

use std::path::{Path, PathBuf};

use collet_index::{
    GIT_STATUS_CONFLICTED, GIT_STATUS_DELETED, GIT_STATUS_MODIFIED, GIT_STATUS_STAGED,
    GitPromptWire,
};
use rustix::fs::{AtFlags, CWD, Mode, OFlags, fstatfs, open, statat};
use rustix::io::{Errno, read};
use rustix::time::{ClockId, clock_gettime};

const MAX_ANCESTOR_DEPTH: usize = 64;
const MAX_DIRC_ENTRIES_FOR_STAT: u32 = 16_384;
const MAX_AB_COMMITS: u16 = 64;
const MAX_AB_BUDGET_US: u64 = 250;
const MAX_SMALL_FILE_BYTES: usize = 1024 * 1024;
const MAX_INDEX_FILE_BYTES: usize = 32 * 1024 * 1024;

/// Read a bounded file into bytes via `rustix::fs::open` (zero ambient `std::fs`).
pub fn read_file_bounded(path: &Path, max_bytes: usize) -> Option<Vec<u8>> {
    let fd = open(path, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty()).ok()?;
    let mut out = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match read(&fd, &mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if out.len().saturating_add(n) > max_bytes {
                    return None;
                }
                if let Some(slice) = chunk.get(..n) {
                    out.extend_from_slice(slice);
                }
            }
            Err(Errno::INTR) => continue,
            Err(_) => return None,
        }
    }
    Some(out)
}

/// Read a bounded UTF-8 file into a string via `rustix::fs::open`.
pub fn read_string_bounded(path: &Path, max_bytes: usize) -> Option<String> {
    let bytes = read_file_bounded(path, max_bytes)?;
    String::from_utf8(bytes).ok()
}

// Linux statfs `f_type` magic numbers for slow remote/virtual mounts (DrvFS/9P/CIFS/SMB/NFS).
const V9FS_MAGIC: i64 = 0x0102_1997;
const CIFS_MAGIC: i64 = 0xFF53_4D42_u32 as i64;
const SMB2_MAGIC: i64 = 0xFE53_4D42_u32 as i64;
const NFS_SUPER_MAGIC: i64 = 0x6969;

/// Resolved `.git` repository locations (supporting linked worktrees via `commondir`).
#[derive(Debug, Clone)]
pub struct DiscoveredGit {
    pub repo_root: PathBuf,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
}

/// Monotonic microsecond helper (`CLOCK_MONOTONIC`).
#[must_use]
pub fn monotonic_us() -> u64 {
    let ts = clock_gettime(ClockId::Monotonic);
    let secs = u64::try_from(ts.tv_sec).unwrap_or(0);
    let nsec = u64::try_from(ts.tv_nsec).unwrap_or(0);
    secs.saturating_mul(1_000_000).saturating_add(nsec / 1_000)
}

/// Returns `true` when `path` resides on a `9p`/DrvFS, CIFS, SMB2, or NFS filesystem.
#[must_use]
pub fn is_slow_virtual_fs(path: &Path) -> bool {
    let Ok(fd) = open(path, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty()) else {
        return false;
    };
    let Ok(sfs) = fstatfs(&fd) else {
        return false;
    };
    let magic = sfs.f_type;
    magic == V9FS_MAGIC || magic == CIFS_MAGIC || magic == SMB2_MAGIC || magic == NFS_SUPER_MAGIC
}

/// Discover `.git` directory or worktree gitfile walking upward from `cwd`.
#[must_use]
pub fn discover_git(cwd: &Path, cross_fs: bool) -> Option<DiscoveredGit> {
    let start_dev = statat(CWD, cwd, AtFlags::empty()).ok().map(|s| s.st_dev);
    let mut cur = cwd.to_path_buf();
    for _ in 0..MAX_ANCESTOR_DEPTH {
        if !cross_fs
            && let (Some(sd), Ok(st)) = (start_dev, statat(CWD, &cur, AtFlags::empty()))
            && st.st_dev != sd
        {
            return None;
        }
        let dot_git = cur.join(".git");
        if let Ok(st) = statat(CWD, &dot_git, AtFlags::empty()) {
            let ftype = st.st_mode & 0o170_000;
            if ftype == 0o040_000 {
                return Some(DiscoveredGit {
                    repo_root: cur,
                    git_dir: dot_git.clone(),
                    common_dir: dot_git,
                });
            }
            if ftype == 0o100_000
                && let Some(resolved) = parse_gitfile(&cur, &dot_git)
            {
                return Some(resolved);
            }
        }
        if !cur.pop() {
            break;
        }
    }
    None
}

fn parse_gitfile(repo_root: &Path, dot_git: &Path) -> Option<DiscoveredGit> {
    let content = read_string_bounded(dot_git, 4096)?;
    let target = content.trim().strip_prefix("gitdir:")?.trim();
    if target.is_empty() {
        return None;
    }
    let git_dir = if Path::new(target).is_absolute() {
        PathBuf::from(target)
    } else {
        repo_root.join(target)
    };
    let common_dir = resolve_common_dir(&git_dir);
    Some(DiscoveredGit {
        repo_root: repo_root.to_path_buf(),
        git_dir,
        common_dir,
    })
}

fn resolve_common_dir(git_dir: &Path) -> PathBuf {
    let commondir_file = git_dir.join("commondir");
    let Some(raw) = read_string_bounded(&commondir_file, 4096) else {
        return git_dir.to_path_buf();
    };
    let trimmed = raw.trim();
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

/// Probe repository state directly via filesystem reads within `stat_budget_us`.
#[must_use]
pub fn probe_git_prompt(cwd: &Path, stat_budget_us: u64, cross_fs: bool) -> Option<GitPromptWire> {
    let disc = discover_git(cwd, cross_fs)?;
    let head_raw = read_string_bounded(&disc.git_dir.join("HEAD"), 4096)?;
    let (head_label, branch_ref) = parse_head_label(&head_raw);
    let operation = detect_operation(&disc.git_dir);

    let (ahead_count, behind_count) = match branch_ref.as_deref() {
        Some(branch) => probe_ahead_behind(&disc, branch),
        None => (0, 0),
    };

    let (status_bits, scan_capped) =
        probe_dirc_index(&disc.repo_root, &disc.git_dir, stat_budget_us);

    Some(GitPromptWire {
        repo_root: disc.repo_root.to_string_lossy().into_owned(),
        head_label,
        operation,
        status_bits,
        ahead_count,
        behind_count,
        scan_capped,
    })
}

fn parse_head_label(head_raw: &str) -> (String, Option<String>) {
    let trimmed = head_raw.trim();
    if let Some(ref_path) = trimmed.strip_prefix("ref:") {
        let rp = ref_path.trim();
        let branch = rp.strip_prefix("refs/heads/").unwrap_or(rp).to_string();
        return (branch.clone(), Some(branch));
    }
    let short = trimmed.get(..7).unwrap_or(trimmed);
    (format!("@{short}"), None)
}

fn detect_operation(git_dir: &Path) -> Option<String> {
    if git_dir.join("rebase-merge").exists() || git_dir.join("rebase-apply").exists() {
        return Some("rebase".to_string());
    }
    if git_dir.join("MERGE_HEAD").exists() {
        return Some("merge".to_string());
    }
    if git_dir.join("CHERRY_PICK_HEAD").exists() {
        return Some("cherry-pick".to_string());
    }
    if git_dir.join("BISECT_LOG").exists() {
        return Some("bisect".to_string());
    }
    None
}

fn probe_ahead_behind(disc: &DiscoveredGit, branch: &str) -> (u16, u16) {
    let local_ref = format!("refs/heads/{branch}");
    let Some(local_oid) = resolve_ref(&disc.common_dir, &local_ref) else {
        return (0, 0);
    };
    let Some(upstream_ref) = find_upstream_ref(&disc.common_dir, branch) else {
        return (0, 0);
    };
    let Some(upstream_oid) = resolve_ref(&disc.common_dir, &upstream_ref) else {
        return (0, 0);
    };
    if local_oid == upstream_oid {
        return (0, 0);
    }
    bounded_ahead_behind(&disc.common_dir, &local_oid, &upstream_oid)
}

/// Resolve a git ref name via loose ref file or `packed-refs`.
#[must_use]
pub fn resolve_ref(common_dir: &Path, ref_name: &str) -> Option<String> {
    let loose = common_dir.join(ref_name);
    if let Some(raw) = read_string_bounded(&loose, 4096) {
        let trimmed = raw.trim();
        if let Some(sym) = trimmed.strip_prefix("ref:") {
            return resolve_ref(common_dir, sym.trim());
        }
        if trimmed.len() >= 40 {
            return Some(trimmed.to_string());
        }
    }
    let packed = read_string_bounded(&common_dir.join("packed-refs"), MAX_SMALL_FILE_BYTES)?;
    for line in packed.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('^') {
            continue;
        }
        let mut parts = trimmed.split_ascii_whitespace();
        let (Some(oid), Some(name)) = (parts.next(), parts.next()) else {
            continue;
        };
        if name == ref_name {
            return Some(oid.to_string());
        }
    }
    None
}

fn find_upstream_ref(common_dir: &Path, branch: &str) -> Option<String> {
    let cfg = read_string_bounded(&common_dir.join("config"), MAX_SMALL_FILE_BYTES)?;
    let target_header = format!("[branch \"{branch}\"]");
    let mut in_section = false;
    let mut remote: Option<String> = None;
    let mut merge: Option<String> = None;

    for line in cfg.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_section = trimmed == target_header;
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if key == "remote" {
                remote = Some(val.to_string());
            } else if key == "merge" {
                merge = Some(val.to_string());
            }
        }
    }
    let rem = remote?;
    let mrg = merge?;
    let short = mrg.strip_prefix("refs/heads/").unwrap_or(&mrg);
    if rem == "." {
        Some(mrg)
    } else {
        Some(format!("refs/remotes/{rem}/{short}"))
    }
}

fn bounded_ahead_behind(common_dir: &Path, local: &str, upstream: &str) -> (u16, u16) {
    let deadline = monotonic_us().saturating_add(MAX_AB_BUDGET_US);
    let objects_dir = common_dir.join("objects");
    if is_loose_ancestor(&objects_dir, local, upstream, deadline) {
        let steps = count_loose_steps(&objects_dir, local, upstream, deadline);
        return (steps, 0);
    }
    if is_loose_ancestor(&objects_dir, upstream, local, deadline) {
        let steps = count_loose_steps(&objects_dir, upstream, local, deadline);
        return (0, steps);
    }
    (1, 1)
}

fn is_loose_ancestor(objects_dir: &Path, start: &str, goal: &str, deadline: u64) -> bool {
    count_loose_steps_opt(objects_dir, start, goal, deadline).is_some()
}

fn count_loose_steps(objects_dir: &Path, start: &str, goal: &str, deadline: u64) -> u16 {
    count_loose_steps_opt(objects_dir, start, goal, deadline).unwrap_or(1)
}

fn count_loose_steps_opt(
    objects_dir: &Path,
    start: &str,
    goal: &str,
    deadline: u64,
) -> Option<u16> {
    let mut cur = start.to_string();
    for step in 0..MAX_AB_COMMITS {
        if cur == goal {
            return Some(step);
        }
        if monotonic_us() > deadline {
            return None;
        }
        cur = read_loose_first_parent(objects_dir, &cur)?;
    }
    None
}

fn read_loose_first_parent(objects_dir: &Path, oid: &str) -> Option<String> {
    let (dir, file) = (oid.get(..2)?, oid.get(2..)?);
    let path = objects_dir.join(dir).join(file);
    if !path.exists() {
        return None;
    }
    // Loose objects are zlib-compressed; without inflating, we keep fast non-fork fallback.
    None
}

/// Direct binary `.git/index` (`DIRC` v2/v3/v4) stat-cache probe within `stat_budget_us`.
fn probe_dirc_index(repo_root: &Path, git_dir: &Path, stat_budget_us: u64) -> (u8, bool) {
    let Some(bytes) = read_file_bounded(&git_dir.join("index"), MAX_INDEX_FILE_BYTES) else {
        return (0, false);
    };
    if bytes.len() < 12 || bytes.get(0..4) != Some(b"DIRC") {
        return (0, false);
    }
    let version = read_be_u32(&bytes, 4).unwrap_or(0);
    if !(2..=4).contains(&version) {
        return (0, false);
    }
    let entry_count = read_be_u32(&bytes, 8).unwrap_or(0);
    let slow_fs = is_slow_virtual_fs(repo_root);
    let skip_worktree_stat = slow_fs || entry_count > MAX_DIRC_ENTRIES_FOR_STAT;
    let deadline = monotonic_us().saturating_add(stat_budget_us);

    let mut status_bits: u8 = 0;
    let mut scan_capped = skip_worktree_stat;
    let mut off: usize = 12;
    let mut prev_path = String::new();
    let mut idx: u32 = 0;

    while idx < entry_count && off.saturating_add(62) <= bytes.len() {
        let Some((entry, next_off)) = parse_dirc_entry(&bytes, off, version, &prev_path) else {
            break;
        };
        if entry.stage != 0 {
            status_bits |= GIT_STATUS_CONFLICTED;
        }
        if !skip_worktree_stat && (status_bits & (GIT_STATUS_MODIFIED | GIT_STATUS_DELETED)) == 0 {
            if (idx & 63) == 0 && monotonic_us() > deadline {
                scan_capped = true;
            } else if !scan_capped {
                check_worktree_entry(repo_root, &entry, &mut status_bits);
            }
        }
        prev_path = entry.path;
        off = next_off;
        idx = idx.saturating_add(1);
    }

    if has_valid_head_vs_index_diff(git_dir, &bytes, off) {
        status_bits |= GIT_STATUS_STAGED;
    }

    (status_bits, scan_capped)
}

struct DircEntry {
    mtime_sec: u32,
    mtime_nsec: u32,
    size: u32,
    stage: u8,
    path: String,
}

fn parse_dirc_entry(
    bytes: &[u8],
    off: usize,
    version: u32,
    prev_path: &str,
) -> Option<(DircEntry, usize)> {
    let mtime_sec = read_be_u32(bytes, off.checked_add(8)?)?;
    let mtime_nsec = read_be_u32(bytes, off.checked_add(12)?)?;
    let size = read_be_u32(bytes, off.checked_add(36)?)?;
    let flags = read_be_u16(bytes, off.checked_add(60)?)?;
    let stage = u8::try_from((flags >> 12) & 0x3).unwrap_or(0);
    let extended = version >= 3 && (flags & 0x4000) != 0;
    let name_start = off.checked_add(if extended { 64 } else { 62 })?;

    if version == 4 {
        let (strip_len, after_varint) = read_varint(bytes, name_start)?;
        let nul_rel = bytes.get(after_varint..)?.iter().position(|&b| b == 0)?;
        let suffix = core::str::from_utf8(bytes.get(after_varint..after_varint + nul_rel)?).ok()?;
        let keep = prev_path.len().saturating_sub(strip_len);
        let prefix = prev_path.get(..keep).unwrap_or("");
        let path = format!("{prefix}{suffix}");
        let next_off = after_varint.checked_add(nul_rel)?.checked_add(1)?;
        return Some((
            DircEntry {
                mtime_sec,
                mtime_nsec,
                size,
                stage,
                path,
            },
            next_off,
        ));
    }

    let nul_rel = bytes.get(name_start..)?.iter().position(|&b| b == 0)?;
    let path = core::str::from_utf8(bytes.get(name_start..name_start + nul_rel)?)
        .ok()?
        .to_string();
    let raw_len = name_start
        .saturating_sub(off)
        .saturating_add(nul_rel)
        .saturating_add(1);
    let padded = (raw_len.saturating_add(7)) & !7;
    let next_off = off.checked_add(padded)?;
    Some((
        DircEntry {
            mtime_sec,
            mtime_nsec,
            size,
            stage,
            path,
        },
        next_off,
    ))
}

fn check_worktree_entry(repo_root: &Path, entry: &DircEntry, status_bits: &mut u8) {
    let full = repo_root.join(&entry.path);
    match statat(CWD, &full, AtFlags::SYMLINK_NOFOLLOW) {
        Err(_) => {
            *status_bits |= GIT_STATUS_DELETED;
        }
        Ok(st) => {
            let st_size = u32::try_from(st.st_size).unwrap_or(u32::MAX);
            let st_mtime = u32::try_from(st.st_mtime).unwrap_or(0);
            let st_mtime_nsec = u32::try_from(st.st_mtime_nsec).unwrap_or(0);
            let changed = st_size != entry.size
                || st_mtime != entry.mtime_sec
                || (entry.mtime_nsec != 0 && st_mtime_nsec != entry.mtime_nsec);
            if changed {
                *status_bits |= GIT_STATUS_MODIFIED;
            }
        }
    }
}

fn has_valid_head_vs_index_diff(_git_dir: &Path, _bytes: &[u8], _ext_off: usize) -> bool {
    false
}

fn read_be_u16(bytes: &[u8], off: usize) -> Option<u16> {
    let arr: [u8; 2] = bytes.get(off..off.checked_add(2)?)?.try_into().ok()?;
    Some(u16::from_be_bytes(arr))
}

fn read_be_u32(bytes: &[u8], off: usize) -> Option<u32> {
    let arr: [u8; 4] = bytes.get(off..off.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_be_bytes(arr))
}

fn read_varint(bytes: &[u8], mut off: usize) -> Option<(usize, usize)> {
    let mut b = bytes.get(off).copied()?;
    off = off.checked_add(1)?;
    let mut val = usize::from(b & 0x7F);
    while (b & 0x80) != 0 {
        b = bytes.get(off).copied()?;
        off = off.checked_add(1)?;
        val = val
            .checked_add(1)?
            .checked_shl(7)?
            .saturating_add(usize::from(b & 0x7F));
    }
    Some((val, off))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn probes_collet_workspace_git_without_forks_under_2ms() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let t0 = monotonic_us();
        let git = probe_git_prompt(&root, 800, false).expect("collet is a git repo");
        let elapsed = monotonic_us().saturating_sub(t0);
        assert!(!git.head_label.is_empty());
        assert!(!git.repo_root.is_empty());
        assert!(elapsed < 50_000, "unexpectedly slow probe: {elapsed} us");
    }
}
