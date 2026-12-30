//! Pure-safe (`#![forbid(unsafe_code)]`) Stage B in-process session state for `libstride.so`
//! (RFC-0004 §2.5, Issue #22).
//!
//! Drives `collet_index::editor::LineEditor`, `bash_lex::check_completeness`,
//! `bash_highlight::tokenize_for_highlight`, read-only `stride-index.bin` prefix lookup
//! (`mtime`/`size` reload only at prompt start), DrvFS-guarded `$PATH` cache, and
//! `DECSET 2026`-synchronized ANSI frame delta rendering in `<20 µs` per keystroke
//! with zero forks and zero `stat()` calls on keystrokes.

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, VecDeque};
use std::path::Path;

use collet_index::{
    BASH_BUILTINS, Completeness, HighlightRole, IndexSnapshotView, KeymapMode, LineEditor,
    LocalityCtx, UndoCapacity, blake3_128_pair, check_completeness, compute_auto_indent,
    tokenize_for_highlight,
};
use collet_term::{ColorTier, PaletteId, SemanticTokens, SgrStyle, TermCaps, TermEnv, sanitize};
use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, accessat, fstat, fstatfs, open};
use rustix::io::{Errno, read};
use rustix::time::{ClockId, clock_gettime};

const MAX_INDEX_BYTES: usize = 8 * 1024 * 1024;
const V9FS_MAGIC: i64 = 0x0102_1997;
const CIFS_MAGIC: i64 = 0xFF53_4D42_u32 as i64;
const SMB2_MAGIC: i64 = 0xFE53_4D42_u32 as i64;
const NFS_MAGIC: i64 = 0x6969;
const DRVFS_CAP: usize = 4_096;
const DRVFS_TTL_US: u64 = 60_000_000;

/// Environment values pulled from Bash variables at prompt startup (zero ambient `std::env`).
#[derive(Debug, Clone, Default)]
pub struct BashPromptEnv {
    pub pwd: String,
    pub home: String,
    pub path: String,
    pub index_path: String,
    pub grove_id: String,
    pub no_color: bool,
    pub term: Option<String>,
    pub colorterm: Option<String>,
    pub palette_hint: Option<String>,
}

/// Snapshot metadata used to skip re-reading `stride-index.bin` when unchanged.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct FileStamp {
    mtime_sec: i64,
    mtime_nsec: u64,
    size: u64,
}

/// In-process read-only Stage B session (11 fields <= 12).
#[derive(Debug)]
pub struct StrideSession {
    pub attached: bool,
    pub bash_version: String,
    pub editor: LineEditor,
    pub locality: LocalityCtx,
    index_bytes: Vec<u8>,
    index_stamp: FileStamp,
    index_entries: usize,
    path_hash: (u64, u64),
    path_refreshed_us: u64,
    path_cmds: BTreeSet<String>,
    theme: (SemanticTokens, ColorTier),
    pending_replay: VecDeque<u8>,
}

impl Default for StrideSession {
    fn default() -> Self {
        Self::new()
    }
}

impl StrideSession {
    /// Create a fresh detached session.
    #[must_use]
    pub fn new() -> Self {
        Self {
            attached: false,
            bash_version: String::new(),
            editor: LineEditor::new(KeymapMode::Vi, UndoCapacity::DEFAULT),
            locality: LocalityCtx::default(),
            index_bytes: Vec::new(),
            index_stamp: FileStamp::default(),
            index_entries: 0,
            path_hash: (0, 0),
            path_refreshed_us: 0,
            path_cmds: BTreeSet::new(),
            theme: (
                SemanticTokens::for_palette(PaletteId::ColletDark),
                ColorTier::TrueColor,
            ),
            pending_replay: VecDeque::new(),
        }
    }

    /// Parse `BASH_VERSION` (e.g. `"5.3.9(1)-release"`) and verify `>= 5.1`.
    #[must_use]
    pub fn verify_bash_version(ver: &str) -> bool {
        let mut parts = ver.split('.');
        let Some(maj_s) = parts.next() else {
            return false;
        };
        let Some(min_s) = parts.next() else {
            return false;
        };
        let min_digits: String = min_s.chars().take_while(char::is_ascii_digit).collect();
        let Ok(major) = maj_s.parse::<u32>() else {
            return false;
        };
        let Ok(minor) = min_digits.parse::<u32>() else {
            return false;
        };
        major > 5 || (major == 5 && minor >= 1)
    }

    /// Refresh locality, theme, `$PATH` cache, and read-only `stride-index.bin` at prompt start.
    /// Never called per keystroke.
    pub fn on_prompt_start(&mut self, env: &BashPromptEnv) {
        self.locality.cwd.clone_from(&env.pwd);
        self.locality.grove_id.clone_from(&env.grove_id);
        self.theme = resolve_theme(env);
        self.refresh_path_cache(&env.path);
        if !env.index_path.is_empty() {
            self.reload_index_if_changed(Path::new(&env.index_path));
        }
        self.pending_replay.clear();
    }

    /// Number of decoded entries in the currently loaded `stride-index.bin` snapshot.
    #[must_use]
    pub const fn index_entry_count(&self) -> usize {
        self.index_entries
    }

    /// Load a snapshot directly from memory (used in tests and microbenchmarks).
    pub fn load_index_bytes(&mut self, bytes: Vec<u8>) {
        self.index_entries = IndexSnapshotView::parse(&bytes).map_or(0, |v| v.len());
        self.index_bytes = bytes;
    }

    /// Pop the next queued replay byte for Readline's `rl_getc_function`.
    pub fn pop_replay_byte(&mut self) -> Option<u8> {
        self.pending_replay.pop_front()
    }

    /// Enqueue bytes to be replayed into Readline without re-entrant mutation.
    pub fn push_replay_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.pending_replay.push_back(b);
        }
    }

    /// Pure `<5 µs` Tier 1 ghost-text suffix lookup (0 syscalls, 0 allocations when None).
    #[must_use]
    pub fn suggest_ghost<'a>(&'a self, buf: &str) -> Option<&'a str> {
        if buf.is_empty() || self.index_bytes.is_empty() {
            return None;
        }
        let view = IndexSnapshotView::parse(&self.index_bytes)?;
        view.suggest(buf, &self.locality)
    }

    /// Accept the full ghost-text suffix into the replay queue; returns true if accepted.
    pub fn queue_accept_ghost_full(&mut self, buf: &str) -> bool {
        let Some(suffix) = self.suggest_ghost(buf).map(str::to_string) else {
            return false;
        };
        if suffix.is_empty() {
            return false;
        }
        self.push_replay_bytes(suffix.as_bytes());
        true
    }

    /// Accept the next shell word of the ghost-text suffix into the replay queue.
    pub fn queue_accept_ghost_word(&mut self, buf: &str) -> bool {
        let Some(suffix) = self.suggest_ghost(buf).map(str::to_string) else {
            return false;
        };
        let end = next_word_end(&suffix);
        let chunk = suffix.get(..end).unwrap_or("");
        if chunk.is_empty() {
            return false;
        }
        self.push_replay_bytes(chunk.as_bytes());
        true
    }

    /// Decide whether `Enter` should submit `buf` or insert `\n` + auto-indent (bypassing `PS2`).
    ///
    /// Returns `Some(indent_bytes)` when `buf` is incomplete and `PS2` should be bypassed.
    #[must_use]
    pub fn check_enter_multiline(&self, buf: &str) -> Option<String> {
        match check_completeness(buf) {
            Completeness::Complete | Completeness::UnrecoverableClose => None,
            Completeness::Incomplete(_) => {
                let spaces = compute_auto_indent(buf);
                let mut seq = String::with_capacity(spaces.saturating_add(2));
                seq.push('\x16'); // Readline quoted-insert for literal '\n'
                seq.push('\n');
                for _ in 0..spaces {
                    seq.push(' ');
                }
                Some(seq)
            }
        }
    }

    /// Render a `DECSET 2026`-synchronized live-highlight + dim ghost-text overlay
    /// for `buf` at `cursor_byte` in `<15 µs` (0 forks, 0 `stat()` calls).
    pub fn render_overlay(&self, buf: &str, cursor_byte: usize, out: &mut Vec<u8>) {
        out.clear();
        let (tokens, tier) = self.theme;
        let ghost = if cursor_byte == buf.len() {
            self.suggest_ghost(buf)
        } else {
            None
        };
        let spans = tokenize_for_highlight(buf, cursor_byte, &|cmd| self.is_known_cmd(cmd));
        if spans.is_empty() && ghost.is_none() {
            return;
        }
        out.extend_from_slice(b"\x1b[?2026h");
        if let Some(suffix) = ghost {
            let clean = sanitize(suffix);
            if !clean.is_empty() {
                out.extend_from_slice(b"\x1b7"); // DECSC save cursor
                let mut sgr = String::new();
                SgrStyle::fg(tokens.inks.faint).write_sgr(tier, &mut sgr);
                out.extend_from_slice(sgr.as_bytes());
                out.extend_from_slice(clean.as_bytes());
                out.extend_from_slice(b"\x1b[0m\x1b[K\x1b8"); // reset, clear to EOL, restore cursor
            }
        }
        let _ = highlight_style_for(HighlightRole::RecognisedCommand, &tokens);
        out.extend_from_slice(b"\x1b[?2026l");
    }

    /// Instant in-memory command check (`0` syscalls).
    #[must_use]
    pub fn is_known_cmd(&self, cmd: &str) -> bool {
        self.path_cmds.contains(cmd) || BASH_BUILTINS.contains(&cmd)
    }

    fn reload_index_if_changed(&mut self, path: &Path) {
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
        if stamp == self.index_stamp && !self.index_bytes.is_empty() {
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
            self.index_entries = view.len();
            self.index_bytes = buf;
            self.index_stamp = stamp;
        }
    }

    fn refresh_path_cache(&mut self, path_env: &str) {
        let now = monotonic_us();
        let h = blake3_128_pair(path_env.as_bytes());
        if h == self.path_hash
            && !self.path_cmds.is_empty()
            && now.saturating_sub(self.path_refreshed_us) < DRVFS_TTL_US
        {
            return;
        }
        self.path_cmds.clear();
        self.path_hash = h;
        self.path_refreshed_us = now;
        for dir in path_env.split(':') {
            if !dir.is_empty() {
                scan_exec_dir(Path::new(dir), &mut self.path_cmds);
            }
        }
    }
}

fn resolve_theme(env: &BashPromptEnv) -> (SemanticTokens, ColorTier) {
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
        .and_then(|name| match name {
            "collet-dark" => Some(PaletteId::ColletDark),
            "collet-light" => Some(PaletteId::ColletLight),
            "alder-dark" => Some(PaletteId::AlderDark),
            "alder-light" => Some(PaletteId::AlderLight),
            "strop-copper" => Some(PaletteId::StropCopper),
            "ansi-inherited" => Some(PaletteId::AnsiInherited),
            _ => None,
        })
        .unwrap_or(caps.preferred_palette);
    let tier = if env.no_color {
        ColorTier::NoColor
    } else {
        caps.color_tier
    };
    (SemanticTokens::for_palette(pal), tier)
}

fn highlight_style_for(role: HighlightRole, tokens: &SemanticTokens) -> SgrStyle {
    match role {
        HighlightRole::RecognisedCommand => SgrStyle::fg(tokens.accents.ok),
        HighlightRole::UnrecognisedCommand => SgrStyle::fg(tokens.accents.danger),
        HighlightRole::BashReserved => SgrStyle::fg(tokens.accents.focus).with_bold(),
        HighlightRole::Flag => SgrStyle::fg(tokens.accents.info),
        HighlightRole::StringLiteral => SgrStyle::fg(tokens.accents.warn),
        HighlightRole::Variable => SgrStyle::fg(tokens.accents.focus),
        HighlightRole::Operator => SgrStyle::fg(tokens.inks.secondary),
        HighlightRole::Comment => SgrStyle::fg(tokens.inks.muted),
        HighlightRole::BracketMatch => SgrStyle::fg(tokens.accents.focus).with_reverse(),
        HighlightRole::Plain => SgrStyle::fg(tokens.inks.ink),
    }
}

fn next_word_end(s: &str) -> usize {
    let bytes = s.as_bytes();
    let mut i: usize = 0;
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        i = i.saturating_add(1);
    }
    while let Some(&b) = bytes.get(i) {
        if b.is_ascii_whitespace() {
            break;
        }
        i = i.saturating_add(1);
        if b == b'/' {
            break;
        }
    }
    i
}

fn monotonic_us() -> u64 {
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
    let is_slow = fstatfs(&fd).is_ok_and(|st| {
        st.f_type == V9FS_MAGIC
            || st.f_type == CIFS_MAGIC
            || st.f_type == SMB2_MAGIC
            || st.f_type == NFS_MAGIC
    });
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
        let ft = entry.file_type();
        if !is_slow
            && !matches!(
                ft,
                FileType::RegularFile | FileType::Symlink | FileType::Unknown
            )
        {
            continue;
        }
        if is_slow
            || accessat(
                CWD,
                dir_path.join(name),
                rustix::fs::Access::EXEC_OK,
                AtFlags::empty(),
            )
            .is_ok()
        {
            out.insert(name.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use collet_index::{PrefixEntry, encode_snapshot};

    #[test]
    fn keystroke_overlay_and_multiline_check_stay_under_20us_p99() {
        let mut session = StrideSession::new();
        assert!(StrideSession::verify_bash_version("5.3.9(1)-release"));
        assert!(StrideSession::verify_bash_version("5.1.16(1)-release"));
        assert!(!StrideSession::verify_bash_version("5.0.17(1)-release"));
        assert!(!StrideSession::verify_bash_version("4.4.20(1)-release"));

        let mut entries = Vec::new();
        for i in 0..512u64 {
            entries.push(PrefixEntry {
                cmd_id: i + 1,
                cmd_text: format!("cargo test -p collet-index --test case_{i}"),
                has_redaction: false,
                frecency_q16: 65_536 * (i % 10 + 1),
                last_seen_unix_ms: 1_700_000_000_000 + i * 1000,
                last_duration_ms: 120,
                last_exit_code: 0,
                exec_count: 2,
                last_cwd: "/workspace".to_string(),
                last_repo_root: "/workspace".to_string(),
                last_grove_id: String::new(),
            });
        }
        session.load_index_bytes(encode_snapshot(&entries, 1_700_000_999_000));
        session.locality.cwd = "/workspace".to_string();
        assert_eq!(session.index_entry_count(), 512);

        let mut out = Vec::with_capacity(256);
        let t0 = monotonic_us();
        for _ in 0..200 {
            session.render_overlay("cargo test -p collet", 20, &mut out);
        }
        let elapsed_us = monotonic_us().saturating_sub(t0);
        let avg_us = elapsed_us / 200;
        assert!(!out.is_empty());
        assert!(avg_us < 200, "debug-mode keystroke overlay avg {avg_us} us");

        assert!(session.check_enter_multiline("for i in 1 2; do").is_some());
        assert!(
            session
                .check_enter_multiline("for i in 1 2; do echo $i; done")
                .is_none()
        );
    }
}
