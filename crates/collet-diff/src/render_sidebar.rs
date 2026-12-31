//! Study `S1` Left File Rail (`SplitDock`, `min_total_cols = 88`, `dock_cols = 28`,
//! `DockSide::Left`) with directory-grouped file headers, `▌` copper selection rail,
//! right-aligned `+add`/`−del` counts, a `GENERATED` group for folded lock files, and a
//! `POSITION` block (RFC-0006 §3.2, ADR-0006, Issue #34).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use collet_term::{
    MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle,
    display_width_sanitized, sanitize,
};
use collet_tui::{CellGrid, ColSpan, FractionalBar, RuledHeading, cut, paint_divider};

use crate::folding::{FileFolds, hunk_ordinal, rail_order};
use crate::model::FileDiff;
use crate::reducer::{FocusPane, SeamState};
use crate::render_panes::fill_span;
use crate::syntax_contrast::clamp_fg_for_bg;
use crate::virtual_index::DocumentKind;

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

/// Rows of the review list: the files not set aside as generated, grouped under directory headers.
fn build_grouped_rows(files: &[FileDiff], folds: &FileFolds) -> Vec<SidebarRow> {
    let mut rows = Vec::with_capacity(files.len().saturating_mul(2));
    let mut prev_dir: Option<String> = None;
    for (idx, file) in files.iter().enumerate() {
        if folds.generated.contains(&idx) {
            continue;
        }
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
        rows.push(SidebarRow::File(idx));
    }
    rows
}

/// Paint the docked `S1` Left File Rail inside `dock` with hairline `│` at `divider_col`.
pub(crate) fn paint_sidebar_dock(
    grid: &mut CellGrid,
    state: &SeamState,
    (files, folds): (&[FileDiff], &FileFolds),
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
    let review = files.len().saturating_sub(folds.generated.len());
    let grouped = !folds.generated.is_empty();
    paint_list_heading(grid, dock, heading_y, (grouped, review, focused), tokens);

    let grouped = build_grouped_rows(files, folds);
    let active_row_pos = grouped
        .iter()
        .position(|r| matches!(r, SidebarRow::File(idx) if *idx == state.nav.sidebar_cursor))
        .unwrap_or_else(|| grouped.len().saturating_sub(1));

    let list_top = heading_y.saturating_add(2);
    let position_reserve: u16 = if body_rows >= 18 { 5 } else { 0 };
    let avail = bottom_excl
        .saturating_sub(list_top)
        .saturating_sub(position_reserve);
    let generated_rows = generated_height(folds.generated.len(), avail);
    let list_avail = usize::from(avail.saturating_sub(generated_rows));
    let start_pos = active_row_pos
        .saturating_sub(list_avail / 2)
        .min(grouped.len().saturating_sub(list_avail));

    let window = (list_top, list_avail, start_pos);
    let mut last_used_y =
        paint_review_rows(grid, state, (files, folds), &grouped, window, dock, tokens);

    if generated_rows > 0 {
        let top = last_used_y.saturating_add(1);
        let rows = (top, generated_rows.saturating_sub(1));
        last_used_y = paint_generated(grid, state, (files, folds), dock, rows, tokens);
    }

    let position_top = last_used_y.saturating_add(2);
    if position_reserve > 0 && position_top.saturating_add(3) <= bottom_excl {
        paint_sidebar_position(grid, state, files.len(), dock, position_top, tokens);
    }
}

/// `FILES`, or `TO REVIEW` when generated files are listed apart, lit while the rail has focus.
fn paint_list_heading(
    grid: &mut CellGrid,
    dock: ColSpan,
    row: u16,
    (grouped, count, focused): (bool, usize, bool),
    tokens: &SemanticTokens,
) {
    let label = if grouped { "TO REVIEW" } else { "FILES" };
    let meta = if focused {
        format!("{count} · focus")
    } else {
        count.to_string()
    };
    paint_heading(grid, dock, row, (label, &meta), tokens);
    if focused {
        let surf = tokens.planes.surface;
        let focus_fg = clamp_fg_for_bg(tokens.accents.focus, surf, tokens, MIN_WCAG_CONTRAST_X100);
        let text = format!(" {label} ");
        grid.put_str(
            dock.start.saturating_add(3),
            row,
            u16::try_from(text.len()).unwrap_or(0),
            &text,
            SgrStyle::fg(focus_fg).with_bg(surf).with_bold(),
        );
    }
}

/// Paint up to `avail` rows of the review list from `top`, returning the next free row.
fn paint_review_rows(
    grid: &mut CellGrid,
    state: &SeamState,
    (files, folds): (&[FileDiff], &FileFolds),
    rows: &[SidebarRow],
    (top, avail, start): (u16, usize, usize),
    dock: ColSpan,
    tokens: &SemanticTokens,
) -> u16 {
    let mut next = top;
    for (slot, item) in rows.iter().skip(start).take(avail).enumerate() {
        let y = top.saturating_add(u16::try_from(slot).unwrap_or(0));
        match item {
            SidebarRow::DirHeader(dir) => paint_dir_header(grid, y, dock, dir, tokens),
            SidebarRow::File(f_idx) => {
                if let Some(file) = files.get(*f_idx) {
                    let row = FileRow {
                        is_active: *f_idx == state.nav.sidebar_cursor,
                        mark: folds.closed.contains(f_idx).then_some("▸"),
                        full_path: false,
                    };
                    paint_file_row(grid, y, dock, file, row, tokens);
                }
            }
        }
        next = y.saturating_add(1);
    }
    next
}

fn paint_heading(
    grid: &mut CellGrid,
    dock: ColSpan,
    row: u16,
    (label, meta): (&str, &str),
    tokens: &SemanticTokens,
) {
    RuledHeading {
        label,
        meta: Some(meta),
        bg: tokens.planes.surface,
    }
    .paint(
        grid,
        dock.start.saturating_add(2),
        row,
        dock.len.saturating_sub(3),
        tokens,
    );
}

/// Screen rows of the `GENERATED` group, its leading blank and heading included: every file when
/// they fit in half the rail, else as many as do with a last row summing the rest.
fn generated_height(count: usize, avail: u16) -> u16 {
    if count == 0 {
        return 0;
    }
    let cap = (avail / 2).max(3);
    u16::try_from(count)
        .unwrap_or(u16::MAX)
        .saturating_add(2)
        .min(cap)
        .min(avail)
}

/// Paint the `GENERATED` heading at `top` with `slots - 1` rows below it, returning the next row.
fn paint_generated(
    grid: &mut CellGrid,
    state: &SeamState,
    (files, folds): (&[FileDiff], &FileFolds),
    dock: ColSpan,
    (top, slots): (u16, u16),
    tokens: &SemanticTokens,
) -> u16 {
    let set: Vec<usize> = folds.generated.iter().copied().collect();
    let closed = set.iter().filter(|i| folds.closed.contains(i)).count();
    let meta = format!("{closed} folded");
    paint_heading(grid, dock, top, ("GENERATED", &meta), tokens);

    let rows = usize::from(slots.saturating_sub(1));
    let shown = if set.len() > rows {
        rows.saturating_sub(1)
    } else {
        set.len()
    };
    // Keep the selected file in view.
    let at = set
        .iter()
        .position(|&i| i == state.nav.sidebar_cursor)
        .unwrap_or(0);
    let first = at
        .saturating_sub(shown.saturating_sub(1))
        .min(set.len().saturating_sub(shown));
    let mut y = top.saturating_add(1);
    for &idx in set.iter().skip(first).take(shown) {
        if let Some(file) = files.get(idx) {
            let row = FileRow {
                is_active: idx == state.nav.sidebar_cursor,
                mark: Some(if folds.closed.contains(&idx) {
                    "▸"
                } else {
                    "▾"
                }),
                full_path: true,
            };
            paint_file_row(grid, y, dock, file, row, tokens);
            y = y.saturating_add(1);
        }
    }
    if shown < set.len() && rows > 0 {
        let rest = set
            .iter()
            .enumerate()
            .filter(|&(i, _)| i < first || i >= first.saturating_add(shown))
            .filter_map(|(_, &idx)| files.get(idx));
        let (n, adds, dels) = rest.fold((0u32, 0u64, 0u64), |(n, a, d), f| {
            (
                n.saturating_add(1),
                a.saturating_add(u64::from(f.lines_added)),
                d.saturating_add(u64::from(f.lines_deleted)),
            )
        });
        let text = format!("+{n} more  +{adds} −{dels}");
        paint_dir_header(grid, y, dock, &text, tokens);
        y = y.saturating_add(1);
    }
    y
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

/// How one file row of the rail is drawn.
#[derive(Clone, Copy)]
struct FileRow {
    is_active: bool,
    /// Fold mark before the name (`▸` closed, `▾` open).
    mark: Option<&'static str>,
    /// Show the path, cut from the front, instead of the basename.
    full_path: bool,
}

fn paint_file_row(
    grid: &mut CellGrid,
    row: u16,
    dock: ColSpan,
    file: &FileDiff,
    FileRow {
        is_active,
        mark,
        full_path,
    }: FileRow,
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

    let mark_w: u16 = if mark.is_some() { 2 } else { 0 };
    let name_avail = dock
        .len
        .saturating_sub(stats_w.saturating_add(5).saturating_add(mark_w));
    let name_fit = if full_path {
        cut::fit_front(usize::from(name_avail), &clean)
    } else {
        cut::fit_back(usize::from(name_avail), base)
    };
    let name_fg = if is_active {
        tokens.inks.ink
    } else {
        clamp_fg_for_bg(tokens.inks.secondary, bg, tokens, MIN_WCAG_CONTRAST_X100)
    };
    let mut name_st = SgrStyle::fg(name_fg).with_bg(bg);
    if is_active {
        name_st = name_st.with_bold();
    }
    if let Some(mark) = mark {
        grid.set(dock.start.saturating_add(2), row, mark, name_st);
    }
    grid.put_str(
        dock.start.saturating_add(2).saturating_add(mark_w),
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

/// `POSITION`: which visible hunk the cursor is at, how far through the hunks that is, and which
/// file.
fn paint_sidebar_position(
    grid: &mut CellGrid,
    state: &SeamState,
    file_count: usize,
    dock: ColSpan,
    top_y: u16,
    tokens: &SemanticTokens,
) {
    let surf = tokens.planes.surface;
    let (hunk, hunks) = hunk_ordinal(&state.vidx, state.nav.active_hunk);
    let meta = format!("hunk {hunk} of {hunks}");
    paint_heading(grid, dock, top_y, ("POSITION", &meta), tokens);

    let width = dock.len.saturating_sub(4);
    let lx = dock.start.saturating_add(2);
    let bps = (hunk as u64)
        .saturating_mul(10_000)
        .checked_div(hunks as u64)
        .unwrap_or(0);
    let fill = SgrStyle::fg(tokens.accents.info).with_bg(surf);
    let track = SgrStyle::fg(tokens.inks.border).with_bg(surf);
    FractionalBar::new(width, bps, fill, track).paint(grid, lx, top_y.saturating_add(1));

    // Files are numbered in rail order.
    let DocumentKind::Diff(ref d) = state.doc else {
        return;
    };
    let order = rail_order(file_count, &d.folds);
    let file = order
        .iter()
        .position(|&f| f == state.nav.sidebar_cursor)
        .map_or(1, |p| p.saturating_add(1));
    // Counted like the TO REVIEW heading; a generated file has no number.
    let review = file_count.saturating_sub(d.folds.generated.len());
    let text = if file <= review {
        format!("file {file} of {review}")
    } else {
        "generated file".to_string()
    };
    let muted_fg = clamp_fg_for_bg(tokens.inks.muted, surf, tokens, MIN_MUTED_CONTRAST_X100);
    grid.put_str(
        lx,
        top_y.saturating_add(2),
        width,
        &text,
        SgrStyle::fg(muted_fg).with_bg(surf),
    );
}
