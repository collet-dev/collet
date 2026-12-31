//! Unified `DocumentKind::Locations(LocationDoc)` model and pure, total decoders for
//! `rg --json`, `cargo --message-format=json`, `collet.loc.v1` JSONL, and explicit
//! `--lens=loc` plain-line extraction (RFC-0010 §3.2–§3.3, Issue #46).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use std::collections::BTreeSet;

use collet_schema::{COLLET_LOC_SCHEMA_V1, ColletLocV1, LocSeverity};
use serde_json::Value;

pub use crate::locations_text::parse_generic_loc_lines;

/// Hard retained-item cap for `LocationDoc` (RFC-0010 §4).
pub const MAX_LOCATION_ITEMS: usize = 200_000;

/// Unified navigable location list fed by `rg-json`, `cargo-json`, `collet.loc.v1`, or `--lens=loc`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocationDoc {
    pub title: String,
    pub source_kind: &'static str,
    pub items: Vec<ColletLocV1>,
}

impl LocationDoc {
    /// Construct a `LocationDoc`, enforcing [`MAX_LOCATION_ITEMS`].
    #[must_use]
    pub fn new(
        title: impl Into<String>,
        source_kind: &'static str,
        mut items: Vec<ColletLocV1>,
    ) -> Self {
        if items.len() > MAX_LOCATION_ITEMS {
            items.truncate(MAX_LOCATION_ITEMS);
        }
        Self {
            title: title.into(),
            source_kind,
            items,
        }
    }

    /// Number of retained location records.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether the document contains zero locations.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Retrieve location record at `idx`.
    #[must_use]
    pub fn get(&self, idx: usize) -> Option<&ColletLocV1> {
        self.items.get(idx)
    }

    /// Append additional streamed records while respecting [`MAX_LOCATION_ITEMS`].
    pub fn push_items(&mut self, more: Vec<ColletLocV1>) {
        let room = MAX_LOCATION_ITEMS.saturating_sub(self.items.len());
        if room == 0 || more.is_empty() {
            return;
        }
        self.items.extend(more.into_iter().take(room));
    }

    /// Distinct file path count across retained locations.
    #[must_use]
    pub fn file_count(&self) -> usize {
        let paths: BTreeSet<&str> = self.items.iter().map(|it| it.path.as_str()).collect();
        paths.len()
    }

    /// Smart-case search across `path`, optional `code`, and `text`.
    #[must_use]
    pub fn search(&self, query: &str) -> Vec<u32> {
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
        for (idx, it) in self.items.iter().enumerate() {
            let code_hit = it
                .code
                .as_deref()
                .is_some_and(|c| smart_contains(c.as_bytes(), &needle, case_sensitive));
            if smart_contains(it.path.as_bytes(), &needle, case_sensitive)
                || smart_contains(it.text.as_bytes(), &needle, case_sensitive)
                || code_hit
            {
                hits.push(u32::try_from(idx).unwrap_or(u32::MAX));
            }
        }
        hits
    }

    /// Jump to next or previous distinct file group starting from `cur`.
    #[must_use]
    pub fn step_file_row(&self, cur: usize, forward: bool) -> Option<u32> {
        let n = self.items.len();
        if n == 0 {
            return None;
        }
        let cur_path = self.items.get(cur).map_or("", |it| it.path.as_str());
        for step in 1..=n {
            let idx = if forward {
                cur.saturating_add(step) % n
            } else {
                cur.saturating_add(n).saturating_sub(step) % n
            };
            if self.items.get(idx).is_some_and(|it| it.path != cur_path) {
                return Some(u32::try_from(idx).unwrap_or(u32::MAX));
            }
        }
        None
    }

    /// Jump to next or previous `Error` item (falling back to next/prev item if none).
    #[must_use]
    pub fn step_landmark_row(&self, cur: usize, forward: bool) -> Option<u32> {
        let n = self.items.len();
        if n == 0 {
            return None;
        }
        let has_errors = self
            .items
            .iter()
            .any(|it| it.severity == LocSeverity::Error);
        if !has_errors {
            let next = if forward {
                cur.saturating_add(1) % n
            } else if cur == 0 {
                n.saturating_sub(1)
            } else {
                cur.saturating_sub(1)
            };
            return Some(u32::try_from(next).unwrap_or(u32::MAX));
        }
        for step in 1..=n {
            let idx = if forward {
                cur.saturating_add(step) % n
            } else {
                cur.saturating_add(n).saturating_sub(step) % n
            };
            if self
                .items
                .get(idx)
                .is_some_and(|it| it.severity == LocSeverity::Error)
            {
                return Some(u32::try_from(idx).unwrap_or(u32::MAX));
            }
        }
        None
    }
}

fn smart_contains(hay: &[u8], needle: &[u8], case_sensitive: bool) -> bool {
    if needle.is_empty() {
        return false;
    }
    if case_sensitive {
        return memchr::memmem::find(hay, needle).is_some();
    }
    let lowered: Vec<u8> = hay.iter().map(u8::to_ascii_lowercase).collect();
    memchr::memmem::find(&lowered, needle).is_some()
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn decode_base64_lossy(input: &str) -> Vec<u8> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
        .collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        let Some(v0) = chunk.first().copied().and_then(b64_val) else {
            break;
        };
        let Some(v1) = chunk.get(1).copied().and_then(b64_val) else {
            break;
        };
        out.push((v0 << 2) | (v1 >> 4));
        if let Some(v2) = chunk.get(2).copied().and_then(b64_val) {
            out.push((v1 << 4) | (v2 >> 2));
            if let Some(v3) = chunk.get(3).copied().and_then(b64_val) {
                out.push((v2 << 6) | v3);
            }
        }
    }
    out
}

fn extract_rg_text(obj: &Value) -> Option<String> {
    if let Some(s) = obj.get("text").and_then(Value::as_str) {
        return Some(s.to_string());
    }
    let b64 = obj.get("bytes").and_then(Value::as_str)?;
    let decoded = decode_base64_lossy(b64);
    Some(String::from_utf8_lossy(&decoded).into_owned())
}

fn parse_rg_match_item(data: &Value) -> Option<ColletLocV1> {
    let path = data.get("path").and_then(extract_rg_text)?;
    if path.is_empty() {
        return None;
    }
    let line = data
        .get("line_number")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(1)
        .max(1);
    let col = data
        .get("submatches")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|m| m.get("start"))
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n.saturating_add(1)).ok())
        .unwrap_or(1)
        .max(1);
    let raw_text = data
        .get("lines")
        .and_then(extract_rg_text)
        .unwrap_or_default();
    let text = raw_text.trim_end_matches(['\r', '\n']).to_string();
    Some(ColletLocV1::new(
        path,
        line,
        col,
        LocSeverity::Match,
        None,
        text,
    ))
}

fn is_rg_envelope_type(ty: &str) -> bool {
    matches!(ty, "begin" | "match" | "context" | "end" | "summary")
}

/// Fast opening-chunk sniffer for `rg --json` JSONL streams.
#[must_use]
pub fn sniff_rg_json(chunk: &[u8]) -> bool {
    for raw in chunk.split(|&b| b == b'\n').take(64) {
        let trimmed = trim_ascii_bytes(raw);
        if !trimmed.starts_with(b"{") {
            continue;
        }
        if let Ok(v) = serde_json::from_slice::<Value>(trimmed)
            && let Some(ty) = v.get("type").and_then(Value::as_str)
            && is_rg_envelope_type(ty)
            && v.get("data").is_some_and(Value::is_object)
        {
            return true;
        }
    }
    false
}

/// Parse `rg --json` JSONL bytes into a [`LocationDoc`].
/// Returns `Some` iff at least one valid `rg --json` envelope is observed.
#[must_use]
pub fn parse_rg_json(title: &str, bytes: &[u8]) -> Option<LocationDoc> {
    let mut saw_rg = false;
    let mut items = Vec::new();
    for raw in bytes.split(|&b| b == b'\n') {
        let trimmed = trim_ascii_bytes(raw);
        if !trimmed.starts_with(b"{") {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(trimmed) else {
            continue;
        };
        let Some(ty) = v.get("type").and_then(Value::as_str) else {
            continue;
        };
        let Some(data) = v.get("data").filter(|d| d.is_object()) else {
            continue;
        };
        if !is_rg_envelope_type(ty) {
            continue;
        }
        saw_rg = true;
        if ty == "match"
            && items.len() < MAX_LOCATION_ITEMS
            && let Some(item) = parse_rg_match_item(data)
        {
            items.push(item);
        }
    }
    saw_rg.then(|| LocationDoc::new(title, "rg-json", items))
}

fn is_cargo_reason(reason: &str) -> bool {
    matches!(
        reason,
        "compiler-message" | "compiler-artifact" | "build-script-executed" | "build-finished"
    )
}

fn parse_cargo_severity(level: &str) -> LocSeverity {
    if level == "error" || level.starts_with("error") {
        LocSeverity::Error
    } else if level == "warning" {
        LocSeverity::Warning
    } else {
        LocSeverity::Info
    }
}

fn parse_cargo_message_item(msg: &Value) -> Option<ColletLocV1> {
    let spans = msg.get("spans").and_then(Value::as_array)?;
    let span = spans
        .iter()
        .find(|s| s.get("is_primary").and_then(Value::as_bool) == Some(true))
        .or_else(|| spans.first())?;
    let path = span.get("file_name").and_then(Value::as_str)?;
    if path.is_empty() {
        return None;
    }
    let line = span
        .get("line_start")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(1)
        .max(1);
    let col = span
        .get("column_start")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(1)
        .max(1);
    let level = msg.get("level").and_then(Value::as_str).unwrap_or("info");
    let severity = parse_cargo_severity(level);
    let code = msg
        .get("code")
        .and_then(|c| c.get("code"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let text = msg
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Some(ColletLocV1::new(path, line, col, severity, code, text))
}

/// Fast opening-chunk sniffer for `cargo --message-format=json` JSONL streams.
#[must_use]
pub fn sniff_cargo_json(chunk: &[u8]) -> bool {
    for raw in chunk.split(|&b| b == b'\n').take(64) {
        let trimmed = trim_ascii_bytes(raw);
        if !trimmed.starts_with(b"{") {
            continue;
        }
        if let Ok(v) = serde_json::from_slice::<Value>(trimmed)
            && let Some(reason) = v.get("reason").and_then(Value::as_str)
            && is_cargo_reason(reason)
        {
            return true;
        }
    }
    false
}

/// Parse `cargo --message-format=json` JSONL bytes into a [`LocationDoc`].
/// Returns `Some` iff at least one Cargo compiler/artifact message is observed.
#[must_use]
pub fn parse_cargo_json(title: &str, bytes: &[u8]) -> Option<LocationDoc> {
    let mut saw_cargo = false;
    let mut items = Vec::new();
    for raw in bytes.split(|&b| b == b'\n') {
        let trimmed = trim_ascii_bytes(raw);
        if !trimmed.starts_with(b"{") {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(trimmed) else {
            continue;
        };
        let Some(reason) = v.get("reason").and_then(Value::as_str) else {
            continue;
        };
        if !is_cargo_reason(reason) {
            continue;
        }
        saw_cargo = true;
        if reason == "compiler-message"
            && items.len() < MAX_LOCATION_ITEMS
            && let Some(msg) = v.get("message")
            && let Some(item) = parse_cargo_message_item(msg)
        {
            items.push(item);
        }
    }
    if !saw_cargo {
        return None;
    }
    items.sort_by_key(|it| it.severity);
    Some(LocationDoc::new(title, "cargo-json", items))
}

/// Fast opening-chunk sniffer for `collet.loc.v1` JSONL streams.
#[must_use]
pub fn sniff_collet_loc(chunk: &[u8]) -> bool {
    for raw in chunk.split(|&b| b == b'\n').take(64) {
        let trimmed = trim_ascii_bytes(raw);
        if !trimmed.starts_with(b"{") {
            continue;
        }
        if let Ok(rec) = serde_json::from_slice::<ColletLocV1>(trimmed)
            && rec.schema == COLLET_LOC_SCHEMA_V1
            && !rec.path.is_empty()
        {
            return true;
        }
    }
    false
}

/// Parse `collet.loc.v1` JSONL records directly into a [`LocationDoc`].
#[must_use]
pub fn parse_collet_loc_jsonl(title: &str, bytes: &[u8]) -> Option<LocationDoc> {
    let mut items = Vec::new();
    for raw in bytes.split(|&b| b == b'\n') {
        let trimmed = trim_ascii_bytes(raw);
        if !trimmed.starts_with(b"{") || items.len() >= MAX_LOCATION_ITEMS {
            continue;
        }
        if let Ok(mut rec) = serde_json::from_slice::<ColletLocV1>(trimmed)
            && rec.schema == COLLET_LOC_SCHEMA_V1
            && !rec.path.is_empty()
        {
            rec.line = rec.line.max(1);
            rec.col = rec.col.max(1);
            items.push(rec);
        }
    }
    (!items.is_empty()).then(|| LocationDoc::new(title, COLLET_LOC_SCHEMA_V1, items))
}

fn trim_ascii_bytes(mut s: &[u8]) -> &[u8] {
    while let Some((&first, rest)) = s.split_first() {
        if first.is_ascii_whitespace() {
            s = rest;
        } else {
            break;
        }
    }
    while let Some((&last, rest)) = s.split_last() {
        if last.is_ascii_whitespace() {
            s = rest;
        } else {
            break;
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch_ansi::{StreamKind, sniff_stream_kind};

    #[test]
    fn parses_rg_json_with_submatch_col_and_base64() {
        let fixture = concat!(
            r#"{"type":"begin","data":{"path":{"text":"src/main.rs"}}}"#,
            "\n",
            r#"{"type":"match","data":{"path":{"text":"src/main.rs"},"lines":{"text":"    fn main() {\n"},"line_number":12,"absolute_offset":100,"submatches":[{"match":{"text":"main"},"start":7,"end":11}]}}"#,
            "\n",
            r#"{"type":"match","data":{"path":{"bytes":"c3JjL2xpYi5ycw=="},"lines":{"bytes":"cHViIGZuIGZvbygpCg=="},"line_number":3,"absolute_offset":10,"submatches":[]}}"#,
            "\n",
            r#"{"type":"summary","data":{"elapsed_total":{"secs":0}}}"#,
            "\n",
        );
        assert_eq!(sniff_stream_kind(fixture.as_bytes()), StreamKind::RgJson);
        let doc = parse_rg_json("rg", fixture.as_bytes()).expect("rg json");
        assert_eq!(doc.source_kind, "rg-json");
        assert_eq!(doc.len(), 2);
        assert_eq!(doc.items[0].path, "src/main.rs");
        assert_eq!(doc.items[0].line, 12);
        assert_eq!(doc.items[0].col, 8);
        assert_eq!(doc.items[0].severity, LocSeverity::Match);
        assert_eq!(doc.items[0].text, "    fn main() {");
        assert_eq!(doc.items[1].path, "src/lib.rs");
        assert_eq!(doc.items[1].line, 3);
        assert_eq!(doc.items[1].col, 1);
        assert_eq!(doc.items[1].text, "pub fn foo()");
    }

    #[test]
    fn parses_cargo_json_and_sorts_errors_before_warnings() {
        let fixture = concat!(
            r#"{"reason":"compiler-message","message":{"message":"unused variable: `x`","code":{"code":"unused_variables"},"level":"warning","spans":[{"file_name":"src/a.rs","line_start":4,"column_start":9,"is_primary":true}]}}"#,
            "\n",
            r#"{"reason":"compiler-message","message":{"message":"mismatched types","code":{"code":"E0308"},"level":"error","spans":[{"file_name":"src/b.rs","line_start":18,"column_start":5,"is_primary":true}]}}"#,
            "\n",
            r#"{"reason":"build-finished","success":false}"#,
            "\n",
        );
        assert_eq!(sniff_stream_kind(fixture.as_bytes()), StreamKind::CargoJson);
        let doc = parse_cargo_json("cargo", fixture.as_bytes()).expect("cargo json");
        assert_eq!(doc.source_kind, "cargo-json");
        assert_eq!(doc.len(), 2);
        assert_eq!(doc.items[0].severity, LocSeverity::Error);
        assert_eq!(doc.items[0].path, "src/b.rs");
        assert_eq!(doc.items[0].line, 18);
        assert_eq!(doc.items[0].col, 5);
        assert_eq!(doc.items[0].code.as_deref(), Some("E0308"));
        assert_eq!(doc.items[1].severity, LocSeverity::Warning);
        assert_eq!(doc.items[1].path, "src/a.rs");
    }

    #[test]
    fn parses_collet_loc_v1_jsonl() {
        let fixture = concat!(
            r#"{"schema":"collet.loc.v1","path":"lean/Collet/Lens.lean","line":12,"col":4,"severity":"error","code":"LEAN","text":"unknown identifier"}"#,
            "\n",
        );
        assert_eq!(sniff_stream_kind(fixture.as_bytes()), StreamKind::ColletLoc);
        let doc = parse_collet_loc_jsonl("reel locs", fixture.as_bytes()).expect("collet loc");
        assert_eq!(doc.len(), 1);
        assert_eq!(doc.items[0].path, "lean/Collet/Lens.lean");
        assert_eq!(doc.items[0].line, 12);
        assert_eq!(doc.items[0].col, 4);
        assert_eq!(doc.items[0].severity, LocSeverity::Error);
    }

    #[test]
    fn generic_loc_extracts_lean_rust_python_and_rejects_urls_and_timestamps() {
        let fixture = concat!(
            "error: lean/Collet/Lens.lean:12:4: unknown identifier 'foo'\n",
            "https://example.com:8080/api:12:34\n",
            "http://127.0.0.1:3000/status\n",
            "file:///tmp/test.txt:10:1\n",
            "12:34:56: server started\n",
            "2026-12-31T12:34:56: log event\n",
            "error[E0308]: mismatched types\n",
            "  --> src/lib.rs:42:9\n",
            "  File \"scripts/check.py\", line 77, in main\n",
            "\x1b[31msrc/app.c:9:2: warning: unused\x1b[0m\n",
        );
        let doc = parse_generic_loc_lines("loc", fixture.as_bytes());
        assert_eq!(doc.len(), 4, "got items: {:?}", doc.items);

        assert_eq!(doc.items[0].path, "lean/Collet/Lens.lean");
        assert_eq!(doc.items[0].line, 12);
        assert_eq!(doc.items[0].col, 4);
        assert_eq!(doc.items[0].severity, LocSeverity::Error);
        assert_eq!(doc.items[0].text, "unknown identifier 'foo'");

        assert_eq!(doc.items[1].path, "src/lib.rs");
        assert_eq!(doc.items[1].line, 42);
        assert_eq!(doc.items[1].col, 9);
        assert_eq!(doc.items[1].code.as_deref(), Some("E0308"));
        assert_eq!(doc.items[1].text, "mismatched types");

        assert_eq!(doc.items[2].path, "scripts/check.py");
        assert_eq!(doc.items[2].line, 77);
        assert_eq!(doc.items[2].col, 1);

        assert_eq!(doc.items[3].path, "src/app.c");
        assert_eq!(doc.items[3].line, 9);
        assert_eq!(doc.items[3].col, 2);
        assert_eq!(doc.items[3].severity, LocSeverity::Warning);
    }

    #[test]
    fn sniff_priority_matches_law_l_iii() {
        let rg = br#"{"type":"begin","data":{"path":{"text":"a.rs"}}}"#;
        assert_eq!(sniff_stream_kind(rg), StreamKind::RgJson);

        let cargo = br#"{"reason":"compiler-artifact","package_id":"collet"}"#;
        assert_eq!(sniff_stream_kind(cargo), StreamKind::CargoJson);

        let loc = br#"{"schema":"collet.loc.v1","path":"a.rs","line":1,"col":1}"#;
        assert_eq!(sniff_stream_kind(loc), StreamKind::ColletLoc);

        let plain_json = br#"{"hello":"world"}"#;
        assert_eq!(sniff_stream_kind(plain_json), StreamKind::JsonStream);

        let binary_rg = b"\x00{\"type\":\"begin\",\"data\":{\"path\":{\"text\":\"a.rs\"}}}";
        assert_eq!(sniff_stream_kind(binary_rg), StreamKind::BinaryHex);
    }
}
