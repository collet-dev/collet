//! Live Process Dossier painter (`G2` docked right-hand `planes.surface` pane via `SplitDock`
//! at `>= 104` cols).
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, display_width_sanitized};
use collet_tui::{
    CellGrid, ColSpan, FractionalBar, HankoStamp, RuledHeading, Sparkline, cut, paint_divider,
};

use crate::attribute::{GroupKey, assign_group};
use crate::rates::ratio_bps;
use crate::schema::SystemSnapshot;
use crate::signal::SignalBarState;
use crate::state::GaugeState;
use crate::types::ProcessRecord;
use crate::view::GaugeHankoSpan;
use crate::view_horizon::put_right;
use crate::view_summary::{format_bps_1dp, format_bytes_iec};

/// Minimum terminal columns for side-by-side `G2` Split Atelier + Docked Process Dossier.
pub const DOSSIER_MIN_COLS: u16 = 104;
/// Standard width of the docked right-hand `planes.surface` Process Dossier (`104..=155` cols).
pub const DOSSIER_DOCK_COLS: u16 = 46;
/// Wide width of the docked right-hand `planes.surface` Process Dossier (`>= 156` cols).
pub const DOSSIER_WIDE_DOCK_COLS: u16 = 52;

/// Shared geometry and theme context for painting the docked `G2` Process Dossier (`6` fields).
pub(crate) struct DossierCtx<'a> {
    pub state: &'a GaugeState,
    pub snap: &'a SystemSnapshot,
    pub dock: ColSpan,
    pub top_y: u16,
    pub bottom_y: u16,
    pub tokens: &'a SemanticTokens,
}

impl DossierCtx<'_> {
    const fn ix(&self) -> u16 {
        self.dock.start.saturating_add(2)
    }

    const fn iw(&self) -> u16 {
        self.dock.len.saturating_sub(4)
    }

    const fn right_excl(&self) -> u16 {
        self.dock.end().saturating_sub(2)
    }

    const fn head_y(&self) -> u16 {
        if self.bottom_y.saturating_sub(self.top_y) >= 24 {
            self.top_y.saturating_add(1)
        } else {
            self.top_y
        }
    }

    const fn sig_top(&self) -> u16 {
        if self.bottom_y.saturating_sub(self.top_y) >= 24 {
            self.bottom_y.saturating_sub(4)
        } else {
            self.bottom_y.saturating_sub(3)
        }
    }
}

fn paint_dossier_heading(
    ctx: &DossierCtx<'_>,
    y: u16,
    label: &str,
    meta: Option<&str>,
    grid: &mut CellGrid,
) {
    let w = if meta.is_some() {
        ctx.iw()
            .saturating_add(1)
            .min(ctx.dock.end().saturating_sub(ctx.ix()))
    } else {
        ctx.iw()
    };
    RuledHeading {
        label,
        meta,
        bg: ctx.tokens.planes.surface,
    }
    .paint(grid, ctx.ix(), y, w, ctx.tokens);
}

fn normalized_proc_history(state: &GaugeState, id: crate::types::ProcessRef, cur: u64) -> Vec<u64> {
    let raw: Vec<u64> = state
        .history
        .proc_cpu_bps
        .get(&id)
        .map(|dq| dq.iter().copied().collect())
        .unwrap_or_else(|| vec![cur]);
    let peak = raw.iter().copied().max().unwrap_or(10_000).max(10_000);
    raw.into_iter()
        .map(|v| ratio_bps(v, peak).as_u64())
        .collect()
}

fn fill_rect(grid: &mut CellGrid, col: u16, row: u16, width: u16, height: u16, style: SgrStyle) {
    let r_end = row.saturating_add(height).min(grid.rows());
    let c_end = col.saturating_add(width).min(grid.cols());
    let mut r = row;
    while r < r_end {
        let mut c = col;
        while c < c_end {
            grid.set(c, r, " ", style);
            c = c.saturating_add(1);
        }
        r = r.saturating_add(1);
    }
}

fn paint_dossier_identity(ctx: &DossierCtx<'_>, rec: &ProcessRecord, grid: &mut CellGrid) {
    let bg = ctx.tokens.planes.surface;
    let muted_st = SgrStyle::fg(ctx.tokens.inks.muted).with_bg(bg);
    let sec_st = SgrStyle::fg(ctx.tokens.inks.secondary).with_bg(bg);
    let ix = ctx.ix();
    let iw = ctx.iw();

    let cpu_bps = ctx
        .state
        .computed
        .proc_rates
        .get(&rec.id)
        .and_then(|r| r.cpu_bps)
        .unwrap_or(0);
    let cpu_txt = format!("{}%", format_bps_1dp(cpu_bps));
    let cpu_w = u16::try_from(display_width_sanitized(&cpu_txt)).unwrap_or(6);

    let y_cpu = ctx.head_y().saturating_add(2);
    grid.put_str(ix, y_cpu, 7, "CPU 60s", muted_st);
    let spark_w = iw.saturating_sub(8).saturating_sub(cpu_w).saturating_sub(2);
    let samples = normalized_proc_history(ctx.state, rec.id, cpu_bps);
    Sparkline::new(
        &samples,
        SgrStyle::fg(ctx.tokens.accents.ok).with_bg(bg),
        SgrStyle::fg(ctx.tokens.accents.warn).with_bg(bg),
        SgrStyle::fg(ctx.tokens.accents.focus).with_bg(bg),
    )
    .paint(grid, ix.saturating_add(8), y_cpu, spark_w);
    let cpu_fg = if cpu_bps >= 8_000 {
        ctx.tokens.accents.focus
    } else if cpu_bps >= 2_500 {
        ctx.tokens.accents.warn
    } else {
        ctx.tokens.inks.ink
    };
    put_right(
        grid,
        ctx.right_excl(),
        y_cpu,
        &cpu_txt,
        SgrStyle::fg(cpu_fg).with_bg(bg).with_bold(),
    );

    let group = assign_group(&rec.cgroup, &ctx.snap.tasks.grove_hints);
    let y_grv = ctx.head_y().saturating_add(4);
    grid.put_str(ix, y_grv, 7, "grove  ", muted_st);
    let (g_label, g_style) = match &group {
        GroupKey::Grove(name) => (
            format!("● {name}"),
            SgrStyle::fg(ctx.tokens.accents.ok).with_bg(bg).with_bold(),
        ),
        GroupKey::Container { .. } => (
            format!("● {}", group.display_name()),
            SgrStyle::fg(ctx.tokens.accents.info)
                .with_bg(bg)
                .with_bold(),
        ),
        _ => (group.display_name(), sec_st),
    };
    let sched = format!(
        "{} · {} thr · ni {}",
        rec.state.code(),
        rec.timing.threads,
        rec.timing.nice
    );
    let sched_w = u16::try_from(display_width_sanitized(&sched)).unwrap_or(0);
    let g_avail = iw
        .saturating_sub(8)
        .saturating_sub(sched_w.saturating_add(1));
    grid.put_str(
        ix.saturating_add(8),
        y_grv,
        g_avail,
        &cut::fit_back(usize::from(g_avail), &g_label),
        g_style,
    );
    put_right(grid, ctx.right_excl(), y_grv, &sched, sec_st);

    let y_pidfd = ctx.head_y().saturating_add(5);
    grid.put_str(ix, y_pidfd, 7, "pidfd  ", muted_st);
    let ppid_s = rec
        .ppid
        .map_or_else(|| "0".to_string(), |p| p.as_u32().to_string());
    let pidfd_s = format!(
        "start {} · ppid {ppid_s} · pgid {}",
        rec.id.start_ticks.as_u64(),
        rec.pgid
    );
    grid.put_str(
        ix.saturating_add(8),
        y_pidfd,
        iw.saturating_sub(8),
        &cut::fit_back(usize::from(iw.saturating_sub(8)), &pidfd_s),
        sec_st,
    );

    let detail = ctx
        .state
        .ui
        .inspector_detail
        .as_ref()
        .filter(|d| d.id == rec.id);
    let fd_str = detail
        .and_then(|d| d.open_fds)
        .map_or_else(|| "—".to_string(), |n| format!("{n} open fds"));
    let y_own = ctx.head_y().saturating_add(6);
    grid.put_str(ix, y_own, 7, "owner  ", muted_st);
    let own_s = format!("{} ({}) · {fd_str}", rec.user, rec.uid);
    grid.put_str(
        ix.saturating_add(8),
        y_own,
        iw.saturating_sub(8),
        &cut::fit_back(usize::from(iw.saturating_sub(8)), &own_s),
        sec_st,
    );
}

fn paint_dossier_cgroup(
    ctx: &DossierCtx<'_>,
    rec: &ProcessRecord,
    sig_top: u16,
    grid: &mut CellGrid,
) {
    let y_cg = ctx.head_y().saturating_add(8);
    if y_cg.saturating_add(2) >= sig_top {
        return;
    }
    let bg = ctx.tokens.planes.surface;
    let ix = ctx.ix();
    let iw = ctx.iw();
    let muted_st = SgrStyle::fg(ctx.tokens.inks.muted).with_bg(bg);
    let ink_st = SgrStyle::fg(ctx.tokens.inks.ink).with_bg(bg);
    paint_dossier_heading(ctx, y_cg, "CGROUP v2", None, grid);
    let path = rec.cgroup.as_str();
    let cap = usize::from(iw);
    if display_width_sanitized(path) <= cap {
        grid.put_str(ix, y_cg.saturating_add(1), iw, path, ink_st);
        return;
    }
    let split_at = path
        .rfind('/')
        .filter(|&p| p > 0 && p < cap)
        .unwrap_or_else(|| path.len().min(cap));
    let first = path.get(..split_at).unwrap_or(path);
    let rest = path.get(split_at..).unwrap_or("");
    grid.put_str(
        ix,
        y_cg.saturating_add(1),
        iw,
        &cut::fit_back(cap, first),
        muted_st,
    );
    grid.put_str(
        ix,
        y_cg.saturating_add(2),
        iw,
        &cut::fit_back(cap, rest),
        ink_st,
    );
}

fn paint_dossier_mem_and_cmd(
    ctx: &DossierCtx<'_>,
    rec: &ProcessRecord,
    sig_top: u16,
    grid: &mut CellGrid,
) {
    let bg = ctx.tokens.planes.surface;
    let ix = ctx.ix();
    let iw = ctx.iw();
    let muted_st = SgrStyle::fg(ctx.tokens.inks.muted).with_bg(bg);
    let ink_st = SgrStyle::fg(ctx.tokens.inks.ink).with_bg(bg);
    let sec_st = SgrStyle::fg(ctx.tokens.inks.secondary).with_bg(bg);
    let track_st = SgrStyle::fg(ctx.tokens.inks.border).with_bg(bg);
    let detail = ctx
        .state
        .ui
        .inspector_detail
        .as_ref()
        .filter(|d| d.id == rec.id);

    let y_mem = ctx.head_y().saturating_add(12);
    if y_mem.saturating_add(5) <= sig_top {
        let pss_b = detail
            .and_then(|d| d.smaps)
            .map_or(rec.mem.rss_bytes, |s| s.pss_bytes);
        let rss_b = rec.mem.rss_bytes;
        let shr_b = rec.mem.shared_bytes;
        let swp_b = rec.mem.swap_bytes.unwrap_or(0);
        let scale = pss_b.max(rss_b).max(shr_b).max(swp_b).max(1);

        paint_dossier_heading(ctx, y_mem, "MEMORY", Some("smaps_rollup"), grid);

        let rows: [(&str, u64, SgrStyle, SgrStyle); 4] = [
            (
                "PSS",
                pss_b,
                ink_st.with_bold(),
                SgrStyle::fg(ctx.tokens.accents.info).with_bg(bg),
            ),
            ("RSS", rss_b, sec_st, sec_st),
            ("SHR", shr_b, sec_st, muted_st),
            ("SWP", swp_b, sec_st, muted_st),
        ];
        let bar_w = iw.saturating_sub(15);
        for (idx, (lbl, bytes, val_st, fill_st)) in rows.into_iter().enumerate() {
            let y = y_mem
                .saturating_add(1)
                .saturating_add(u16::try_from(idx).unwrap_or(0));
            if y >= sig_top {
                break;
            }
            grid.put_str(ix, y, 3, lbl, muted_st);
            let val_s = format!("{:>8}", format_bytes_iec(bytes));
            grid.put_str(ix.saturating_add(5), y, 9, &val_s, val_st);
            if bar_w >= 4 {
                let bps = ratio_bps(bytes, scale).as_u64();
                FractionalBar::new(bar_w, bps, fill_st, track_st).paint(
                    grid,
                    ix.saturating_add(15),
                    y,
                );
            }
        }
    }

    let y_cmd = ctx.head_y().saturating_add(18);
    if y_cmd.saturating_add(2) < sig_top {
        let fd_meta = detail.and_then(|d| d.open_fds).map(|n| format!("{n} open"));
        paint_dossier_heading(ctx, y_cmd, "CMD & FDs", fd_meta.as_deref(), grid);
        grid.put_str(
            ix,
            y_cmd.saturating_add(1),
            iw,
            &cut::fit_back(usize::from(iw), &rec.command),
            sec_st,
        );
        if let Some(cwd) = detail.and_then(|d| d.cwd.as_deref()) {
            let cwd_line = format!("cwd  {cwd}");
            grid.put_str(
                ix,
                y_cmd.saturating_add(2),
                iw,
                &cut::fit_back(usize::from(iw), &cwd_line),
                muted_st,
            );
        }
    }
}

fn paint_dossier_signal_dock(
    ctx: &DossierCtx<'_>,
    rec: &ProcessRecord,
    signal_bar: Option<&SignalBarState>,
    hanko_spans: &mut Vec<GaugeHankoSpan>,
    grid: &mut CellGrid,
) {
    if ctx.bottom_y < 4 {
        return;
    }
    let y0 = ctx.sig_top();
    let ix = ctx.ix();
    let iw = ctx.iw();

    if let Some(bar) = signal_bar {
        let raised = ctx.tokens.planes.raised;
        let raised_st = SgrStyle::fg(ctx.tokens.inks.ink).with_bg(raised);
        fill_rect(grid, ctx.dock.start, y0, ctx.dock.len, 3, raised_st);
        grid.set(
            ctx.dock.start,
            y0,
            "▌",
            SgrStyle::fg(ctx.tokens.accents.focus).with_bg(raised),
        );
        grid.put_str(
            ix,
            y0,
            20,
            "PIDFD SIGNAL ARMED",
            SgrStyle::fg(ctx.tokens.accents.focus)
                .with_bg(raised)
                .with_bold(),
        );
        let badge_txt = format!("{} SIG{}", bar.signal.number(), bar.signal.label());
        let stamp = HankoStamp::focus(&badge_txt, ctx.tokens);
        let sw = stamp.width();
        if ctx.right_excl() >= ix.saturating_add(19).saturating_add(sw) {
            let sx = ctx.right_excl().saturating_sub(sw);
            let painted = stamp.paint(grid, sx, y0);
            hanko_spans.push(GaugeHankoSpan {
                row: y0,
                start_col: sx,
                len: painted,
            });
        }
        let line1 = format!(
            "verified start {} · zero PID reuse",
            bar.target.start_ticks.as_u64()
        );
        grid.put_str(
            ix,
            y0.saturating_add(1),
            iw,
            &cut::fit_back(usize::from(iw), &line1),
            SgrStyle::fg(ctx.tokens.inks.secondary).with_bg(raised),
        );
        grid.put_str(
            ix,
            y0.saturating_add(2),
            iw,
            &cut::fit_back(usize::from(iw), "↵ confirm · ←/→ signal · c cgroup.kill"),
            SgrStyle::fg(ctx.tokens.inks.secondary).with_bg(raised),
        );
    } else {
        let bg = ctx.tokens.planes.surface;
        paint_dossier_heading(ctx, y0, "SAFE SIGNAL (pidfd)", Some("k / F9"), grid);
        let bound = format!(
            "Target bound to ({}, start {}).",
            rec.id.pid.as_u32(),
            rec.id.start_ticks.as_u64()
        );
        grid.put_str(
            ix,
            y0.saturating_add(1),
            iw,
            &cut::fit_back(usize::from(iw), &bound),
            SgrStyle::fg(ctx.tokens.inks.muted).with_bg(bg),
        );
        let hint = format!("k SIGTERM · p PGID {} · c cgroup.kill", rec.pgid);
        grid.put_str(
            ix,
            y0.saturating_add(2),
            iw,
            &cut::fit_back(usize::from(iw), &hint),
            SgrStyle::fg(ctx.tokens.inks.secondary).with_bg(bg),
        );
    }
}

/// Paint the docked right-hand `planes.surface` Process Dossier (`G2`, `>= 104` cols).
pub(crate) fn paint_docked_dossier(
    ctx: &DossierCtx<'_>,
    divider_col: u16,
    hanko_spans: &mut Vec<GaugeHankoSpan>,
    grid: &mut CellGrid,
) {
    paint_divider(
        grid,
        divider_col,
        ctx.top_y,
        ctx.bottom_y,
        SgrStyle::fg(ctx.tokens.inks.border).with_bg(ctx.tokens.planes.ground),
    );
    let bg = ctx.tokens.planes.surface;
    fill_rect(
        grid,
        ctx.dock.start,
        ctx.top_y,
        ctx.dock.len,
        ctx.bottom_y.saturating_sub(ctx.top_y),
        SgrStyle::fg(ctx.tokens.inks.ink).with_bg(bg),
    );

    let Some(id) = ctx.state.ui.pinned_process else {
        paint_dossier_heading(
            ctx,
            ctx.head_y(),
            "DOSSIER",
            Some("no process selected"),
            grid,
        );
        return;
    };
    let Some(rec) = ctx.state.find_process(id) else {
        return;
    };

    let heading = format!("DOSSIER · {}", rec.comm);
    let pid_meta = format!("PID {}", rec.id.pid.as_u32());
    paint_dossier_heading(ctx, ctx.head_y(), &heading, Some(&pid_meta), grid);

    paint_dossier_identity(ctx, rec, grid);
    let sig_top = ctx.sig_top();
    paint_dossier_cgroup(ctx, rec, sig_top, grid);
    paint_dossier_mem_and_cmd(ctx, rec, sig_top, grid);
    paint_dossier_signal_dock(
        ctx,
        rec,
        ctx.state.ui.signal_bar.as_ref(),
        hanko_spans,
        grid,
    );
}
