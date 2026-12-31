//! `rustix::fs` atomic file, `0600` regular-file verification, and directory helpers
//! (RFC-0004 §4.3, zero ambient `std::fs`).

use std::os::fd::AsFd;
use std::path::{Path, PathBuf};

use rustix::fs::{
    Access, AtFlags, CWD, FileType, Mode, OFlags, accessat, chmod, fstat, mkdir, open, rename,
    statat,
};
use rustix::io::{Errno, write};

/// Check whether `path` is an existing directory without following broken symlinks.
#[must_use]
pub fn dir_exists(path: &Path) -> bool {
    let Ok(st) = statat(CWD, path, AtFlags::empty()) else {
        return false;
    };
    FileType::from_raw_mode(st.st_mode) == FileType::Directory
}

/// Returns `true` when `path` is a symbolic link (`lstat` / `SYMLINK_NOFOLLOW`).
#[must_use]
pub fn is_symlink(path: &Path) -> bool {
    let Ok(st) = statat(CWD, path, AtFlags::SYMLINK_NOFOLLOW) else {
        return false;
    };
    FileType::from_raw_mode(st.st_mode) == FileType::Symlink
}

/// Returns `true` when `path` exists (following symlinks) as a regular readable file.
#[must_use]
pub fn is_readable_file(path: &Path) -> bool {
    let Ok(st) = statat(CWD, path, AtFlags::empty()) else {
        return false;
    };
    FileType::from_raw_mode(st.st_mode) == FileType::RegularFile
        && accessat(CWD, path, Access::READ_OK, AtFlags::empty()).is_ok()
}

/// Returns `true` when `path` exists on disk (including dangling symlinks).
#[must_use]
pub fn path_exists_lstat(path: &Path) -> bool {
    statat(CWD, path, AtFlags::SYMLINK_NOFOLLOW).is_ok()
}

/// Create parent directories of `file_path` with `0700` mode.
pub fn ensure_parent_dir_0700(file_path: &Path) -> Result<(), String> {
    let Some(parent) = file_path.parent() else {
        return Ok(());
    };
    if parent.as_os_str().is_empty() {
        return Ok(());
    }
    let mut cur = PathBuf::new();
    for comp in parent.components() {
        cur.push(comp);
        if cur.as_os_str() == "/" {
            continue;
        }
        match mkdir(&cur, Mode::RWXU) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(err) => return Err(format!("mkdir {} failed: {err}", cur.display())),
        }
    }
    Ok(())
}

/// Open or create `path` with `O_NOFOLLOW | 0600`, rejecting symlinks, FIFOs, and devices.
pub fn ensure_regular_file_0600(path: &Path) -> Result<(), String> {
    let mode = Mode::RUSR | Mode::WUSR;
    let flags = OFlags::RDWR | OFlags::CREATE | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let fd = open(path, flags, mode)
        .map_err(|e| format!("open {} (0600 nofollow) failed: {e}", path.display()))?;
    let st = fstat(&fd).map_err(|e| format!("fstat {} failed: {e}", path.display()))?;
    if FileType::from_raw_mode(st.st_mode) != FileType::RegularFile {
        return Err(format!("refusing non-regular DB path {}", path.display()));
    }
    let _ = chmod(path, mode);
    Ok(())
}

/// Tighten `-wal` and `-shm` SQLite sidecars to `0600` if present.
pub fn tighten_sidecar_perms(db_path: &Path) {
    let mode = Mode::RUSR | Mode::WUSR;
    let base = db_path.as_os_str().to_string_lossy();
    let wal = PathBuf::from(format!("{base}-wal"));
    let shm = PathBuf::from(format!("{base}-shm"));
    let _ = chmod(&wal, mode);
    let _ = chmod(&shm, mode);
}

/// Atomically write `bytes` to `target` with `0600` permissions via temp file + `rename`.
pub fn write_atomic_0600(target: &Path, bytes: &[u8], pid: u32) -> Result<(), String> {
    ensure_parent_dir_0700(target)?;
    let tmp = PathBuf::from(format!("{}.tmp.{pid}", target.display()));
    let mode = Mode::RUSR | Mode::WUSR;
    let flags =
        OFlags::WRONLY | OFlags::CREATE | OFlags::TRUNC | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let fd = open(&tmp, flags, mode)
        .map_err(|e| format!("open temp snapshot {} failed: {e}", tmp.display()))?;
    let mut rem = bytes;
    while !rem.is_empty() {
        match write(fd.as_fd(), rem) {
            Ok(0) => return Err("short write to temp snapshot".to_string()),
            Ok(n) => rem = rem.get(n..).unwrap_or(b""),
            Err(Errno::INTR) => continue,
            Err(e) => return Err(format!("write temp snapshot failed: {e}")),
        }
    }
    drop(fd);
    rename(&tmp, target).map_err(|e| {
        format!(
            "atomic rename {} -> {} failed: {e}",
            tmp.display(),
            target.display()
        )
    })?;
    let _ = chmod(target, mode);
    Ok(())
}

/// Atomically write `bytes` to `target` with `0644` permissions (for non-secret config files).
pub fn write_atomic_0644(target: &Path, bytes: &[u8], pid: u32) -> Result<(), String> {
    ensure_parent_dir_0700(target)?;
    let tmp = PathBuf::from(format!("{}.tmp.{pid}", target.display()));
    let mode = Mode::RUSR | Mode::WUSR | Mode::RGRP | Mode::ROTH;
    let flags =
        OFlags::WRONLY | OFlags::CREATE | OFlags::TRUNC | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let fd = open(&tmp, flags, mode)
        .map_err(|e| format!("open temp config {} failed: {e}", tmp.display()))?;
    let mut rem = bytes;
    while !rem.is_empty() {
        match write(fd.as_fd(), rem) {
            Ok(0) => return Err("short write to temp config".to_string()),
            Ok(n) => rem = rem.get(n..).unwrap_or(b""),
            Err(Errno::INTR) => continue,
            Err(e) => return Err(format!("write temp config failed: {e}")),
        }
    }
    drop(fd);
    rename(&tmp, target).map_err(|e| {
        format!(
            "atomic rename {} -> {} failed: {e}",
            tmp.display(),
            target.display()
        )
    })?;
    let _ = chmod(target, mode);
    Ok(())
}

/// Format relative age for drawer metadata display.
#[must_use]
pub fn format_relative_age(now_ms: u64, then_ms: u64) -> String {
    let secs = now_ms.saturating_sub(then_ms) / 1_000;
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3_600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h", secs / 3_600)
    } else {
        format!("{}d", secs / 86_400)
    }
}
