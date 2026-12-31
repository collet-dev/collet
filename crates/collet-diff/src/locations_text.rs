//! Explicit `--lens=loc` audited plain-line location extractor (RFC-0010 §3.2, Issue #46).
//!
//! Parses `path:line[:col]: message`, Rust `--> path:line:col`, and Python
//! `File "path", line N` over SGR-stripped lines while rejecting URLs and timestamps.
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_schema::{ColletLocV1, LocSeverity};

use crate::locations::{LocationDoc, MAX_LOCATION_ITEMS};
use crate::patch_ansi::strip_ansi_sgr;

fn is_url_scheme_or_prefix(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.contains("://")
        || matches!(
            lower.as_str(),
            "http" | "https" | "file" | "ftp" | "ssh" | "ws" | "wss"
        )
}

fn is_plausible_loc_path(path: &str) -> bool {
    if path.is_empty() || path.bytes().any(|b| b.is_ascii_whitespace()) {
        return false;
    }
    if is_url_scheme_or_prefix(path) || path.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    // Reject ISO timestamps like `2026-12-31T12` before `:34:56`
    if let Some((date_part, hour_part)) = path.rsplit_once('T')
        && hour_part.len() == 2
        && hour_part.bytes().all(|b| b.is_ascii_digit())
        && date_part.bytes().all(|b| b.is_ascii_digit() || b == b'-')
    {
        return false;
    }
    path.contains('/') || path.contains('.')
}

fn infer_severity_from_text(text: &str) -> LocSeverity {
    let lower = text.trim_start().to_ascii_lowercase();
    if lower.starts_with("error") {
        LocSeverity::Error
    } else if lower.starts_with("warning") || lower.starts_with("warn:") {
        LocSeverity::Warning
    } else if lower.starts_with("info") || lower.starts_with("note") {
        LocSeverity::Info
    } else {
        LocSeverity::Match
    }
}

fn strip_leading_severity(line: &str) -> (Option<LocSeverity>, &str) {
    if let Some(rest) = line.strip_prefix("error:") {
        return (Some(LocSeverity::Error), rest.trim_start());
    }
    if let Some(rest) = line.strip_prefix("warning:") {
        return (Some(LocSeverity::Warning), rest.trim_start());
    }
    if let Some(rest) = line.strip_prefix("info:") {
        return (Some(LocSeverity::Info), rest.trim_start());
    }
    if let Some(rest) = line.strip_prefix("note:") {
        return (Some(LocSeverity::Info), rest.trim_start());
    }
    (None, line)
}

fn parse_line_col_rest(after_path: &str) -> Option<(u32, u32, &str)> {
    let (line_s, rest1) = match after_path.split_once(':') {
        Some((a, b)) => (a, b),
        None => (after_path, ""),
    };
    if line_s.is_empty() || !line_s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let line = line_s.parse::<u32>().ok().filter(|&n| n >= 1)?;
    if rest1.is_empty() {
        return Some((line, 1, ""));
    }
    let (maybe_col, rest2) = match rest1.split_once(':') {
        Some((a, b)) => (a, b),
        None => (rest1, ""),
    };
    if !maybe_col.is_empty()
        && maybe_col.bytes().all(|b| b.is_ascii_digit())
        && let Ok(col) = maybe_col.parse::<u32>()
        && col >= 1
    {
        return Some((line, col, rest2.trim()));
    }
    Some((line, 1, rest1.trim()))
}

fn parse_rust_arrow_loc(
    trimmed: &str,
    pending: Option<&(LocSeverity, Option<String>, String)>,
) -> Option<ColletLocV1> {
    let target = trimmed.strip_prefix("--> ")?.trim();
    let (path, rest) = target.split_once(':')?;
    if !is_plausible_loc_path(path) {
        return None;
    }
    let (line, col, tail) = parse_line_col_rest(rest)?;
    let (sev, code, msg) = match pending {
        Some((s, c, m)) => (*s, c.clone(), m.clone()),
        None => (LocSeverity::Info, None, tail.to_string()),
    };
    Some(ColletLocV1::new(path, line, col, sev, code, msg))
}

fn parse_python_file_loc(trimmed: &str) -> Option<ColletLocV1> {
    let after_prefix = trimmed.strip_prefix("File \"")?;
    let (path, rest) = after_prefix.split_once("\", line ")?;
    if !is_plausible_loc_path(path) {
        return None;
    }
    let digits_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    let num_s = rest.get(..digits_len)?;
    let line = num_s.parse::<u32>().ok().filter(|&n| n >= 1)?;
    let tail = rest
        .get(digits_len..)
        .unwrap_or("")
        .trim_start_matches([',', ' ']);
    Some(ColletLocV1::new(
        path,
        line,
        1,
        LocSeverity::Error,
        None,
        tail,
    ))
}

fn parse_colon_loc(trimmed: &str) -> Option<ColletLocV1> {
    let (lead_sev, body) = strip_leading_severity(trimmed);
    let (path, rest) = body.split_once(':')?;
    if !is_plausible_loc_path(path) {
        return None;
    }
    let (line, col, msg) = parse_line_col_rest(rest)?;
    let sev = lead_sev.unwrap_or_else(|| infer_severity_from_text(msg));
    Some(ColletLocV1::new(path, line, col, sev, None, msg))
}

fn parse_rust_header(trimmed: &str) -> Option<(LocSeverity, Option<String>, String)> {
    let (sev, rest) = if let Some(r) = trimmed.strip_prefix("error") {
        (LocSeverity::Error, r)
    } else {
        (LocSeverity::Warning, trimmed.strip_prefix("warning")?)
    };
    if let Some(after_open) = rest.strip_prefix('[')
        && let Some((code, after_close)) = after_open.split_once("]: ")
    {
        return Some((sev, Some(code.to_string()), after_close.trim().to_string()));
    }
    let msg = rest.strip_prefix(": ")?.trim();
    Some((sev, None, msg.to_string()))
}

/// Explicit `--lens=loc` audited extractor over SGR-stripped plain lines
/// (`path:line[:col]: message`, Rust `--> path:line:col`, Python `File "path", line N`),
/// rejecting URLs and timestamps cleanly (RFC-0010 §3.2, Issue #46).
#[must_use]
pub fn parse_generic_loc_lines(title: &str, bytes: &[u8]) -> LocationDoc {
    let mut items = Vec::new();
    let mut pending_diag: Option<(LocSeverity, Option<String>, String)> = None;
    for raw in bytes.split(|&b| b == b'\n') {
        if items.len() >= MAX_LOCATION_ITEMS {
            break;
        }
        let no_cr = raw.strip_suffix(b"\r").unwrap_or(raw);
        let stripped = strip_ansi_sgr(no_cr);
        let line_owned = String::from_utf8_lossy(stripped.as_ref());
        let trimmed = line_owned.trim();
        if trimmed.is_empty() {
            pending_diag = None;
            continue;
        }
        if let Some(loc) = parse_rust_arrow_loc(trimmed, pending_diag.as_ref()) {
            items.push(loc);
            pending_diag = None;
            continue;
        }
        if let Some(loc) = parse_python_file_loc(trimmed) {
            items.push(loc);
            continue;
        }
        if let Some(loc) = parse_colon_loc(trimmed) {
            items.push(loc);
            continue;
        }
        if let Some(hdr) = parse_rust_header(trimmed) {
            pending_diag = Some(hdr);
        }
    }
    LocationDoc::new(title, "loc", items)
}
