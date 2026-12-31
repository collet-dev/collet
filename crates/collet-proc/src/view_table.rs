//! Aligned table painters (`AlignedColumns`, `gutter = 2`) for `gauge` process & tree ledgers
//! (`G1`, `G2`), plus shared row/badge/command helpers used by [`crate::view_table_aux`].
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, TermColor};
use collet_tui::{
    AlignedColumnSpec, AlignedColumns, CellGrid, ColSpan, ColumnAlign, FractionalBar, cut,
};

use crate::attribute::GroupKey;
use crate::rates::{irix_to_solaris_bps, ratio_bps};
use crate::schema::SystemSnapshot;
use crate::state::{GaugeState, GaugeTab, SortColumn, VisibleRow};
use crate::types::{CoreCount, ProcessRecord, ProcessRef};
use crate::view_horizon::paint_hline;
use crate::view_summary::{format_bps_1dp, format_bytes_compact};
use crate::view_table_aux::{paint_group_header_row, paint_group_member_row, paint_port_row};

/// Active ledger column geometry mode (varies by tab, dock state, and viewport width).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableMode {
    ProcsFull,
    ProcsCompact,
    GrovesFull,
    GrovesCompact,
    PortsFull,
    PortsCompact,
}

/// Read-only context for painting table headers and rows inside `primary`.
pub(crate) struct TablePaintCtx<'a> {
    pub state: &'a GaugeState,
    pub snap: &'a SystemSnapshot,
    pub primary: ColSpan,
    pub mode: TableMode,
    pub cols: &'a AlignedColumns,
    pub tokens: &'a SemanticTokens,
}

#[derive(Clone, Copy)]
pub(crate) struct CmdStyle {
    pub prefix: SgrStyle,
    pub comm: SgrStyle,
    pub arg: SgrStyle,
}

const PORTS_FULL_SPECS: [AlignedColumnSpec; 7] = [
    AlignedColumnSpec::fixed_left(5),
    AlignedColumnSpec::fixed_right(6),
    AlignedColumnSpec::flex(12, 16, 2, ColumnAlign::Left),
    AlignedColumnSpec::flex(10, 14, 1, ColumnAlign::Left),
    AlignedColumnSpec::fixed_right(6),
    AlignedColumnSpec::fixed_left(7),
    AlignedColumnSpec::flex(12, 0, 4, ColumnAlign::Left),
];
const PORTS_COMPACT_SPECS: [AlignedColumnSpec; 5] = [
    AlignedColumnSpec::fixed_left(5),
    AlignedColumnSpec::fixed_right(6),
    AlignedColumnSpec::flex(9, 15, 2, ColumnAlign::Left),
    AlignedColumnSpec::fixed_right(5),
    AlignedColumnSpec::flex(8, 0, 3, ColumnAlign::Left),
];
const GROVES_FULL_SPECS: [AlignedColumnSpec; 7] = [
    AlignedColumnSpec::flex(22, 34, 3, ColumnAlign::Left),
    AlignedColumnSpec::fixed_left(7),
    AlignedColumnSpec::fixed_right(5),
    AlignedColumnSpec::fixed_right(6),
    AlignedColumnSpec::fixed_right(6),
    AlignedColumnSpec::fixed_right(6),
    AlignedColumnSpec::flex(16, 0, 4, ColumnAlign::Left),
];
const GROVES_COMPACT_SPECS: [AlignedColumnSpec; 4] = [
    AlignedColumnSpec::flex(14, 24, 3, ColumnAlign::Left),
    AlignedColumnSpec::fixed_right(5),
    AlignedColumnSpec::fixed_right(6),
    AlignedColumnSpec::fixed_right(6),
];
const PROCS_FULL_SPECS: [AlignedColumnSpec; 8] = [
    AlignedColumnSpec::fixed_right(6),
    AlignedColumnSpec::fixed_left(6),
    AlignedColumnSpec::flex(10, 17, 1, ColumnAlign::Left),
    AlignedColumnSpec::fixed_right(6),
    AlignedColumnSpec::flex(4, 6, 1, ColumnAlign::Left),
    AlignedColumnSpec::fixed_right(6),
    AlignedColumnSpec::fixed_right(6),
    AlignedColumnSpec::flex(12, 0, 5, ColumnAlign::Left),
];
const PROCS_COMPACT_SPECS: [AlignedColumnSpec; 4] = [
    AlignedColumnSpec::fixed_right(6),
    AlignedColumnSpec::fixed_right(6),
    AlignedColumnSpec::fixed_right(6),
    AlignedColumnSpec::flex(10, 0, 5, ColumnAlign::Left),
];

/// Resolve the active [`TableMode`] and precompute [`AlignedColumns`] (`gutter >= 2`, `left_pad = 2`).
#[must_use]
pub(crate) fn build_table_columns(
    tab: GaugeTab,
    primary: ColSpan,
    _docked: bool,
) -> (TableMode, AlignedColumns) {
    let wide = primary.len >= 90;
    let left_pad = primary.start.saturating_add(2);
    let avail_end = primary.end().saturating_sub(1);
    let (mode, specs): (TableMode, &[AlignedColumnSpec]) = match tab {
        GaugeTab::Ports if wide => (TableMode::PortsFull, &PORTS_FULL_SPECS),
        GaugeTab::Ports => (TableMode::PortsCompact, &PORTS_COMPACT_SPECS),
        GaugeTab::Groups if wide => (TableMode::GrovesFull, &GROVES_FULL_SPECS),
        GaugeTab::Groups => (TableMode::GrovesCompact, &GROVES_COMPACT_SPECS),
        GaugeTab::Flat | GaugeTab::Tree if wide => (TableMode::ProcsFull, &PROCS_FULL_SPECS),
        GaugeTab::Flat | GaugeTab::Tree => (TableMode::ProcsCompact, &PROCS_COMPACT_SPECS),
    };
    (mode, AlignedColumns::new(specs, avail_end, left_pad, 2))
}

pub(crate) fn fill_primary_row(grid: &mut CellGrid, primary: ColSpan, row: u16, style: SgrStyle) {
    let end = primary.end().min(grid.cols());
    let mut c = primary.start;
    while c < end {
        grid.set(c, row, " ", style);
        c = c.saturating_add(1);
    }
}

pub(crate) fn paint_selection_primary(
    grid: &mut CellGrid,
    primary: ColSpan,
    row: u16,
    tokens: &SemanticTokens,
) {
    let sel_st = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.selection);
    fill_primary_row(grid, primary, row, sel_st);
    grid.set(
        primary.start,
        row,
        "▌",
        SgrStyle::fg(tokens.accents.focus).with_bg(tokens.planes.selection),
    );
}

pub(crate) fn put_two_ink_cmd(
    grid: &mut CellGrid,
    span: ColSpan,
    row: u16,
    prefix: &str,
    cmd: &str,
    styles: CmdStyle,
) {
    if span.len == 0 {
        return;
    }
    let clean_cmd = collet_term::sanitize(cmd);
    let mut x = span.start;
    let end = span.end();

    if !prefix.is_empty() {
        let p_avail = end.saturating_sub(x);
        let p_fit = cut::fit_back(usize::from(p_avail), prefix);
        x = x.saturating_add(grid.put_str(x, row, p_avail, &p_fit, styles.prefix));
    }
    if x >= end {
        return;
    }
    let rem = end.saturating_sub(x);
    let (exe, args) = match clean_cmd.find(char::is_whitespace) {
        Some(idx) => (
            clean_cmd.get(..idx).unwrap_or(&clean_cmd),
            clean_cmd.get(idx..).unwrap_or(""),
        ),
        None => (clean_cmd.as_str(), ""),
    };
    let exe_fit = cut::fit_back(usize::from(rem), exe);
    x = x.saturating_add(grid.put_str(x, row, rem, &exe_fit, styles.comm));

    if !args.is_empty() && x < end {
        let arg_rem = end.saturating_sub(x);
        let arg_fit = cut::fit_back(usize::from(arg_rem), args);
        grid.put_str(x, row, arg_rem, &arg_fit, styles.arg);
    }
}

fn grove_badge_color(group: &GroupKey, tokens: &SemanticTokens, selected: bool) -> TermColor {
    if selected {
        return tokens.inks.ink;
    }
    match group {
        GroupKey::Grove(name) if name == "cadence" => tokens.accents.info,
        GroupKey::Grove(_) => tokens.accents.ok,
        GroupKey::Container { .. } => tokens.accents.info,
        _ => tokens.inks.muted,
    }
}

pub(crate) fn paint_grove_cell(
    grid: &mut CellGrid,
    span: ColSpan,
    row: u16,
    group: &GroupKey,
    bg: TermColor,
    selected: bool,
    tokens: &SemanticTokens,
) {
    if span.len == 0 {
        return;
    }
    let is_badge = matches!(group, GroupKey::Grove(_) | GroupKey::Container { .. });
    let fg = grove_badge_color(group, tokens, selected);
    let st = if selected && is_badge {
        SgrStyle::fg(fg).with_bg(bg).with_bold()
    } else {
        SgrStyle::fg(fg).with_bg(bg)
    };
    let text = if is_badge {
        format!("● {}", group.display_name())
    } else {
        group.display_name()
    };
    let fitted = cut::fit_back(usize::from(span.len), &text);
    grid.put_str(span.start, row, span.len, &fitted, st);
}

pub(crate) fn format_io_cell(read_bps: Option<u64>, write_bps: Option<u64>) -> String {
    match (read_bps, write_bps) {
        (None, None) => "—".to_string(),
        (r, w) => {
            let sum = r.unwrap_or(0).saturating_add(w.unwrap_or(0));
            if sum == 0 {
                "—".to_string()
            } else {
                format_bytes_compact(sum)
            }
        }
    }
}

fn header_spec(
    mode: TableMode,
    tab: GaugeTab,
    sort_col: SortColumn,
    desc: bool,
) -> Vec<(String, bool)> {
    let arrow = if desc { "↓" } else { "↑" };
    let plain = |lbl: &str| (lbl.to_string(), false);
    let mark = |lbl: &str, active: bool| -> (String, bool) {
        if active {
            (format!("{lbl} {arrow}"), true)
        } else {
            plain(lbl)
        }
    };
    let cmd_lbl = if tab == GaugeTab::Tree {
        "GENEALOGY (F5)"
    } else {
        "COMMAND"
    };
    match mode {
        TableMode::ProcsFull => vec![
            mark("PID", sort_col == SortColumn::Pid),
            plain("USER"),
            mark("GROVE", sort_col == SortColumn::Grove),
            mark("CPU%", sort_col == SortColumn::Cpu),
            plain("LOAD"),
            mark("MEM", sort_col == SortColumn::Mem),
            mark("IO/s", sort_col == SortColumn::Io),
            plain(cmd_lbl),
        ],
        TableMode::ProcsCompact => vec![
            mark("PID", sort_col == SortColumn::Pid),
            mark("CPU%", sort_col == SortColumn::Cpu),
            mark("MEM", sort_col == SortColumn::Mem),
            plain(cmd_lbl),
        ],
        TableMode::GrovesFull => vec![
            plain("GROUP / PROCESS"),
            plain("KIND"),
            plain("TASKS"),
            mark("CPU%", sort_col == SortColumn::Cpu),
            mark("RSS", sort_col == SortColumn::Mem),
            mark("IO/s", sort_col == SortColumn::Io),
            plain("LIMIT / CGROUP PATH"),
        ],
        TableMode::GrovesCompact => vec![
            plain("GROUP / PROCESS"),
            plain("TASKS"),
            mark("CPU%", sort_col == SortColumn::Cpu),
            mark("RSS", sort_col == SortColumn::Mem),
        ],
        TableMode::PortsFull => vec![
            plain("PROTO"),
            ("PORT ↑".to_string(), true),
            plain("BIND ADDRESS"),
            plain("GROVE"),
            plain("PID"),
            plain("USER"),
            plain("PROCESS / COMMAND"),
        ],
        TableMode::PortsCompact => vec![
            plain("PROTO"),
            ("PORT ↑".to_string(), true),
            plain("BIND"),
            plain("PID"),
            plain("COMMAND"),
        ],
    }
}

/// Paint the aligned table header on `header_y` and hairline separator on `header_y + 1`.
pub(crate) fn paint_table_header(ctx: &TablePaintCtx<'_>, header_y: u16, grid: &mut CellGrid) {
    let bg = ctx.tokens.planes.ground;
    let hdr_st = SgrStyle::fg(ctx.tokens.inks.muted).with_bg(bg).with_bold();
    let active_st = SgrStyle::fg(ctx.tokens.accents.focus)
        .with_bg(bg)
        .with_bold();
    fill_primary_row(grid, ctx.primary, header_y, hdr_st);

    let items = header_spec(
        ctx.mode,
        ctx.state.view.tab,
        ctx.state.view.sort_col,
        ctx.state.view.sort_desc,
    );
    for (idx, (label, is_active)) in items.iter().enumerate() {
        let st = if *is_active { active_st } else { hdr_st };
        ctx.cols.paint_cell(grid, header_y, idx, label, st);
    }
    paint_hline(
        grid,
        ctx.primary.start,
        ctx.primary.len,
        header_y.saturating_add(1),
        SgrStyle::fg(ctx.tokens.inks.border).with_bg(bg),
    );
}

pub(crate) fn proc_cpu_display(
    ctx: &TablePaintCtx<'_>,
    id: ProcessRef,
) -> (Option<u64>, String, String) {
    let pr = ctx
        .state
        .computed
        .proc_rates
        .get(&id)
        .copied()
        .unwrap_or_default();
    let cores = CoreCount::clamped(ctx.snap.host.logical_cpus);
    let cpu_disp = pr.cpu_bps.map(|b| {
        if ctx.state.view.solaris_mode {
            irix_to_solaris_bps(b, cores).as_u64()
        } else {
            b
        }
    });
    let cpu_str = cpu_disp.map_or_else(|| "—".to_string(), format_bps_1dp);
    let io_str = format_io_cell(pr.io_read_bytes_per_sec, pr.io_write_bytes_per_sec);
    (cpu_disp, cpu_str, io_str)
}

pub(crate) fn cpu_value_style(
    cpu_bps: Option<u64>,
    bg: TermColor,
    selected: bool,
    tokens: &SemanticTokens,
) -> SgrStyle {
    let val = cpu_bps.unwrap_or(0);
    if selected {
        let base = SgrStyle::fg(tokens.inks.ink).with_bg(bg);
        if val >= 8_000 { base.with_bold() } else { base }
    } else if val >= 8_000 {
        SgrStyle::fg(tokens.accents.focus).with_bg(bg).with_bold()
    } else if val >= 2_500 {
        SgrStyle::fg(tokens.accents.warn).with_bg(bg)
    } else {
        SgrStyle::fg(tokens.inks.secondary).with_bg(bg)
    }
}

fn paint_load_micro_bar(
    grid: &mut CellGrid,
    span: ColSpan,
    row: u16,
    cpu_bps: Option<u64>,
    bg: TermColor,
    selected: bool,
    tokens: &SemanticTokens,
) {
    let raw = cpu_bps.unwrap_or(0);
    let heat = ratio_bps(raw, 16_000).as_u64();
    let track_st = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    if heat < 200 {
        let mut c = span.start;
        while c < span.end() {
            grid.set(c, row, "·", track_st);
            c = c.saturating_add(1);
        }
        return;
    }
    let fill_fg = if selected || raw >= 8_000 {
        tokens.accents.focus
    } else if raw >= 2_500 {
        tokens.accents.warn
    } else {
        tokens.accents.ok
    };
    FractionalBar::new(span.len, heat, SgrStyle::fg(fill_fg).with_bg(bg), track_st)
        .with_track("·")
        .paint(grid, span.start, row);
}

fn paint_proc_ledger_row(
    ctx: &TablePaintCtx<'_>,
    rec: &ProcessRecord,
    tree_prefix: &str,
    group: &GroupKey,
    y: u16,
    selected: bool,
    grid: &mut CellGrid,
) {
    let bg = if selected {
        paint_selection_primary(grid, ctx.primary, y, ctx.tokens);
        ctx.tokens.planes.selection
    } else {
        let g = ctx.tokens.planes.ground;
        fill_primary_row(
            grid,
            ctx.primary,
            y,
            SgrStyle::fg(ctx.tokens.inks.ink).with_bg(g),
        );
        g
    };
    if ctx.state.marked.contains(&rec.id) && ctx.primary.len > 1 {
        let st = SgrStyle::fg(ctx.tokens.accents.focus)
            .with_bg(bg)
            .with_bold();
        grid.set(ctx.primary.start.saturating_add(1), y, "*", st);
    }
    let (cpu_disp, cpu_str, io_str) = proc_cpu_display(ctx, rec.id);
    let pid_str = rec.id.pid.as_u32().to_string();
    let mem_str = format_bytes_compact(rec.mem.rss_bytes);
    let inks = ctx.tokens.inks;
    let pid_st = if selected {
        SgrStyle::fg(inks.ink).with_bg(bg).with_bold()
    } else {
        SgrStyle::fg(inks.muted).with_bg(bg)
    };
    let sec_st = SgrStyle::fg(if selected { inks.ink } else { inks.secondary }).with_bg(bg);
    let cpu_st = cpu_value_style(cpu_disp, bg, selected, ctx.tokens);
    let comm_st = if selected {
        SgrStyle::fg(inks.ink).with_bg(bg).with_bold()
    } else {
        SgrStyle::fg(inks.ink).with_bg(bg)
    };
    let arg_st = SgrStyle::fg(if selected { inks.secondary } else { inks.muted }).with_bg(bg);
    let cmd_styles = CmdStyle {
        prefix: SgrStyle::fg(inks.muted).with_bg(bg),
        comm: comm_st,
        arg: arg_st,
    };

    if ctx.mode == TableMode::ProcsCompact {
        ctx.cols.paint_cell(grid, y, 0, &pid_str, pid_st);
        ctx.cols.paint_cell(grid, y, 1, &cpu_str, cpu_st);
        ctx.cols.paint_cell(grid, y, 2, &mem_str, sec_st);
        if let Some(c_span) = ctx.cols.span(3) {
            put_two_ink_cmd(grid, c_span, y, tree_prefix, &rec.command, cmd_styles);
        }
        return;
    }

    ctx.cols.paint_cell(grid, y, 0, &pid_str, pid_st);
    ctx.cols.paint_cell(grid, y, 1, &rec.user, sec_st);
    if let Some(g_span) = ctx.cols.span(2) {
        paint_grove_cell(grid, g_span, y, group, bg, selected, ctx.tokens);
    }
    ctx.cols.paint_cell(grid, y, 3, &cpu_str, cpu_st);
    if let Some(l_span) = ctx.cols.span(4) {
        paint_load_micro_bar(grid, l_span, y, cpu_disp, bg, selected, ctx.tokens);
    }
    ctx.cols.paint_cell(grid, y, 5, &mem_str, sec_st);
    ctx.cols.paint_cell(
        grid,
        y,
        6,
        &io_str,
        SgrStyle::fg(ctx.tokens.inks.muted).with_bg(bg),
    );
    if let Some(c_span) = ctx.cols.span(7) {
        put_two_ink_cmd(grid, c_span, y, tree_prefix, &rec.command, cmd_styles);
    }
}

/// Paint one visible row into `grid` using the aligned ledger columns.
pub(crate) fn paint_visible_row(
    ctx: &TablePaintCtx<'_>,
    item: &VisibleRow,
    y: u16,
    selected: bool,
    grid: &mut CellGrid,
) {
    match item {
        VisibleRow::Process {
            id,
            tree_prefix,
            group,
        } => {
            let Some(rec) = ctx.state.find_process(*id) else {
                return;
            };
            if matches!(ctx.mode, TableMode::GrovesFull | TableMode::GrovesCompact) {
                paint_group_member_row(ctx, rec, tree_prefix, y, selected, grid);
            } else {
                paint_proc_ledger_row(ctx, rec, tree_prefix, group, y, selected, grid);
            }
        }
        VisibleRow::GroupHeader { key, expanded } => {
            paint_group_header_row(ctx, key, *expanded, y, selected, grid);
        }
        VisibleRow::Port {
            port_idx,
            owner,
            group,
        } => {
            paint_port_row(ctx, *port_idx, *owner, group.as_ref(), y, selected, grid);
        }
    }
}
