//! Study `S1` Left File Rail (`SplitDock`, `min_total_cols = 88`, `dock_cols = 28`,
//! `DockSide::Left`) with directory-grouped file headers, `▌` copper selection rail,
//! right-aligned `+add`/`−del` counts, and `SUMMARY` hunk dots + `StackedBar`
//! (RFC-0006 §3.2, Issue #34).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use collet_term::{
    MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle,
    display_width_sanitized, sanitize,
};
use collet_tui::{CellGrid, ColSpan, RuledHeading, StackedBar, StackedSegment, cut, paint_divider};

use crate::model::FileDiff;
use crate::reducer::{FocusPane, SeamState};
use crate::render_panes::fill_span;
use crate::syntax_contrast::clamp_fg_for_bg;

/// Minimum total terminal width required to dock the `S1` Left File Rail (`88` cols).
pub const SIDEBAR_MIN_COLS: u16 = 88;

/// Standard width of the `S1` Left File Rail when docked (`88..=159` cols).
pub const SIDEBAR_DOCK_COLS: u16 = 28;

/// Minimum total terminal width required to widen the `S1` Left File Rail to 34 cols (`160` cols).
pub const SIDEBAR_WIDE_MIN_COLS: u16 = 160;

/// Wide width of the `S1` Left File Rail (`>= 160` cols).
pub const SIDEBAR_WIDE_DOCK_COLS: u16 = 34;

enum SidebarRow {
    DirHeader(String),
    File(usize),
}

fn split_dir_and_base(path: &str) -> (&str, &str) {
    match path.rsplit_once('/') {
        Some((dir, base)) => (dir, base),
        None => ("", path),
    }
}

fn build_grouped_rows(files: &[FileDiff]) -> (Vec<SidebarRow>, usize) {
    let mut rows = Vec::with_capacity(files.len().saturating_mul(2));
    let mut prev_dir: Option<String> = None;
    let mut file_to_row = vec![0usize; files.len()];
    for (idx, file) in files.iter().enumerate() {
        let clean = sanitize(file.effective_path());
        let (dir, _) = split_dir_and_base(&clean);
        let dir_owned = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        if !dir_owned.is_empty() && prev_dir.as_deref() != Some(dir_owned.as_str()) {
            rows.push(SidebarRow::DirHeader(dir_owned.clone()));
            prev_dir = Some(dir_owned);
        }
        if let Some(slot) = file_to_row.get_mut(idx) {
            *slot = rows.len();
        }
        rows.push(SidebarRow::File(idx));
    }
    let active_hint = file_to_row.first().copied().unwrap_or(0);
    (rows, active_hint)
}

/// Paint the docked `S1` Left File Rail inside `dock` with hairline `│` at `divider_col`.
pub(crate) fn paint_sidebar_dock(
    grid: &mut CellGrid,
    state: &SeamState,
    files: &[FileDiff],
    dock: ColSpan,
    divider_col: u16,
    body_rows: u16,
    tokens: &SemanticTokens,
) {
    let surf = tokens.planes.surface;
    let focused = state.ui.focus_pane == FocusPane::Sidebar;
    let top_y: u16 = 2;
    let bottom_excl = top_y.saturating_add(body_rows);
    for r in top_y..bottom_excl {
        fill_span(grid, dock.start, r, dock.len, SgrStyle::PLAIN.with_bg(surf));
    }
    let div_fg = if focused {
        tokens.inks.muted
    } else {
        tokens.inks.border
    };
    paint_divider(
        grid,
        divider_col,
        top_y,
        bottom_excl,
        SgrStyle::fg(div_fg).with_bg(tokens.planes.ground),
    );

    if body_rows < 2 || dock.len < 8 {
        return;
    }

    let heading_y: u16 = top_y.saturating_add(1).min(bottom_excl.saturating_sub(1));
    let count_meta = if focused {
        format!("{} · focus", files.len())
    } else {
        files.len().to_string()
    };
    let s_pad: u16 = 2;
    RuledHeading {
        label: "FILES",
        meta: Some(&count_meta),
        bg: surf,
    }
    .paint(
        grid,
        dock.start.saturating_add(s_pad),
        heading_y,
        dock.len
            .saturating_sub(s_pad.saturating_mul(2))
            .saturating_add(1),
        tokens,
    );
    if focused {
        let focus_fg = clamp_fg_for_bg(tokens.accents.focus, surf, tokens, MIN_WCAG_CONTRAST_X100);
        grid.put_str(
            dock.start.saturating_add(s_pad).saturating_add(1),
            heading_y,
            7,
            " FILES ",
            SgrStyle::fg(focus_fg).with_bg(surf).with_bold(),
        );
    }

    let (grouped, _) = build_grouped_rows(files);
    let active_row_pos = grouped
        .iter()
        .position(|r| matches!(r, SidebarRow::File(idx) if *idx == state.nav.sidebar_cursor))
        .unwrap_or(0);

    let list_top = heading_y.saturating_add(2);
    let summary_reserve: u16 = if body_rows >= 18 { 8 } else { 0 };
    let list_bottom = bottom_excl.saturating_sub(summary_reserve);
    let list_avail = usize::from(list_bottom.saturating_sub(list_top));
    let start_pos = active_row_pos.saturating_sub(list_avail / 2);

    let mut last_used_y = list_top;
    for slot in 0..list_avail {
        let Some(item) = grouped.get(start_pos.saturating_add(slot)) else {
            break;
        };
        let y = list_top.saturating_add(u16::try_from(slot).unwrap_or(0));
        match item {
            SidebarRow::DirHeader(dir) => paint_dir_header(grid, y, dock, dir, tokens),
            SidebarRow::File(f_idx) => {
                if let Some(file) = files.get(*f_idx) {
                    paint_file_row(
                        grid,
                        y,
                        dock,
                        file,
                        *f_idx == state.nav.sidebar_cursor,
                        tokens,
                    );
                }
            }
        }
        last_used_y = y.saturating_add(1);
    }

    let summary_top = last_used_y.saturating_add(2);
    if summary_top.saturating_add(7) <= bottom_excl {
        paint_sidebar_summary(grid, state, dock, summary_top, tokens);
    }
}

fn paint_dir_header(
    grid: &mut CellGrid,
    row: u16,
    dock: ColSpan,
    dir: &str,
    tokens: &SemanticTokens,
) {
    let surf = tokens.planes.surface;
    let fg = clamp_fg_for_bg(tokens.inks.muted, surf, tokens, MIN_MUTED_CONTRAST_X100);
    let avail = dock.len.saturating_sub(3);
    let fitted = cut::fit_front(usize::from(avail), dir);
    grid.put_str(
        dock.start.saturating_add(2),
        row,
        avail,
        &fitted,
        SgrStyle::fg(fg).with_bg(surf),
    );
}

fn paint_file_row(
    grid: &mut CellGrid,
    row: u16,
    dock: ColSpan,
    file: &FileDiff,
    is_active: bool,
    tokens: &SemanticTokens,
) {
    let bg = if is_active {
        tokens.planes.selection
    } else {
        tokens.planes.surface
    };
    fill_span(grid, dock.start, row, dock.len, SgrStyle::PLAIN.with_bg(bg));
    if is_active {
        grid.set(
            dock.start,
            row,
            "▌",
            SgrStyle::fg(tokens.accents.focus).with_bg(bg),
        );
    }
    let clean = sanitize(file.effective_path());
    let (_, base) = split_dir_and_base(&clean);

    let add_s = format!("+{}", file.lines_added);
    let del_s = format!("−{}", file.lines_deleted);
    let del_w = u16::try_from(display_width_sanitized(&del_s)).unwrap_or(2);
    let add_w = u16::try_from(display_width_sanitized(&add_s)).unwrap_or(2);
    let stats_w = add_w.saturating_add(1).saturating_add(del_w);

    let name_avail = dock.len.saturating_sub(stats_w.saturating_add(5));
    let name_fit = cut::fit_back(usize::from(name_avail), base);
    let name_fg = if is_active {
        tokens.inks.ink
    } else {
        clamp_fg_for_bg(tokens.inks.secondary, bg, tokens, MIN_WCAG_CONTRAST_X100)
    };
    let mut name_st = SgrStyle::fg(name_fg).with_bg(bg);
    if is_active {
        name_st = name_st.with_bold();
    }
    grid.put_str(
        dock.start.saturating_add(2),
        row,
        name_avail,
        &name_fit,
        name_st,
    );

    let right_edge = dock.end().saturating_sub(2);
    let del_x = right_edge.saturating_sub(del_w);
    let add_x = del_x.saturating_sub(1).saturating_sub(add_w);

    let add_fg = clamp_fg_for_bg(tokens.accents.ok, bg, tokens, MIN_WCAG_CONTRAST_X100);
    let del_raw_fg = if file.lines_deleted > 0 {
        tokens.accents.danger
    } else {
        tokens.inks.muted
    };
    let del_min = if file.lines_deleted > 0 {
        MIN_WCAG_CONTRAST_X100
    } else {
        MIN_MUTED_CONTRAST_X100
    };
    let del_fg = clamp_fg_for_bg(del_raw_fg, bg, tokens, del_min);

    grid.put_str(add_x, row, add_w, &add_s, SgrStyle::fg(add_fg).with_bg(bg));
    grid.put_str(del_x, row, del_w, &del_s, SgrStyle::fg(del_fg).with_bg(bg));
}

fn paint_sidebar_summary(
    grid: &mut CellGrid,
    state: &SeamState,
    dock: ColSpan,
    top_y: u16,
    tokens: &SemanticTokens,
) {
    let surf = tokens.planes.surface;
    RuledHeading {
        label: "SUMMARY",
        meta: None,
        bg: surf,
    }
    .paint(
        grid,
        dock.start.saturating_add(2),
        top_y,
        dock.len.saturating_sub(4),
        tokens,
    );

    let muted_fg = clamp_fg_for_bg(tokens.inks.muted, surf, tokens, MIN_MUTED_CONTRAST_X100);
    let muted_st = SgrStyle::fg(muted_fg).with_bg(surf);
    let ok_fg = clamp_fg_for_bg(tokens.accents.ok, surf, tokens, MIN_WCAG_CONTRAST_X100);
    let del_fg = clamp_fg_for_bg(tokens.accents.danger, surf, tokens, MIN_WCAG_CONTRAST_X100);
    let focus_fg = clamp_fg_for_bg(tokens.accents.focus, surf, tokens, MIN_WCAG_CONTRAST_X100);

    let lx = dock.start.saturating_add(2);
    let vx = dock.start.saturating_add(11);
    let val_w = dock.end().saturating_sub(vx).saturating_sub(1);

    let r_add = top_y.saturating_add(2);
    grid.put_str(lx, r_add, 9, "added", muted_st);
    let add_txt = format!("+{} lines", state.vidx.total_adds);
    grid.put_str(
        vx,
        r_add,
        val_w,
        &add_txt,
        SgrStyle::fg(ok_fg).with_bg(surf),
    );

    let r_del = top_y.saturating_add(3);
    grid.put_str(lx, r_del, 9, "removed", muted_st);
    let del_txt = format!("−{} lines", state.vidx.total_dels);
    grid.put_str(
        vx,
        r_del,
        val_w,
        &del_txt,
        SgrStyle::fg(del_fg).with_bg(surf),
    );

    let r_hunk = top_y.saturating_add(4);
    grid.put_str(lx, r_hunk, 9, "hunks", muted_st);
    paint_sidebar_hunk_dots(grid, state, vx, r_hunk, val_w, focus_fg, muted_fg, surf);

    let r_bar = top_y.saturating_add(6);
    let bar_w = dock.len.saturating_sub(4);
    let total = state.vidx.total_adds.saturating_add(state.vidx.total_dels);
    let (add_bps, del_bps) = match state
        .vidx
        .total_adds
        .saturating_mul(10_000)
        .checked_div(total)
    {
        Some(a) => (a, 10_000u64.saturating_sub(a)),
        None => (0, 0),
    };
    let segs = [
        StackedSegment {
            bps: add_bps,
            style: SgrStyle::fg(tokens.accents.ok).with_bg(surf),
        },
        StackedSegment {
            bps: del_bps,
            style: SgrStyle::fg(tokens.accents.danger).with_bg(surf),
        },
    ];
    StackedBar::new(bar_w, &segs, SgrStyle::fg(tokens.inks.border).with_bg(surf))
        .paint(grid, lx, r_bar);
}

#[allow(clippy::too_many_arguments)]
fn paint_sidebar_hunk_dots(
    grid: &mut CellGrid,
    state: &SeamState,
    x0: u16,
    row: u16,
    max_w: u16,
    focus_fg: collet_term::TermColor,
    muted_fg: collet_term::TermColor,
    bg: collet_term::TermColor,
) {
    let h_tot = state.vidx.hunk_table.len();
    if h_tot == 0 {
        grid.put_str(x0, row, max_w, "0", SgrStyle::fg(muted_fg).with_bg(bg));
        return;
    }
    let cur = state.nav.active_hunk.saturating_add(1).min(h_tot);
    let dots = h_tot.min(4);
    let mut x = x0;
    let limit = x0.saturating_add(max_w);
    for idx in 0..dots {
        if x >= limit {
            break;
        }
        let lit = if state.ui.pick_hunk {
            state.marked_hunks.contains(&idx)
        } else {
            idx == state.nav.active_hunk
        };
        let (glyph, fg) = if lit {
            ("●", focus_fg)
        } else {
            ("○", muted_fg)
        };
        grid.set(x, row, glyph, SgrStyle::fg(fg).with_bg(bg));
        x = x.saturating_add(2);
    }
    let tail = format!("({cur}/{h_tot})");
    if x < limit {
        grid.put_str(
            x,
            row,
            limit.saturating_sub(x),
            &tail,
            SgrStyle::fg(muted_fg).with_bg(bg),
        );
    }
}
