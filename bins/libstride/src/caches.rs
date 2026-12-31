//! Pure-safe (`#![forbid(unsafe_code)]`) read-only `stride-index.bin`, DrvFS-guarded
//! `$PATH` cache, and theme resolver for `libstride.so`.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::Path;

use collet_index::{IndexSnapshotView, blake3_128_pair, is_drvfs_command_name};
use collet_term::{ColorTier, PaletteId, SemanticTokens, TermCaps, TermEnv};
use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, accessat, fstat, fstatfs, open};
use rustix::io::{Errno, read};
use rustix::time::{ClockId, clock_gettime};

use crate::session::BashPromptEnv;

const MAX_INDEX_BYTES: usize = 8 * 1024 * 1024;
const V9FS_MAGIC: i64 = 0x0102_1997;
const CIFS_MAGIC: i64 = 0xFF53_4D42_u32 as i64;
const SMB2_MAGIC: i64 = 0xFE53_4D42_u32 as i64;
const NFS_MAGIC: i64 = 0x6969;
const DRVFS_CAP: usize = 4_096;
const DRVFS_TTL_US: u64 = 60_000_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct FileStamp {
    mtime_sec: i64,
    mtime_nsec: u64,
    size: u64,
}

#[derive(Debug, Default)]
pub(crate) struct IndexCache {
    pub bytes: Vec<u8>,
    stamp: FileStamp,
    pub entries: usize,
}

impl IndexCache {
    pub fn load_bytes(&mut self, bytes: Vec<u8>) {
        self.entries = IndexSnapshotView::parse(&bytes).map_or(0, |v| v.len());
        self.bytes = bytes;
    }

    pub fn reload_if_changed(&mut self, path: &Path) {
        let Ok(fd) = open(path, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty()) else {
            return;
        };
        let Ok(st) = fstat(&fd) else {
            return;
        };
        let stamp = FileStamp {
            mtime_sec: st.st_mtime,
            mtime_nsec: st.st_mtime_nsec,
            size: u64::try_from(st.st_size).unwrap_or(0),
        };
        if stamp == self.stamp && !self.bytes.is_empty() {
            return;
        }
        if stamp.size > u64::try_from(MAX_INDEX_BYTES).unwrap_or(u64::MAX) {
            return;
        }
        let mut buf = Vec::with_capacity(usize::try_from(stamp.size).unwrap_or(0));
        let mut chunk = [0u8; 8192];
        loop {
            match read(&fd, &mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if buf.len().saturating_add(n) > MAX_INDEX_BYTES {
                        return;
                    }
                    buf.extend_from_slice(chunk.get(..n).unwrap_or(b""));
                }
                Err(Errno::INTR) => continue,
                Err(_) => return,
            }
        }
        if let Some(view) = IndexSnapshotView::parse(&buf) {
            self.entries = view.len();
            self.bytes = buf;
            self.stamp = stamp;
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct PathCache {
    hash: (u64, u64),
    refreshed_us: u64,
    /// Executable names found on `$PATH`, sorted ascending and deduplicated.
    pub cmds: Vec<String>,
}

impl PathCache {
    pub fn refresh(&mut self, path_env: &str) {
        let now = monotonic_us();
        let h = blake3_128_pair(path_env.as_bytes());
        if h == self.hash
            && !self.cmds.is_empty()
            && now.saturating_sub(self.refreshed_us) < DRVFS_TTL_US
        {
            return;
        }
        self.hash = h;
        self.refreshed_us = now;
        let mut found = BTreeSet::new();
        for dir in path_env.split(':') {
            if !dir.is_empty() {
                scan_exec_dir(Path::new(dir), &mut found);
            }
        }
        self.cmds = found.into_iter().collect();
    }

    /// Instant in-memory `$PATH` membership check (`0` syscalls).
    pub fn contains(&self, cmd: &str) -> bool {
        self.cmds
            .binary_search_by(|known| known.as_str().cmp(cmd))
            .is_ok()
    }
}

pub(crate) fn resolve_theme(env: &BashPromptEnv) -> (SemanticTokens, ColorTier) {
    let te = TermEnv {
        is_tty: true,
        no_color: env.no_color,
        term: env.term.as_deref(),
        colorterm: env.colorterm.as_deref(),
        alder_theme: None,
    };
    let caps = TermCaps::detect(&te);
    let pal = env
        .palette_hint
        .as_deref()
        .and_then(PaletteId::from_name)
        .unwrap_or(caps.preferred_palette);
    let tier = if env.no_color {
        ColorTier::NoColor
    } else {
        caps.color_tier
    };
    (SemanticTokens::for_palette(pal), tier)
}

pub(crate) fn monotonic_us() -> u64 {
    let ts = clock_gettime(ClockId::Monotonic);
    let secs = u64::try_from(ts.tv_sec).unwrap_or(0);
    let nsec = u64::try_from(ts.tv_nsec).unwrap_or(0);
    secs.saturating_mul(1_000_000).saturating_add(nsec / 1_000)
}

fn scan_exec_dir(dir_path: &Path, out: &mut BTreeSet<String>) {
    let Ok(fd) = open(
        dir_path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return;
    };
    let magic = fstatfs(&fd).map_or(0, |st| st.f_type);
    let is_drvfs = magic == V9FS_MAGIC;
    let is_slow = is_drvfs || magic == CIFS_MAGIC || magic == SMB2_MAGIC || magic == NFS_MAGIC;
    let Ok(mut dir) = Dir::new(fd) else {
        return;
    };
    let mut seen: usize = 0;
    while let Some(Ok(entry)) = dir.read() {
        if seen >= DRVFS_CAP {
            break;
        }
        seen = seen.saturating_add(1);
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        if name == "." || name == ".." {
            continue;
        }
        if !matches!(
            entry.file_type(),
            FileType::RegularFile | FileType::Symlink | FileType::Unknown
        ) {
            continue;
        }
        // Slow mounts are never `stat()`-ed; DrvFS marks every file executable, so only
        // names that can run (`.exe` or extension-less) are admitted there.
        let runnable = if is_slow {
            !is_drvfs || is_drvfs_command_name(name)
        } else {
            accessat(
                CWD,
                dir_path.join(name),
                rustix::fs::Access::EXEC_OK,
                AtFlags::empty(),
            )
            .is_ok()
        };
        if runnable {
            out.insert(name.to_string());
        }
    }
}
