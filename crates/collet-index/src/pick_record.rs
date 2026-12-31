//! Pure record-preserving input parsing, column alignment, and byte-exact
//! selection/projection for `stride pick` (RFC-0010 §5, Laws `L-IVa` & `L-IVb`, Issue #44).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use collet_term::{display_width, sanitize};
use serde_json::Value;

const MAX_ALIGN_COL_WIDTH: usize = 40;

/// Record parsing and emission mode for `stride pick`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum PickInputMode {
    #[default]
    Lines,
    Jsonl {
        show_fields: Vec<String>,
    },
    Delimited {
        delimiter: String,
        show_cols: Vec<usize>,
        emit_cols: Option<Vec<usize>>,
    },
}

/// One parsed candidate retaining its byte-exact original input record (`L-IVa`/`L-IVb`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickRecord {
    pub index: usize,
    pub raw: String,
    pub display: String,
}

/// Split raw stdin bytes into records using either `\0` (`read0`) or `\n` (stripping `\r`).
#[must_use]
pub fn split_input_records(bytes: &[u8], read0: bool, max_records: usize) -> Vec<String> {
    let mut out = Vec::new();
    let delim = if read0 { b'\0' } else { b'\n' };
    for piece in bytes.split(|&b| b == delim) {
        if out.len() >= max_records {
            break;
        }
        let cleaned = if read0 {
            piece
        } else {
            piece.strip_suffix(b"\r").unwrap_or(piece)
        };
        if cleaned.is_empty() {
            continue;
        }
        out.push(String::from_utf8_lossy(cleaned).into_owned());
    }
    out
}

/// Parse a comma-separated list of field names for `--jsonl --show`.
#[must_use]
pub fn parse_show_fields(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Parse a comma-separated list of 1-based positive column indices (e.g. `"1,2,3"`).
pub fn parse_col_list(raw: &str) -> Result<Vec<usize>, String> {
    let mut cols = Vec::new();
    for tok in raw.split(',') {
        let trimmed = tok.trim();
        if trimmed.is_empty() {
            continue;
        }
        let n = trimmed
            .parse::<usize>()
            .map_err(|_| format!("invalid column index '{trimmed}' (expected integer >= 1)"))?;
        if n == 0 {
            return Err("column indices are 1-based (got 0)".to_string());
        }
        cols.push(n);
    }
    if cols.is_empty() {
        return Err("expected at least one 1-based column index".to_string());
    }
    Ok(cols)
}

/// Parse `--emit <COLS>` (`"all"` -> `None` for whole-line emission, else 1-based column indices).
pub fn parse_emit_cols(raw: &str) -> Result<Option<Vec<usize>>, String> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("all") {
        return Ok(None);
    }
    parse_col_list(trimmed).map(Some)
}

/// Resolve a top-level field or dot-separated path (e.g. `"local_port"` or `"data.pid"`).
///
/// For single-segment names absent at top level, checks `data.<field>` so Collet JSONL
/// envelopes work seamlessly alongside flat records.
#[must_use]
pub fn resolve_json_field<'a>(val: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = val;
    for seg in path.split('.') {
        cur = cur.get(seg)?;
    }
    Some(cur)
}

fn lookup_json_display_field<'a>(val: &'a Value, path: &str) -> Option<&'a Value> {
    if let Some(found) = resolve_json_field(val, path) {
        return Some(found);
    }
    if !path.contains('.') {
        return val.get("data").and_then(|d| d.get(path));
    }
    None
}

fn format_json_cell(val: Option<&Value>) -> String {
    match val {
        None | Some(Value::Null) => "-".to_string(),
        Some(Value::String(s)) => sanitize(s),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(other) => sanitize(&other.to_string()),
    }
}

fn pad_cell(cell: &str, target_width: usize) -> String {
    let w = display_width(cell);
    if w >= target_width {
        return cell.to_string();
    }
    let mut s = String::with_capacity(cell.len().saturating_add(target_width.saturating_sub(w)));
    s.push_str(cell);
    for _ in 0..target_width.saturating_sub(w) {
        s.push(' ');
    }
    s
}

fn compute_col_widths(rows: &[Option<Vec<String>>], col_count: usize) -> Vec<usize> {
    let mut widths = vec![0usize; col_count];
    for row in rows.iter().flatten() {
        for (i, cell) in row.iter().enumerate() {
            if let Some(slot) = widths.get_mut(i) {
                let w = display_width(cell).min(MAX_ALIGN_COL_WIDTH);
                if w > *slot {
                    *slot = w;
                }
            }
        }
    }
    widths
}

fn format_aligned_row(cells: &[String], widths: &[usize]) -> String {
    let last_idx = cells.len().saturating_sub(1);
    let mut out = String::new();
    for (i, cell) in cells.iter().enumerate() {
        if i > 0 {
            out.push_str("  ");
        }
        if i < last_idx {
            let w = widths.get(i).copied().unwrap_or(0);
            out.push_str(&pad_cell(cell, w));
        } else {
            out.push_str(cell);
        }
    }
    out
}

fn build_jsonl_records(raw_records: Vec<String>, show_fields: &[String]) -> Vec<PickRecord> {
    if show_fields.is_empty() {
        return build_plain_records(raw_records);
    }
    let mut parsed_rows: Vec<Option<Vec<String>>> = Vec::with_capacity(raw_records.len());
    for raw in &raw_records {
        let cells = serde_json::from_str::<Value>(raw)
            .ok()
            .filter(Value::is_object)
            .map(|val| {
                show_fields
                    .iter()
                    .map(|f| format_json_cell(lookup_json_display_field(&val, f)))
                    .collect::<Vec<_>>()
            });
        parsed_rows.push(cells);
    }
    let widths = compute_col_widths(&parsed_rows, show_fields.len());
    raw_records
        .into_iter()
        .zip(parsed_rows)
        .enumerate()
        .map(|(index, (raw, cells_opt))| {
            let display = match cells_opt {
                Some(cells) => format_aligned_row(&cells, &widths),
                None => raw.clone(),
            };
            PickRecord {
                index,
                raw,
                display,
            }
        })
        .collect()
}

fn extract_delim_display_cells(raw: &str, delim: &str, show_cols: &[usize]) -> Vec<String> {
    let fields: Vec<&str> = if delim.is_empty() {
        vec![raw]
    } else {
        raw.split(delim).collect()
    };
    if show_cols.is_empty() {
        return fields.into_iter().map(sanitize).collect();
    }
    show_cols
        .iter()
        .map(|&col| {
            col.checked_sub(1)
                .and_then(|i| fields.get(i).copied())
                .map_or_else(String::new, sanitize)
        })
        .collect()
}

fn build_delimited_records(
    raw_records: Vec<String>,
    delimiter: &str,
    show_cols: &[usize],
) -> Vec<PickRecord> {
    let mut rows: Vec<Option<Vec<String>>> = Vec::with_capacity(raw_records.len());
    let mut max_cols = show_cols.len();
    for raw in &raw_records {
        let cells = extract_delim_display_cells(raw, delimiter, show_cols);
        if cells.len() > max_cols {
            max_cols = cells.len();
        }
        rows.push(Some(cells));
    }
    let widths = compute_col_widths(&rows, max_cols);
    raw_records
        .into_iter()
        .zip(rows)
        .enumerate()
        .map(|(index, (raw, cells_opt))| {
            let display = match cells_opt {
                Some(cells) => format_aligned_row(&cells, &widths),
                None => raw.clone(),
            };
            PickRecord {
                index,
                raw,
                display,
            }
        })
        .collect()
}

fn build_plain_records(raw_records: Vec<String>) -> Vec<PickRecord> {
    raw_records
        .into_iter()
        .enumerate()
        .map(|(index, raw)| {
            let display = raw.clone();
            PickRecord {
                index,
                raw,
                display,
            }
        })
        .collect()
}

/// Build aligned display records while retaining each original raw line byte-for-byte.
#[must_use]
pub fn build_pick_records(raw_records: Vec<String>, mode: &PickInputMode) -> Vec<PickRecord> {
    match mode {
        PickInputMode::Lines => build_plain_records(raw_records),
        PickInputMode::Jsonl { show_fields } => build_jsonl_records(raw_records, show_fields),
        PickInputMode::Delimited {
            delimiter,
            show_cols,
            ..
        } => build_delimited_records(raw_records, delimiter, show_cols),
    }
}

/// Whole-record selection (`L-IVa`): returns a byte-exact, order-preserving subsequence
/// of `inputs` selected by `chosen_indices`.
///
/// Mirrors `Collet.Lens.selectRecords` and is differentially verified against `collet-calc`.
#[must_use]
pub fn select_records(inputs: &[String], chosen_indices: &[usize]) -> Vec<String> {
    let mut out = Vec::new();
    for (idx, rec) in inputs.iter().enumerate() {
        if chosen_indices.contains(&idx) {
            out.push(rec.clone());
        }
    }
    out
}

/// Project valid 1-based column indices from `fields` (total on `0` and out-of-bounds).
///
/// Mirrors `Collet.Lens.projectCols`.
#[must_use]
pub fn project_cols<'a>(fields: &[&'a str], emit_cols: &[usize]) -> Vec<&'a str> {
    let mut out = Vec::new();
    for &c in emit_cols {
        if let Some(idx) = c.checked_sub(1)
            && let Some(&f) = fields.get(idx)
        {
            out.push(f);
        }
    }
    out
}

/// Split `rec` by `delim` and join valid 1-based `emit_cols` by `delim`.
///
/// Mirrors `Collet.Lens.projectRecord`.
#[must_use]
pub fn project_record(delim: &str, emit_cols: &[usize], rec: &str) -> String {
    let fields: Vec<&str> = if delim.is_empty() {
        vec![rec]
    } else {
        rec.split(delim).collect()
    };
    project_cols(&fields, emit_cols).join(delim)
}

/// Delimited field-projection selection (`L-IVb`): selects chosen records in input order
/// and projects each independently by `(delim, emit_cols)` with zero cross-record bleed.
///
/// Mirrors `Collet.Lens.selectProjected` and is differentially verified against `collet-calc`.
#[must_use]
pub fn select_projected(
    inputs: &[String],
    delim: &str,
    emit_cols: &[usize],
    chosen_indices: &[usize],
) -> Vec<String> {
    select_records(inputs, chosen_indices)
        .into_iter()
        .map(|rec| project_record(delim, emit_cols, &rec))
        .collect()
}

/// Emit a single record according to `mode` (raw line for `Lines`/`Jsonl`/whole-line `Delimited`,
/// or delimiter-projected columns for `Delimited { emit_cols: Some(..) }`).
#[must_use]
pub fn format_emitted_record(raw: &str, mode: &PickInputMode) -> String {
    match mode {
        PickInputMode::Delimited {
            delimiter,
            emit_cols: Some(cols),
            ..
        } => project_record(delimiter, cols, raw),
        PickInputMode::Lines
        | PickInputMode::Jsonl { .. }
        | PickInputMode::Delimited {
            emit_cols: None, ..
        } => raw.to_string(),
    }
}

/// Emit selected records in original input order per `L-IVa` / `L-IVb`.
#[must_use]
pub fn emit_selected_records(
    records: &[PickRecord],
    mode: &PickInputMode,
    chosen_indices: &[usize],
) -> Vec<String> {
    let raw_inputs: Vec<String> = records.iter().map(|r| r.raw.clone()).collect();
    match mode {
        PickInputMode::Delimited {
            delimiter,
            emit_cols: Some(cols),
            ..
        } => select_projected(&raw_inputs, delimiter, cols, chosen_indices),
        PickInputMode::Lines
        | PickInputMode::Jsonl { .. }
        | PickInputMode::Delimited {
            emit_cols: None, ..
        } => select_records(&raw_inputs, chosen_indices),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jsonl_mode_aligns_display_and_preserves_byte_exact_raw_record() {
        let raw1 = r#"{"local_port":8080,"comm":"node","grove":"web","pid":42,"start_ticks":999}"#;
        let raw2 =
            r#"{"local_port":5432,"comm":"postgres","grove":"db","pid":77,"start_ticks":111}"#;
        let raw3 = "not-json-fallback";
        let mode = PickInputMode::Jsonl {
            show_fields: parse_show_fields("local_port,comm,grove"),
        };
        let recs = build_pick_records(
            vec![raw1.to_string(), raw2.to_string(), raw3.to_string()],
            &mode,
        );
        assert_eq!(recs.len(), 3);
        assert_eq!(recs[0].display, "8080  node      web");
        assert_eq!(recs[1].display, "5432  postgres  db");
        assert_eq!(recs[2].display, "not-json-fallback");
        assert_eq!(recs[0].raw, raw1);

        // Selecting out-of-order indices [2, 0] emits in original input order [0, 2] (L-IVa).
        let emitted = emit_selected_records(&recs, &mode, &[2, 0, 99, 0]);
        assert_eq!(emitted, vec![raw1.to_string(), raw3.to_string()]);
    }

    #[test]
    fn jsonl_dot_path_and_envelope_fallback_resolve_cleanly() {
        let raw = r#"{"kind":"gauge.port.v1","data":{"pid":123,"local_port":3000}}"#;
        let mode = PickInputMode::Jsonl {
            show_fields: parse_show_fields("data.pid,local_port"),
        };
        let recs = build_pick_records(vec![raw.to_string()], &mode);
        assert_eq!(recs[0].display, "123  3000");
        assert_eq!(recs[0].raw, raw);
    }

    #[test]
    fn delimited_mode_projects_1based_columns_safely_and_handles_read0() {
        let input = b"abc123\t2 days ago\tAlice\tFix bug\0def456\t1 hour ago\tBob\tAdd feature\0";
        let raw = split_input_records(input, true, 100);
        assert_eq!(raw.len(), 2);

        let mode = PickInputMode::Delimited {
            delimiter: "\t".to_string(),
            show_cols: parse_col_list("1,3,4").expect("cols"),
            emit_cols: parse_emit_cols("1").expect("emit"),
        };
        let recs = build_pick_records(raw, &mode);
        assert_eq!(recs[0].display, "abc123  Alice  Fix bug");
        assert_eq!(recs[1].display, "def456  Bob    Add feature");

        let emitted = emit_selected_records(&recs, &mode, &[1, 0]);
        assert_eq!(emitted, vec!["abc123".to_string(), "def456".to_string()]);

        // Out-of-bounds and 0 column indices never panic (L-IVb).
        assert_eq!(project_record("\t", &[0, 99, 1], "abc123\trest"), "abc123");
    }
}
