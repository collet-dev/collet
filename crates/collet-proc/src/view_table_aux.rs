//! Auxiliary aligned table row painters for `G3a` Grove Observatory (`G`) and `G3b` `F6` Ports.
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, TermColor};
use collet_tui::{CellGrid, ColSpan, FractionalBar, cut};

use crate::attribute::{GroupKey, GroupRollup};
use crate::rates::ratio_bps;
use crate::schema::SystemSnapshot;
use crate::state::{GaugeState, VisibleRow};
use crate::types::{ProcessRecord, ProcessRef};
use crate::view_summary::{format_bps_1dp, format_bytes_compact};
use crate::view_table::{
    CmdStyle, TableMode, TablePaintCtx, cpu_value_style, fill_primary_row, format_io_cell,
    paint_grove_cell, paint_selection_primary, proc_cpu_display, put_two_ink_cmd,
};

fn is_wildcard_bind(addr: &str) -> bool {
    matches!(addr, "0.0.0.0" | "::" | "*")
}

fn is_loopback_bind(addr: &str) -> bool {
    addr == "::1" || addr == "127.0.0.1" || addr.starts_with("127.")
}

fn group_header_label_and_color(
    key: &GroupKey,
    expanded: bool,
    selected: bool,
    tokens: &SemanticTokens,
) -> (String, TermColor) {
    let fold = if expanded { "▾ " } else { "▸ " };
    let label = match key {
        GroupKey::Grove(name) => format!("{fold}grove:{name}"),
        GroupKey::Container { .. } => format!("{fold}{}", key.display_name()),
        GroupKey::Unit(name) => format!("{fold}slice:{name}"),
        GroupKey::App(name) => format!("{fold}app:{name}"),
        GroupKey::Host => format!("{fold}host"),
    };
    let fg = if selected {
        tokens.inks.ink
    } else {
        match key {
            GroupKey::Grove(name) if name == "cadence" => tokens.accents.info,
            GroupKey::Grove(_) => tokens.accents.ok,
            GroupKey::Container { .. } => tokens.accents.info,
            _ => tokens.inks.secondary,
        }
    };
    (label, fg)
}

fn paint_group_limit_cell(
    ctx: &TablePaintCtx<'_>,
    g: &GroupRollup,
    lim_span: ColSpan,
    y: u16,
    bar_style: SgrStyle,
    selected: bool,
    grid: &mut CellGrid,
) {
    let bg = bar_style.bg;
    let path_st = SgrStyle::fg(if selected {
        ctx.tokens.inks.secondary
    } else {
        ctx.tokens.inks.muted
    })
    .with_bg(bg);
    let cg_max = ctx
        .snap
        .tasks
        .cgroup_stats
        .get(&g.cgroup_path)
        .and_then(|s| s.memory_max_bytes);
    let Some(limit) = cg_max.filter(|&l| l > 0 && lim_span.len >= 20) else {
        ctx.cols
            .paint_cell(grid, y, 6, g.cgroup_path.as_str(), path_st);
        return;
    };
    let bps = ratio_bps(g.rss_sum, limit).as_u64();
    let bar_len: u16 = if lim_span.len >= 34 { 14 } else { 10 };
    FractionalBar::new(
        bar_len,
        bps,
        bar_style,
        SgrStyle::fg(ctx.tokens.inks.border).with_bg(bg),
    )
    .paint(grid, lim_span.start, y);
    let leaf = g.cgroup_path.segments().last().map_or("/", String::as_str);
    let txt = format!(
        " {}% of {} · /{leaf}",
        bps / 100,
        format_bytes_compact(limit)
    );
    let rem = lim_span.len.saturating_sub(bar_len);
    grid.put_str(
        lim_span.start.saturating_add(bar_len),
        y,
        rem,
        &cut::fit_back(usize::from(rem), &txt),
        path_st,
    );
}

/// Paint a collapsible `▾`/`▸` group rollup header row (`G3a`).
pub(crate) fn paint_group_header_row(
    ctx: &TablePaintCtx<'_>,
    key: &GroupKey,
    expanded: bool,
    y: u16,
    selected: bool,
    grid: &mut CellGrid,
) {
    let Some(g) = ctx.state.computed.groups.iter().find(|g| &g.key == key) else {
        return;
    };
    let gr = ctx
        .state
        .computed
        .group_rates_map
        .get(key)
        .copied()
        .unwrap_or_default();
    let bg = if selected {
        paint_selection_primary(grid, ctx.primary, y, ctx.tokens);
        ctx.tokens.planes.selection
    } else {
        let s = ctx.tokens.planes.surface;
        fill_primary_row(
            grid,
            ctx.primary,
            y,
            SgrStyle::fg(ctx.tokens.inks.ink).with_bg(s),
        );
        s
    };

    let (label, label_fg) = group_header_label_and_color(key, expanded, selected, ctx.tokens);
    let label_st = SgrStyle::fg(label_fg).with_bg(bg).with_bold();
    let tasks_s = g.members.len().to_string();
    let cpu_str = gr.cpu_bps.map_or_else(|| "—".to_string(), format_bps_1dp);
    let rss_s = format_bytes_compact(g.rss_sum);
    let io_s = format_io_cell(gr.io_read_bytes_per_sec, gr.io_write_bytes_per_sec);
    let tasks_st = SgrStyle::fg(if selected {
        ctx.tokens.inks.ink
    } else {
        ctx.tokens.inks.muted
    })
    .with_bg(bg);
    let cpu_st = cpu_value_style(gr.cpu_bps, bg, selected, ctx.tokens);
    let rss_st = SgrStyle::fg(if selected {
        ctx.tokens.inks.ink
    } else {
        ctx.tokens.inks.secondary
    })
    .with_bg(bg);
    let muted_st = SgrStyle::fg(ctx.tokens.inks.muted).with_bg(bg);

    if ctx.mode == TableMode::GrovesCompact {
        ctx.cols.paint_cell(grid, y, 0, &label, label_st);
        ctx.cols.paint_cell(grid, y, 1, &tasks_s, tasks_st);
        ctx.cols.paint_cell(grid, y, 2, &cpu_str, cpu_st);
        ctx.cols.paint_cell(grid, y, 3, &rss_s, rss_st);
        return;
    }

    let kind_st = SgrStyle::fg(if selected {
        ctx.tokens.inks.secondary
    } else if matches!(key, GroupKey::Grove(_)) {
        label_fg
    } else {
        ctx.tokens.inks.muted
    })
    .with_bg(bg);
    ctx.cols.paint_cell(grid, y, 0, &label, label_st);
    ctx.cols.paint_cell(grid, y, 1, key.kind_label(), kind_st);
    ctx.cols.paint_cell(grid, y, 2, &tasks_s, tasks_st);
    ctx.cols.paint_cell(grid, y, 3, &cpu_str, cpu_st);
    ctx.cols.paint_cell(grid, y, 4, &rss_s, rss_st);
    ctx.cols.paint_cell(grid, y, 5, &io_s, muted_st);
    if let Some(lim_span) = ctx.cols.span(6) {
        let bar_fg = if selected {
            ctx.tokens.accents.focus
        } else {
            label_fg
        };
        paint_group_limit_cell(
            ctx,
            g,
            lim_span,
            y,
            SgrStyle::fg(bar_fg).with_bg(bg),
            selected,
            grid,
        );
    }
}

/// Paint an indented `├`/`└` member process row inside an expanded grove (`G3a`).
pub(crate) fn paint_group_member_row(
    ctx: &TablePaintCtx<'_>,
    rec: &ProcessRecord,
    branch: &str,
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

    let (cpu_disp, cpu_str, io_str) = proc_cpu_display(ctx, rec.id);
    let rss_s = format_bytes_compact(rec.mem.rss_bytes);
    let cpu_st = cpu_value_style(cpu_disp, bg, selected, ctx.tokens);
    let rss_st = SgrStyle::fg(if selected {
        ctx.tokens.inks.ink
    } else {
        ctx.tokens.inks.secondary
    })
    .with_bg(bg);
    let muted_st = SgrStyle::fg(ctx.tokens.inks.muted).with_bg(bg);

    if let Some(span0) = ctx.cols.span(0) {
        let prefix = format!("  {branch}{} ", rec.id.pid.as_u32());
        let comm_st = if selected {
            SgrStyle::fg(ctx.tokens.inks.ink).with_bg(bg).with_bold()
        } else {
            SgrStyle::fg(ctx.tokens.inks.ink).with_bg(bg)
        };
        put_two_ink_cmd(
            grid,
            span0,
            y,
            &prefix,
            &rec.comm,
            CmdStyle {
                prefix: muted_st,
                comm: comm_st,
                arg: muted_st,
            },
        );
    }

    if ctx.mode == TableMode::GrovesCompact {
        ctx.cols.paint_cell(grid, y, 2, &cpu_str, cpu_st);
        ctx.cols.paint_cell(grid, y, 3, &rss_s, rss_st);
        return;
    }

    ctx.cols.paint_cell(grid, y, 3, &cpu_str, cpu_st);
    ctx.cols.paint_cell(grid, y, 4, &rss_s, rss_st);
    ctx.cols.paint_cell(grid, y, 5, &io_str, muted_st);
    let args = rec
        .command
        .find(char::is_whitespace)
        .and_then(|idx| rec.command.get(idx..))
        .map(str::trim_start)
        .filter(|s| !s.is_empty())
        .unwrap_or(&rec.command);
    let arg_st = SgrStyle::fg(if selected {
        ctx.tokens.inks.secondary
    } else {
        ctx.tokens.inks.muted
    })
    .with_bg(bg);
    ctx.cols.paint_cell(grid, y, 6, args, arg_st);
}

struct PortRowStyles {
    proto: SgrStyle,
    port: SgrStyle,
    addr: SgrStyle,
    pid: SgrStyle,
    user: SgrStyle,
    cmd: CmdStyle,
}

fn port_row_styles(
    proto_s: &str,
    addr: &str,
    bg: TermColor,
    selected: bool,
    tokens: &SemanticTokens,
) -> PortRowStyles {
    let proto_fg = if selected {
        tokens.inks.ink
    } else if proto_s.starts_with("udp") {
        tokens.accents.warn
    } else {
        tokens.accents.info
    };
    let addr_fg = if selected {
        tokens.inks.ink
    } else if is_wildcard_bind(addr) {
        tokens.accents.warn
    } else if is_loopback_bind(addr) {
        tokens.accents.ok
    } else {
        tokens.inks.secondary
    };
    let ink = SgrStyle::fg(tokens.inks.ink).with_bg(bg);
    let sec = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let muted = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    PortRowStyles {
        proto: SgrStyle::fg(proto_fg).with_bg(bg),
        port: ink.with_bold(),
        addr: SgrStyle::fg(addr_fg).with_bg(bg),
        pid: if selected { ink } else { muted },
        user: if selected { ink } else { sec },
        cmd: CmdStyle {
            prefix: muted,
            comm: if selected { ink.with_bold() } else { ink },
            arg: if selected { sec } else { muted },
        },
    }
}

/// Paint a listening/bound socket row (`G3b` `F6` Ports) with wildcard vs loopback tinting.
pub(crate) fn paint_port_row(
    ctx: &TablePaintCtx<'_>,
    port_idx: usize,
    owner: Option<ProcessRef>,
    group: Option<&GroupKey>,
    y: u16,
    selected: bool,
    grid: &mut CellGrid,
) {
    let Some(row) = ctx.snap.tasks.ports.get(port_idx) else {
        return;
    };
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

    let rec = owner.and_then(|id| ctx.state.find_process(id));
    let proto_s = row.proto.as_str();
    let st = port_row_styles(proto_s, &row.local_addr, bg, selected, ctx.tokens);
    let port_s = row.local_port.to_string();
    let pid_s = owner.map_or_else(|| "—".to_string(), |o| o.pid.as_u32().to_string());
    let user_s = rec.map_or_else(|| row.uid.to_string(), |r| r.user.clone());
    let cmd_s = rec.map_or("—", |r| r.command.as_str());

    ctx.cols.paint_cell(grid, y, 0, proto_s, st.proto);
    ctx.cols.paint_cell(grid, y, 1, &port_s, st.port);
    ctx.cols.paint_cell(grid, y, 2, &row.local_addr, st.addr);

    if ctx.mode == TableMode::PortsCompact {
        ctx.cols.paint_cell(grid, y, 3, &pid_s, st.pid);
        if let Some(c_span) = ctx.cols.span(4) {
            put_two_ink_cmd(grid, c_span, y, "", cmd_s, st.cmd);
        }
        return;
    }

    if let Some(g_span) = ctx.cols.span(3) {
        if let Some(gk) = group {
            paint_grove_cell(grid, g_span, y, gk, bg, selected, ctx.tokens);
        } else {
            ctx.cols.paint_cell(
                grid,
                y,
                3,
                "—",
                SgrStyle::fg(ctx.tokens.inks.muted).with_bg(bg),
            );
        }
    }
    ctx.cols.paint_cell(grid, y, 4, &pid_s, st.pid);
    ctx.cols.paint_cell(grid, y, 5, &user_s, st.user);
    if let Some(c_span) = ctx.cols.span(6) {
        put_two_ink_cmd(grid, c_span, y, "", cmd_s, st.cmd);
    }
}

/// Paint the bottom socket-inode → `(pid, start_ticks)` provenance line for `F6` Ports (`G3b`).
pub(crate) fn paint_port_provenance(
    state: &GaugeState,
    snap: &SystemSnapshot,
    rows: &[VisibleRow],
    row_y: u16,
    primary: ColSpan,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) {
    let Some(VisibleRow::Port {
        port_idx,
        owner,
        group,
    }) = rows.get(state.ui.scroll.cursor)
    else {
        return;
    };
    let Some(port_row) = snap.tasks.ports.get(*port_idx) else {
        return;
    };
    let bg = tokens.planes.ground;
    let dot_fg = if is_wildcard_bind(&port_row.local_addr) {
        tokens.accents.warn
    } else {
        tokens.accents.ok
    };
    let detail = match owner {
        Some(o) => {
            let grp = group
                .as_ref()
                .map_or_else(|| "host".to_string(), GroupKey::display_name);
            format!(
                "Socket :{} resolves via inode {} → PID {} (pidfd start {} · {grp}).",
                port_row.local_port,
                port_row.inode,
                o.pid.as_u32(),
                o.start_ticks.as_u64()
            )
        }
        None => format!(
            "Socket :{} (inode {}) has no visible user process owner.",
            port_row.local_port, port_row.inode
        ),
    };
    let x = primary.start.saturating_add(2);
    let avail = primary.len.saturating_sub(5);
    if avail < 8 {
        return;
    }
    grid.put_str(x, row_y, 2, "● ", SgrStyle::fg(dot_fg).with_bg(bg));
    grid.put_str(
        x.saturating_add(2),
        row_y,
        avail,
        &cut::fit_back(usize::from(avail), &detail),
        SgrStyle::fg(tokens.inks.muted).with_bg(bg),
    );
}
