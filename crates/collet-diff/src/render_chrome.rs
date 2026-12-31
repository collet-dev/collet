//! Sanzo Wada Row-0 masthead chrome for `seam` v0.2
//! (Studies `S1`, `S2`, `S3a`, `S3b`, RFC-0006 §3.2, Issue #34).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use core::fmt::Write as _;

use collet_term::{
    MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle, TermColor,
    display_width_sanitized, sanitize,
};
use collet_tui::{CellGrid, HankoStamp, cut};

use crate::hex_render::{format_usize_commas, hex_format_tag};
use crate::json_doc::JsonViewMode;
use crate::reducer::SeamState;
use crate::render::{SeamFrameMeta, SeamHankoSpan};
use crate::syntax_contrast::clamp_fg_for_bg;
use crate::virtual_index::{DocumentKind, PlainStyleMode, ViewMode};

/// Paint Row `0` Wada masthead with `SEAM` hanko stamp, source title, optional `--pick-hunk`
/// dot map or JSONPath breadcrumb, active view pill, and right summary.
pub(crate) fn paint_top_bar(
    state: &SeamState,
    cols: u16,
    tokens: &SemanticTokens,
    meta: &mut SeamFrameMeta,
    grid: &mut CellGrid,
) {
    let surf = tokens.planes.surface;
    grid.fill_row(0, SgrStyle::fg(tokens.inks.ink).with_bg(surf));

    let stamp = HankoStamp::focus("SEAM", tokens);
    let stamp_w = stamp.paint(grid, 0, 0);
    meta.hanko_spans.push(SeamHankoSpan {
        row: 0,
        start_col: 0,
        len: stamp_w,
    });

    let left_x = stamp_w.saturating_add(2);
    let right_bound = paint_masthead_right(state, cols, left_x, tokens, grid);
    paint_masthead_left(state, left_x, right_bound, tokens, grid);
}

fn paint_masthead_right(
    state: &SeamState,
    cols: u16,
    left_x: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> u16 {
    let surf = tokens.planes.surface;
    let right_margin: u16 = if cols >= 100 { 2 } else { 1 };
    let mut right_edge = cols.saturating_sub(right_margin);

    let (summary, sum_fg) = masthead_summary(state, tokens);
    let sum_w = u16::try_from(display_width_sanitized(&summary)).unwrap_or(0);
    if sum_w > 0 && right_edge > left_x.saturating_add(sum_w).saturating_add(10) {
        let sx = right_edge.saturating_sub(sum_w);
        let fg = clamp_fg_for_bg(sum_fg, surf, tokens, MIN_WCAG_CONTRAST_X100);
        grid.put_str(sx, 0, sum_w, &summary, SgrStyle::fg(fg).with_bg(surf));
        let gap: u16 = if cols >= 100 { 3 } else { 2 };
        right_edge = sx.saturating_sub(gap);
    }

    paint_masthead_view_tabs(state, cols, left_x, right_edge, tokens, grid)
}

fn frame_noun(count: usize) -> &'static str {
    if count == 1 { "frame" } else { "frames" }
}

fn diff_masthead_summary(
    state: &SeamState,
    file_count: usize,
    tokens: &SemanticTokens,
) -> (String, TermColor) {
    if state.ui.pick_hunk {
        let s = format!(
            "Unified · +{} −{}",
            state.vidx.total_adds, state.vidx.total_dels
        );
        return (s, tokens.accents.ok);
    }
    let noun = if file_count == 1 { "file" } else { "files" };
    let mut s = format!(
        "{file_count} {noun} · +{} −{}",
        state.vidx.total_adds, state.vidx.total_dels
    );
    // With the rail docked the folded files are listed there; without it, say they exist.
    if let DocumentKind::Diff(ref d) = state.doc
        && !d.folds.closed.is_empty()
        && !state.sidebar_visible()
    {
        let _ = write!(s, " · {} folded", d.folds.closed.len());
    }
    (s, tokens.inks.secondary)
}

fn hex_masthead_summary(
    state: &SeamState,
    h: &crate::hex::HexDocument,
    tokens: &SemanticTokens,
) -> (String, TermColor) {
    let off = h.selected_offset(state.cursor.row as usize);
    let pct_tenths = off
        .saturating_mul(1000)
        .checked_div(h.bytes.len())
        .unwrap_or(0);
    (
        format!("0x{off:08x} · {}.{}%", pct_tenths / 10, pct_tenths % 10),
        tokens.inks.secondary,
    )
}

fn masthead_summary(state: &SeamState, tokens: &SemanticTokens) -> (String, TermColor) {
    if state.stream.in_progress {
        if let DocumentKind::JsonStream(ref j) = state.doc {
            return (
                format!(
                    "● streaming · {} {}",
                    j.frame_count,
                    frame_noun(j.frame_count)
                ),
                tokens.accents.ok,
            );
        }
        return ("● streaming".to_string(), tokens.accents.ok);
    }
    if state.stream.truncated {
        return ("cap 256 MiB".to_string(), tokens.accents.warn);
    }
    match &state.doc {
        DocumentKind::Diff(d) => {
            let review = d.files.len().saturating_sub(d.folds.generated.len());
            diff_masthead_summary(state, review, tokens)
        }
        DocumentKind::Hex(h) => hex_masthead_summary(state, h, tokens),
        DocumentKind::JsonStream(j) => (
            format!(
                "● {} {} · {} nodes",
                j.frame_count,
                frame_noun(j.frame_count),
                j.nodes.len()
            ),
            tokens.accents.ok,
        ),
        DocumentKind::PlainText(p) => (format!("{} lines", p.lines.len()), tokens.inks.secondary),
        DocumentKind::Locations(l) => {
            let files = l.file_count();
            let f_noun = if files == 1 { "file" } else { "files" };
            (
                format!("{} locs · {files} {f_noun}", l.len()),
                tokens.inks.secondary,
            )
        }
    }
}

fn paint_masthead_view_tabs(
    state: &SeamState,
    cols: u16,
    left_x: u16,
    right_edge: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> u16 {
    let surf = tokens.planes.surface;
    let active_st = SgrStyle::fg(clamp_fg_for_bg(
        tokens.accents.focus,
        tokens.planes.raised,
        tokens,
        MIN_WCAG_CONTRAST_X100,
    ))
    .with_bg(tokens.planes.raised)
    .with_bold();
    let inactive_st = SgrStyle::fg(clamp_fg_for_bg(
        tokens.inks.muted,
        surf,
        tokens,
        MIN_MUTED_CONTRAST_X100,
    ))
    .with_bg(surf);

    let tabs: Vec<(&str, bool)> = match &state.doc {
        DocumentKind::Diff(_) => {
            if state.ui.pick_hunk {
                return right_edge;
            }
            let eff = state.effective_mode_for(cols);
            vec![
                ("Split", eff == ViewMode::Split),
                ("Unified", eff == ViewMode::Unified),
            ]
        }
        DocumentKind::Hex(_) => vec![("Hex", true)],
        DocumentKind::JsonStream(j) => vec![
            ("Tree", j.view_mode == JsonViewMode::Tree),
            ("Table", j.view_mode == JsonViewMode::Table),
        ],
        DocumentKind::PlainText(p) => match p.style_mode {
            PlainStyleMode::Man => vec![("Man", true)],
            PlainStyleMode::Styled => vec![("Styled", true)],
            PlainStyleMode::Syntax => vec![("Pager", true)],
        },
        DocumentKind::Locations(_) => vec![("Locations", true)],
    };

    let gap: u16 = if cols >= 100 { 2 } else { 1 };
    let mut total_w: u16 = 0;
    for (idx, &(lbl, _)) in tabs.iter().enumerate() {
        if idx > 0 {
            total_w = total_w.saturating_add(gap);
        }
        let lw = u16::try_from(display_width_sanitized(lbl)).unwrap_or(0);
        total_w = total_w.saturating_add(lw.saturating_add(2));
    }
    if right_edge < left_x.saturating_add(total_w).saturating_add(12) {
        return right_edge;
    }

    let mut x = right_edge.saturating_sub(total_w);
    let new_bound = x.saturating_sub(2);
    for (idx, (lbl, active)) in tabs.into_iter().enumerate() {
        if idx > 0 {
            x = x.saturating_add(gap);
        }
        let text = format!(" {lbl} ");
        let w = u16::try_from(display_width_sanitized(&text)).unwrap_or(0);
        let st = if active { active_st } else { inactive_st };
        x = x.saturating_add(grid.put_str(x, 0, w, &text, st));
    }
    new_bound
}

fn paint_masthead_left(
    state: &SeamState,
    left_x: u16,
    right_bound: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let surf = tokens.planes.surface;
    let avail = right_bound.saturating_sub(left_x);
    if avail < 4 {
        return;
    }
    let title_st = SgrStyle::fg(tokens.inks.ink).with_bg(surf).with_bold();
    let muted_fg = clamp_fg_for_bg(tokens.inks.muted, surf, tokens, MIN_MUTED_CONTRAST_X100);
    let muted_st = SgrStyle::fg(muted_fg).with_bg(surf);

    match &state.doc {
        DocumentKind::Diff(d) => {
            let label = if state.ui.pick_hunk {
                let first_p = d.files.first().map_or_else(
                    || sanitize(&d.source_label),
                    |f| sanitize(f.effective_path()),
                );
                format!("pick-hunk · {first_p}")
            } else {
                sanitize(&d.source_label)
            };
            let title_max = if state.ui.pick_hunk && avail > 36 {
                avail.saturating_sub(28)
            } else {
                avail
            };
            let fitted = cut::fit_back(usize::from(title_max), &label);
            let w = grid.put_str(left_x, 0, title_max, &fitted, title_st);
            let mx = left_x.saturating_add(w).saturating_add(2);
            if state.ui.pick_hunk {
                paint_pick_hunk_dot_map(state, mx, right_bound, tokens, grid);
            } else if mx.saturating_add(11) <= right_bound {
                grid.put_str(
                    mx,
                    0,
                    right_bound.saturating_sub(mx),
                    "· Histogram",
                    muted_st,
                );
            }
        }
        DocumentKind::Hex(h) => {
            let title = sanitize(&h.title);
            let fitted = cut::fit_back(usize::from(avail), &title);
            let w = grid.put_str(left_x, 0, avail, &fitted, title_st);
            let mx = left_x.saturating_add(w).saturating_add(2);
            if mx.saturating_add(8) <= right_bound {
                let tag = hex_format_tag(&h.bytes).map_or_else(
                    || format!("· {} B", format_usize_commas(h.bytes.len())),
                    |t| format!("· {t} · {} B", format_usize_commas(h.bytes.len())),
                );
                let rem = right_bound.saturating_sub(mx);
                let fit_m = cut::fit_back(usize::from(rem), &tag);
                grid.put_str(mx, 0, rem, &fit_m, muted_st);
            }
        }
        DocumentKind::JsonStream(j) => {
            let title = sanitize(&j.title);
            let path = j.jsonpath_for_visible_row(state.cursor.row as usize);
            let title_cap = avail.min(26);
            let fitted = cut::fit_back(usize::from(title_cap), &title);
            let w = grid.put_str(left_x, 0, title_cap, &fitted, title_st);
            let px = left_x.saturating_add(w).saturating_add(2);
            if px.saturating_add(4) <= right_bound {
                let rem = right_bound.saturating_sub(px);
                let crumb = format!("· {path}");
                let fit_c = cut::fit_back(usize::from(rem), &crumb);
                let info_fg =
                    clamp_fg_for_bg(tokens.accents.info, surf, tokens, MIN_WCAG_CONTRAST_X100);
                grid.put_str(px, 0, rem, &fit_c, SgrStyle::fg(info_fg).with_bg(surf));
            }
        }
        DocumentKind::PlainText(p) => {
            let title = sanitize(&p.title);
            let fitted = cut::fit_back(usize::from(avail), &title);
            grid.put_str(left_x, 0, avail, &fitted, title_st);
        }
        DocumentKind::Locations(l) => {
            let label = format!("{} · {}", sanitize(&l.title), l.source_kind);
            let fitted = cut::fit_back(usize::from(avail), &label);
            grid.put_str(left_x, 0, avail, &fitted, title_st);
        }
    }
}

fn paint_pick_hunk_dot_map(
    state: &SeamState,
    x0: u16,
    right_bound: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let total = state.vidx.hunk_table.len();
    if total == 0 || x0.saturating_add(16) > right_bound {
        return;
    }
    let surf = tokens.planes.surface;
    let focus_fg = clamp_fg_for_bg(tokens.accents.focus, surf, tokens, MIN_WCAG_CONTRAST_X100);
    let muted_fg = clamp_fg_for_bg(tokens.inks.muted, surf, tokens, MIN_MUTED_CONTRAST_X100);
    let sec_fg = clamp_fg_for_bg(tokens.inks.secondary, surf, tokens, MIN_WCAG_CONTRAST_X100);

    let dots = total.min(8);
    let mut x = x0;
    for idx in 0..dots {
        if x.saturating_add(2) > right_bound {
            break;
        }
        let marked = state.marked_hunks.contains(&idx);
        let (glyph, fg) = if marked {
            ("●", focus_fg)
        } else {
            ("○", muted_fg)
        };
        grid.set(x, 0, glyph, SgrStyle::fg(fg).with_bg(surf));
        x = x.saturating_add(2);
    }
    let label = format!(" {} of {total} hunks marked", state.marked_hunks.len());
    if x.saturating_add(8) <= right_bound {
        let rem = right_bound.saturating_sub(x);
        let fitted = cut::fit_back(usize::from(rem), &label);
        grid.put_str(x, 0, rem, &fitted, SgrStyle::fg(sec_fg).with_bg(surf));
    }
}
