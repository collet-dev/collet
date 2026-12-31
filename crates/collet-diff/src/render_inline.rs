//! Direct non-AltScreen inline renderer (`seam --paging=never` / `--inline`, RFC-0005 §4,
//! RFC-0006 §3.2, Issue #27, Issue #34).
//!
//! Renders any [`DocumentKind`] directly to a `String` for `stdout` with `SGR 39/49` ground
//! inheritance and zero `/dev/tty` open (`effects = []`, `#![forbid(unsafe_code)]`).

use core::fmt::Write as _;

use collet_term::{ColorTier, SemanticTokens, SgrStyle, TermColor, sanitize};
use collet_tui::{CellGrid, ViewportGeom};

use crate::hex::{
    HEX_BYTES_PER_ROW, HexDisplayRow, HexDocument, ascii_preview_char, hex_byte_style,
    hex_row_offset,
};
use crate::hex_render::format_usize_commas;
use crate::json_doc::JsonStreamDoc;
use crate::model::{DiffLine, FileDiff, FilePayload, LineOrigin};
use crate::render::SeamFrameMeta;
use crate::render_inline_table::{
    paint_inline_table_section, push_styled, render_json_table_inline,
};
use crate::render_locations::render_locations_inline;
use crate::render_styled::render_styled_line_inline;
use crate::syntax::{LineLexState, highlight_line};
use crate::syntax_contrast::role_style;
use crate::syntax_tables::LangId;
use crate::virtual_index::{DocumentKind, PlainDocument, PlainStyleMode};

/// Render any [`DocumentKind`] inline for `stdout` with `SGR 39/49` terminal ground inheritance.
#[must_use]
pub fn render_inline(
    doc: &DocumentKind,
    cols: u16,
    tokens: &SemanticTokens,
    tier: ColorTier,
) -> String {
    let width = cols.max(40);
    match doc {
        DocumentKind::Diff(d) => render_diff_inline(&d.files, &d.langs, width, tokens, tier),
        DocumentKind::PlainText(p) => render_plain_inline(p, tokens, tier),
        DocumentKind::Hex(h) => render_hex_inline(h, tokens, tier),
        DocumentKind::JsonStream(j) => render_json_inline(j, width, tokens, tier),
        DocumentKind::Locations(l) => render_locations_inline(l, width, tokens, tier),
    }
}

/// Render an inline [`JsonStreamDoc`] table into a `CellGrid` with [`SeamFrameMeta`]
/// (for `.plate` golden snapshots & `FrameAuditor` verification).
#[must_use]
pub fn render_inline_grid(
    doc: &DocumentKind,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
) -> (CellGrid, SeamFrameMeta) {
    let cols = geom.cols.max(1);
    let rows = geom.rows.max(1);
    let mut grid = CellGrid::new(cols, rows);
    grid.clear(SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.ground));
    let mut meta = SeamFrameMeta::default();
    if let DocumentKind::JsonStream(j) = doc
        && let Some(ref tbl) = j.table
    {
        let _ = paint_inline_table_section(&mut grid, 0, tbl, tokens, &mut meta);
    }
    (grid, meta)
}

fn render_diff_inline(
    files: &[FileDiff],
    langs: &[LangId],
    width: u16,
    tokens: &SemanticTokens,
    tier: ColorTier,
) -> String {
    let mut out = String::new();
    let rule = "─".repeat(usize::from(width.min(120)));
    let border_st = SgrStyle::fg(tokens.inks.border);
    let file_st = SgrStyle::fg(tokens.inks.ink).with_bold();
    let hunk_st = SgrStyle::fg(tokens.accents.info);

    for (idx, file) in files.iter().enumerate() {
        let lang = langs.get(idx).copied().unwrap_or(LangId::PLAIN);
        push_styled(&mut out, &rule, border_st, tier);
        out.push('\n');
        let hdr = format!(
            "{}  (+{} −{})",
            sanitize(file.effective_path()),
            file.lines_added,
            file.lines_deleted
        );
        push_styled(&mut out, &hdr, file_st, tier);
        out.push('\n');

        let FilePayload::Text(ref txt) = file.payload else {
            push_styled(
                &mut out,
                "  [binary or non-text change]\n",
                SgrStyle::fg(tokens.inks.muted),
                tier,
            );
            continue;
        };
        for hunk in &txt.hunks {
            let tail = hunk
                .header_context
                .as_deref()
                .map_or(String::new(), |c| format!(" {}", sanitize(c)));
            let h_hdr = format!(
                "@@ -{},{} +{},{} @@{tail}\n",
                hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count
            );
            push_styled(&mut out, &h_hdr, hunk_st, tier);
            let mut lex_st = LineLexState::NORMAL;
            for line in &hunk.lines {
                lex_st = render_diff_line_inline(&mut out, line, lang, lex_st, tokens, tier);
            }
        }
    }
    out
}

fn render_diff_line_inline(
    out: &mut String,
    line: &DiffLine,
    lang: LangId,
    lex_st: LineLexState,
    tokens: &SemanticTokens,
    tier: ColorTier,
) -> LineLexState {
    let (sigil, sigil_st, bg) = match line.origin {
        LineOrigin::Context => (' ', SgrStyle::fg(tokens.inks.muted), TermColor::Default),
        LineOrigin::Addition => (
            '+',
            SgrStyle::fg(tokens.accents.ok).with_bold(),
            tokens.planes.diff_add_bg,
        ),
        LineOrigin::Deletion => (
            '-',
            SgrStyle::fg(tokens.accents.danger).with_bold(),
            tokens.planes.diff_del_bg,
        ),
    };
    let old_n = line
        .old_lineno
        .map_or_else(|| "    ".to_string(), |n| format!("{n:>4}"));
    let new_n = line
        .new_lineno
        .map_or_else(|| "    ".to_string(), |n| format!("{n:>4}"));
    push_styled(
        out,
        &format!("{old_n} {new_n} "),
        SgrStyle::fg(tokens.inks.muted),
        tier,
    );
    push_styled(out, &sigil.to_string(), sigil_st, tier);

    let (spans, next_st) = highlight_line(lang, &line.content, lex_st);
    for span in spans {
        let s = span.start as usize;
        let e = span.end as usize;
        let raw = line.content.get(s..e).unwrap_or(&[]);
        let text = sanitize(&String::from_utf8_lossy(raw));
        let st = role_style(span.role, tokens, bg, tier);
        push_styled(out, &text, st, tier);
    }
    out.push('\n');
    next_st
}

fn render_plain_inline(p: &PlainDocument, tokens: &SemanticTokens, tier: ColorTier) -> String {
    let mut out = String::new();
    let num_st = SgrStyle::fg(tokens.inks.muted);
    let div_st = SgrStyle::fg(tokens.inks.border);
    let mut lex_st = LineLexState::NORMAL;
    for (idx, line) in p.lines.iter().enumerate() {
        if p.style_mode != PlainStyleMode::Syntax {
            let runs = p
                .styled_runs
                .get(idx)
                .map_or(&[] as &[collet_term::StyleRun], Vec::as_slice);
            render_styled_line_inline(&mut out, line, runs, p.style_mode, tokens, tier);
            out.push('\n');
            continue;
        }
        let n = idx.saturating_add(1);
        push_styled(&mut out, &format!("{n:>5} "), num_st, tier);
        push_styled(&mut out, "│ ", div_st, tier);
        let (spans, next_st) = highlight_line(p.lang, line, lex_st);
        lex_st = next_st;
        for span in spans {
            let s = span.start as usize;
            let e = span.end as usize;
            let raw = line.get(s..e).unwrap_or(&[]);
            let text = sanitize(&String::from_utf8_lossy(raw));
            let st = role_style(span.role, tokens, TermColor::Default, tier);
            push_styled(&mut out, &text, st, tier);
        }
        out.push('\n');
    }
    out
}

fn render_hex_inline(h: &HexDocument, tokens: &SemanticTokens, tier: ColorTier) -> String {
    let mut out = String::new();
    let hdr_st = SgrStyle::fg(tokens.inks.muted).with_bold();
    let off_st = SgrStyle::fg(tokens.inks.muted);
    let div_st = SgrStyle::fg(tokens.inks.border);

    push_styled(&mut out, "OFFSET   ", hdr_st, tier);
    push_styled(&mut out, "│ ", div_st, tier);
    push_styled(
        &mut out,
        "00 01 02 03 04 05 06 07  08 09 0a 0b 0c 0d 0e 0f ",
        hdr_st,
        tier,
    );
    push_styled(&mut out, "│ ", div_st, tier);
    push_styled(&mut out, "0123456789abcdef\n", hdr_st, tier);
    push_styled(&mut out, &"─".repeat(78), div_st, tier);
    out.push('\n');

    for vis in 0..h.visible_row_count() {
        let Some(entry) = h.display_row(vis) else {
            break;
        };
        match entry {
            HexDisplayRow::ZeroRun {
                start_offset,
                end_offset,
                byte_len,
            } => {
                let band = format!(
                    "         │ ··· {} zero bytes collapsed (0x{start_offset:08x}..0x{end_offset:08x}) ···\n",
                    format_usize_commas(byte_len)
                );
                push_styled(&mut out, &band, off_st, tier);
            }
            HexDisplayRow::Data { raw_row } => {
                let slice = h.row_slice(raw_row);
                let offset = hex_row_offset(raw_row);
                push_styled(&mut out, &format!("{offset:08x} "), off_st, tier);
                push_styled(&mut out, "│ ", div_st, tier);
                for i in 0..HEX_BYTES_PER_ROW {
                    if i == 8 {
                        out.push(' ');
                    }
                    if let Some(&b) = slice.get(i) {
                        let st = hex_byte_style(b, tokens, TermColor::Default);
                        push_styled(&mut out, &format!("{b:02x} "), st, tier);
                    } else {
                        out.push_str("   ");
                    }
                }
                push_styled(&mut out, "│ ", div_st, tier);
                for &b in slice {
                    let st = hex_byte_style(b, tokens, TermColor::Default);
                    let ch = ascii_preview_char(b);
                    let mut buf = [0u8; 4];
                    push_styled(&mut out, ch.encode_utf8(&mut buf), st, tier);
                }
                out.push('\n');
            }
        }
    }
    out
}

fn render_json_inline(
    j: &JsonStreamDoc,
    width: u16,
    tokens: &SemanticTokens,
    tier: ColorTier,
) -> String {
    if let Some(ref tbl) = j.table {
        return render_json_table_inline(tbl, width, tokens, tier);
    }
    let mut out = String::new();
    for row in 0..j.visible_tree_nodes.len() {
        let line = j.format_visible_row_plain(row);
        let _ = writeln!(out, "{line}");
    }
    out
}
