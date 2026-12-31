//! Descriptor-relative `tmpfs` ring persistence (`0700` dirs, `0600` atomic files,
//! stale-ring `/proc/<pid>/stat` `start_ticks` verification, and silent `ENOSPC`
//! blast-radius isolation; RFC-0013 §2.2, §3).
//!
//! Uses strictly capability-relative `rustix::fs::{openat, mkdirat, unlinkat, renameat,
//! fchmod, Dir::read_from}` with ZERO ambient path calls (`TAU-S050` clean).

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use collet_reel::{
    MAX_BLOCK_BYTES, ProcStatIdentity, ReelBlockEntry, ReelBlockV1, ReelRing, ReelSessionV1,
    ReelStatsV1, parse_proc_stat_identity,
};
use rustix::fs::{AtFlags, Dir, Mode, OFlags, fchmod, mkdirat, openat, renameat, unlinkat};
use rustix::io::{Errno, read, write};

/// Maximum metadata file bytes (`index.jsonl`, `stats.json`, `session.json`).
pub const MAX_META_BYTES: usize = 4 * 1024 * 1024;

/// Maximum raw block payload file bytes (`4 MiB` + safety headroom).
pub const MAX_RAW_FILE_BYTES: usize = MAX_BLOCK_BYTES + 1024;

const MAX_PROC_STAT_BYTES: usize = 16 * 1024;

/// Canonical ring subdirectory name (`reel-<tty_nr>`).
#[must_use]
pub fn ring_dir_name(tty_nr: u32) -> String {
    format!("reel-{tty_nr}")
}

/// Write every byte in `bytes` to `fd`, retrying on `EINTR`.
pub fn write_all_fd(fd: BorrowedFd<'_>, mut bytes: &[u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        match write(fd, bytes) {
            Ok(0) => {
                return Err(io::Error::new(io::ErrorKind::WriteZero, "short zero write"));
            }
            Ok(n) => bytes = bytes.get(n..).unwrap_or(b""),
            Err(Errno::INTR) => continue,
            Err(err) => return Err(io::Error::from(err)),
        }
    }
    Ok(())
}

/// Read a bounded file relative to `dir` with `O_NOFOLLOW | O_CLOEXEC`.
pub fn read_file_at(dir: BorrowedFd<'_>, rel: &str, max_bytes: usize) -> io::Result<Vec<u8>> {
    let fd = openat(
        dir,
        rel,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
    )
    .map_err(io::Error::from)?;
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match read(&fd, &mut buf) {
            Ok(0) => return Ok(out),
            Ok(n) => {
                if out.len().saturating_add(n) > max_bytes {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "file exceeds bounded size",
                    ));
                }
                if let Some(chunk) = buf.get(..n) {
                    out.extend_from_slice(chunk);
                }
            }
            Err(Errno::INTR) => continue,
            Err(err) => return Err(io::Error::from(err)),
        }
    }
}

/// Parse `/proc/<target>` (`"self/stat"` or `"<pid>/stat"`) via open `proc_fd`.
#[must_use]
pub fn read_proc_stat_at(proc_fd: BorrowedFd<'_>, target: &str) -> Option<ProcStatIdentity> {
    let bytes = read_file_at(proc_fd, target, MAX_PROC_STAT_BYTES).ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    parse_proc_stat_identity(text)
}

/// Verify that `session.relay_pid` is alive with matching `start_ticks`.
#[must_use]
pub fn is_session_live(proc_fd: BorrowedFd<'_>, session: &ReelSessionV1) -> bool {
    let target = format!("{}/stat", session.relay_pid);
    read_proc_stat_at(proc_fd, &target).is_some_and(|st| st.start_ticks == session.start_ticks)
}

/// Atomically write `bytes` into `dir/<name>` with mode `0600` via temp file + `renameat`.
pub fn write_atomic_at_0600(
    dir: BorrowedFd<'_>,
    name: &str,
    bytes: &[u8],
    pid: u32,
) -> io::Result<()> {
    let tmp = format!("{name}.tmp.{pid}");
    let mode = Mode::RUSR | Mode::WUSR;
    let flags =
        OFlags::WRONLY | OFlags::CREATE | OFlags::TRUNC | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let fd = openat(dir, &tmp, flags, mode).map_err(io::Error::from)?;
    if let Err(err) = write_all_fd(fd.as_fd(), bytes) {
        drop(fd);
        let _ = unlinkat(dir, &tmp, AtFlags::empty());
        return Err(err);
    }
    let _ = fchmod(&fd, mode);
    drop(fd);
    if let Err(err) = renameat(dir, &tmp, dir, name) {
        let _ = unlinkat(dir, &tmp, AtFlags::empty());
        return Err(io::Error::from(err));
    }
    Ok(())
}

fn unlink_dir_files(dir_fd: BorrowedFd<'_>) {
    let Ok(mut dir) = Dir::read_from(dir_fd) else {
        return;
    };
    let mut names = Vec::new();
    while let Some(Ok(entry)) = dir.next() {
        let raw = entry.file_name().to_bytes();
        if raw == b"." || raw == b".." {
            continue;
        }
        if let Ok(name) = std::str::from_utf8(raw) {
            names.push(name.to_string());
        }
    }
    for name in &names {
        let _ = unlinkat(dir_fd, name.as_str(), AtFlags::empty());
    }
}

/// Best-effort descriptor-relative purge of `<parent_fd>/<dir_name>` and its `blocks/` subdir.
pub fn purge_ring_dir(parent_fd: BorrowedFd<'_>, dir_name: &str) {
    let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let Ok(ring_fd) = openat(parent_fd, dir_name, dir_flags, Mode::empty()) else {
        return;
    };
    if let Ok(blocks_fd) = openat(&ring_fd, "blocks", dir_flags, Mode::empty()) {
        unlink_dir_files(blocks_fd.as_fd());
        drop(blocks_fd);
        let _ = unlinkat(&ring_fd, "blocks", AtFlags::REMOVEDIR);
    }
    unlink_dir_files(ring_fd.as_fd());
    drop(ring_fd);
    let _ = unlinkat(parent_fd, dir_name, AtFlags::REMOVEDIR);
}

/// Active `tmpfs` ring directory store owned by the PTY relay (`4` fields <= 12).
pub struct RingStore {
    ring_fd: OwnedFd,
    blocks_fd: OwnedFd,
    relay_pid: u32,
    tty_nr: u32,
}

impl RingStore {
    /// Initialize `reel-<tty_nr>/` under `parent_fd`, purging any stale dead-relay ring first.
    pub fn init(
        parent_fd: BorrowedFd<'_>,
        proc_fd: BorrowedFd<'_>,
        session: &ReelSessionV1,
    ) -> io::Result<Self> {
        let dir_name = ring_dir_name(session.tty_nr);
        let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;

        if let Ok(existing_fd) = openat(parent_fd, &dir_name, dir_flags, Mode::empty()) {
            let live = read_session_at(existing_fd.as_fd())
                .is_ok_and(|existing| is_session_live(proc_fd, &existing));
            drop(existing_fd);
            if live {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("active reel session already owns {dir_name}"),
                ));
            }
            purge_ring_dir(parent_fd, &dir_name);
        }

        match mkdirat(parent_fd, &dir_name, Mode::RWXU) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(err) => return Err(io::Error::from(err)),
        }
        let ring_fd = openat(parent_fd, &dir_name, dir_flags, Mode::empty())?;
        let _ = fchmod(&ring_fd, Mode::RWXU);

        match mkdirat(&ring_fd, "blocks", Mode::RWXU) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(err) => return Err(io::Error::from(err)),
        }
        let blocks_fd = openat(&ring_fd, "blocks", dir_flags, Mode::empty())?;
        let _ = fchmod(&blocks_fd, Mode::RWXU);

        let sess_bytes = serde_json::to_vec(session)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        write_atomic_at_0600(
            ring_fd.as_fd(),
            "session.json",
            &sess_bytes,
            session.relay_pid,
        )?;
        write_atomic_at_0600(ring_fd.as_fd(), "index.jsonl", b"", session.relay_pid)?;

        let stats_bytes = serde_json::to_vec(&ReelStatsV1::new(session.tty_nr))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        write_atomic_at_0600(
            ring_fd.as_fd(),
            "stats.json",
            &stats_bytes,
            session.relay_pid,
        )?;

        Ok(Self {
            ring_fd,
            blocks_fd,
            relay_pid: session.relay_pid,
            tty_nr: session.tty_nr,
        })
    }

    /// Persist a newly sealed block, unlink evicted blocks, and update `index.jsonl` + `stats.json`.
    ///
    /// On ANY filesystem error (`ENOSPC`, `EACCES`, etc.), marks `ring.mark_degraded()` and
    /// returns silently so PTY forwarding is never disrupted.
    pub fn persist_sealed(&self, ring: &mut ReelRing, entry: &ReelBlockEntry, evicted: &[u64]) {
        if self.try_persist_sealed(ring, entry, evicted).is_err() {
            ring.mark_degraded();
        }
    }

    fn try_persist_sealed(
        &self,
        ring: &ReelRing,
        entry: &ReelBlockEntry,
        evicted: &[u64],
    ) -> io::Result<()> {
        let block_name = format!("{}.raw", entry.meta.seq);
        write_atomic_at_0600(
            self.blocks_fd.as_fd(),
            &block_name,
            &entry.raw_bytes,
            self.relay_pid,
        )?;
        for &old_seq in evicted {
            let old_name = format!("{old_seq}.raw");
            let _ = unlinkat(self.blocks_fd.as_fd(), &old_name, AtFlags::empty());
        }

        let mut index_buf = Vec::new();
        for item in ring.iter() {
            let line = serde_json::to_string(&item.meta)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
            index_buf.extend_from_slice(line.as_bytes());
            index_buf.push(b'\n');
        }
        write_atomic_at_0600(
            self.ring_fd.as_fd(),
            "index.jsonl",
            &index_buf,
            self.relay_pid,
        )?;

        let mut stats = read_stats(self.ring_fd.as_fd(), self.tty_nr);
        stats.blocks_recorded = ring.blocks_recorded();
        stats.total_bytes = ring.total_bytes() as u64;
        let stats_bytes = serde_json::to_vec(&stats)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        write_atomic_at_0600(
            self.ring_fd.as_fd(),
            "stats.json",
            &stats_bytes,
            self.relay_pid,
        )?;
        Ok(())
    }
}

/// Read `session.json` from an open ring directory descriptor.
pub fn read_session_at(ring_fd: BorrowedFd<'_>) -> Result<ReelSessionV1, String> {
    let bytes = read_file_at(ring_fd, "session.json", MAX_META_BYTES)
        .map_err(|e| format!("failed to read session.json: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("invalid session.json: {e}"))
}

/// Parse `<tty_nr>-<start_ticks>` from `COLLET_REEL_KEY`.
#[must_use]
pub fn parse_reel_key(key: &str) -> Option<(u32, u64)> {
    let (tty_str, ticks_str) = key.split_once('-')?;
    let tty_nr = tty_str.parse::<u32>().ok()?;
    let ticks = ticks_str.parse::<u64>().ok()?;
    Some((tty_nr, ticks))
}

/// Check whether the current process is already inside a live `reel` session on its own PTY.
#[must_use]
pub fn is_nested_live_session(
    parent_fd: BorrowedFd<'_>,
    proc_fd: BorrowedFd<'_>,
    reel_key: Option<&str>,
) -> bool {
    let Some(key) = reel_key else {
        return false;
    };
    let Some((key_tty, key_ticks)) = parse_reel_key(key) else {
        return false;
    };
    let Some(self_stat) = read_proc_stat_at(proc_fd, "self/stat") else {
        return false;
    };
    if self_stat.tty_nr <= 0 || u32::try_from(self_stat.tty_nr).ok() != Some(key_tty) {
        return false;
    }
    let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let Ok(ring_fd) = openat(parent_fd, ring_dir_name(key_tty), dir_flags, Mode::empty()) else {
        return false;
    };
    read_session_at(ring_fd.as_fd())
        .is_ok_and(|s| s.start_ticks == key_ticks && is_session_live(proc_fd, &s))
}

/// Resolve and validate the live ring directory for query subcommands.
///
/// Prefers `/proc/self/stat` `tty_nr` when `> 0`, falling back to `COLLET_REEL_KEY` when
/// `tty_nr == 0` (e.g., redirected/detached pipelines).
pub fn open_live_ring(
    parent_fd: BorrowedFd<'_>,
    proc_fd: BorrowedFd<'_>,
    reel_key: Option<&str>,
) -> Result<(OwnedFd, ReelSessionV1), String> {
    let self_stat = read_proc_stat_at(proc_fd, "self/stat");
    let (tty_nr, expected_ticks) = match self_stat.and_then(|s| (s.tty_nr > 0).then_some(s.tty_nr))
    {
        Some(tty) => {
            let dev = u32::try_from(tty).unwrap_or(0);
            (dev, None)
        }
        None => {
            let key = reel_key.ok_or_else(|| {
                "no active reel session (controlling tty absent and COLLET_REEL_KEY unset)"
                    .to_string()
            })?;
            let (dev, ticks) =
                parse_reel_key(key).ok_or_else(|| format!("malformed COLLET_REEL_KEY '{key}'"))?;
            (dev, Some(ticks))
        }
    };

    let dir_name = ring_dir_name(tty_nr);
    let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let ring_fd = openat(parent_fd, &dir_name, dir_flags, Mode::empty())
        .map_err(|_| format!("no active reel session for tty {tty_nr}"))?;
    let session = read_session_at(ring_fd.as_fd())?;
    if !is_session_live(proc_fd, &session) {
        return Err(format!(
            "reel session for tty {tty_nr} is stale (relay exited)"
        ));
    }
    if let Some(ticks) = expected_ticks
        && session.start_ticks != ticks
    {
        return Err(format!(
            "reel session key mismatch for tty {tty_nr} (stale COLLET_REEL_KEY)"
        ));
    }
    Ok((ring_fd, session))
}

/// Read all `reel.block.v1` entries from `index.jsonl` in oldest-first order.
pub fn read_index(ring_fd: BorrowedFd<'_>) -> Result<Vec<ReelBlockV1>, String> {
    let bytes = read_file_at(ring_fd, "index.jsonl", MAX_META_BYTES)
        .map_err(|e| format!("failed to read index.jsonl: {e}"))?;
    let text = std::str::from_utf8(&bytes).map_err(|e| format!("non-UTF-8 index.jsonl: {e}"))?;
    let mut blocks = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(rec) = serde_json::from_str::<ReelBlockV1>(trimmed) {
            blocks.push(rec);
        }
    }
    Ok(blocks)
}

/// Read raw bytes for block `seq` from `blocks/<seq>.raw`.
pub fn read_block_raw(ring_fd: BorrowedFd<'_>, seq: u64) -> Result<Vec<u8>, String> {
    let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let blocks_fd = openat(ring_fd, "blocks", dir_flags, Mode::empty())
        .map_err(|e| format!("failed to open blocks dir: {e}"))?;
    let name = format!("{seq}.raw");
    read_file_at(blocks_fd.as_fd(), &name, MAX_RAW_FILE_BYTES)
        .map_err(|e| format!("block {seq} payload unavailable: {e}"))
}

/// Read `stats.json` (falling back to zeroed [`ReelStatsV1`] if missing/corrupt).
#[must_use]
pub fn read_stats(ring_fd: BorrowedFd<'_>, tty_nr: u32) -> ReelStatsV1 {
    let Ok(bytes) = read_file_at(ring_fd, "stats.json", MAX_META_BYTES) else {
        return ReelStatsV1::new(tty_nr);
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| ReelStatsV1::new(tty_nr))
}

/// Atomically increment `queries_served` in `stats.json` (best-effort; never fails a query).
pub fn increment_queries_served(ring_fd: BorrowedFd<'_>, tty_nr: u32, my_pid: u32) -> ReelStatsV1 {
    let mut stats = read_stats(ring_fd, tty_nr);
    stats.queries_served = stats.queries_served.saturating_add(1);
    if let Ok(bytes) = serde_json::to_vec(&stats) {
        let _ = write_atomic_at_0600(ring_fd, "stats.json", &bytes, my_pid);
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use collet_reel::SealedSpan;
    use rustix::fs::open;
    use tempfile::TempDir;

    fn open_dir(path: &std::path::Path) -> OwnedFd {
        open(
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .expect("open dir")
    }

    #[test]
    fn ring_store_persists_evicts_and_purges_cleanly() {
        let tmp = TempDir::new().expect("tempdir");
        let parent_fd = open_dir(tmp.path());
        let proc_fd = open_dir(std::path::Path::new("/proc"));
        let me = read_proc_stat_at(proc_fd.as_fd(), "self/stat").expect("self stat");

        let session = ReelSessionV1 {
            relay_pid: me.pid,
            tty_nr: 34899,
            start_ticks: me.start_ticks,
        };
        let store = RingStore::init(parent_fd.as_fd(), proc_fd.as_fd(), &session).expect("init");
        let mut ring = ReelRing::new();
        let span = SealedSpan {
            cmd: "echo hi".to_string(),
            cwd: "/tmp".to_string(),
            exit: 0,
            t0_ms: 10,
            t1_ms: 20,
            bytes: b"hi\n".to_vec(),
            truncated: false,
            alt_screen_skipped: false,
        };
        let (entry, evicted) = ring.push_sealed_evicting(span, 34899).expect("push");
        store.persist_sealed(&mut ring, &entry, &evicted);

        let ring_fd = openat(
            parent_fd.as_fd(),
            "reel-34899",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .expect("open ring");
        let idx = read_index(ring_fd.as_fd()).expect("index");
        assert_eq!(idx.len(), 1);
        assert_eq!(idx[0].cmd, "echo hi");
        assert_eq!(read_block_raw(ring_fd.as_fd(), 1).expect("raw"), b"hi\n");

        let stats = increment_queries_served(ring_fd.as_fd(), 34899, me.pid);
        assert_eq!(stats.queries_served, 1);
        drop(ring_fd);
        drop(store);

        purge_ring_dir(parent_fd.as_fd(), "reel-34899");
        assert!(!tmp.path().join("reel-34899").exists());
    }
}
