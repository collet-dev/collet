//! Pure-safe (`#![forbid(unsafe_code)]`) mount-aware `$PATH` executable cache for
//! `libstride.so` (RFC-0004 §2.3.1, ADR-0008).
//!
//! A prompt never waits for a slow mount: native directories are rescanned only when
//! their mtime changes, and 9p/DrvFS, CIFS and NFS directories are read once per
//! session, one at a time, while Readline waits for input.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::os::fd::BorrowedFd;
use std::path::Path;

use collet_index::{
    blake3_128_pair, is_slow_fs_magic, parse_slow_mounts, path_on_slow_mount, slow_mount_admits,
};
use rustix::fs::{
    AtFlags, CWD, Dir, DirEntry, FileType, Mode, OFlags, accessat, fstatfs, openat, statat,
};

use crate::complete_fs::read_text_bounded;

const DRVFS_CAP: usize = 4_096;
const MOUNTINFO_MAX_BYTES: usize = 64 * 1024;
/// Not-yet-executable files remembered per native directory, so a later `chmod +x`
/// (which leaves the directory mtime alone) is noticed at the next prompt.
const MAX_PENDING: usize = 16;

/// `(mtime_sec, mtime_nsec, dev, ino)` of a `$PATH` directory; all zero when it is missing.
type DirStamp = (i64, u64, u64, u64);

/// One `$PATH` directory and the executable names found in it (`6` fields <= 12).
#[derive(Debug, Default)]
pub(crate) struct PathDir {
    pub path: String,
    /// Executable names in this directory, sorted ascending.
    pub names: Vec<String>,
    slow: bool,
    scanned: bool,
    /// Regular files here that were not executable at the last scan (native only).
    pending: Vec<String>,
    stamp: DirStamp,
}

/// The commands Bash can run by name: `$PATH` executables per directory, the shell's own
/// aliases and functions, and all of them as one merged sorted list (`5` fields <= 12).
#[derive(Debug)]
pub(crate) struct PathCache {
    /// Bash's working directory, which a relative `$PATH` entry is looked up from.
    cwd: BorrowedFd<'static>,
    hash: (u64, u64),
    /// `$PATH` directories in lookup order, without duplicates.
    pub dirs: Vec<PathDir>,
    /// Aliases, then functions, each held like a directory named `alias` / `function`.
    /// Bash looks a command word up in this order before it searches `$PATH`.
    shell: [PathDir; 2],
    /// Every command name known, sorted ascending and deduplicated.
    pub cmds: Vec<String>,
}

impl PathCache {
    /// An empty cache holding the one directory it may open files from.
    #[tauten::startup]
    pub fn new() -> Self {
        Self {
            cwd: CWD,
            hash: (0, 0),
            dirs: Vec::new(),
            shell: <[PathDir; 2]>::default(),
            cmds: Vec::new(),
        }
    }

    /// Prompt-start refresh: one `stat()` per native directory and nothing on slow
    /// mounts. A native directory is read again only when its mtime changed or one of
    /// its not-yet-executable files became executable.
    pub fn refresh(&mut self, path_env: &str) {
        let h = blake3_128_pair(path_env.as_bytes());
        let mut dirty = h != self.hash;
        if dirty {
            self.hash = h;
            self.relist(path_env);
        }
        let cwd = self.cwd;
        let mut seen: Vec<(u64, u64)> = Vec::new();
        for dir in self.dirs.iter_mut().filter(|d| !d.slow) {
            let stamp: DirStamp = statat(cwd, dir.path.as_str(), AtFlags::empty())
                .map_or((0, 0, 0, 0), |st| {
                    (st.st_mtime, st.st_mtime_nsec, st.st_dev, st.st_ino)
                });
            // `/bin` is usually a link to `/usr/bin`: read one directory once.
            let id = (stamp.2, stamp.3);
            let repeat = seen.contains(&id);
            seen.push(id);
            if repeat {
                // No stamp is kept: once the other entry leaves `$PATH`, this one is read.
                dirty |= !dir.names.is_empty();
                dir.names = Vec::new();
                dir.stamp = DirStamp::default();
                dir.scanned = true;
                continue;
            }
            let woke = dir.pending.iter().any(|name| is_exec(cwd, &dir.path, name));
            if dir.scanned && stamp == dir.stamp && !woke {
                continue;
            }
            dir.stamp = stamp;
            dir.scan(cwd);
            dirty = true;
        }
        if dirty {
            self.merge();
        }
    }

    /// Take the aliases and the functions Bash holds at this prompt, in any order.
    /// Nothing is rebuilt unless a name was added or removed since the last prompt.
    pub fn set_shell_names(&mut self, lists: [Vec<String>; 2]) {
        let mut dirty = false;
        for ((dir, names), kind) in self.shell.iter_mut().zip(lists).zip(["alias", "function"]) {
            if dir.names != names {
                dir.path = kind.to_string();
                dir.names = names;
                dirty = true;
            }
        }
        if dirty {
            self.merge();
        }
    }

    /// Read one slow-mount directory that this session has not read yet. Returns `false`
    /// when none is left, so the caller can stop asking.
    pub fn scan_pending(&mut self) -> bool {
        let Some(dir) = self.dirs.iter_mut().find(|d| !d.scanned) else {
            return false;
        };
        dir.scan(self.cwd);
        if !dir.names.is_empty() {
            self.merge();
        }
        true
    }

    /// Instant in-memory `$PATH` membership check (`0` syscalls).
    pub fn contains(&self, cmd: &str) -> bool {
        self.cmds
            .binary_search_by(|known| known.as_str().cmp(cmd))
            .is_ok()
    }

    /// Where Bash would take `cmd` from: `alias`, `function`, or the first `$PATH`
    /// directory holding it (`0` syscalls: a binary search per directory).
    pub fn home_of(&self, cmd: &str) -> Option<&str> {
        let shell = self.shell.iter().find(|d| d.names.iter().any(|n| n == cmd));
        shell
            .or_else(|| {
                let has = |d: &&PathDir| d.names.binary_search_by(|n| n.as_str().cmp(cmd)).is_ok();
                self.dirs.iter().find(has)
            })
            .map(|d| d.path.as_str())
    }

    /// Rebuild the directory list for a new `$PATH`, keeping what is already known about
    /// each directory so a slow mount is still read at most once per session.
    fn relist(&mut self, path_env: &str) {
        let text = read_text_bounded(Path::new("/proc/self/mountinfo"), MOUNTINFO_MAX_BYTES)
            .unwrap_or_default();
        let mounts = parse_slow_mounts(&text);
        let mut old = core::mem::take(&mut self.dirs);
        for path in path_env.split(':') {
            if path.is_empty() || self.dirs.iter().any(|d| d.path == path) {
                continue;
            }
            let dir = match old.iter().position(|d| d.path == path) {
                Some(at) => old.swap_remove(at),
                None => PathDir {
                    path: path.to_string(),
                    slow: path_on_slow_mount(&mounts, path),
                    ..PathDir::default()
                },
            };
            self.dirs.push(dir);
        }
    }

    fn merge(&mut self) {
        let mut all = BTreeSet::new();
        for name in self.shell.iter().chain(&self.dirs).flat_map(|d| &d.names) {
            all.insert(name.clone());
        }
        self.cmds = all.into_iter().collect();
    }
}

impl PathDir {
    /// A directory already read, for tests of code that only looks commands up.
    #[cfg(test)]
    pub(crate) fn listing(path: &str, names: &[&str]) -> Self {
        Self {
            path: path.to_string(),
            names: names.iter().map(ToString::to_string).collect(),
            scanned: true,
            ..Self::default()
        }
    }

    /// Read the directory once: `getdents64` only on slow mounts, plus one `access()`
    /// per candidate on native ones.
    fn scan(&mut self, cwd: BorrowedFd<'_>) {
        let mut found = BTreeSet::new();
        self.scanned = true;
        self.pending.clear();
        if let Ok(fd) = openat(
            cwd,
            self.path.as_str(),
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            let magic = fstatfs(&fd).map_or(0, |st| st.f_type);
            // A symlinked `$PATH` entry can lead to a slow mount `mountinfo` did not show.
            self.slow |= is_slow_fs_magic(magic);
            let entries = Dir::new(fd).into_iter().flatten();
            for entry in entries.take(DRVFS_CAP).flatten() {
                if let Some(name) = candidate_name(&entry) {
                    self.admit(cwd, name, magic, &mut found);
                }
            }
        }
        self.names = found.into_iter().collect();
    }

    /// Keep `name` when it can be run. On a native filesystem a file that is not
    /// executable yet is remembered, so a later `chmod +x` is noticed.
    fn admit(&mut self, cwd: BorrowedFd<'_>, name: &str, magic: i64, found: &mut BTreeSet<String>) {
        let runnable = slow_mount_admits(magic, name);
        if runnable.unwrap_or_else(|| is_exec(cwd, &self.path, name)) {
            found.insert(name.to_string());
        } else if runnable.is_none() && self.pending.len() < MAX_PENDING {
            self.pending.push(name.to_string());
        }
    }
}

/// The entry's name when it could be a command: a regular file, a link, or an entry whose
/// type the filesystem does not report.
fn candidate_name(entry: &DirEntry) -> Option<&str> {
    let name = entry.file_name().to_str().ok()?;
    let is_file = matches!(
        entry.file_type(),
        FileType::RegularFile | FileType::Symlink | FileType::Unknown
    );
    (is_file && name != "." && name != "..").then_some(name)
}

fn is_exec(cwd: BorrowedFd<'_>, dir: &str, name: &str) -> bool {
    accessat(
        cwd,
        Path::new(dir).join(name),
        rustix::fs::Access::EXEC_OK,
        AtFlags::empty(),
    )
    .is_ok()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::thread::sleep;
    use std::time::Duration;

    use super::*;

    fn write_file(dir: &Path, name: &str, mode: u32) {
        let path = dir.join(name);
        fs::write(&path, "#!/bin/sh\n").expect("write");
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("chmod");
    }

    #[test]
    fn native_dir_is_read_again_only_when_its_mtime_changes() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bin = tmp.path().join("bin");
        fs::create_dir(&bin).expect("mkdir");
        write_file(&bin, "zq-first", 0o755);
        let path_env = format!("{}:{}:/nonexistent-zq", bin.display(), bin.display());

        let mut cache = PathCache::new();
        cache.refresh(&path_env);
        assert_eq!(cache.cmds, ["zq-first"]);
        assert_eq!(cache.dirs.len(), 2, "duplicate `$PATH` entries collapse");
        assert!(
            cache
                .dirs
                .iter()
                .all(|d| d.scanned && !d.slow && d.pending.is_empty())
        );

        // Same mtime: the directory is not read, so a name planted behind the cache's back
        // stays as it is.
        if let Some(dir) = cache.dirs.first_mut() {
            dir.names = vec!["zq-planted".to_string()];
        }
        cache.refresh(&path_env);
        assert_eq!(cache.dirs.first().map(|d| d.names.len()), Some(1));
        assert!(
            cache
                .dirs
                .first()
                .is_some_and(|d| d.names == ["zq-planted"])
        );

        // A new file changes the directory mtime and is picked up at the next prompt.
        sleep(Duration::from_millis(20));
        write_file(&bin, "zq-second", 0o755);
        write_file(&bin, "zq-notes", 0o644);
        cache.refresh(&path_env);
        assert_eq!(cache.cmds, ["zq-first", "zq-second"]);
        assert!(cache.contains("zq-second") && !cache.contains("zq-notes"));

        // `chmod +x` leaves the directory mtime alone, yet the file was remembered as
        // not yet executable and is noticed at the next prompt.
        let mtime_before = fs::metadata(&bin)
            .and_then(|m| m.modified())
            .expect("mtime");
        fs::set_permissions(bin.join("zq-notes"), fs::Permissions::from_mode(0o755))
            .expect("chmod");
        let mtime_after = fs::metadata(&bin)
            .and_then(|m| m.modified())
            .expect("mtime");
        assert_eq!(
            mtime_before, mtime_after,
            "the directory itself did not change"
        );
        cache.refresh(&path_env);
        assert!(cache.contains("zq-notes"));
        assert!(cache.dirs.iter().all(|d| d.pending.is_empty()));
    }

    #[test]
    fn linked_directory_is_read_once_its_target_leaves_the_path() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bin = tmp.path().join("usr-bin");
        let link = tmp.path().join("bin");
        fs::create_dir(&bin).expect("mkdir");
        std::os::unix::fs::symlink(&bin, &link).expect("symlink");
        write_file(&bin, "zq-tool", 0o755);

        let mut cache = PathCache::new();
        cache.refresh(&format!("{}:{}", bin.display(), link.display()));
        assert_eq!(cache.cmds, ["zq-tool"]);
        assert!(cache.dirs.last().is_some_and(|d| d.names.is_empty()));

        cache.refresh(&link.display().to_string());
        assert_eq!(cache.cmds, ["zq-tool"]);
    }

    #[test]
    fn slow_mount_dir_is_never_read_at_a_prompt_and_only_once_per_session() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let win = tmp.path().join("win");
        fs::create_dir(&win).expect("mkdir");
        write_file(&win, "zq-tool", 0o755);
        let win_path = win.display().to_string();

        // A directory already classified as slow (as `mountinfo` does for `/mnt/c`).
        let mut cache = PathCache {
            hash: blake3_128_pair(win_path.as_bytes()),
            ..PathCache::new()
        };
        cache.dirs.push(PathDir {
            path: win_path.clone(),
            slow: true,
            ..PathDir::default()
        });
        cache.refresh(&win_path);
        assert!(cache.cmds.is_empty(), "a prompt must not read a slow mount");

        // The idle pass reads it once, then reports nothing left to do.
        assert!(cache.scan_pending());
        assert_eq!(cache.cmds, ["zq-tool"]);
        assert!(!cache.scan_pending());

        // Neither a changed directory nor a changed `$PATH` makes a prompt read it again.
        sleep(Duration::from_millis(20));
        write_file(&win, "zq-later", 0o755);
        cache.refresh(&win_path);
        cache.refresh(&format!("/nonexistent-zq:{win_path}"));
        assert_eq!(cache.cmds, ["zq-tool"]);
        assert!(!cache.scan_pending());
        assert_eq!(cache.dirs.len(), 2);
    }
}
