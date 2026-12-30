//! Auto-Table projection (including `hyperfine --export-json`) and `CellGrid`
//! rendering helpers for [`crate::json_doc::JsonStreamDoc`] (RFC-0005 §4, Issue #27).

use collet_term::{SgrStyle, sanitize};
use collet_tui::{CellGrid, ColumnSpec, apportion_table, cut};
use serde_json::Value;

use crate::json_doc::{JsonNodeKind, JsonStreamDoc, JsonTable, JsonViewMode};
use crate::render_panes::{PaintCtx, fill_span};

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
    for item in results {
        let cmd = item.get("command")?.as_str()?;
        let mean = item.get("mean")?.as_f64()?;
        let stddev = item.get("stddev").and_then(Value::as_f64).unwrap_or(0.0);
        let min_v = item.get("min").and_then(Value::as_f64).unwrap_or(mean);
        let max_v = item.get("max").and_then(Value::as_f64).unwrap_or(mean);
        if mean > 0.0 && mean < min_mean {
            min_mean = mean;
        }
        parsed.push((cmd, mean, stddev, min_v, max_v));
    }
    let headers = vec![
        "COMMAND".to_string(),
        "MEAN ± σ".to_string(),
        "MIN".to_string(),
        "MAX".to_string(),
        "RELATIVE".to_string(),
    ];
    let rows = parsed
        .into_iter()
        .map(|(cmd, mean, stddev, min_v, max_v)| {
            let rel = if min_mean.is_finite() && min_mean > 0.0 {
                format!("{:.2}x", mean / min_mean)
            } else {
                "1.00x".to_string()
            };
            vec![
                sanitize(cmd),
                format!("{} ± {}", format_secs(mean), format_secs(stddev)),
                format_secs(min_v),
                format_secs(max_v),
                rel,
            ]
        })
        .collect();
    Some(JsonTable {
        headers,
        rows,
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
    let mut headers = Vec::new();
    for obj in objects.iter().take(32) {
        for k in obj.keys() {
            let clean = sanitize(k);
            if !headers.contains(&clean) && headers.len() < MAX_TABLE_COLS {
                headers.push(clean);
            }
        }
    }
    if headers.is_empty() {
        return None;
    }
    let rows = objects
        .iter()
        .map(|obj| {
            headers
                .iter()
                .map(|h| {
                    obj.get(h)
                        .map_or_else(|| "—".to_string(), format_table_cell)
                })
                .collect()
        })
        .collect();
    Some(JsonTable {
        headers,
        rows,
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
            let natural = collet_term::display_width(hdr).max(max_cell).clamp(6, 48);
            let min_w = u16::try_from(natural.min(12)).unwrap_or(6);
            let max_w = if col_i == 0 && tbl.is_hyperfine {
                0
            } else {
                u16::try_from(natural.saturating_add(2)).unwrap_or(48)
            };
            let weight = if col_i == 0 { 3 } else { 1 };
            ColumnSpec::flex(min_w, max_w, weight)
        })
        .collect();
    apportion_table(&specs, avail_cols, 3)
}

/// Paint one visible row of a [`JsonStreamDoc`] into `grid`.
pub(crate) fn paint_json_row(
    grid: &mut CellGrid,
    row_y: u16,
    doc: &JsonStreamDoc,
    vis_row: u32,
    ctx: PaintCtx<'_>,
) {
    let bg = ctx.tokens.planes.ground;
    fill_span(
        grid,
        ctx.base_col,
        row_y,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    match doc.view_mode {
        JsonViewMode::Tree => paint_json_tree_row(grid, row_y, doc, vis_row as usize, ctx),
        JsonViewMode::Table => {
            if let Some(ref tbl) = doc.table {
                paint_json_table_row(grid, row_y, tbl, vis_row as usize, ctx);
            } else {
                paint_json_tree_row(grid, row_y, doc, vis_row as usize, ctx);
            }
        }
    }
}

fn paint_json_tree_row(
    grid: &mut CellGrid,
    row_y: u16,
    doc: &JsonStreamDoc,
    vis_row: usize,
    ctx: PaintCtx<'_>,
) {
    let Some(&nid) = doc.visible_tree_nodes.get(vis_row) else {
        return;
    };
    let Some(node) = doc.nodes.get(nid) else {
        return;
    };
    let bg = ctx.tokens.planes.ground;
    let limit = ctx.base_col.saturating_add(ctx.pane_cols);
    let indent_cols = node.depth.saturating_mul(2).min(ctx.pane_cols);
    let mut x = ctx.base_col.saturating_add(indent_cols);

    let glyph = if node.children.is_empty() {
        "· "
    } else if node.collapsed {
        "▸ "
    } else {
        "▾ "
    };
    let glyph_st = SgrStyle::fg(ctx.tokens.inks.muted).with_bg(bg);
    x = x.saturating_add(grid.put_str(x, row_y, limit.saturating_sub(x), glyph, glyph_st));

    if let Some(ref k) = node.key {
        let key_st = SgrStyle::fg(ctx.tokens.syntax.keyword)
            .with_bg(bg)
            .with_bold();
        let label = format!("{k}: ");
        x = x.saturating_add(grid.put_str(x, row_y, limit.saturating_sub(x), &label, key_st));
    }

    let val_fg = match node.kind {
        JsonNodeKind::String => ctx.tokens.syntax.string,
        JsonNodeKind::Number => ctx.tokens.syntax.constant,
        JsonNodeKind::Bool => ctx.tokens.accents.ok,
        JsonNodeKind::Null => ctx.tokens.inks.muted,
        JsonNodeKind::Object | JsonNodeKind::Array => ctx.tokens.inks.secondary,
    };
    let val_st = SgrStyle::fg(val_fg).with_bg(bg);
    grid.put_str(
        x,
        row_y,
        limit.saturating_sub(x),
        &cut::fit_back(usize::from(limit.saturating_sub(x)), &node.summary),
        val_st,
    );
}

fn paint_json_table_row(
    grid: &mut CellGrid,
    row_y: u16,
    tbl: &JsonTable,
    vis_row: usize,
    ctx: PaintCtx<'_>,
) {
    let widths = apportion_json_table(tbl, ctx.pane_cols.saturating_sub(2));
    let bg = if vis_row == 0 {
        ctx.tokens.planes.raised
    } else {
        ctx.tokens.planes.ground
    };
    fill_span(
        grid,
        ctx.base_col,
        row_y,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    let sep_st = SgrStyle::fg(ctx.tokens.inks.border).with_bg(bg);
    let mut x = ctx.base_col.saturating_add(1);
    let limit = ctx.base_col.saturating_add(ctx.pane_cols);

    if vis_row == 1 {
        let rule = "─".repeat(usize::from(ctx.pane_cols.saturating_sub(2)));
        grid.put_str(x, row_y, limit.saturating_sub(x), &rule, sep_st);
        return;
    }

    let (cells, style): (&[String], SgrStyle) = if vis_row == 0 {
        (
            &tbl.headers,
            SgrStyle::fg(ctx.tokens.accents.focus)
                .with_bg(bg)
                .with_bold(),
        )
    } else {
        let Some(row) = tbl.rows.get(vis_row.saturating_sub(2)) else {
            return;
        };
        (row, SgrStyle::fg(ctx.tokens.inks.ink).with_bg(bg))
    };

    for (col_i, (&w, cell)) in widths.iter().zip(cells.iter()).enumerate() {
        if col_i > 0 && x < limit {
            grid.put_str(x, row_y, limit.saturating_sub(x), " │ ", sep_st);
            x = x.saturating_add(3);
        }
        if x >= limit {
            break;
        }
        let fit = cut::fit_back(usize::from(w), cell);
        grid.put_str(x, row_y, w.min(limit.saturating_sub(x)), &fit, style);
        x = x.saturating_add(w);
    }
}
