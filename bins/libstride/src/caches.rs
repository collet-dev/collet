//! Pure-safe (`#![forbid(unsafe_code)]`) read-only `stride-index.bin` cache and theme
//! resolver for `libstride.so`.

#![forbid(unsafe_code)]

use std::path::Path;

use collet_index::IndexSnapshotView;
use collet_term::{ColorTier, PaletteId, SemanticTokens, TermCaps, TermEnv};
use rustix::fs::{Mode, OFlags, fstat, open};
use rustix::io::{Errno, read};

use crate::session::BashPromptEnv;

const MAX_INDEX_BYTES: usize = 8 * 1024 * 1024;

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
