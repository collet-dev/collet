//! Pure JSON / JSONL Tree-Fold & Auto-Table Presenter (`DocumentKind::JsonStream`,
//! RFC-0005 §4, Issue #27).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero indexing.
//! Preorder fold visibility mirrors `Collet.Diff.json_fold_preserves_preorder`.

use core::fmt::Write as _;

use collet_term::sanitize;
use serde_json::Value;

pub use crate::json_table::apportion_json_table;
use crate::json_table::build_auto_table;
pub(crate) use crate::json_table::paint_json_row;

/// Maximum JSON tree nodes materialized for huge streams to protect memory budget.
const MAX_JSON_NODES: usize = 65_536;

/// Interactive projection mode for [`JsonStreamDoc`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum JsonViewMode {
    #[default]
    Tree,
    Table,
}

/// Semantic kind of a node in the flattened JSON tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonNodeKind {
    Object,
    Array,
    String,
    Number,
    Bool,
    Null,
}

/// Single node in the preorder-indexed JSON tree (`7` fields <= 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonTreeNode {
    pub id: usize,
    pub depth: u16,
    pub key: Option<String>,
    pub summary: String,
    pub kind: JsonNodeKind,
    pub children: Vec<usize>,
    pub collapsed: bool,
}

/// Auto-projected columnar table for arrays of objects, JSONL streams, and `hyperfine --export-json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonTable {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub is_hyperfine: bool,
}

/// Parsed JSON / JSONL document supporting `z` tree folding and `t` Auto-Table toggle (`6` fields).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonStreamDoc {
    pub title: String,
    pub nodes: Vec<JsonTreeNode>,
    pub roots: Vec<usize>,
    pub visible_tree_nodes: Vec<usize>,
    pub view_mode: JsonViewMode,
    pub table: Option<JsonTable>,
}

/// Sniff whether `bytes` starts with a valid JSON object/array or JSONL stream.
#[must_use]
pub fn sniff_json_stream(bytes: &[u8]) -> bool {
    let Ok(text) = core::str::from_utf8(bytes) else {
        return false;
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let first = trimmed.as_bytes().first().copied().unwrap_or(0);
    if first != b'{' && first != b'[' {
        return false;
    }
    if serde_json::from_str::<Value>(trimmed).is_ok() {
        return true;
    }
    let mut valid_lines = 0usize;
    for line in trimmed.lines().take(16) {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        if serde_json::from_str::<Value>(l).is_ok() {
            valid_lines = valid_lines.saturating_add(1);
        } else {
            return false;
        }
    }
    valid_lines > 0
}

fn parse_values(bytes: &[u8]) -> Vec<Value> {
    let text = String::from_utf8_lossy(bytes);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        return vec![val];
    }
    let mut out = Vec::new();
    for line in trimmed.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<Value>(l) {
            out.push(val);
        }
    }
    out
}

impl JsonStreamDoc {
    /// Parse a JSON document or JSONL stream into a foldable tree + optional Auto-Table.
    #[must_use]
    pub fn parse(title: impl Into<String>, bytes: &[u8]) -> Option<Self> {
        let values = parse_values(bytes);
        if values.is_empty() {
            return None;
        }
        let table = build_auto_table(&values);
        let mut nodes = Vec::new();
        let mut roots = Vec::new();
        let multi = values.len() > 1;
        for (idx, val) in values.iter().enumerate() {
            if nodes.len() >= MAX_JSON_NODES {
                break;
            }
            let key = if multi {
                Some(format!("[{idx}]"))
            } else {
                None
            };
            let root_id = build_tree_node(val, key, 0, multi, &mut nodes);
            roots.push(root_id);
        }
        let mut doc = Self {
            title: title.into(),
            nodes,
            roots,
            visible_tree_nodes: Vec::new(),
            view_mode: if table.as_ref().is_some_and(|t| t.is_hyperfine) {
                JsonViewMode::Table
            } else {
                JsonViewMode::Tree
            },
            table,
        };
        doc.rebuild_visible_tree();
        Some(doc)
    }

    /// Recompute visible preorder node indices honoring `collapsed` flags.
    pub fn rebuild_visible_tree(&mut self) {
        let mut vis = Vec::new();
        for &root in &self.roots {
            collect_visible(&self.nodes, root, &mut vis);
        }
        self.visible_tree_nodes = vis;
    }

    /// Total visible rows in the active [`JsonViewMode`].
    #[must_use]
    pub fn visible_row_count(&self) -> usize {
        match self.view_mode {
            JsonViewMode::Tree => self.visible_tree_nodes.len(),
            JsonViewMode::Table => self
                .table
                .as_ref()
                .map_or(self.visible_tree_nodes.len(), |t| {
                    t.rows.len().saturating_add(2)
                }),
        }
    }

    /// Toggle collapse/expand at `visible_row` in Tree mode; returns `true` if changed.
    pub fn toggle_fold_at_row(&mut self, visible_row: usize) -> bool {
        if self.view_mode != JsonViewMode::Tree {
            return false;
        }
        let Some(&node_id) = self.visible_tree_nodes.get(visible_row) else {
            return false;
        };
        let Some(node) = self.nodes.get_mut(node_id) else {
            return false;
        };
        if node.children.is_empty() {
            return false;
        }
        node.collapsed = !node.collapsed;
        self.rebuild_visible_tree();
        true
    }

    /// Toggle between Tree view and Auto-Table view (if a table projection exists).
    pub fn toggle_view_mode(&mut self) -> bool {
        if self.table.is_none() {
            return false;
        }
        self.view_mode = match self.view_mode {
            JsonViewMode::Tree => JsonViewMode::Table,
            JsonViewMode::Table => JsonViewMode::Tree,
        };
        true
    }

    /// Format a plain single-line string for `visible_row` (for search & OSC 52 yank).
    #[must_use]
    pub fn format_visible_row_plain(&self, visible_row: usize) -> String {
        match self.view_mode {
            JsonViewMode::Tree => {
                let Some(&nid) = self.visible_tree_nodes.get(visible_row) else {
                    return String::new();
                };
                let Some(node) = self.nodes.get(nid) else {
                    return String::new();
                };
                let indent = "  ".repeat(usize::from(node.depth));
                let glyph = if node.children.is_empty() {
                    "· "
                } else if node.collapsed {
                    "▸ "
                } else {
                    "▾ "
                };
                match node.key.as_deref() {
                    Some(k) => format!("{indent}{glyph}{k}: {}", node.summary),
                    None => format!("{indent}{glyph}{}", node.summary),
                }
            }
            JsonViewMode::Table => {
                let Some(ref tbl) = self.table else {
                    return String::new();
                };
                if visible_row == 0 {
                    tbl.headers.join(" │ ")
                } else if visible_row == 1 {
                    "─".repeat(40)
                } else {
                    tbl.rows
                        .get(visible_row.saturating_sub(2))
                        .map_or_else(String::new, |r| r.join(" │ "))
                }
            }
        }
    }

    /// Smart-case search across visible rows in the active mode.
    #[must_use]
    pub fn search(&self, query: &str) -> Vec<u32> {
        if query.is_empty() {
            return Vec::new();
        }
        let case_sensitive = query.bytes().any(|b| b.is_ascii_uppercase());
        let needle = if case_sensitive {
            query.to_string()
        } else {
            query.to_ascii_lowercase()
        };
        let count = self.visible_row_count();
        let mut hits = Vec::new();
        for row in 0..count {
            let text = self.format_visible_row_plain(row);
            let matched = if case_sensitive {
                text.contains(&needle)
            } else {
                text.to_ascii_lowercase().contains(&needle)
            };
            if matched {
                hits.push(u32::try_from(row).unwrap_or(u32::MAX));
            }
        }
        hits
    }
}

fn collect_visible(nodes: &[JsonTreeNode], id: usize, out: &mut Vec<usize>) {
    let Some(node) = nodes.get(id) else {
        return;
    };
    out.push(id);
    if !node.collapsed {
        for &child in &node.children {
            collect_visible(nodes, child, out);
        }
    }
}

fn preview_scalar(val: &Value) -> String {
    match val {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => format!("\"{}\"", sanitize(s)),
        Value::Array(a) => format!("[{} items]", a.len()),
        Value::Object(m) => {
            let mut preview = String::from("{");
            for (idx, (k, v)) in m.iter().take(3).enumerate() {
                if idx > 0 {
                    preview.push_str(", ");
                }
                let short_v = match v {
                    Value::Object(sub) => format!("{{{} keys}}", sub.len()),
                    Value::Array(sub) => format!("[{}]", sub.len()),
                    other => preview_scalar(other),
                };
                let _ = write!(preview, "{}: {short_v}", sanitize(k));
            }
            if m.len() > 3 {
                let _ = write!(preview, ", … ({} keys)", m.len());
            }
            preview.push('}');
            preview
        }
    }
}

fn build_tree_node(
    val: &Value,
    key: Option<String>,
    depth: u16,
    collapse_by_default: bool,
    nodes: &mut Vec<JsonTreeNode>,
) -> usize {
    let id = nodes.len();
    let kind = match val {
        Value::Object(_) => JsonNodeKind::Object,
        Value::Array(_) => JsonNodeKind::Array,
        Value::String(_) => JsonNodeKind::String,
        Value::Number(_) => JsonNodeKind::Number,
        Value::Bool(_) => JsonNodeKind::Bool,
        Value::Null => JsonNodeKind::Null,
    };
    let summary = preview_scalar(val);
    let collapsed = collapse_by_default && matches!(val, Value::Object(_) | Value::Array(_));
    nodes.push(JsonTreeNode {
        id,
        depth,
        key,
        summary,
        kind,
        children: Vec::new(),
        collapsed,
    });
    let mut children = Vec::new();
    match val {
        Value::Object(map) => {
            for (k, v) in map {
                if nodes.len() >= MAX_JSON_NODES {
                    break;
                }
                let cid = build_tree_node(
                    v,
                    Some(sanitize(k)),
                    depth.saturating_add(1),
                    depth >= 1,
                    nodes,
                );
                children.push(cid);
            }
        }
        Value::Array(arr) => {
            for (idx, v) in arr.iter().enumerate() {
                if nodes.len() >= MAX_JSON_NODES {
                    break;
                }
                let cid = build_tree_node(
                    v,
                    Some(format!("[{idx}]")),
                    depth.saturating_add(1),
                    depth >= 1,
                    nodes,
                );
                children.push(cid);
            }
        }
        _ => {}
    }
    if let Some(slot) = nodes.get_mut(id) {
        slot.children = children;
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jsonl_folds_preorder_and_formats_hyperfine_table() {
        let jsonl = b"{\"kind\":\"gauge.snapshot.v1\",\"pid\":10}\n{\"kind\":\"gauge.snapshot.v1\",\"pid\":20}\n";
        assert!(sniff_json_stream(jsonl));
        let mut doc = JsonStreamDoc::parse("gauge", jsonl).expect("parse jsonl");
        assert_eq!(doc.visible_tree_nodes.len(), 2);
        assert!(doc.toggle_fold_at_row(0));
        assert!(doc.visible_tree_nodes.len() > 2);
        assert!(doc.toggle_view_mode());
        assert_eq!(doc.view_mode, JsonViewMode::Table);

        let hf = br#"{"results":[{"command":"seam","mean":0.004,"stddev":0.0005,"min":0.003,"max":0.005},{"command":"delta","mean":0.012,"stddev":0.001,"min":0.010,"max":0.014}]}"#;
        let hf_doc = JsonStreamDoc::parse("bench.json", hf).expect("parse hyperfine");
        assert_eq!(hf_doc.view_mode, JsonViewMode::Table);
        let tbl = hf_doc.table.as_ref().expect("hyperfine table");
        assert!(tbl.is_hyperfine);
        assert!(tbl.rows[0][1].contains("±"));
        assert_eq!(tbl.rows[0][4], "1.00x");
        assert_eq!(tbl.rows[1][4], "3.00x");
    }
}
