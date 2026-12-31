//! Auto-Table projection (`hyperfine --export-json`, `duckdb -json`, JSONL streams)
//! and `AlignedColumns` column sizing for [`crate::json_doc::JsonStreamDoc`]
//! (RFC-0005 §4, RFC-0006 §3.2, Issue #34).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use collet_term::sanitize;
use collet_tui::{AlignedColumnSpec, AlignedColumns, ColumnAlign, ColumnSpec, apportion_table};
use serde_json::Value;

use crate::json_doc::JsonTable;

const MAX_TABLE_COLS: usize = 8;

fn try_build_hyperfine_table(values: &[Value]) -> Option<JsonTable> {
    if values.len() != 1 {
        return None;
    }
    let results = values.first()?.get("results")?.as_array()?;
    if results.is_empty() {
        return None;
    }
    let mut parsed = Vec::with_capacity(results.len());
    let mut min_mean = f64::INFINITY;
    let mut max_mean = 0.0_f64;
    let mut best_row: Option<usize> = None;
    for (idx, item) in results.iter().enumerate() {
        let cmd = item.get("command")?.as_str()?;
        let mean = item.get("mean")?.as_f64()?;
        let stddev = item.get("stddev").and_then(Value::as_f64).unwrap_or(0.0);
        let min_v = item.get("min").and_then(Value::as_f64).unwrap_or(mean);
        let max_v = item.get("max").and_then(Value::as_f64).unwrap_or(mean);
        if mean > 0.0 && mean < min_mean {
            min_mean = mean;
            best_row = Some(idx);
        }
        if mean > max_mean {
            max_mean = mean;
        }
        parsed.push((cmd, mean, stddev, min_v, max_v));
    }
    let headers = vec![
        "COMMAND".to_string(),
        "MEAN ± σ".to_string(),
        "MIN".to_string(),
        "MAX".to_string(),
        "SPEED".to_string(),
    ];
    let aligns = vec![
        ColumnAlign::Left,
        ColumnAlign::Right,
        ColumnAlign::Right,
        ColumnAlign::Right,
        ColumnAlign::Right,
    ];
    let mut rows = Vec::with_capacity(parsed.len());
    let mut rel_bps = Vec::with_capacity(parsed.len());
    for (cmd, mean, stddev, min_v, max_v) in parsed {
        let rel = if min_mean.is_finite() && min_mean > 0.0 {
            format!("{:.2}×", mean / min_mean)
        } else {
            "1.00×".to_string()
        };
        let ratio = if max_mean > 0.0 {
            ((mean / max_mean).clamp(0.0, 1.0) * 10_000.0).round() as u64
        } else {
            0
        };
        rel_bps.push(ratio.min(10_000));
        rows.push(vec![
            sanitize(cmd),
            format!("{} ± {}", format_secs(mean), format_secs(stddev)),
            format_secs(min_v),
            format_secs(max_v),
            rel,
        ]);
    }
    Some(JsonTable {
        headers,
        rows,
        aligns,
        rel_bps,
        best_row,
        bar_col_title: Some("RELATIVE".to_string()),
        is_hyperfine: true,
    })
}

fn format_secs(sec: f64) -> String {
    if sec < 0.001 {
        format!("{:.1} µs", sec * 1_000_000.0)
    } else if sec < 1.0 {
        format!("{:.2} ms", sec * 1_000.0)
    } else {
        format!("{sec:.3} s")
    }
}

fn detect_numeric_columns(
    headers: &[String],
    objects: &[&serde_json::Map<String, Value>],
) -> (Vec<ColumnAlign>, Vec<u64>, Option<String>) {
    let mut aligns = Vec::with_capacity(headers.len());
    let mut numeric_vals: Vec<Option<Vec<f64>>> = Vec::with_capacity(headers.len());
    for h in headers {
        let mut vals = Vec::with_capacity(objects.len());
        let mut all_num = true;
        let mut any_num = false;
        for obj in objects {
            match obj.get(h) {
                Some(Value::Number(n)) => {
                    any_num = true;
                    vals.push(n.as_f64().unwrap_or(0.0).max(0.0));
                }
                Some(Value::Null) | None => vals.push(0.0),
                _ => {
                    all_num = false;
                    break;
                }
            }
        }
        if all_num && any_num {
            aligns.push(ColumnAlign::Right);
            numeric_vals.push(Some(vals));
        } else {
            aligns.push(ColumnAlign::Left);
            numeric_vals.push(None);
        }
    }

    let chosen_col = pick_share_column(headers, &numeric_vals);
    if objects.len() >= 2
        && headers.len() <= 5
        && let Some(col_idx) = chosen_col
        && let Some(Some(vals)) = numeric_vals.get(col_idx)
    {
        let total: f64 = vals.iter().copied().sum();
        if total > 0.0 {
            let bps: Vec<u64> = vals
                .iter()
                .map(|&v| ((v / total).clamp(0.0, 1.0) * 10_000.0).round() as u64)
                .collect();
            return (aligns, bps, Some("SHARE".to_string()));
        }
    }
    (aligns, Vec::new(), None)
}

fn pick_share_column(headers: &[String], numeric_vals: &[Option<Vec<f64>>]) -> Option<usize> {
    let preferred = [
        "mb", "mib", "gib", "bytes", "rss", "size", "mem", "ms", "us", "total", "count",
    ];
    for (idx, (h, vals)) in headers.iter().zip(numeric_vals.iter()).enumerate() {
        if vals.is_none() {
            continue;
        }
        let lower = h.to_ascii_lowercase();
        if preferred.iter().any(|kw| lower.contains(kw)) {
            return Some(idx);
        }
    }
    numeric_vals.iter().rposition(Option::is_some)
}

pub(crate) fn build_auto_table(values: &[Value]) -> Option<JsonTable> {
    if let Some(hf) = try_build_hyperfine_table(values) {
        return Some(hf);
    }
    let objects: Vec<&serde_json::Map<String, Value>> = if values.len() > 1 {
        values.iter().filter_map(Value::as_object).collect()
    } else if let Some(arr) = values.first().and_then(Value::as_array) {
        arr.iter().filter_map(Value::as_object).collect()
    } else if let Some(obj) = values.first().and_then(Value::as_object) {
        vec![obj]
    } else {
        Vec::new()
    };
    if objects.is_empty() {
        return None;
    }
    let mut raw_keys = Vec::new();
    for obj in objects.iter().take(32) {
        for k in obj.keys() {
            let clean = sanitize(k);
            if !raw_keys.contains(&clean) && raw_keys.len() < MAX_TABLE_COLS {
                raw_keys.push(clean);
            }
        }
    }
    if raw_keys.is_empty() {
        return None;
    }
    let (aligns, rel_bps, bar_col_title) = detect_numeric_columns(&raw_keys, &objects);
    let rows = objects
        .iter()
        .map(|obj| {
            raw_keys
                .iter()
                .map(|h| {
                    obj.get(h)
                        .map_or_else(|| "—".to_string(), format_table_cell)
                })
                .collect()
        })
        .collect();
    let headers: Vec<String> = raw_keys
        .into_iter()
        .map(|k| k.replace('_', " ").to_ascii_uppercase())
        .collect();
    Some(JsonTable {
        headers,
        rows,
        aligns,
        rel_bps,
        best_row: None,
        bar_col_title,
        is_hyperfine: false,
    })
}

fn format_table_cell(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => sanitize(s),
        Value::Array(a) => format!("[{}]", a.len()),
        Value::Object(m) => format!("{{{} keys}}", m.len()),
    }
}

/// Compute column widths for `tbl` using `collet_tui::apportion_table`.
#[must_use]
pub fn apportion_json_table(tbl: &JsonTable, avail_cols: u16) -> Vec<u16> {
    let specs: Vec<ColumnSpec> = tbl
        .headers
        .iter()
        .enumerate()
        .map(|(col_i, hdr)| {
            let max_cell = tbl
                .rows
                .iter()
                .take(64)
                .filter_map(|r| r.get(col_i))
                .map(|s| collet_term::display_width(s))
                .max()
                .unwrap_or(4);
            let natural = collet_term::display_width(hdr).max(max_cell).clamp(4, 48);
            let min_w = u16::try_from(natural.min(12)).unwrap_or(4);
            let max_w = if col_i == 0 && tbl.is_hyperfine {
                0
            } else {
                u16::try_from(natural.saturating_add(2)).unwrap_or(48)
            };
            let weight = if col_i == 0 { 3 } else { 1 };
            ColumnSpec::flex(min_w, max_w, weight)
        })
        .collect();
    apportion_table(&specs, avail_cols, 2)
}

/// Build an [`AlignedColumns`] layout (`gutter = 2`) for `tbl`, including an optional
/// trailing `FractionalBar` relative/share column when viewport width permits.
#[must_use]
pub fn build_json_aligned_columns(
    tbl: &JsonTable,
    cols: u16,
    left_pad: u16,
) -> (AlignedColumns, bool) {
    let show_bar = tbl.bar_col_title.is_some()
        && tbl.rel_bps.len() == tbl.rows.len()
        && cols >= left_pad.saturating_add(64);
    let mut specs = Vec::with_capacity(tbl.headers.len().saturating_add(1));
    for (col_i, hdr) in tbl.headers.iter().enumerate() {
        let align = tbl.aligns.get(col_i).copied().unwrap_or(ColumnAlign::Left);
        let max_cell = tbl
            .rows
            .iter()
            .take(64)
            .filter_map(|r| r.get(col_i))
            .map(|s| collet_term::display_width(s))
            .max()
            .unwrap_or(4);
        let natural = collet_term::display_width(hdr).max(max_cell).clamp(3, 36);
        let min_w = u16::try_from(natural.min(10)).unwrap_or(3);
        let max_w = u16::try_from(natural).unwrap_or(36);
        let weight = if col_i == 0 { 3 } else { 1 };
        specs.push(AlignedColumnSpec::flex(min_w, max_w, weight, align));
    }
    if show_bar {
        let min_bar = if tbl.is_hyperfine { 14 } else { 12 };
        specs.push(AlignedColumnSpec::flex(min_bar, 32, 3, ColumnAlign::Left));
    }
    let aligned = AlignedColumns::new(&specs, cols, left_pad, 2);
    (aligned, show_bar)
}
