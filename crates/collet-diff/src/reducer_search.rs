//! SIMD smart-case search, clean unified hunk patch formatting, and OSC 52 base64
//! clipboard payload encoding for `seam` (RFC-0003 §2.4, §7.3).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use core::fmt::Write as _;

use crate::model::{FileDiff, FilePayload, Hunk, LineOrigin};
use crate::virtual_index::{BlockKind, DocumentKind, ViewMode, VirtualDocIndex};

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Pure safe RFC 4648 base64 encoder for OSC 52 clipboard payloads (zero external crates).
#[must_use]
pub fn encode_base64(input: &[u8]) -> String {
    let cap = input.len().div_ceil(3).saturating_mul(4);
    let mut out = String::with_capacity(cap);
    for chunk in input.chunks(3) {
        let b0 = chunk.first().copied().unwrap_or(0);
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        let i0 = ((n >> 18) & 0x3F) as usize;
        let i1 = ((n >> 12) & 0x3F) as usize;
        let i2 = ((n >> 6) & 0x3F) as usize;
        let i3 = (n & 0x3F) as usize;
        out.push(char::from(B64_TABLE.get(i0).copied().unwrap_or(b'A')));
        out.push(char::from(B64_TABLE.get(i1).copied().unwrap_or(b'A')));
        if chunk.len() > 1 {
            out.push(char::from(B64_TABLE.get(i2).copied().unwrap_or(b'A')));
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(char::from(B64_TABLE.get(i3).copied().unwrap_or(b'A')));
        } else {
            out.push('=');
        }
    }
    out
}

/// Format an OSC 52 terminal clipboard sequence (`\x1b]52;c;<base64>\x07`).
#[must_use]
pub fn osc52_sequence(payload: &str) -> String {
    let b64 = encode_base64(payload.as_bytes());
    format!("\x1b]52;c;{b64}\x07")
}

/// Format a single hunk into a clean unified patch with zero ANSI escapes or gutter numbers.
#[must_use]
pub fn format_hunk_as_patch(file: &FileDiff, hunk: &Hunk) -> String {
    let mut out = String::new();
    let old_p = file
        .old_path
        .as_deref()
        .map_or_else(|| "/dev/null".to_string(), |p| format!("a/{p}"));
    let new_p = file
        .new_path
        .as_deref()
        .map_or_else(|| "/dev/null".to_string(), |p| format!("b/{p}"));
    let _ = writeln!(out, "--- {old_p}");
    let _ = writeln!(out, "+++ {new_p}");
    let _ = write!(
        out,
        "@@ -{},{} +{},{} @@",
        hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count
    );
    if let Some(ref ctx) = hunk.header_context {
        let _ = write!(out, " {ctx}");
    }
    out.push('\n');
    for line in &hunk.lines {
        let sigil = match line.origin {
            LineOrigin::Context => ' ',
            LineOrigin::Addition => '+',
            LineOrigin::Deletion => '-',
        };
        out.push(sigil);
        out.push_str(&String::from_utf8_lossy(&line.content));
        out.push('\n');
        if !line.eof_newline {
            out.push_str("\\ No newline at end of file\n");
        }
    }
    out
}

fn smart_case_contains(haystack: &[u8], needle: &[u8], case_sensitive: bool) -> bool {
    if needle.is_empty() {
        return false;
    }
    if case_sensitive {
        return memchr::memmem::find(haystack, needle).is_some();
    }
    let lowered: Vec<u8> = haystack.iter().map(u8::to_ascii_lowercase).collect();
    memchr::memmem::find(&lowered, needle).is_some()
}

/// Find all virtual row indices in `vidx` matching smart-case `query` under `mode`.
#[must_use]
pub fn search_virtual_rows(
    doc: &DocumentKind,
    vidx: &VirtualDocIndex,
    mode: ViewMode,
    query: &str,
) -> Vec<u32> {
    if query.is_empty() {
        return Vec::new();
    }
    let case_sensitive = query.bytes().any(|b| b.is_ascii_uppercase());
    let needle: Vec<u8> = if case_sensitive {
        query.as_bytes().to_vec()
    } else {
        query.bytes().map(|b| b.to_ascii_lowercase()).collect()
    };
    let mut hits = Vec::new();
    match doc {
        DocumentKind::PlainText(p) => {
            for (idx, line) in p.lines.iter().enumerate() {
                if smart_case_contains(line, &needle, case_sensitive) {
                    hits.push(u32::try_from(idx).unwrap_or(u32::MAX));
                }
            }
        }
        DocumentKind::Diff(d) => {
            search_diff_blocks(&d.files, vidx, mode, &needle, case_sensitive, &mut hits);
        }
        DocumentKind::Hex(h) => return h.search_visible_rows(query),
        DocumentKind::JsonStream(j) => return j.search(query),
    }
    hits
}

fn search_diff_blocks(
    files: &[FileDiff],
    vidx: &VirtualDocIndex,
    mode: ViewMode,
    needle: &[u8],
    case_sensitive: bool,
    hits: &mut Vec<u32>,
) {
    for blk in &vidx.blocks {
        let Some(file) = files.get(blk.file_idx as usize) else {
            continue;
        };
        let top = blk.cum_top(mode);
        match blk.kind {
            BlockKind::FileHeader => {
                if smart_case_contains(file.effective_path().as_bytes(), needle, case_sensitive) {
                    hits.push(top);
                }
            }
            BlockKind::HunkContextRun {
                hunk_idx,
                line_start,
                line_count,
            } => search_context_run(
                file,
                hunk_idx,
                (line_start, line_count),
                top,
                (needle, case_sensitive),
                hits,
            ),
            BlockKind::HunkChangeRun {
                hunk_idx,
                del_start,
                del_count,
                add_start,
                add_count,
            } => {
                if let Some(hunk) = file.hunks().get(hunk_idx as usize) {
                    search_change_run(
                        hunk,
                        mode,
                        top,
                        (del_start, del_count, add_start, add_count),
                        (needle, case_sensitive),
                        hits,
                    );
                }
            }
            BlockKind::CollapsedGap {
                old_start,
                line_count,
                expanded: true,
                ..
            } => search_expanded_gap(
                file,
                (old_start, line_count),
                top,
                (needle, case_sensitive),
                hits,
            ),
            _ => {}
        }
    }
}

fn search_context_run(
    file: &FileDiff,
    hunk_idx: u32,
    range: (u32, u32),
    top: u32,
    query: (&[u8], bool),
    hits: &mut Vec<u32>,
) {
    let Some(hunk) = file.hunks().get(hunk_idx as usize) else {
        return;
    };
    let (line_start, line_count) = range;
    for off in 0..line_count {
        let li = line_start.saturating_add(off) as usize;
        if let Some(l) = hunk.lines.get(li)
            && smart_case_contains(&l.content, query.0, query.1)
        {
            hits.push(top.saturating_add(off));
        }
    }
}

fn search_expanded_gap(
    file: &FileDiff,
    range: (u32, u32),
    top: u32,
    query: (&[u8], bool),
    hits: &mut Vec<u32>,
) {
    let FilePayload::Text(ref txt) = file.payload else {
        return;
    };
    let (old_start, line_count) = range;
    for off in 0..line_count {
        let oi = old_start.saturating_add(off) as usize;
        if let Some(raw) = txt.old_lines.get(oi)
            && smart_case_contains(raw, query.0, query.1)
        {
            hits.push(top.saturating_add(off));
        }
    }
}

fn search_change_run(
    hunk: &Hunk,
    mode: ViewMode,
    top: u32,
    run: (u32, u32, u32, u32),
    query: (&[u8], bool),
    hits: &mut Vec<u32>,
) {
    match mode {
        ViewMode::Unified => search_change_unified(hunk, top, run, query, hits),
        ViewMode::Split => search_change_split(hunk, top, run, query, hits),
    }
}

fn search_change_unified(
    hunk: &Hunk,
    top: u32,
    run: (u32, u32, u32, u32),
    query: (&[u8], bool),
    hits: &mut Vec<u32>,
) {
    let (del_start, del_count, add_start, add_count) = run;
    for k in 0..del_count {
        let li = del_start.saturating_add(k) as usize;
        if hunk
            .lines
            .get(li)
            .is_some_and(|l| smart_case_contains(&l.content, query.0, query.1))
        {
            hits.push(top.saturating_add(k));
        }
    }
    for k in 0..add_count {
        let li = add_start.saturating_add(k) as usize;
        if hunk
            .lines
            .get(li)
            .is_some_and(|l| smart_case_contains(&l.content, query.0, query.1))
        {
            hits.push(top.saturating_add(del_count).saturating_add(k));
        }
    }
}

fn search_change_split(
    hunk: &Hunk,
    top: u32,
    run: (u32, u32, u32, u32),
    query: (&[u8], bool),
    hits: &mut Vec<u32>,
) {
    let (del_start, del_count, add_start, add_count) = run;
    let rows = del_count.max(add_count);
    for r in 0..rows {
        let d_hit = r < del_count
            && hunk
                .lines
                .get(del_start.saturating_add(r) as usize)
                .is_some_and(|l| smart_case_contains(&l.content, query.0, query.1));
        let a_hit = r < add_count
            && hunk
                .lines
                .get(add_start.saturating_add(r) as usize)
                .is_some_and(|l| smart_case_contains(&l.content, query.0, query.1));
        if d_hit || a_hit {
            hits.push(top.saturating_add(r));
        }
    }
}
