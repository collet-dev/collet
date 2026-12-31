//! ANSI-aware binary byte-stream secret redactor (`redact_ansi_bytes`, RFC-0013 §2.3).
//!
//! Splits on ASCII whitespace and ANSI CSI/OSC/DCS escape boundaries so colored secrets like
//! `\x1b[32mghp_1234567890abcdef\x1b[0m` become `\x1b[32m<REDACTED>\x1b[0m` while non-UTF-8
//! bytes and SGR sequences pass through verbatim. Strictly `effects = []`, zero panics,
//! zero slice indexing.

use std::borrow::Cow;

use crate::redact::{PrevTokenCtx, REDACTED_MARKER, redact_token};

const PEM_BEGIN: &[u8] = b"-----BEGIN ";
const PEM_END: &[u8] = b"-----END ";
const PEM_DASHES: &[u8] = b"-----";
const PEM_PRIV: &[u8] = b"PRIVATE KEY";

/// Redact modeled secrets from raw PTY output bytes while preserving ANSI escapes
/// and non-UTF-8 bytes verbatim. Returns `(redacted_bytes, redaction_count)`.
#[must_use]
pub fn redact_ansi_bytes(raw: &[u8]) -> (Vec<u8>, u32) {
    let mut count: u32 = 0;
    let pem_scrubbed = scrub_pem_bytes(raw, &mut count);
    let bytes = pem_scrubbed.as_ref();
    let mut out = Vec::with_capacity(bytes.len());
    let mut prev = PrevTokenCtx::None;
    let mut pos: usize = 0;

    while let Some(&b) = bytes.get(pos) {
        if b.is_ascii_whitespace() {
            let (end, has_eol) = scan_ws_run(bytes, pos);
            if let Some(ws) = bytes.get(pos..end) {
                out.extend_from_slice(ws);
            }
            if has_eol {
                prev = PrevTokenCtx::None;
            }
            pos = end;
        } else if b == 0x1B {
            let end = scan_ansi_escape_end(bytes, pos);
            if let Some(seq) = bytes.get(pos..end) {
                out.extend_from_slice(seq);
            }
            pos = end;
        } else {
            let end = scan_token_end(bytes, pos);
            if let Some(tok_bytes) = bytes.get(pos..end) {
                prev = process_token_bytes(tok_bytes, prev, &mut out, &mut count);
            }
            pos = end;
        }
    }

    (out, count)
}

fn process_token_bytes(
    tok_bytes: &[u8],
    prev: PrevTokenCtx,
    out: &mut Vec<u8>,
    count: &mut u32,
) -> PrevTokenCtx {
    match std::str::from_utf8(tok_bytes) {
        Ok(tok_str) => {
            let mut tmp = String::with_capacity(tok_str.len());
            let next_prev = redact_token(tok_str, prev, &mut tmp, count);
            out.extend_from_slice(tmp.as_bytes());
            next_prev
        }
        Err(_) => {
            out.extend_from_slice(tok_bytes);
            PrevTokenCtx::None
        }
    }
}

fn scan_ws_run(bytes: &[u8], start: usize) -> (usize, bool) {
    let mut pos = start;
    let mut has_eol = false;
    while let Some(&b) = bytes.get(pos) {
        if !b.is_ascii_whitespace() {
            break;
        }
        if b == b'\n' || b == b'\r' {
            has_eol = true;
        }
        pos = pos.saturating_add(1);
    }
    (pos, has_eol)
}

fn scan_token_end(bytes: &[u8], start: usize) -> usize {
    let mut pos = start;
    while let Some(&b) = bytes.get(pos) {
        if b.is_ascii_whitespace() || b == 0x1B {
            break;
        }
        pos = pos.saturating_add(1);
    }
    pos
}

fn scan_ansi_escape_end(bytes: &[u8], start: usize) -> usize {
    let Some(&next) = bytes.get(start.saturating_add(1)) else {
        return bytes.len();
    };
    let body_start = start.saturating_add(2);
    match next {
        b'[' => scan_csi_end(bytes, body_start),
        b']' => scan_osc_end(bytes, body_start),
        b'P' | b'X' | b'^' | b'_' => scan_st_end(bytes, body_start),
        0x20..=0x2F => scan_n_byte_esc_end(bytes, body_start),
        _ => body_start,
    }
}

fn scan_csi_end(bytes: &[u8], start: usize) -> usize {
    let mut pos = start;
    while let Some(&b) = bytes.get(pos) {
        if (0x40..=0x7E).contains(&b) {
            return pos.saturating_add(1);
        }
        if b == 0x1B {
            return pos;
        }
        pos = pos.saturating_add(1);
    }
    bytes.len()
}

fn scan_osc_end(bytes: &[u8], start: usize) -> usize {
    let mut pos = start;
    while let Some(&b) = bytes.get(pos) {
        if b == 0x07 {
            return pos.saturating_add(1);
        }
        if b == 0x1B && bytes.get(pos.saturating_add(1)) == Some(&b'\\') {
            return pos.saturating_add(2);
        }
        pos = pos.saturating_add(1);
    }
    bytes.len()
}

fn scan_st_end(bytes: &[u8], start: usize) -> usize {
    let mut pos = start;
    while let Some(&b) = bytes.get(pos) {
        if b == 0x1B && bytes.get(pos.saturating_add(1)) == Some(&b'\\') {
            return pos.saturating_add(2);
        }
        pos = pos.saturating_add(1);
    }
    bytes.len()
}

fn scan_n_byte_esc_end(bytes: &[u8], start: usize) -> usize {
    let mut pos = start;
    while let Some(&b) = bytes.get(pos) {
        if !(0x20..=0x2F).contains(&b) {
            return pos.saturating_add(1);
        }
        pos = pos.saturating_add(1);
    }
    bytes.len()
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn scrub_pem_bytes<'a>(input: &'a [u8], count: &mut u32) -> Cow<'a, [u8]> {
    let Some(mut offset) = find_subslice(input, PEM_BEGIN) else {
        return Cow::Borrowed(input);
    };
    let mut out = Vec::with_capacity(input.len());
    let mut rest = input;
    loop {
        if let Some(before) = rest.get(..offset) {
            out.extend_from_slice(before);
        }
        let after_begin = rest.get(offset..).unwrap_or(&[]);
        let hdr_end = after_begin
            .get(PEM_BEGIN.len()..)
            .and_then(|tail| find_subslice(tail, PEM_DASHES))
            .map(|k| PEM_BEGIN.len().saturating_add(k).saturating_add(5));
        let is_priv = hdr_end
            .and_then(|end| after_begin.get(..end))
            .is_some_and(|hdr| find_subslice(hdr, PEM_PRIV).is_some());
        if !is_priv {
            out.extend_from_slice(PEM_BEGIN);
            rest = after_begin.get(PEM_BEGIN.len()..).unwrap_or(&[]);
        } else {
            out.extend_from_slice(REDACTED_MARKER.as_bytes());
            *count = count.saturating_add(1);
            rest = skip_past_pem_end_bytes(after_begin);
        }
        match find_subslice(rest, PEM_BEGIN) {
            Some(next) => offset = next,
            None => {
                out.extend_from_slice(rest);
                break;
            }
        }
    }
    Cow::Owned(out)
}

fn skip_past_pem_end_bytes(after_begin: &[u8]) -> &[u8] {
    let Some(end_pos) = find_subslice(after_begin, PEM_END) else {
        return &[];
    };
    let tail = after_begin
        .get(end_pos.saturating_add(PEM_END.len())..)
        .unwrap_or(&[]);
    match find_subslice(tail, PEM_DASHES) {
        Some(close) => tail.get(close.saturating_add(5)..).unwrap_or(&[]),
        None => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_colored_secrets_preserving_sgr_and_idempotence() {
        let raw = b"\x1b[32mghp_1234567890abcdef\x1b[0m\n";
        let (redacted, count) = redact_ansi_bytes(raw);
        assert_eq!(redacted, b"\x1b[32m<REDACTED>\x1b[0m\n");
        assert_eq!(count, 1);

        let (second, count2) = redact_ansi_bytes(&redacted);
        assert_eq!(second, redacted);
        assert_eq!(count2, 0);
    }

    #[test]
    fn resets_prev_context_on_newline_and_preserves_non_utf8() {
        let raw = b"Authorization:\nplain_token\r\n\xff\xfe \x1b[31mAKIAIOSFODNN7EXAMPLE\x1b[0m";
        let (redacted, count) = redact_ansi_bytes(raw);
        assert_eq!(
            redacted,
            b"Authorization:\nplain_token\r\n\xff\xfe \x1b[31m<REDACTED>\x1b[0m"
        );
        assert_eq!(count, 1);
    }

    #[test]
    fn scrubs_pem_blocks_inside_ansi_and_binary_streams() {
        let raw =
            b"\xff\x1b[33m-----BEGIN RSA PRIVATE KEY-----\nabc\n-----END RSA PRIVATE KEY-----\x1b[0m";
        let (redacted, count) = redact_ansi_bytes(raw);
        assert_eq!(redacted, b"\xff\x1b[33m<REDACTED>\x1b[0m");
        assert_eq!(count, 1);
    }
}
