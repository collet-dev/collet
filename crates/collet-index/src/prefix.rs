//! Lock-free binary prefix snapshot (`stride-index.bin`) codec & `<5 µs` sorted
//! prefix autosuggestion engine (RFC-0004 §2.2.1, §2.3.1, Law II).

use crate::complete::{BASH_BUILTINS, is_windows_exe, parse_completion_context};
use crate::frecency::{LocalityCtx, ilog2_q8, locality_bonus};
use crate::schema::IndexSnapshotHeader;

/// Magic header bytes for `stride-index.bin` v1.
pub const SNAPSHOT_MAGIC: [u8; 8] = *b"STRIDX01";
/// Binary snapshot format version.
pub const SNAPSHOT_VERSION: u32 = 1;

const HEADER_BYTES: usize = 24;
const RECORD_FIXED_BYTES: usize = 51;
const MAX_PREFIX_SCAN: usize = 64;
const MAX_COMMAND_SCAN: usize = 256;

/// Most commands a writer puts into `stride-index.bin` (the most recently used ones).
pub const SNAPSHOT_MAX_ENTRIES: usize = 8_192;

/// Owned entry stored inside or decoded from `stride-index.bin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefixEntry {
    pub cmd_id: u64,
    pub cmd_text: String,
    pub has_redaction: bool,
    pub frecency_q16: u64,
    pub last_seen_unix_ms: u64,
    pub last_duration_ms: u64,
    pub last_exit_code: i32,
    pub exec_count: u32,
    pub last_cwd: String,
    pub last_repo_root: String,
    pub last_grove_id: String,
}

/// Zero-copy borrowed entry view over a validated `stride-index.bin` byte slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrefixEntryRef<'a> {
    pub cmd_id: u64,
    pub cmd_text: &'a str,
    pub has_redaction: bool,
    pub frecency_q16: u64,
    pub last_seen_unix_ms: u64,
    pub last_duration_ms: u64,
    pub last_exit_code: i32,
    pub exec_count: u32,
    pub last_cwd: &'a str,
    pub last_repo_root: &'a str,
    pub last_grove_id: &'a str,
}

/// Encode `entries` into the sorted, read-only `stride-index.bin` binary layout.
#[must_use]
pub fn encode_snapshot(entries: &[PrefixEntry], generated_at_unix_ms: u64) -> Vec<u8> {
    let mut order: Vec<usize> = (0..entries.len()).collect();
    order.sort_by(|&a, &b| {
        let ca = entries.get(a).map_or("", |e| e.cmd_text.as_str());
        let cb = entries.get(b).map_or("", |e| e.cmd_text.as_str());
        ca.as_bytes().cmp(cb.as_bytes())
    });

    let count = u32::try_from(order.len()).unwrap_or(u32::MAX);
    let offset_table_bytes = order.len().saturating_mul(4);
    let mut records = Vec::new();
    let mut offsets: Vec<u32> = Vec::with_capacity(order.len());
    let base_off = HEADER_BYTES.saturating_add(offset_table_bytes);

    for idx in order {
        let Some(entry) = entries.get(idx) else {
            continue;
        };
        let off = u32::try_from(base_off.saturating_add(records.len())).unwrap_or(u32::MAX);
        offsets.push(off);
        encode_record(entry, &mut records);
    }

    let mut out = Vec::with_capacity(base_off.saturating_add(records.len()));
    out.extend_from_slice(&SNAPSHOT_MAGIC);
    out.extend_from_slice(&SNAPSHOT_VERSION.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&generated_at_unix_ms.to_le_bytes());
    for off in offsets {
        out.extend_from_slice(&off.to_le_bytes());
    }
    out.extend_from_slice(&records);
    out
}

fn encode_record(entry: &PrefixEntry, out: &mut Vec<u8>) {
    let cmd_bytes = entry.cmd_text.as_bytes();
    let cwd_bytes = entry.last_cwd.as_bytes();
    let repo_bytes = entry.last_repo_root.as_bytes();
    let grove_bytes = entry.last_grove_id.as_bytes();

    let cmd_len = u32::try_from(cmd_bytes.len()).unwrap_or(u32::MAX);
    let cwd_len = u16::try_from(cwd_bytes.len()).unwrap_or(u16::MAX);
    let repo_len = u16::try_from(repo_bytes.len()).unwrap_or(u16::MAX);
    let grove_len = u16::try_from(grove_bytes.len()).unwrap_or(u16::MAX);
    let flags: u8 = u8::from(entry.has_redaction);

    out.extend_from_slice(&entry.cmd_id.to_le_bytes());
    out.extend_from_slice(&entry.frecency_q16.to_le_bytes());
    out.extend_from_slice(&entry.last_seen_unix_ms.to_le_bytes());
    out.extend_from_slice(&entry.last_duration_ms.to_le_bytes());
    out.extend_from_slice(&entry.last_exit_code.to_le_bytes());
    out.extend_from_slice(&entry.exec_count.to_le_bytes());
    out.push(flags);
    out.extend_from_slice(&cmd_len.to_le_bytes());
    out.extend_from_slice(&cwd_len.to_le_bytes());
    out.extend_from_slice(&repo_len.to_le_bytes());
    out.extend_from_slice(&grove_len.to_le_bytes());
    out.extend_from_slice(cmd_bytes.get(..cmd_len as usize).unwrap_or(&[]));
    out.extend_from_slice(cwd_bytes.get(..cwd_len as usize).unwrap_or(&[]));
    out.extend_from_slice(repo_bytes.get(..repo_len as usize).unwrap_or(&[]));
    out.extend_from_slice(grove_bytes.get(..grove_len as usize).unwrap_or(&[]));
}

/// Zero-copy validated view over a `stride-index.bin` buffer.
#[derive(Debug, Clone, Copy)]
pub struct IndexSnapshotView<'a> {
    bytes: &'a [u8],
    header: IndexSnapshotHeader,
}

impl<'a> IndexSnapshotView<'a> {
    /// Validate header and offset-table bounds without allocating.
    #[must_use]
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() < HEADER_BYTES {
            return None;
        }
        let magic: [u8; 8] = bytes.get(0..8)?.try_into().ok()?;
        if magic != SNAPSHOT_MAGIC {
            return None;
        }
        let format_version = read_u32_le(bytes, 8)?;
        if format_version != SNAPSHOT_VERSION {
            return None;
        }
        let entry_count = read_u32_le(bytes, 12)?;
        let generated_at_unix_ms = read_u64_le(bytes, 16)?;
        let table_end = HEADER_BYTES.checked_add((entry_count as usize).checked_mul(4)?)?;
        if bytes.len() < table_end {
            return None;
        }
        Some(Self {
            bytes,
            header: IndexSnapshotHeader {
                magic,
                format_version,
                entry_count,
                generated_at_unix_ms,
            },
        })
    }

    /// Return the parsed snapshot header.
    #[must_use]
    pub const fn header(&self) -> IndexSnapshotHeader {
        self.header
    }

    /// Return number of sorted command entries in this snapshot.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.header.entry_count as usize
    }

    /// Returns `true` when the snapshot holds zero entries.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.header.entry_count == 0
    }

    /// Decode entry at sorted index `idx` without heap allocation.
    #[must_use]
    pub fn get(&self, idx: usize) -> Option<PrefixEntryRef<'a>> {
        if idx >= self.len() {
            return None;
        }
        let off_pos = HEADER_BYTES.checked_add(idx.checked_mul(4)?)?;
        let rec_off = read_u32_le(self.bytes, off_pos)? as usize;
        decode_record(self.bytes, rec_off)
    }

    /// Binary-search for the best unredacted ghost-text suffix extending `buf`.
    ///
    /// Guarantees:
    /// - Returns `None` when `buf` is empty.
    /// - Never returns an empty suffix.
    /// - Never originates from an entry with `has_redaction == true`.
    #[must_use]
    pub fn suggest(&self, buf: &str, ctx: &LocalityCtx) -> Option<&'a str> {
        if buf.is_empty() || self.is_empty() {
            return None;
        }
        let lo = self.lower_bound(buf.as_bytes());
        let mut best: Option<(&'a str, u64, u64)> = None;
        let end = lo.saturating_add(MAX_PREFIX_SCAN).min(self.len());
        for idx in lo..end {
            let Some(entry) = self.get(idx) else {
                break;
            };
            let Some(suffix) = entry.cmd_text.strip_prefix(buf) else {
                break;
            };
            if entry.has_redaction || suffix.is_empty() {
                continue;
            }
            let score = suggest_score(entry, ctx);
            let better = match best {
                None => true,
                Some((_, bs, bt)) => score > bs || (score == bs && entry.last_seen_unix_ms > bt),
            };
            if better {
                best = Some((suffix, score, entry.last_seen_unix_ms));
            }
        }
        best.map(|(s, _, _)| s)
    }

    /// Runs recorded for `name` as the first word of a command line, also behind `sudo`:
    /// `(run count, last run in Unix milliseconds)`. `(0, 0)` when there are none.
    ///
    /// Entries are sorted bytewise, so each range (`name`, `name ...`) is contiguous and
    /// the walk stops at the first entry that continues the word (`gitk` after `git`).
    #[must_use]
    pub fn command_runs(&self, name: &str) -> (u64, u64) {
        let mut runs = (0u64, 0u64);
        for key in [name.to_string(), format!("sudo {name}")] {
            let mut idx = self.lower_bound(key.as_bytes());
            while let Some(entry) = self.get(idx) {
                let Some(rest) = entry.cmd_text.strip_prefix(key.as_str()) else {
                    break;
                };
                match rest.bytes().next() {
                    None | Some(b' ' | b'\t' | b'\n') => {
                        runs.0 = runs.0.saturating_add(u64::from(entry.exec_count));
                        runs.1 = runs.1.max(entry.last_seen_unix_ms);
                    }
                    Some(byte) if byte > b' ' => break,
                    Some(_) => {}
                }
                idx = idx.saturating_add(1);
            }
        }
        runs
    }

    /// Whether the snapshot holds the whole recorded history: a writer keeps at most
    /// [`SNAPSHOT_MAX_ENTRIES`] commands, so a full snapshot may have dropped older ones.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.len() < SNAPSHOT_MAX_ENTRIES
    }

    /// Collect all decoded entries (used by in-process `Ctrl-R` fuzzy drawer).
    #[must_use]
    pub fn iter(&self) -> SnapshotIter<'a> {
        SnapshotIter {
            view: *self,
            idx: 0,
        }
    }

    fn lower_bound(&self, key: &[u8]) -> usize {
        let mut lo: usize = 0;
        let mut hi: usize = self.len();
        while lo < hi {
            let mid = lo.saturating_add(hi.saturating_sub(lo) / 2);
            let mid_bytes = self
                .get(mid)
                .map_or(b"".as_slice(), |e| e.cmd_text.as_bytes());
            if mid_bytes < key {
                lo = mid.saturating_add(1);
            } else {
                hi = mid;
            }
        }
        lo
    }
}

/// Iterator over borrowed entries in an [`IndexSnapshotView`].
pub struct SnapshotIter<'a> {
    view: IndexSnapshotView<'a>,
    idx: usize,
}

impl<'a> Iterator for SnapshotIter<'a> {
    type Item = PrefixEntryRef<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let item = self.view.get(self.idx)?;
        self.idx = self.idx.saturating_add(1);
        Some(item)
    }
}

/// Pure slice-based prefix suggestion helper (matches Lean 4 `prefixSuggest`).
#[must_use]
pub fn suggest_from_entries<'a>(
    entries: &'a [PrefixEntry],
    buf: &str,
    ctx: &LocalityCtx,
) -> Option<&'a str> {
    if buf.is_empty() {
        return None;
    }
    let mut best: Option<(&'a str, u64, u64)> = None;
    for entry in entries {
        if entry.has_redaction {
            continue;
        }
        let Some(suffix) = entry.cmd_text.strip_prefix(buf) else {
            continue;
        };
        if suffix.is_empty() {
            continue;
        }
        let score = locality_bonus(&entry.last_cwd, &entry.last_repo_root, ctx)
            .saturating_add(ilog2_q8(entry.frecency_q16).saturating_mul(8));
        let better = match best {
            None => true,
            Some((_, bs, bt)) => score > bs || (score == bs && entry.last_seen_unix_ms > bt),
        };
        if better {
            best = Some((suffix, score, entry.last_seen_unix_ms));
        }
    }
    best.map(|(s, _, _)| s)
}

/// Tier 1 fallback ghost text for a command that history has never seen (ADR-0004).
///
/// When `buf` ends in a plain word in command position that is not yet a known command,
/// returns the suffix completing it to the shortest command in `sorted_cmds` (the cached
/// `$PATH` executables, ascending bytewise) or the Bash builtins, ties broken bytewise and
/// Windows `.exe` names last. A word that already names a command gets no tail. Zero
/// syscalls: one binary search plus a scan bounded by `MAX_COMMAND_SCAN`.
#[must_use]
pub fn suggest_command<'a>(buf: &str, sorted_cmds: &'a [String]) -> Option<&'a str> {
    let ctx = parse_completion_context(buf, buf.len());
    let word = ctx.prefix.as_str();
    if ctx.word_index != 0
        || word.is_empty()
        || word.starts_with('.')
        || !is_command_word(word)
        || BASH_BUILTINS.contains(&word)
    {
        return None;
    }
    let lo = sorted_cmds.partition_point(|cmd| cmd.as_str() < word);
    let on_path = sorted_cmds
        .get(lo..)
        .unwrap_or_default()
        .iter()
        .take(MAX_COMMAND_SCAN)
        .map(String::as_str)
        .take_while(|name| name.starts_with(word));
    let builtins = BASH_BUILTINS
        .iter()
        .copied()
        .filter(|name| name.starts_with(word));
    let mut best: Option<&'a str> = None;
    for name in on_path.chain(builtins) {
        if name == word {
            return None;
        }
        if is_command_word(name) && best.is_none_or(|b| ghost_rank(name) < ghost_rank(b)) {
            best = Some(name);
        }
    }
    best.and_then(|name| name.get(word.len()..))
}

/// Fallback order: native commands before Windows `.exe`, then shortest, then bytewise.
fn ghost_rank(name: &str) -> (bool, usize, &str) {
    (is_windows_exe(name), name.len(), name)
}

/// `true` when a directory entry on a 9p/DrvFS `$PATH` mount can be run as a command: a
/// Windows `.exe`, or an extension-less name such as the `code` launcher script. DrvFS
/// marks every file executable, so the name is the only signal that costs no `stat()`
/// (RFC-0004 §2.3.1, ADR-0004).
#[must_use]
pub fn is_drvfs_command_name(name: &str) -> bool {
    !name.contains('.') || is_windows_exe(name)
}

/// `true` when `s` holds only bytes that need no shell quoting inside a command name.
fn is_command_word(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+'))
}

fn suggest_score(entry: PrefixEntryRef<'_>, ctx: &LocalityCtx) -> u64 {
    let w_loc = locality_bonus(entry.last_cwd, entry.last_repo_root, ctx);
    let w_frec = ilog2_q8(entry.frecency_q16).saturating_mul(8);
    let w_grove = if !ctx.grove_id.is_empty() && entry.last_grove_id == ctx.grove_id {
        64
    } else {
        0
    };
    w_loc.saturating_add(w_frec).saturating_add(w_grove)
}

fn decode_record(bytes: &[u8], off: usize) -> Option<PrefixEntryRef<'_>> {
    if bytes.len() < off.checked_add(RECORD_FIXED_BYTES)? {
        return None;
    }
    let cmd_id = read_u64_le(bytes, off)?;
    let frecency_q16 = read_u64_le(bytes, off + 8)?;
    let last_seen_unix_ms = read_u64_le(bytes, off + 16)?;
    let last_duration_ms = read_u64_le(bytes, off + 24)?;
    let last_exit_code = read_i32_le(bytes, off + 32)?;
    let exec_count = read_u32_le(bytes, off + 36)?;
    let flags = bytes.get(off + 40).copied()?;
    let cmd_len = read_u32_le(bytes, off + 41)? as usize;
    let cwd_len = read_u16_le(bytes, off + 45)? as usize;
    let repo_len = read_u16_le(bytes, off + 47)? as usize;
    let grove_len = read_u16_le(bytes, off + 49)? as usize;

    let p0 = off.checked_add(RECORD_FIXED_BYTES)?;
    let p1 = p0.checked_add(cmd_len)?;
    let p2 = p1.checked_add(cwd_len)?;
    let p3 = p2.checked_add(repo_len)?;
    let p4 = p3.checked_add(grove_len)?;

    let cmd_text = core::str::from_utf8(bytes.get(p0..p1)?).ok()?;
    let last_cwd = core::str::from_utf8(bytes.get(p1..p2)?).ok()?;
    let last_repo_root = core::str::from_utf8(bytes.get(p2..p3)?).ok()?;
    let last_grove_id = core::str::from_utf8(bytes.get(p3..p4)?).ok()?;

    Some(PrefixEntryRef {
        cmd_id,
        cmd_text,
        has_redaction: (flags & 1) != 0,
        frecency_q16,
        last_seen_unix_ms,
        last_duration_ms,
        last_exit_code,
        exec_count,
        last_cwd,
        last_repo_root,
        last_grove_id,
    })
}

fn read_u16_le(bytes: &[u8], off: usize) -> Option<u16> {
    let arr: [u8; 2] = bytes.get(off..off.checked_add(2)?)?.try_into().ok()?;
    Some(u16::from_le_bytes(arr))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Option<u32> {
    let arr: [u8; 4] = bytes.get(off..off.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_le_bytes(arr))
}

fn read_i32_le(bytes: &[u8], off: usize) -> Option<i32> {
    let arr: [u8; 4] = bytes.get(off..off.checked_add(4)?)?.try_into().ok()?;
    Some(i32::from_le_bytes(arr))
}

fn read_u64_le(bytes: &[u8], off: usize) -> Option<u64> {
    let arr: [u8; 8] = bytes.get(off..off.checked_add(8)?)?.try_into().ok()?;
    Some(u64::from_le_bytes(arr))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frecency::ONE_Q16;

    fn mk_entry(id: u64, cmd: &str, redacted: bool, frec: u64, cwd: &str) -> PrefixEntry {
        PrefixEntry {
            cmd_id: id,
            cmd_text: cmd.to_string(),
            has_redaction: redacted,
            frecency_q16: frec,
            last_seen_unix_ms: 1_700_000_000_000 + id,
            last_duration_ms: 50,
            last_exit_code: 0,
            exec_count: 1,
            last_cwd: cwd.to_string(),
            last_repo_root: "/ws/collet".to_string(),
            last_grove_id: String::new(),
        }
    }

    #[test]
    fn command_runs_count_lines_that_start_with_the_command_word() {
        let mut entries = vec![
            mk_entry(1, "git", false, ONE_Q16, "/ws"),
            mk_entry(2, "git status", false, ONE_Q16, "/ws"),
            mk_entry(3, "git\tlog", false, ONE_Q16, "/ws"),
            mk_entry(4, "git-lfs pull", false, ONE_Q16, "/ws"),
            mk_entry(5, "gitk --all", false, ONE_Q16, "/ws"),
            mk_entry(9, "sudo git gc", false, ONE_Q16, "/ws"),
            mk_entry(6, "sudo gitk", false, ONE_Q16, "/ws"),
            mk_entry(7, "echo git status", false, ONE_Q16, "/ws"),
        ];
        if let Some(status) = entries.get_mut(1) {
            status.exec_count = 40;
        }
        let blob = encode_snapshot(&entries, 1_700_000_000_000);
        let view = IndexSnapshotView::parse(&blob).expect("valid snapshot");

        // `git`, `git status` (40 runs), `git<TAB>log` and `sudo git gc`; not `git-lfs`,
        // `gitk` or a line that only mentions `git`.
        assert_eq!(view.command_runs("git"), (43, 1_700_000_000_009));
        assert_eq!(view.command_runs("gitk"), (2, 1_700_000_000_006));
        assert_eq!(view.command_runs("git-lfs"), (1, 1_700_000_000_004));
        assert_eq!(view.command_runs("gi"), (0, 0));
        assert_eq!(view.command_runs("gauge"), (0, 0));
        assert!(view.is_complete());
    }

    #[test]
    fn snapshot_roundtrip_and_redacted_exclusion() {
        let entries = vec![
            mk_entry(1, "cargo test --workspace", false, ONE_Q16, "/ws/collet"),
            mk_entry(2, "cargo tauten check", false, ONE_Q16, "/ws/other"),
            mk_entry(
                3,
                "cargo publish --token <REDACTED>",
                true,
                ONE_Q16 * 100,
                "/ws/collet",
            ),
        ];
        let blob = encode_snapshot(&entries, 1_700_000_000_000);
        let view = IndexSnapshotView::parse(&blob).expect("valid snapshot");
        assert_eq!(view.len(), 3);

        let ctx = LocalityCtx {
            cwd: "/ws/collet".to_string(),
            repo_root: "/ws/collet".to_string(),
            grove_id: String::new(),
        };
        assert_eq!(view.suggest("cargo p", &ctx), None);
        assert_eq!(view.suggest("cargo t", &ctx), Some("est --workspace"));
        assert_eq!(view.suggest("", &ctx), None);
        assert_eq!(view.suggest("cargo test --workspace", &ctx), None);
    }

    #[test]
    fn command_fallback_completes_never_run_executables_on_path() {
        let mut cmds: Vec<String> = [
            "gauge",
            "gawk",
            "gawkbug",
            "git",
            "gau\x1b[31mevil",
            "gau ge",
            "python3",
            "python3.12",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        cmds.sort();

        assert_eq!(suggest_command("gau", &cmds), Some("ge"));
        assert_eq!(suggest_command("g", &cmds), Some("it"));
        assert_eq!(suggest_command("ga", &cmds), Some("wk"));
        assert_eq!(suggest_command("pyt", &cmds), Some("hon3"));
        assert_eq!(suggest_command("ls | gau", &cmds), Some("ge"));
        assert_eq!(suggest_command("true && gaug", &cmds), Some("e"));
        // Builtins compete with `$PATH` entries: shortest wins, ties break bytewise.
        assert_eq!(suggest_command("ex", &cmds), Some("ec"));
        assert_eq!(suggest_command("read", &cmds), None);
        assert_eq!(suggest_command("reada", &cmds), Some("rray"));

        // A Windows `.exe` is proposed only when no native command extends the word.
        let wsl: Vec<String> = ["notepad.exe", "wsl.exe", "wslpath-long"]
            .into_iter()
            .map(str::to_string)
            .collect();
        assert_eq!(suggest_command("ws", &wsl), Some("lpath-long"));
        assert_eq!(suggest_command("note", &wsl), Some("pad.exe"));

        // A word that already names a command never grows a tail.
        assert_eq!(suggest_command("gawk", &cmds), None);
        assert_eq!(suggest_command("python3", &cmds), None);
        // Only a lone command word qualifies: no arguments, paths, variables or quotes.
        for buf in [
            "", "gauge ", "echo gau", "sudo gau", "./gau", ".g", "~/gau", "$gau", "\"gau", "'gau",
            "g*", "nomatch",
        ] {
            assert_eq!(suggest_command(buf, &cmds), None, "buf={buf:?}");
        }
        assert_eq!(suggest_command("gau", &[]), None);

        // DrvFS admission: `.exe` and extension-less names only, never `.dll` and friends.
        for (name, runnable) in [
            ("wsl.exe", true),
            ("NOTEPAD.EXE", true),
            ("code", true),
            ("gameux.dll", false),
            ("npm.cmd", false),
            ("en-US.mof", false),
            ("tool.exe.config", false),
        ] {
            assert_eq!(is_drvfs_command_name(name), runnable, "name={name:?}");
        }

        assert_eq!(suggest_command("ty", &[]), Some("pe"));

        // The scan past the binary-search seek is bounded, and stays correct at the bound.
        let many: Vec<String> = (0..2_000).map(|i| format!("zz{i:04}-tool")).collect();
        assert_eq!(suggest_command("zz", &many), Some("0000-tool"));
        assert_eq!(suggest_command("zz1999", &many), Some("-tool"));
    }
}
