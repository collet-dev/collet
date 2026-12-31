//! `COMPUTE` folio shared by the two-folio and three-folio Broadsheet, and the one-line list of
//! busy cores used wherever the per-core band is closed.
//!
//! Pure `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, display_width_sanitized};
use collet_tui::{CellGrid, Sparkline, StackedBar, StackedSegment};

use crate::schema::SystemSnapshot;
use crate::state::GaugeState;
use crate::types::UnitBps;
use crate::view_core_band::{BUSY_BPS, busiest, busy_count, index_digits, pct2};
use crate::view_horizon::{format_temp_freq, put_right};
use crate::view_horizon_eq::paint_core_equalizer;
use crate::view_summary::format_bps_1dp;

/// What the rows under the CPU legend show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CpuRows {
    /// Band closed: one-line core meters and the busiest cores by name.
    Meters,
    /// Band open in a short window: the card ends at the legend.
    Legend,
    /// Band open in a tall window: one-minute history and the busiest cores by name.
    History,
}

pub(crate) struct CpuFolio<'a> {
    pub state: &'a GaugeState,
    pub snap: &'a SystemSnapshot,
    /// `[left, right)` columns.
    pub span: (u16, u16),
    pub rows: CpuRows,
    /// Pressure readings belong here unless another folio shows them.
    pub psi: bool,
    pub tokens: &'a SemanticTokens,
}

fn width(text: &str) -> u16 {
    u16::try_from(display_width_sanitized(text)).unwrap_or(0)
}

/// Paint `n of m busy` and the busiest cores by name inside `[x, right)`; returns the end column.
pub(crate) fn paint_busy_cores(
    cores: &[Option<UnitBps>],
    span: (u16, u16),
    row: u16,
    tokens: &SemanticTokens,
    grid: &mut CellGrid,
) -> u16 {
    let (mut x, right) = span;
    let bg = tokens.planes.surface;
    let secondary = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let hot = SgrStyle::fg(tokens.accents.warn).with_bg(bg).with_bold();
    let busy = busy_count(cores);
    let head = format!("{busy} of {} busy", cores.len());
    if x.saturating_add(width(&head)) > right {
        return x;
    }
    x = x.saturating_add(grid.put_str(x, row, width(&head), &head, secondary));
    let digits = index_digits(cores.len());
    let ranked = busiest(cores);
    let mut left = busy;
    for (core, bps) in ranked.into_iter().take_while(|c| c.1 >= BUSY_BPS) {
        let name = format!("c{core:0digits$} {}%", pct2(bps));
        // Keep room for the `+n` that owns up to the cores left out.
        let more = if left > 1 { 5 } else { 0 };
        let end = x.saturating_add(2).saturating_add(width(&name));
        if end.saturating_add(more) > right {
            break;
        }
        grid.put_str(x.saturating_add(2), row, width(&name), &name, hot);
        x = end;
        left = left.saturating_sub(1);
    }
    let more = format!("+{left}");
    if left > 0 && left < busy && x.saturating_add(2).saturating_add(width(&more)) <= right {
        x = x.saturating_add(2);
        x = x.saturating_add(grid.put_str(x, row, width(&more), &more, secondary));
    }
    x
}

impl CpuFolio<'_> {
    fn paint_history(&self, grid: &mut CellGrid, span: (u16, u16), row: u16) {
        let bg = self.tokens.planes.surface;
        let ok = SgrStyle::fg(self.tokens.accents.ok).with_bg(bg);
        let warn = SgrStyle::fg(self.tokens.accents.warn).with_bg(bg);
        let samples: Vec<u64> = self.state.history.cpu_bps.iter().copied().collect();
        Sparkline::new(&samples, ok, ok, warn).paint(
            grid,
            span.0,
            row,
            span.1.saturating_sub(span.0),
        );
    }

    fn paint_heading(&self, grid: &mut CellGrid) {
        let (left, right) = self.span;
        let bg = self.tokens.planes.surface;
        let label = SgrStyle::fg(self.tokens.inks.muted).with_bg(bg);
        let ink = SgrStyle::fg(self.tokens.inks.ink).with_bg(bg).with_bold();
        grid.put_str(left, 3, 7, "COMPUTE", label.with_bold());
        let total = self.state.computed.cpu_total_bps.map_or(0, |b| b.as_u64());
        let pct = format!("{}%", format_bps_1dp(total));
        let x = left.saturating_add(9);
        let mut from = x
            .saturating_add(grid.put_str(x, 3, 8, &pct, ink))
            .saturating_add(2);
        if let Some(grove) = self.state.active_grove.as_deref()
            && self.rows == CpuRows::History
        {
            let secondary = SgrStyle::fg(self.tokens.inks.secondary).with_bg(bg);
            from = from.saturating_add(grid.put_str(from, 3, 16, grove, secondary));
        }
        let mut until = right;
        if let Some(temp) = format_temp_freq(self.snap)
            && from.saturating_add(width(&temp)) <= right
        {
            put_right(grid, right, 3, &temp, label);
            until = right.saturating_sub(width(&temp).saturating_add(2));
        }
        if self.rows != CpuRows::History && from < until {
            let shown = u16::try_from(self.state.history.cpu_bps.len()).unwrap_or(u16::MAX);
            let start = until.saturating_sub(shown).max(from);
            self.paint_history(grid, (start, until), 3);
        }
    }

    fn paint_split(&self, grid: &mut CellGrid) {
        let (left, right) = self.span;
        let tokens = self.tokens;
        let bg = tokens.planes.surface;
        let secondary = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
        let muted = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
        let tri = self.state.computed.cpu_tri.unwrap_or_default();
        let parts = [
            ("usr", tri.user.as_u64(), tokens.accents.ok),
            ("sys", tri.sys.as_u64(), tokens.accents.info),
            ("io", tri.iowait.as_u64(), tokens.accents.warn),
        ];
        let segments = parts.map(|(_, bps, fg)| StackedSegment {
            bps,
            style: SgrStyle::fg(fg).with_bg(bg),
        });
        let track = SgrStyle::fg(tokens.inks.border).with_bg(bg);
        StackedBar::new(right.saturating_sub(left), &segments, track).paint(grid, left, 4);
        let mut x = left;
        for (name, bps, fg) in parts {
            grid.put_str(x, 5, 1, "▪", SgrStyle::fg(fg).with_bg(bg));
            let text = format!("{name} {}%", bps / 100);
            x = x.saturating_add(2);
            x = x.saturating_add(grid.put_str(x, 5, 8, &text, secondary));
            x = x.saturating_add(2);
        }
        if !self.psi || self.snap.psi.is_unsupported() {
            return;
        }
        let avg = |r: Option<crate::types::PsiResource>| {
            format_bps_1dp(r.map_or(0, |r| r.some.avg10_bps.as_u64()))
        };
        let (cpu, io) = (avg(self.snap.psi.cpu), avg(self.snap.psi.io));
        let text = format!("PSI cpu {cpu}% · io {io}%");
        if x.saturating_add(width(&text)) <= right {
            put_right(grid, right, 5, &text, muted);
        }
    }

    /// Paint rows `3..=5`, plus `6..=7` when [`CpuRows`] asks for them.
    pub(crate) fn paint(&self, grid: &mut CellGrid) {
        self.paint_heading(grid);
        self.paint_split(grid);
        if self.rows == CpuRows::Legend {
            return;
        }
        let (left, right) = self.span;
        let tokens = self.tokens;
        let muted = SgrStyle::fg(tokens.inks.muted).with_bg(tokens.planes.surface);
        let x = left.saturating_add(7);
        let cores = &self.state.computed.per_core_bps;
        grid.put_str(left, 7, 5, "BUSY", muted);
        let mut names_end = right;
        if self.rows == CpuRows::History {
            grid.put_str(left, 6, 5, "1-MIN", muted);
            self.paint_history(grid, (x, right), 6);
        } else {
            grid.put_str(left, 6, 5, "CORES", muted);
            paint_core_equalizer(cores, x, right, 6, tokens, grid);
            put_right(grid, right, 7, "C opens", muted);
            names_end = right.saturating_sub(9);
        }
        paint_busy_cores(cores, (x, names_end), 7, tokens, grid);
    }
}
