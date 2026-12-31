//! Incremental, chunk-resumable unified diff / `git diff` parser and format sniffer
//! (RFC-0003 §2.6, Issue #8).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use crate::model::{
    DiffAlgorithm, DiffLine, FileDiff, FileMeta, FilePayload, FileStatus, Hunk, LineOrigin,
    TextDiffPayload,
};
pub use crate::patch_ansi::{StreamKind, sniff_stream_kind, strip_ansi_sgr};

struct ActiveHunk {
    old_start: u32,
    old_count: u32,
    new_start: u32,
    new_count: u32,
    header_context: Option<String>,
    old_cursor: u32,
    new_cursor: u32,
    old_remaining: u32,
    new_remaining: u32,
    lines_added: u32,
    lines_deleted: u32,
    lines: Vec<DiffLine>,
}

impl ActiveHunk {
    fn is_satisfied(&self) -> bool {
        self.old_remaining == 0 && self.new_remaining == 0
    }

    fn finish(self) -> Hunk {
        Hunk {
            old_start: self.old_start,
            old_count: self.old_count,
            new_start: self.new_start,
            new_count: self.new_count,
            header_context: self.header_context,
            lines_added: self.lines_added,
            lines_deleted: self.lines_deleted,
            lines: self.lines,
        }
    }
}

struct ActiveFile {
    status: FileStatus,
    old_path: Option<String>,
    new_path: Option<String>,
    meta: FileMeta,
    is_binary: bool,
    old_eof_newline: bool,
    new_eof_newline: bool,
    hunks: Vec<Hunk>,
    current_hunk: Option<ActiveHunk>,
    last_origin: Option<LineOrigin>,
}

impl ActiveFile {
    fn new(old_path: Option<String>, new_path: Option<String>) -> Self {
        Self {
            status: FileStatus::Modified,
            old_path,
            new_path,
            meta: FileMeta::default(),
            is_binary: false,
            old_eof_newline: true,
            new_eof_newline: true,
            hunks: Vec::new(),
            current_hunk: None,
            last_origin: None,
        }
    }

    fn flush_hunk(&mut self) {
        if let Some(h) = self.current_hunk.take() {
            self.hunks.push(h.finish());
        }
    }

    fn finish(mut self) -> FileDiff {
        self.flush_hunk();
        let adds = self
            .hunks
            .iter()
            .fold(0u32, |acc, h| acc.saturating_add(h.lines_added));
        let dels = self
            .hunks
            .iter()
            .fold(0u32, |acc, h| acc.saturating_add(h.lines_deleted));
        let payload = if self.is_binary {
            FilePayload::Binary {
                old_bytes: self.meta.old_size_bytes,
                new_bytes: self.meta.new_size_bytes,
            }
        } else if self.hunks.is_empty() {
            FilePayload::Empty
        } else {
            FilePayload::Text(TextDiffPayload {
                hunks: self.hunks,
                old_lines: Vec::new(),
                new_lines: Vec::new(),
                old_eof_newline: self.old_eof_newline,
                new_eof_newline: self.new_eof_newline,
            })
        };
        FileDiff {
            status: self.status,
            old_path: self.old_path,
            new_path: self.new_path,
            meta: self.meta,
            algorithm: DiffAlgorithm::Histogram,
            lines_added: adds,
            lines_deleted: dels,
            payload,
        }
    }
}

/// Incremental, chunk-resumable unified diff parser.
///
/// Feeding any byte stream in arbitrary chunk sizes produces the exact same `Vec<FileDiff>`
/// as parsing the complete buffer at once. Strips ANSI SGR escapes cleanly so colored
/// `git show` / `git log -p` / `git diff --color=always` streams parse identically.
#[derive(Default)]
pub struct PatchParser {
    line_buf: Vec<u8>,
    active: Option<ActiveFile>,
    completed: Vec<FileDiff>,
    commit_hash: Option<String>,
    commit_subject: Option<String>,
}

impl PatchParser {
    /// Construct a fresh incremental parser.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Optional concise `"<short_sha> · <subject>"` captured from a `git show` preamble.
    #[must_use]
    pub fn commit_summary(&self) -> Option<String> {
        let sha = self.commit_hash.as_deref()?;
        match self.commit_subject.as_deref() {
            Some(subj) if !subj.is_empty() => Some(format!("{sha} · {subj}")),
            _ => Some(sha.to_string()),
        }
    }

    /// Feed an arbitrary byte chunk into the parser.
    pub fn feed(&mut self, chunk: &[u8]) {
        let mut start = 0usize;
        for nl in memchr::memchr_iter(b'\n', chunk) {
            if let Some(piece) = chunk.get(start..nl) {
                self.line_buf.extend_from_slice(piece);
            }
            let line = core::mem::take(&mut self.line_buf);
            self.process_line(&line);
            start = nl.saturating_add(1);
        }
        if let Some(tail) = chunk.get(start..) {
            self.line_buf.extend_from_slice(tail);
        }
    }

    /// Drain all fully completed [`FileDiff`] entries accumulated so far.
    pub fn drain_completed(&mut self) -> Vec<FileDiff> {
        core::mem::take(&mut self.completed)
    }

    /// Signal EOF, flush any trailing incomplete line and active file, and return all files.
    pub fn finish(&mut self) -> Vec<FileDiff> {
        if !self.line_buf.is_empty() {
            let line = core::mem::take(&mut self.line_buf);
            self.process_line(&line);
        }
        if let Some(file) = self.active.take() {
            self.completed.push(file.finish());
        }
        core::mem::take(&mut self.completed)
    }

    fn start_new_file(&mut self, old_path: Option<String>, new_path: Option<String>) {
        if let Some(prev) = self.active.take() {
            self.completed.push(prev.finish());
        }
        self.active = Some(ActiveFile::new(old_path, new_path));
    }

    fn process_line(&mut self, raw_line: &[u8]) {
        let clean = strip_ansi_sgr(raw_line);
        let line = clean.as_ref();
        if let Some((old_p, new_p)) = parse_diff_git_header(line) {
            self.start_new_file(old_p, new_p);
            return;
        }
        if self.active.is_none() && self.completed.is_empty() {
            self.capture_commit_preamble(line);
        }
        if let Some(ref mut file) = self.active
            && file
                .current_hunk
                .as_ref()
                .is_some_and(|h| !h.is_satisfied())
            && process_hunk_body_line(file, line)
        {
            return;
        }
        if line.starts_with(b"\\ No newline at end of file") {
            if let Some(ref mut file) = self.active {
                apply_no_eof_newline(file);
            }
            return;
        }
        if let Some(hunk) = parse_hunk_header(line) {
            let file = self
                .active
                .get_or_insert_with(|| ActiveFile::new(None, None));
            file.flush_hunk();
            file.current_hunk = Some(hunk);
            file.last_origin = None;
            return;
        }
        self.process_header_line(line);
    }

    fn capture_commit_preamble(&mut self, line: &[u8]) {
        let trimmed = line.strip_suffix(b"\r").unwrap_or(line);
        if self.commit_hash.is_none()
            && let Some(rest) = trimmed.strip_prefix(b"commit ")
            && let Ok(text) = core::str::from_utf8(rest)
            && let Some(tok) = text.split_whitespace().next()
            && tok.len() >= 7
            && tok.bytes().all(|b| b.is_ascii_hexdigit())
        {
            let short = tok.get(..7).unwrap_or(tok);
            self.commit_hash = Some(short.to_string());
            return;
        }
        if self.commit_hash.is_some()
            && self.commit_subject.is_none()
            && let Some(rest) = trimmed.strip_prefix(b"    ")
            && let Ok(text) = core::str::from_utf8(rest)
        {
            let subj = collet_term::sanitize(text.trim());
            if !subj.is_empty() {
                self.commit_subject = Some(subj);
            }
        }
    }

    fn process_header_line(&mut self, line: &[u8]) {
        if let Some(rest) = line.strip_prefix(b"--- ") {
            let parsed = parse_patch_path(rest);
            if self
                .active
                .as_ref()
                .is_some_and(|f| !f.hunks.is_empty() || f.current_hunk.is_some())
            {
                self.start_new_file(parsed, None);
            } else {
                let file = self
                    .active
                    .get_or_insert_with(|| ActiveFile::new(None, None));
                if parsed.is_none() {
                    file.status = FileStatus::Added;
                }
                file.old_path = parsed;
            }
            return;
        }
        let Some(ref mut file) = self.active else {
            return;
        };
        apply_extended_header(file, line);
    }
}

fn process_hunk_body_line(file: &mut ActiveFile, line: &[u8]) -> bool {
    let Some(ref mut hunk) = file.current_hunk else {
        return false;
    };
    let Some(&prefix) = line.first() else {
        if hunk.old_remaining > 0 && hunk.new_remaining > 0 {
            push_context_line(hunk, &[]);
            file.last_origin = Some(LineOrigin::Context);
            return true;
        }
        return false;
    };
    let body = line.get(1..).unwrap_or(&[]);
    match prefix {
        b' ' if hunk.old_remaining > 0 && hunk.new_remaining > 0 => {
            push_context_line(hunk, body);
            file.last_origin = Some(LineOrigin::Context);
            true
        }
        b'-' if hunk.old_remaining > 0 => {
            hunk.lines.push(DiffLine {
                origin: LineOrigin::Deletion,
                old_lineno: Some(hunk.old_cursor),
                new_lineno: None,
                content: body.to_vec(),
                eof_newline: true,
                emphasis: Vec::new(),
            });
            hunk.old_cursor = hunk.old_cursor.saturating_add(1);
            hunk.old_remaining = hunk.old_remaining.saturating_sub(1);
            hunk.lines_deleted = hunk.lines_deleted.saturating_add(1);
            file.last_origin = Some(LineOrigin::Deletion);
            true
        }
        b'+' if hunk.new_remaining > 0 => {
            hunk.lines.push(DiffLine {
                origin: LineOrigin::Addition,
                old_lineno: None,
                new_lineno: Some(hunk.new_cursor),
                content: body.to_vec(),
                eof_newline: true,
                emphasis: Vec::new(),
            });
            hunk.new_cursor = hunk.new_cursor.saturating_add(1);
            hunk.new_remaining = hunk.new_remaining.saturating_sub(1);
            hunk.lines_added = hunk.lines_added.saturating_add(1);
            file.last_origin = Some(LineOrigin::Addition);
            true
        }
        b'\\' if line.starts_with(b"\\ No newline at end of file") => {
            apply_no_eof_newline(file);
            true
        }
        _ => false,
    }
}

fn push_context_line(hunk: &mut ActiveHunk, body: &[u8]) {
    hunk.lines.push(DiffLine {
        origin: LineOrigin::Context,
        old_lineno: Some(hunk.old_cursor),
        new_lineno: Some(hunk.new_cursor),
        content: body.to_vec(),
        eof_newline: true,
        emphasis: Vec::new(),
    });
    hunk.old_cursor = hunk.old_cursor.saturating_add(1);
    hunk.new_cursor = hunk.new_cursor.saturating_add(1);
    hunk.old_remaining = hunk.old_remaining.saturating_sub(1);
    hunk.new_remaining = hunk.new_remaining.saturating_sub(1);
}

fn apply_no_eof_newline(file: &mut ActiveFile) {
    if let Some(ref mut hunk) = file.current_hunk
        && let Some(last) = hunk.lines.last_mut()
    {
        last.eof_newline = false;
    }
    match file.last_origin {
        Some(LineOrigin::Deletion) => file.old_eof_newline = false,
        Some(LineOrigin::Addition) => file.new_eof_newline = false,
        Some(LineOrigin::Context) => {
            file.old_eof_newline = false;
            file.new_eof_newline = false;
        }
        None => {}
    }
}

fn apply_extended_header(file: &mut ActiveFile, line: &[u8]) {
    if let Some(rest) = line.strip_prefix(b"+++ ") {
        let parsed = parse_patch_path(rest);
        if parsed.is_none() {
            file.status = FileStatus::Deleted;
        }
        file.new_path = parsed;
    } else if let Some(rest) = line.strip_prefix(b"new file mode ") {
        file.status = FileStatus::Added;
        file.meta.new_mode_octal = parse_mode_u32(rest);
    } else if let Some(rest) = line.strip_prefix(b"deleted file mode ") {
        file.status = FileStatus::Deleted;
        file.meta.old_mode_octal = parse_mode_u32(rest);
    } else if let Some(rest) = line.strip_prefix(b"old mode ") {
        file.meta.old_mode_octal = parse_mode_u32(rest);
    } else if let Some(rest) = line.strip_prefix(b"new mode ") {
        file.meta.new_mode_octal = parse_mode_u32(rest);
    } else if let Some(rest) = line.strip_prefix(b"rename from ") {
        file.status = FileStatus::Renamed;
        file.old_path = Some(decode_clean_path(rest));
    } else if let Some(rest) = line.strip_prefix(b"rename to ") {
        file.status = FileStatus::Renamed;
        file.new_path = Some(decode_clean_path(rest));
    } else if let Some(rest) = line.strip_prefix(b"copy from ") {
        file.status = FileStatus::Copied;
        file.old_path = Some(decode_clean_path(rest));
    } else if let Some(rest) = line.strip_prefix(b"copy to ") {
        file.status = FileStatus::Copied;
        file.new_path = Some(decode_clean_path(rest));
    } else if let Some(rest) = line.strip_prefix(b"similarity index ") {
        file.meta.similarity_bps = parse_similarity_pct_to_bps(rest);
    } else if line.starts_with(b"GIT binary patch")
        || (line.starts_with(b"Binary files ") && line.ends_with(b" differ"))
    {
        file.is_binary = true;
    }
}

fn parse_mode_u32(bytes: &[u8]) -> Option<u32> {
    let text = core::str::from_utf8(bytes).ok()?.trim();
    text.parse::<u32>().ok()
}

fn parse_similarity_pct_to_bps(bytes: &[u8]) -> Option<u16> {
    let text = core::str::from_utf8(bytes).ok()?.trim();
    let pct = text.strip_suffix('%').unwrap_or(text).parse::<u16>().ok()?;
    Some(pct.saturating_mul(100).min(10_000))
}

fn decode_clean_path(bytes: &[u8]) -> String {
    let trimmed = bytes.strip_suffix(b"\r").unwrap_or(bytes);
    let raw = String::from_utf8_lossy(trimmed);
    let unquoted = raw
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(&raw);
    collet_term::sanitize(unquoted)
}

fn parse_patch_path(bytes: &[u8]) -> Option<String> {
    let trimmed = bytes.strip_suffix(b"\r").unwrap_or(bytes);
    let before_tab = match memchr::memchr(b'\t', trimmed) {
        Some(t) => trimmed.get(..t).unwrap_or(trimmed),
        None => trimmed,
    };
    let clean = decode_clean_path(before_tab);
    if clean == "/dev/null" {
        return None;
    }
    let stripped = clean
        .strip_prefix("a/")
        .or_else(|| clean.strip_prefix("b/"))
        .unwrap_or(&clean);
    Some(stripped.to_string())
}

fn parse_diff_git_header(line: &[u8]) -> Option<(Option<String>, Option<String>)> {
    let rest = line.strip_prefix(b"diff --git ")?;
    let trimmed = rest.strip_suffix(b"\r").unwrap_or(rest);
    let text = core::str::from_utf8(trimmed).ok()?;
    let (lhs, rhs) = split_git_diff_paths(text)?;
    let old_p = lhs.strip_prefix("a/").unwrap_or(lhs);
    let new_p = rhs.strip_prefix("b/").unwrap_or(rhs);
    Some((
        Some(collet_term::sanitize(old_p)),
        Some(collet_term::sanitize(new_p)),
    ))
}

fn split_git_diff_paths(s: &str) -> Option<(&str, &str)> {
    if let Some(after_q) = s.strip_prefix('"')
        && let Some(end_q) = after_q.find("\" ")
    {
        let lhs = after_q.get(..end_q)?;
        let rhs_raw = after_q.get(end_q.saturating_add(2)..)?;
        let rhs = rhs_raw
            .strip_prefix('"')
            .and_then(|r| r.strip_suffix('"'))
            .unwrap_or(rhs_raw);
        return Some((lhs, rhs));
    }
    if let Some(idx) = s.find(" b/") {
        let lhs = s.get(..idx)?;
        let rhs = s.get(idx.saturating_add(1)..)?;
        return Some((lhs, rhs));
    }
    s.split_once(' ')
}

fn parse_range_spec(spec: &str) -> Option<(u32, u32)> {
    if let Some((start_s, count_s)) = spec.split_once(',') {
        let start = start_s.parse::<u32>().ok()?;
        let count = count_s.parse::<u32>().ok()?;
        Some((start, count))
    } else {
        let start = spec.parse::<u32>().ok()?;
        Some((start, 1))
    }
}

fn parse_hunk_header(line: &[u8]) -> Option<ActiveHunk> {
    let rest = line.strip_prefix(b"@@ -")?;
    let text = core::str::from_utf8(rest.strip_suffix(b"\r").unwrap_or(rest)).ok()?;
    let (coords, tail) = text.split_once(" @@")?;
    let (old_spec, new_spec_raw) = coords.split_once(' ')?;
    let new_spec = new_spec_raw.strip_prefix('+')?;
    let (old_start, old_count) = parse_range_spec(old_spec)?;
    let (new_start, new_count) = parse_range_spec(new_spec)?;
    let ctx_raw = tail.trim();
    let header_context = if ctx_raw.is_empty() {
        None
    } else {
        Some(collet_term::sanitize(ctx_raw))
    };
    Some(ActiveHunk {
        old_start,
        old_count,
        new_start,
        new_count,
        header_context,
        old_cursor: old_start.max(1),
        new_cursor: new_start.max(1),
        old_remaining: old_count,
        new_remaining: new_count,
        lines_added: 0,
        lines_deleted: 0,
        lines: Vec::new(),
    })
}

/// Convenience helper: parse a complete unified diff buffer in one shot.
#[must_use]
pub fn parse_unified_patch(bytes: &[u8]) -> Vec<FileDiff> {
    let mut parser = PatchParser::new();
    parser.feed(bytes);
    parser.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_PATCH: &[u8] = concat!(
        "diff --git a/src/old.rs b/src/new.rs\n",
        "similarity index 88%\n",
        "rename from src/old.rs\n",
        "rename to src/new.rs\n",
        "--- a/src/old.rs\n",
        "+++ b/src/new.rs\n",
        "@@ -1,3 +1,4 @@ fn main()\n",
        " fn main() {\n",
        "-    let a = 1;\n",
        "+    let a = 2;\n",
        "+    let b = 3;\n",
        " }\n",
        "\\ No newline at end of file\n",
        "diff --git a/assets/icon.png b/assets/icon.png\n",
        "new file mode 100644\n",
        "Binary files /dev/null and b/assets/icon.png differ\n",
    )
    .as_bytes();

    #[test]
    fn sniffer_distinguishes_patch_and_plain_text() {
        assert_eq!(sniff_stream_kind(SAMPLE_PATCH), StreamKind::UnifiedDiff);
        assert_eq!(
            sniff_stream_kind(b"just some regular log output\nline 2\n"),
            StreamKind::PlainText
        );
        assert_eq!(sniff_stream_kind(b""), StreamKind::Unknown);
    }

    #[test]
    fn arbitrary_chunk_splits_match_whole_buffer_parse() {
        let whole = parse_unified_patch(SAMPLE_PATCH);
        assert_eq!(whole.len(), 2);
        assert_eq!(whole[0].status, FileStatus::Renamed);
        assert_eq!(whole[0].meta.similarity_bps, Some(8800));
        assert_eq!(whole[0].lines_added, 2);
        assert_eq!(whole[0].lines_deleted, 1);
        assert!(whole[1].is_binary());
        assert_eq!(whole[1].meta.new_mode_octal, Some(100_644));

        for step in [1usize, 2, 3, 7, 13, 64] {
            let mut p = PatchParser::new();
            for chunk in SAMPLE_PATCH.chunks(step) {
                p.feed(chunk);
            }
            let chunked = p.finish();
            assert_eq!(chunked, whole, "mismatch for chunk size {step}");
        }
    }

    #[test]
    fn ansi_colored_git_show_sniffs_and_parses_identically() {
        let colored = concat!(
            "\x1b[33mcommit a74645fafe567c4acaf918d6b6df50918126e5b3\x1b[m\n",
            "Author: Tarek Nawara <tarek@example.com>\n",
            "Date:   Thu Dec 31 05:49:19 2026 +0000\n",
            "\n",
            "    Fix libstride dispatch\n",
            "\n",
            "\x1b[38;2;150;143;133mdiff --git a/src/old.rs b/src/new.rs\x1b[m\n",
            "\x1b[38;2;150;143;133m--- a/src/old.rs\x1b[m\n",
            "\x1b[38;2;150;143;133m+++ b/src/new.rs\x1b[m\n",
            "\x1b[1;38;2;169;195;207m@@ -1,3 +1,4 @@\x1b[m \x1b[mfn main()\x1b[m\n",
            " fn main() {\x1b[m\n",
            "\x1b[38;2;239;149;132m-    let a = 1;\x1b[m\n",
            "\x1b[38;2;164;211;189m+\x1b[m\x1b[38;2;164;211;189m    let a = 2;\x1b[m\n",
            "\x1b[38;2;164;211;189m+    let b = 3;\x1b[m\n",
            " }\x1b[m\n",
        )
        .as_bytes();

        assert_eq!(sniff_stream_kind(colored), StreamKind::UnifiedDiff);
        let mut p = PatchParser::new();
        p.feed(colored);
        let files = p.finish();
        assert_eq!(
            p.commit_summary().as_deref(),
            Some("a74645f · Fix libstride dispatch")
        );
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].lines_added, 2);
        assert_eq!(files[0].lines_deleted, 1);

        for step in [1usize, 3, 11, 29] {
            let mut cp = PatchParser::new();
            for chunk in colored.chunks(step) {
                cp.feed(chunk);
            }
            assert_eq!(cp.finish(), files, "colored chunk mismatch {step}");
        }
    }

    #[test]
    fn long_commit_message_still_sniffs_as_unified_diff() {
        let mut buf = String::from("commit 1234567890abcdef\nAuthor: Test\n\n");
        for i in 0..90 {
            buf.push_str(&format!("    long commit body line {i}\n"));
        }
        buf.push_str(
            "\x1b[1mdiff --git a/a.rs b/a.rs\x1b[m\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-a\n+b\n",
        );
        assert_eq!(sniff_stream_kind(buf.as_bytes()), StreamKind::UnifiedDiff);
    }
}
