//! Header, status bar, file/hunk banners, and help overlay chrome for `seam`
//! (RFC-0003 §7.1, §7.2).

use collet_term::{SemanticTokens, SgrStyle, sanitize};
use collet_tui::CellGrid;

use crate::model::{FileDiff, FilePayload, Hunk};
use crate::reducer::SeamState;
use crate::render_panes::{PaintCtx, fill_span};
use crate::virtual_index::{DocumentKind, ViewMode};

pub(crate) fn paint_top_bar(
    state: &SeamState,
    cols: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let bar_style = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.raised);
    grid.fill_row(0, bar_style);
    let title = match &state.doc {
        DocumentKind::Diff(d) => format!(" seam — {}", sanitize(&d.source_label)),
        DocumentKind::PlainText(p) => format!(" seam — {}", sanitize(&p.title)),
        DocumentKind::Hex(h) => format!(" seam — {} ({} B)", sanitize(&h.title), h.bytes.len()),
        DocumentKind::JsonStream(j) => format!(" seam — {}", sanitize(&j.title)),
    };
    let eff = state.effective_mode();
    let mode_badge = match (&state.doc, state.ui.view_mode, eff) {
        (DocumentKind::PlainText(_), _, _) => "[Pager]",
        (DocumentKind::Hex(_), _, _) => "[Hex]",
        (DocumentKind::JsonStream(j), _, _) => match j.view_mode {
            crate::json_doc::JsonViewMode::Tree => "[JSON Tree]",
            crate::json_doc::JsonViewMode::Table => "[JSON Table]",
        },
        (_, ViewMode::Split, ViewMode::Split) => "[Split]",
        (_, ViewMode::Split, ViewMode::Unified) => "[Auto-Unified <80c]",
        (_, ViewMode::Unified, _) => "[Unified]",
    };
    let stream_badge = if state.stream.in_progress {
        " [streaming…]"
    } else if state.stream.truncated {
        " [stream cap 256 MiB]"
    } else {
        ""
    };
    let right = format!("{mode_badge}{stream_badge} ");
    let right_w = u16::try_from(right.len()).unwrap_or(0);
    let title_max = cols.saturating_sub(right_w.saturating_add(1));
    grid.put_str(0, 0, title_max, &title, bar_style.with_bold());
    if right_w < cols {
        grid.put_str(
            cols.saturating_sub(right_w),
            0,
            right_w,
            &right,
            SgrStyle::fg(tokens.accents.focus).with_bg(tokens.planes.raised),
        );
    }
}

pub(crate) fn paint_file_header(grid: &mut CellGrid, row: u16, file: &FileDiff, ctx: PaintCtx<'_>) {
    let bg = ctx.tokens.planes.surface;
    fill_span(
        grid,
        ctx.base_col,
        row,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    let label = format!(" {}", sanitize(file.effective_path()));
    let stats = format!("+{} -{} ", file.lines_added, file.lines_deleted);
    let sw = u16::try_from(stats.len()).unwrap_or(0);
    grid.put_str(
        ctx.base_col,
        row,
        ctx.pane_cols.saturating_sub(sw.saturating_add(1)),
        &label,
        SgrStyle::fg(ctx.tokens.inks.ink).with_bg(bg).with_bold(),
    );
    if sw < ctx.pane_cols {
        grid.put_str(
            ctx.base_col
                .saturating_add(ctx.pane_cols.saturating_sub(sw)),
            row,
            sw,
            &stats,
            SgrStyle::fg(ctx.tokens.inks.secondary).with_bg(bg),
        );
    }
}

pub(crate) fn paint_file_notice(grid: &mut CellGrid, row: u16, file: &FileDiff, ctx: PaintCtx<'_>) {
    let bg = ctx.tokens.planes.ground;
    fill_span(
        grid,
        ctx.base_col,
        row,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    let msg = match file.payload {
        FilePayload::Binary {
            old_bytes,
            new_bytes,
        } => format!("  [binary file: {:?} -> {:?} bytes]", old_bytes, new_bytes),
        FilePayload::TooLarge {
            old_bytes,
            new_bytes,
        } => format!(
            "  [file exceeds diff size cap: {:?} -> {:?} bytes]",
            old_bytes, new_bytes
        ),
        _ => "  [mode or rename change; no text hunks]".to_string(),
    };
    grid.put_str(
        ctx.base_col,
        row,
        ctx.pane_cols,
        &msg,
        SgrStyle::fg(ctx.tokens.inks.muted).with_bg(bg),
    );
}

pub(crate) fn paint_hunk_header(
    grid: &mut CellGrid,
    row: u16,
    hunk: &Hunk,
    is_active: bool,
    is_marked: bool,
    ctx: PaintCtx<'_>,
) {
    let bg = ctx.tokens.planes.hunk_bg;
    fill_span(
        grid,
        ctx.base_col,
        row,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    let bar = if is_active { "▌" } else { " " };
    let bar_fg = if is_active {
        ctx.tokens.accents.focus
    } else {
        ctx.tokens.inks.faint
    };
    grid.set(
        ctx.base_col,
        row,
        bar,
        SgrStyle::fg(bar_fg).with_bg(bg).with_bold(),
    );
    let ctx_tail = hunk
        .header_context
        .as_deref()
        .map_or(String::new(), |c| format!(" {}", sanitize(c)));
    let mark = if is_marked { "[*] " } else { "" };
    let hdr = format!(
        "{mark}@@ -{},{} +{},{} @@{ctx_tail}",
        hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count
    );
    let hdr_fg = if is_active {
        ctx.tokens.accents.focus
    } else {
        ctx.tokens.accents.info
    };
    grid.put_str(
        ctx.base_col.saturating_add(1),
        row,
        ctx.pane_cols.saturating_sub(1),
        &hdr,
        SgrStyle::fg(hdr_fg).with_bg(bg),
    );
}

pub(crate) fn paint_status_bar(
    state: &SeamState,
    cols: u16,
    row: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let style = SgrStyle::fg(tokens.inks.secondary).with_bg(tokens.planes.raised);
    grid.fill_row(row, style);
    let left = if state.search.editing {
        format!("/{}", sanitize(&state.search.query))
    } else if let Some(ref toast) = state.toast {
        format!(" {}", sanitize(toast))
    } else {
        " n/p hunk  s split/unified  b files  j/k scroll  / search  y yank  q quit".to_string()
    };
    let right = match &state.doc {
        DocumentKind::Diff(d) => {
            let h_tot = state.vidx.hunk_table.len();
            let h_cur = if h_tot == 0 {
                0
            } else {
                state.nav.active_hunk.saturating_add(1).min(h_tot)
            };
            format!(
                "hunk {h_cur}/{h_tot} · {} files · +{} -{} ",
                d.files.len(),
                state.vidx.total_adds,
                state.vidx.total_dels
            )
        }
        DocumentKind::PlainText(p) => {
            format!(
                "line {}/{} ",
                state.nav.scroll_top.saturating_add(1),
                p.lines.len()
            )
        }
        DocumentKind::Hex(h) => {
            let off = crate::hex::hex_row_offset(state.nav.scroll_top as usize);
            format!("0x{off:08x} / {} B ", h.bytes.len())
        }
        DocumentKind::JsonStream(j) => {
            format!(
                "row {}/{} ",
                state.nav.scroll_top.saturating_add(1),
                j.visible_row_count()
            )
        }
    };
    let rw = u16::try_from(right.len()).unwrap_or(0);
    grid.put_str(
        0,
        row,
        cols.saturating_sub(rw.saturating_add(1)),
        &left,
        style,
    );
    if rw < cols {
        grid.put_str(
            cols.saturating_sub(rw),
            row,
            rw,
            &right,
            SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.raised),
        );
    }
}

pub(crate) fn paint_help_card(cols: u16, rows: u16, tokens: &SemanticTokens, grid: &mut CellGrid) {
    let lines = [
        " seam — Keybindings (Esc / F1 to close) ",
        " j/k ↑/↓     scroll   Ctrl-d/u  half-page ",
        " n/p ]c/[c   hunk     ]f/[f J/K file      ",
        " s           split    b / Tab   sidebar   ",
        " h/l 0       pan      z / Enter expand gap",
        " /           search   y/yf/Y    yank patch",
    ];
    let card_w: u16 = 44;
    let card_h = u16::try_from(lines.len()).unwrap_or(6);
    let x0 = cols.saturating_sub(card_w) / 2;
    let y0 = rows.saturating_sub(card_h) / 2;
    let style = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.raised);
    for (i, text) in lines.iter().enumerate() {
        let r = y0.saturating_add(u16::try_from(i).unwrap_or(0));
        fill_span(grid, x0, r, card_w.min(cols.saturating_sub(x0)), style);
        grid.put_str(x0, r, card_w.min(cols.saturating_sub(x0)), text, style);
    }
}
