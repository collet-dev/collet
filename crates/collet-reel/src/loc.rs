//! Pure non-regex `path:line[:col]` location extractor (`extract_locs`, RFC-0013 §2.4).
//!
//! Runs over `collet_term::vt_line::project_vt_lines` and extracts canonical `collet.loc.v1`
//! records for Rust/Cargo diagnostics (`error[E..]` + `--> p:l:c`), Lean 4 `lake build` /
//! `gcc` / `clang` / `rg` (`p:l[:c]: ...`), and Python tracebacks (`File "...", line L`),
//! while rejecting URLs and timestamps.
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_schema::{ColletLocV1, LocSeverity};
use collet_term::vt_line::project_vt_lines;

#[derive(Debug, Default)]
struct PendingDiag {
    severity: LocSeverity,
    code: Option<String>,
    message: String,
    active: bool,
}

/// Extract deterministic `collet.loc.v1` locations from raw PTY transcript bytes.
#[must_use]
pub fn extract_locs(raw: &[u8]) -> Vec<ColletLocV1> {
    let lines = project_vt_lines(raw);
    let mut locs = Vec::new();
    let mut pending = PendingDiag::default();

    for line in &lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            pending.active = false;
            continue;
        }
        if let Some(loc) = try_parse_rust_arrow(trimmed, &mut pending) {
            locs.push(loc);
            continue;
        }
        if update_pending_rust_header(trimmed, &mut pending) {
            continue;
        }
        if let Some(loc) = try_parse_python_traceback(trimmed) {
            pending.active = false;
            locs.push(loc);
            continue;
        }
        if let Some(loc) = try_parse_colon_loc(trimmed) {
            pending.active = false;
            locs.push(loc);
        }
    }

    locs
}

fn update_pending_rust_header(trimmed: &str, pending: &mut PendingDiag) -> bool {
    let (sev, rest) = if let Some(r) = trimmed.strip_prefix("error") {
        (LocSeverity::Error, r)
    } else if let Some(r) = trimmed.strip_prefix("warning") {
        (LocSeverity::Warning, r)
    } else if let Some(r) = trimmed.strip_prefix("note:") {
        pending.severity = LocSeverity::Info;
        pending.code = None;
        pending.message = r.trim().to_string();
        pending.active = true;
        return true;
    } else {
        return false;
    };

    if let Some(msg) = rest.strip_prefix(':') {
        pending.severity = sev;
        pending.code = None;
        pending.message = msg.trim().to_string();
        pending.active = true;
        return true;
    }
    if let Some(bracketed) = rest.strip_prefix('[')
        && let Some((code, after)) = bracketed.split_once("]:")
    {
        pending.severity = sev;
        pending.code = (!code.is_empty()).then(|| code.to_string());
        pending.message = after.trim().to_string();
        pending.active = true;
        return true;
    }
    false
}

fn try_parse_rust_arrow(trimmed: &str, pending: &mut PendingDiag) -> Option<ColletLocV1> {
    let rest = trimmed
        .strip_prefix("--> ")
        .or_else(|| trimmed.strip_prefix("::: "))?;
    let (path, line, col, trailing) = parse_path_line_col(rest)?;
    let (sev, code, msg) = if pending.active {
        let m = if pending.message.is_empty() {
            trailing.to_string()
        } else {
            pending.message.clone()
        };
        (pending.severity, pending.code.clone(), m)
    } else {
        (LocSeverity::Match, None, trailing.to_string())
    };
    Some(ColletLocV1::new(path, line, col, sev, code, msg))
}

fn try_parse_python_traceback(trimmed: &str) -> Option<ColletLocV1> {
    let rest = trimmed.strip_prefix("File \"")?;
    let (path, after_path) = rest.split_once("\", line ")?;
    if !is_plausible_path(path) {
        return None;
    }
    let digits_len = after_path.bytes().take_while(u8::is_ascii_digit).count();
    if digits_len == 0 {
        return None;
    }
    let line = after_path.get(..digits_len)?.parse::<u32>().ok()?;
    if line == 0 {
        return None;
    }
    let tail = after_path
        .get(digits_len..)
        .unwrap_or("")
        .trim_start_matches(',')
        .trim();
    Some(ColletLocV1::new(
        path,
        line,
        1,
        LocSeverity::Error,
        None,
        tail,
    ))
}

fn try_parse_colon_loc(trimmed: &str) -> Option<ColletLocV1> {
    let (path, line, col, rest) = parse_path_line_col(trimmed)?;
    let msg_raw = rest.strip_prefix(':').map_or(rest, str::trim);
    let (sev, code, msg) = classify_inline_message(msg_raw);
    Some(ColletLocV1::new(path, line, col, sev, code, msg))
}

fn parse_path_line_col(s: &str) -> Option<(&str, u32, u32, &str)> {
    let search_from = if has_windows_drive_prefix(s) { 2 } else { 0 };
    let rel_colon = s.get(search_from..)?.find(':')?;
    let colon1 = search_from.saturating_add(rel_colon);
    let path = s.get(..colon1)?.trim();
    let after1 = s.get(colon1.saturating_add(1)..)?;
    if after1.starts_with("//") || !is_plausible_path(path) {
        return None;
    }
    let (line, after_line) = take_positive_u32(after1)?;
    let (col, remainder) = match after_line.strip_prefix(':') {
        Some(after_c2) => match take_positive_u32(after_c2) {
            Some((c, rem)) => (c, rem),
            None => (1, after_line),
        },
        None => (1, after_line),
    };
    if !remainder.is_empty() && !remainder.starts_with(':') && !remainder.starts_with(' ') {
        return None;
    }
    Some((path, line, col, remainder.trim()))
}

fn take_positive_u32(s: &str) -> Option<(u32, &str)> {
    let digits_len = s.bytes().take_while(u8::is_ascii_digit).count();
    if digits_len == 0 {
        return None;
    }
    let val = s.get(..digits_len)?.parse::<u32>().ok()?;
    if val == 0 {
        return None;
    }
    Some((val, s.get(digits_len..).unwrap_or("")))
}

fn has_windows_drive_prefix(s: &str) -> bool {
    let b = s.as_bytes();
    b.first().is_some_and(u8::is_ascii_alphabetic)
        && b.get(1) == Some(&b':')
        && matches!(b.get(2), Some(b'\\' | b'/'))
}

fn classify_inline_message(raw: &str) -> (LocSeverity, Option<String>, &str) {
    if let Some(rest) = raw.strip_prefix("error:") {
        return (LocSeverity::Error, None, rest.trim());
    }
    if let Some(rest) = raw.strip_prefix("error[")
        && let Some((code, msg)) = rest.split_once("]:")
    {
        return (
            LocSeverity::Error,
            (!code.is_empty()).then(|| code.to_string()),
            msg.trim(),
        );
    }
    if let Some(rest) = raw.strip_prefix("warning:") {
        return (LocSeverity::Warning, None, rest.trim());
    }
    if let Some(rest) = raw.strip_prefix("info:") {
        return (LocSeverity::Info, None, rest.trim());
    }
    if let Some(rest) = raw.strip_prefix("note:") {
        return (LocSeverity::Info, None, rest.trim());
    }
    (LocSeverity::Match, None, raw)
}

fn is_plausible_path(path: &str) -> bool {
    if path.is_empty() || path.len() > 512 {
        return false;
    }
    if is_url_scheme_or_timestamp(path) {
        return false;
    }
    let first = path.as_bytes().first().copied();
    if matches!(first, Some(b'"' | b'\'' | b'{' | b'[' | b'(')) {
        return false;
    }
    if path
        .bytes()
        .any(|b| b.is_ascii_control() || b == b' ' || b == b'\t')
    {
        return false;
    }
    path.contains('/') || path.contains('\\') || has_file_extension(path)
}

fn is_url_scheme_or_timestamp(path: &str) -> bool {
    const SCHEMES: [&str; 9] = [
        "http", "https", "ftp", "ws", "wss", "file", "ssh", "mailto", "data",
    ];
    if SCHEMES.iter().any(|sc| path.eq_ignore_ascii_case(sc)) {
        return true;
    }
    if path.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        return true;
    }
    // Reject ISO-8601 date-time prefixes like `2026-12-31T08`
    if let Some((date_part, hour_part)) = path.split_once('T')
        && date_part.bytes().all(|b| b.is_ascii_digit() || b == b'-')
        && hour_part.bytes().all(|b| b.is_ascii_digit())
    {
        return true;
    }
    false
}

fn has_file_extension(path: &str) -> bool {
    let Some((_, ext)) = path.rsplit_once('.') else {
        return matches!(path, "Makefile" | "Dockerfile" | "Justfile" | "Rakefile");
    };
    !ext.is_empty() && ext.len() <= 16 && ext.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_rust_lean_gcc_rg_and_python_locs() {
        let output = b"\x1b[1;31merror[E0308]\x1b[0m: mismatched types\n\
                       \x1b[34m --> \x1b[0mcrates/collet-reel/src/ring.rs:42:17\n\
                       error: Collet/Reel.lean:118:4: unknown identifier 'foo'\n\
                       lean/Collet/Reel.lean:118:4: error: unknown identifier 'foo'\n\
                       src/main.c:9:2: warning: unused variable\n\
                       crates/collet-term/src/lib.rs:12:pub mod redact;\n\
                         File \"/app/worker.py\", line 77, in run_job\n";
        let locs = extract_locs(output);
        assert_eq!(locs.len(), 5);

        assert_eq!(locs[0].path, "crates/collet-reel/src/ring.rs");
        assert_eq!(locs[0].line, 42);
        assert_eq!(locs[0].col, 17);
        assert_eq!(locs[0].severity, LocSeverity::Error);
        assert_eq!(locs[0].code.as_deref(), Some("E0308"));
        assert_eq!(locs[0].text, "mismatched types");

        assert_eq!(locs[1].path, "lean/Collet/Reel.lean");
        assert_eq!(locs[1].line, 118);
        assert_eq!(locs[1].col, 4);
        assert_eq!(locs[1].severity, LocSeverity::Error);

        assert_eq!(locs[2].path, "src/main.c");
        assert_eq!(locs[2].severity, LocSeverity::Warning);

        assert_eq!(locs[3].path, "crates/collet-term/src/lib.rs");
        assert_eq!(locs[3].line, 12);
        assert_eq!(locs[3].col, 1);

        assert_eq!(locs[4].path, "/app/worker.py");
        assert_eq!(locs[4].line, 77);
        assert_eq!(locs[4].text, "in run_job");
    }

    #[test]
    fn rejects_urls_timestamps_and_json_fields() {
        let noise = b"https://example.com:8080/foo\n\
                      http://127.0.0.1:3000/api\n\
                      12:34:56 info started\n\
                      2026-12-31T08:46:03Z ok\n\
                      {\"line\": 42, \"col\": 1}\n";
        assert!(extract_locs(noise).is_empty());
    }
}
