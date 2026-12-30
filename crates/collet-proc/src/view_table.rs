//! Table header, row, and inspector drawer painting helpers for [`crate::view`].

use collet_term::{SemanticTokens, SgrStyle};
use collet_tui::{CellGrid, ColumnSpec, ViewportGeom, cut};

use crate::attribute::GroupKey;
use crate::rates::irix_to_solaris_bps;
use crate::schema::SystemSnapshot;
use crate::state::{GaugeState, GaugeTab, SortColumn, VisibleRow};
use crate::types::CoreCount;
use crate::view_summary::{format_bps_1dp, format_bytes_compact, format_bytes_iec};

/// Read-only context passed into table row painting helpers.
pub(crate) struct RowPaintCtx<'a> {
    pub state: &'a GaugeState,
    pub snap: &'a SystemSnapshot,
    pub widths: &'a [u16],
    pub tokens: &'a SemanticTokens,
}

pub(crate) fn table_specs_for(tab: GaugeTab) -> [ColumnSpec; 7] {
    match tab {
        GaugeTab::Ports => [
            ColumnSpec::fixed(7),
            ColumnSpec::fixed(6),
            ColumnSpec::flex(10, 16, 1),
            ColumnSpec::fixed(7),
            ColumnSpec::flex(6, 10, 1),
            ColumnSpec::flex(12, 24, 2),
            ColumnSpec::flex(12, 0, 4),
        ],
        GaugeTab::Flat | GaugeTab::Tree | GaugeTab::Groups => [
            ColumnSpec::fixed(7),
            ColumnSpec::flex(6, 10, 1),
            ColumnSpec::flex(10, 18, 2),
            ColumnSpec::fixed(7),
            ColumnSpec::fixed(7),
            ColumnSpec::fixed(7),
            ColumnSpec::flex(12, 0, 5),
        ],
    }
}

pub(crate) fn paint_table_header(
    state: &GaugeState,
    y: u16,
    widths: &[u16],
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let hdr_st = SgrStyle::fg(tokens.inks.secondary)
        .with_bg(tokens.planes.raised)
        .with_bold();
    grid.fill_row(y, hdr_st);
    let arrow = if state.view.sort_desc { "▼" } else { "▲" };
    let labels: [&str; 7] = match state.view.tab {
        GaugeTab::Groups => [
            "  TASKS",
            "KIND",
            "GROVE / CGROUP",
            "CPU%",
            "RSS SUM",
            "IO/s",
            "CGROUP / COMMAND",
        ],
        GaugeTab::Ports => [
            "  PROTO",
            "PORT",
            "GROVE / CGROUP",
            "PID",
            "USER",
            "ADDR",
            "COMMAND",
        ],
        GaugeTab::Flat | GaugeTab::Tree => [
            "    PID",
            "USER",
            "GROVE / CGROUP",
            "CPU%",
            "MEM",
            "IO/s",
            "COMMAND",
        ],
    };
    let mut x: u16 = 0;
    for (idx, (&w, &raw_lbl)) in widths.iter().zip(labels.iter()).enumerate() {
        let is_sorted = matches!(
            (idx, state.view.sort_col),
            (0, SortColumn::Pid)
                | (2, SortColumn::Grove)
                | (3, SortColumn::Cpu)
                | (4, SortColumn::Mem)
                | (5, SortColumn::Io)
        );
        let text = if is_sorted {
            format!("{raw_lbl} {arrow}")
        } else {
            raw_lbl.to_string()
        };
        let st = if is_sorted {
            SgrStyle::fg(tokens.accents.focus)
                .with_bg(tokens.planes.raised)
                .with_bold()
        } else {
            hdr_st
        };
        grid.put_str(x, y, w, &cut::fit_back(usize::from(w), &text), st);
        x = x.saturating_add(w).saturating_add(1);
        if x >= geom.cols {
            break;
        }
    }
}

fn format_io_cell(read_bps: Option<u64>, write_bps: Option<u64>) -> String {
    match (read_bps, write_bps) {
        (None, None) => "—".to_string(),
        (r, w) => format_bytes_compact(r.unwrap_or(0).saturating_add(w.unwrap_or(0))),
    }
}

fn format_process_cells(
    ctx: &RowPaintCtx<'_>,
    id: crate::types::ProcessRef,
    tree_prefix: &str,
    group: &GroupKey,
    marker: &str,
) -> Option<([String; 7], bool, bool)> {
    let rec = ctx.state.find_process(id)?;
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
    let cpu_str = cpu_disp.map_or_else(|| "—".into(), format_bps_1dp);
    let hot_cpu = cpu_disp.is_some_and(|b| b >= 2500);
    let is_grove = matches!(group, GroupKey::Grove(_));
    let cells = [
        format!("{marker}{:>6}", rec.id.pid.as_u32()),
        rec.user.clone(),
        group.display_name(),
        format!("{cpu_str:>6}"),
        format!("{:>6}", format_bytes_compact(rec.mem.rss_bytes)),
        format!(
            "{:>6}",
            format_io_cell(pr.io_read_bytes_per_sec, pr.io_write_bytes_per_sec)
        ),
        format!("{tree_prefix}{}", rec.command),
    ];
    Some((cells, hot_cpu, is_grove))
}

fn format_group_cells(
    ctx: &RowPaintCtx<'_>,
    key: &GroupKey,
    expanded: bool,
    marker: &str,
) -> Option<([String; 7], bool, bool)> {
    let g = ctx.state.computed.groups.iter().find(|g| &g.key == key)?;
    let gr = ctx
        .state
        .computed
        .group_rates_map
        .get(key)
        .copied()
        .unwrap_or_default();
    let cpu_str = gr.cpu_bps.map_or_else(|| "—".into(), format_bps_1dp);
    let hot_cpu = gr.cpu_bps.is_some_and(|b| b >= 2500);
    let is_grove = matches!(key, GroupKey::Grove(_));
    let fold = if expanded { "▾" } else { "▸" };
    let cells = [
        format!("{marker}{fold}{:>5}", g.members.len()),
        key.kind_label().to_string(),
        key.display_name(),
        format!("{cpu_str:>6}"),
        format!("{:>6}", format_bytes_compact(g.rss_sum)),
        format!(
            "{:>6}",
            format_io_cell(gr.io_read_bytes_per_sec, gr.io_write_bytes_per_sec)
        ),
        g.cgroup_path.as_str().to_string(),
    ];
    Some((cells, hot_cpu, is_grove))
}

fn format_port_cells(
    ctx: &RowPaintCtx<'_>,
    port_idx: usize,
    owner: Option<crate::types::ProcessRef>,
    group: Option<&GroupKey>,
    marker: &str,
) -> Option<([String; 7], bool, bool)> {
    let row = ctx.snap.tasks.ports.get(port_idx)?;
    let rec = owner.and_then(|id| ctx.state.find_process(id));
    let is_grove = matches!(group, Some(GroupKey::Grove(_)));
    let pid_s = owner.map_or_else(|| "—".to_string(), |o| o.pid.as_u32().to_string());
    let user_s = rec.map_or_else(|| row.uid.to_string(), |r| r.user.clone());
    let grove_s = group.map_or_else(|| "—".to_string(), GroupKey::display_name);
    let cmd_s = rec.map_or_else(|| "—".to_string(), |r| r.command.clone());
    let cells = [
        format!("{marker}{:>6}", row.proto.as_str()),
        format!("{:>5}", row.local_port),
        grove_s,
        format!("{pid_s:>6}"),
        user_s,
        row.local_addr.clone(),
        cmd_s,
    ];
    Some((cells, false, is_grove))
}

pub(crate) fn paint_process_row(
    ctx: &RowPaintCtx<'_>,
    row_item: &VisibleRow,
    y: u16,
    selected: bool,
    grid: &mut CellGrid,
) {
    let base_bg = if selected {
        ctx.tokens.planes.selection
    } else {
        ctx.tokens.planes.ground
    };
    let base_st = SgrStyle::fg(ctx.tokens.inks.ink).with_bg(base_bg);
    let row_st = if selected {
        base_st.with_bold()
    } else {
        base_st
    };
    grid.fill_row(y, row_st);

    let marker = if selected { "▶" } else { " " };
    let formatted = match row_item {
        VisibleRow::Process {
            id,
            tree_prefix,
            group,
        } => format_process_cells(ctx, *id, tree_prefix, group, marker),
        VisibleRow::GroupHeader { key, expanded } => {
            format_group_cells(ctx, key, *expanded, marker)
        }
        VisibleRow::Port {
            port_idx,
            owner,
            group,
        } => format_port_cells(ctx, *port_idx, *owner, group.as_ref(), marker),
    };
    let Some((cells, hot_cpu, is_grove)) = formatted else {
        return;
    };

    let marker_st = SgrStyle::fg(ctx.tokens.accents.focus)
        .with_bg(base_bg)
        .with_bold();
    let grove_st = SgrStyle::fg(ctx.tokens.accents.ok).with_bg(base_bg);
    let mut x: u16 = 0;
    for (idx, (&w, cell)) in ctx.widths.iter().zip(cells.iter()).enumerate() {
        let cell_st = match idx {
            0 if selected => marker_st,
            2 if is_grove => grove_st,
            3 if hot_cpu => marker_st,
            _ => row_st,
        };
        grid.put_str(x, y, w, &cut::fit_back(usize::from(w), cell), cell_st);
        x = x.saturating_add(w).saturating_add(1);
    }
}

pub(crate) fn paint_inspector_drawer(
    state: &GaugeState,
    y_start: u16,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let Some(id) = state.ui.pinned_process else {
        return;
    };
    let Some(rec) = state.find_process(id) else {
        return;
    };
    let hdr_st = SgrStyle::fg(tokens.accents.focus)
        .with_bg(tokens.planes.surface)
        .with_bold();
    let body_st = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.surface);

    let title = format!(
        "─ INSPECTOR · PID {} (start_ticks {}) ─",
        rec.id.pid.as_u32(),
        rec.id.start_ticks.as_u64()
    );
    grid.fill_row(y_start, hdr_st);
    grid.put_str(
        0,
        y_start,
        geom.cols,
        &cut::fit_back(usize::from(geom.cols), &title),
        hdr_st,
    );

    let detail = state.ui.inspector_detail.as_ref().filter(|d| d.id == id);
    let fds = detail
        .and_then(|d| d.open_fds)
        .map_or_else(|| "—".into(), |n| n.to_string());
    let pss = detail
        .and_then(|d| d.smaps)
        .map_or_else(|| "—".into(), |s| format_bytes_iec(s.pss_bytes));
    let cwd = detail.and_then(|d| d.cwd.as_deref()).unwrap_or("—");

    let lines = [
        format!(" cmdline  {}", rec.command),
        format!(
            " identity pid {} · ppid {} · pgid {} · uid {} ({}) · state {} · nice {} · threads {} · fds {}",
            rec.id.pid.as_u32(),
            rec.ppid
                .map_or_else(|| "0".into(), |p| p.as_u32().to_string()),
            rec.pgid,
            rec.uid,
            rec.user,
            rec.state.code(),
            rec.timing.nice,
            rec.timing.threads,
            fds,
        ),
        format!(" cgroup   {}", rec.cgroup.as_str()),
        format!(
            " memory   rss {} · pss {} · shared {} · swap {} · cwd {}",
            format_bytes_iec(rec.mem.rss_bytes),
            pss,
            format_bytes_iec(rec.mem.shared_bytes),
            rec.mem
                .swap_bytes
                .map_or_else(|| "—".into(), format_bytes_iec),
            cwd,
        ),
    ];
    for (offset, line) in lines.iter().enumerate() {
        let row = y_start
            .saturating_add(1)
            .saturating_add(u16::try_from(offset).unwrap_or(0));
        if row >= geom.rows.saturating_sub(1) {
            break;
        }
        grid.fill_row(row, body_st);
        grid.put_str(
            0,
            row,
            geom.cols,
            &cut::fit_back(usize::from(geom.cols), line),
            body_st,
        );
    }
}
