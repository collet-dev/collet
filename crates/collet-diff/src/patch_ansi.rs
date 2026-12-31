//! Pure, zero-panic ANSI CSI/OSC byte-stream stripper for diff sniffing and patch parsing
//! (Issue #38, extensible for RFC-0010 safe SGR lenses).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero allocations on plain ASCII lines.

use std::borrow::Cow;

/// Auto-detected piped `stdin` stream format from the first available bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    Unknown,
    UnifiedDiff,
    RgJson,
    CargoJson,
    ColletLoc,
    JsonStream,
    BinaryHex,
    Styled,
    PlainText,
}

fn has_unified_diff_header(chunk: &[u8]) -> bool {
    let mut saw_minus = false;
    for raw_line in chunk.split(|&b| b == b'\n').take(256) {
        let no_cr = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        let stripped = strip_ansi_sgr(no_cr);
        let line = stripped.as_ref();
        if line.starts_with(b"diff --git ")
            || line.starts_with(b"@@ -")
            || line.starts_with(b"GIT binary patch")
            || (line.starts_with(b"Binary files ") && line.ends_with(b" differ"))
        {
            return true;
        }
        if line.starts_with(b"--- ") {
            saw_minus = true;
        } else if saw_minus && line.starts_with(b"+++ ") {
            return true;
        }
    }
    false
}

/// Sniff opening stream chunk following strict Law `L-III` priority:
/// `BinaryHex -> RgJson -> CargoJson -> ColletLoc -> JsonStream -> UnifiedDiff (SGR-stripped) -> Styled -> PlainText`.
#[must_use]
pub fn sniff_stream_kind(chunk: &[u8]) -> StreamKind {
    if chunk.is_empty() {
        return StreamKind::Unknown;
    }
    if crate::intern::is_binary_blob(chunk) {
        return StreamKind::BinaryHex;
    }
    if crate::locations::sniff_rg_json(chunk) {
        return StreamKind::RgJson;
    }
    if crate::locations::sniff_cargo_json(chunk) {
        return StreamKind::CargoJson;
    }
    if crate::locations::sniff_collet_loc(chunk) {
        return StreamKind::ColletLoc;
    }
    if crate::json_doc::sniff_json_stream(chunk) {
        return StreamKind::JsonStream;
    }
    if has_unified_diff_header(chunk) {
        return StreamKind::UnifiedDiff;
    }
    if collet_term::has_ansi_sgr(chunk) || collet_term::has_man_overstrike(chunk) {
        return StreamKind::Styled;
    }
    StreamKind::PlainText
}

fn skip_csi(line: &[u8], start: usize) -> usize {
    let mut i = start;
    while let Some(&c) = line.get(i) {
        i = i.saturating_add(1);
        if (0x40..=0x7e).contains(&c) {
            break;
        }
    }
    i
}

fn skip_osc(line: &[u8], start: usize) -> usize {
    let mut i = start;
    while let Some(&c) = line.get(i) {
        if c == 0x07 {
            return i.saturating_add(1);
        }
        if c == 0x1b && line.get(i.saturating_add(1)) == Some(&b'\\') {
            return i.saturating_add(2);
        }
        i = i.saturating_add(1);
    }
    i
}

fn skip_escape(line: &[u8], esc_idx: usize) -> usize {
    match line.get(esc_idx.saturating_add(1)).copied() {
        Some(b'[') => skip_csi(line, esc_idx.saturating_add(2)),
        Some(b']') => skip_osc(line, esc_idx.saturating_add(2)),
        Some(_) => esc_idx.saturating_add(2),
        None => esc_idx.saturating_add(1),
    }
}

/// Strip ANSI CSI (`\x1b[...<final>`) and OSC (`\x1b]...(\x07|\x1b\\)`) escape sequences
/// from a single line without allocating when no ESC byte is present.
#[must_use]
pub fn strip_ansi_sgr(line: &[u8]) -> Cow<'_, [u8]> {
    if !line.contains(&0x1b) {
        return Cow::Borrowed(line);
    }
    let mut out = Vec::with_capacity(line.len());
    let mut i: usize = 0;
    while let Some(&b) = line.get(i) {
        if b == 0x1b {
            i = skip_escape(line, i);
        } else {
            out.push(b);
            i = i.saturating_add(1);
        }
    }
    Cow::Owned(out)
}
