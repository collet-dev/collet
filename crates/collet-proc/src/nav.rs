//! List-level Vim navigation, yank, and mouse selection for `gauge` (RFC-0014 §6, Issue #53).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_tui::{
    CANON_YANK_REF, CountPrefix, Intent, KeyCode, KeyPress, MouseKind, ScreenAnchor,
    ScreenSelection, align_scroll, osc52_sequence, screen_anchor_row,
};

use crate::keymap::{
    ACT_ALIGN_BOTTOM, ACT_ALIGN_CENTER, ACT_ALIGN_TOP, ACT_SCREEN_BOTTOM, ACT_SCREEN_MIDDLE,
    ACT_SCREEN_TOP,
};
use crate::net::BoundPortRow;
use crate::state::{GaugeEffect, GaugeState, GaugeTab, VisibleRow};
use crate::state_keys::open_view;

/// Rows the table loses to chrome before the first frame reports its real layout.
const DEFAULT_CHROME_ROWS: u16 = 8;

/// Where the last painted frame put the table's data rows and pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableLayout {
    /// First data row on screen.
    pub top: u16,
    /// Data rows that fit.
    pub rows: u16,
    /// `[start, end)` columns of the table pane (excludes a docked dossier).
    pub pane: (u16, u16),
    /// `[start, end)` columns of each masthead tab, in [`GaugeTab::ALL`] order.
    pub tabs: [(u16, u16); 4],
    pub cores: CoreBandState,
}

/// Whether the painted frame showed the per-core band.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CoreBandState {
    /// This view or window has no room for it.
    #[default]
    Unavailable,
    Hidden,
    Shown,
}

/// Pending keys, drag selection, and copy toast (`6` fields).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListNav {
    pub count: CountPrefix,
    pub prefix: Option<KeyPress>,
    pub drag: Option<ScreenSelection>,
    pub toast: Option<String>,
    pub layout: Option<TableLayout>,
    /// The user chose a row. Until then Procs keeps the selection on the top row.
    pub row_chosen: bool,
}

impl ListNav {
    /// Drop the innermost pending layer for `Esc`. `false` when there was none.
    pub(crate) fn unwind(&mut self) -> bool {
        if self.prefix.is_some() || self.count.is_pending() {
            self.prefix = None;
            self.count = CountPrefix::NONE;
            return true;
        }
        false
    }
}

/// Pending count and chord prefix as typed (`"12g"`), or `None` when idle.
pub(crate) fn pending_text(nav: &ListNav) -> Option<String> {
    let mut out = nav.count.get().map_or_else(String::new, |n| n.to_string());
    if let Some(KeyCode::Char(c)) = nav.prefix.map(|k| k.code) {
        out.push(c);
    }
    if out.is_empty() { None } else { Some(out) }
}

/// Data rows visible in the table.
pub(crate) fn table_rows(state: &GaugeState) -> u16 {
    let guess = state.viewport_rows.saturating_sub(DEFAULT_CHROME_ROWS);
    state.ui.nav.layout.map_or(guess, |l| l.rows).max(1)
}

fn go_to_row(state: &mut GaugeState, row: usize, effects: &mut Vec<GaugeEffect>) {
    let row = isize::try_from(row).unwrap_or(isize::MAX);
    let cur = isize::try_from(state.ui.scroll.cursor).unwrap_or(isize::MAX);
    state.move_cursor(row.saturating_sub(cur), effects);
}

fn steps(count: CountPrefix, unit: isize) -> isize {
    let n = isize::try_from(count.or_one()).unwrap_or(isize::MAX);
    n.saturating_mul(unit)
}

/// Handle list motions and yanks. `false` leaves `intent` to the caller.
pub(crate) fn dispatch_nav(
    state: &mut GaugeState,
    intent: Intent,
    count: CountPrefix,
    effects: &mut Vec<GaugeEffect>,
) -> bool {
    let page = isize::try_from(table_rows(state)).unwrap_or(1);
    match intent {
        Intent::MoveDown => state.move_cursor(steps(count, 1), effects),
        Intent::MoveUp => state.move_cursor(steps(count, -1), effects),
        Intent::PageDown => state.move_cursor(steps(count, page), effects),
        Intent::PageUp => state.move_cursor(steps(count, -page), effects),
        Intent::Local(collet_tui::CANON_HALF_PAGE_DOWN) => {
            state.move_cursor(steps(count, (page / 2).max(1)), effects);
        }
        Intent::Local(collet_tui::CANON_HALF_PAGE_UP) => {
            state.move_cursor(steps(count, -(page / 2).max(1)), effects);
        }
        Intent::Top | Intent::Bottom => {
            let fallback = if intent == Intent::Top { 0 } else { usize::MAX };
            let row = count
                .get()
                .map_or(fallback, |n| (n as usize).saturating_sub(1));
            go_to_row(state, row, effects);
        }
        Intent::Local(id @ (ACT_SCREEN_TOP | ACT_SCREEN_MIDDLE | ACT_SCREEN_BOTTOM)) => {
            let anchor = match id {
                ACT_SCREEN_TOP => ScreenAnchor::Top,
                ACT_SCREEN_MIDDLE => ScreenAnchor::Middle,
                _ => ScreenAnchor::Bottom,
            };
            let row = screen_anchor_row(
                anchor,
                state.ui.scroll.offset,
                usize::from(table_rows(state)),
                state.visible_rows().len(),
                count.or_one(),
            );
            go_to_row(state, row, effects);
        }
        Intent::Local(id @ (ACT_ALIGN_TOP | ACT_ALIGN_CENTER | ACT_ALIGN_BOTTOM)) => {
            let anchor = match id {
                ACT_ALIGN_TOP => ScreenAnchor::Top,
                ACT_ALIGN_CENTER => ScreenAnchor::Middle,
                _ => ScreenAnchor::Bottom,
            };
            state.ui.scroll.offset = align_scroll(
                anchor,
                state.visible_rows().len(),
                usize::from(table_rows(state)),
                state.ui.scroll.cursor,
            );
        }
        Intent::Yank => yank(state, short_text(state), effects),
        Intent::Local(CANON_YANK_REF) => yank(state, full_text(state), effects),
        _ => return false,
    }
    true
}

fn current_row(state: &GaugeState) -> Option<VisibleRow> {
    let mut rows = state.visible_rows();
    (state.ui.scroll.cursor < rows.len()).then(|| rows.swap_remove(state.ui.scroll.cursor))
}

fn port_at(state: &GaugeState, idx: usize) -> Option<&BoundPortRow> {
    state.curr.as_ref()?.tasks.ports.get(idx)
}

fn socket_text(port: &BoundPortRow) -> String {
    if port.local_addr.contains(':') {
        format!("[{}]:{}", port.local_addr, port.local_port)
    } else {
        format!("{}:{}", port.local_addr, port.local_port)
    }
}

/// `y`: PID, grove name, or `addr:port` of the selected row.
fn short_text(state: &GaugeState) -> Option<String> {
    match current_row(state)? {
        VisibleRow::Process { id, .. } => Some(id.pid.as_u32().to_string()),
        VisibleRow::GroupHeader { key, .. } => Some(key.display_name()),
        VisibleRow::Port { port_idx, .. } => port_at(state, port_idx).map(socket_text),
    }
}

/// `Y`: full command line, cgroup path, or the port owner's command line.
fn full_text(state: &GaugeState) -> Option<String> {
    let command = |id| {
        let rec = state.find_process(id)?;
        let full = rec.command.trim();
        Some(if full.is_empty() {
            rec.comm.to_string()
        } else {
            full.to_string()
        })
    };
    match current_row(state)? {
        VisibleRow::Process { id, .. } => command(id),
        VisibleRow::GroupHeader { key, .. } => state
            .computed
            .groups
            .iter()
            .find(|g| g.key == key)
            .map(|g| g.cgroup_path.as_str().to_string()),
        VisibleRow::Port {
            owner, port_idx, ..
        } => match owner {
            Some(id) => command(id),
            None => port_at(state, port_idx).map(socket_text),
        },
    }
}

fn yank(state: &mut GaugeState, text: Option<String>, effects: &mut Vec<GaugeEffect>) {
    let Some(text) = text.filter(|t| !t.is_empty()) else {
        state.ui.nav.toast = Some("nothing to copy".to_string());
        return;
    };
    state.ui.nav.toast = Some(format!("copied {}", collet_term::sanitize(&text)));
    effects.push(GaugeEffect::YankOsc52(osc52_sequence(&text)));
}

/// Wheel, click-to-select, and drag copy-on-release.
pub(crate) fn handle_mouse(
    state: &mut GaugeState,
    kind: MouseKind,
    col: u16,
    row: u16,
    effects: &mut Vec<GaugeEffect>,
) {
    match kind {
        MouseKind::ScrollUp => state.move_cursor(-3, effects),
        MouseKind::ScrollDown => state.move_cursor(3, effects),
        MouseKind::LeftDown => {
            state.ui.nav.toast = None;
            state.ui.nav.drag = Some(begin_drag(state, col, row));
        }
        MouseKind::LeftDrag => {
            let mut sel = state
                .ui
                .nav
                .drag
                .unwrap_or_else(|| begin_drag(state, col, row));
            sel.focus_col = col;
            sel.focus_row = row;
            state.ui.nav.drag = Some(sel);
        }
        MouseKind::LeftUp => {
            if let Some(mut sel) = state.ui.nav.drag.take() {
                sel.focus_col = col;
                sel.focus_row = row;
                if sel.has_span() {
                    effects.push(GaugeEffect::CopyScreenSelection(sel));
                } else if row == 0 {
                    open_clicked_tab(state, col, effects);
                } else {
                    select_clicked_row(state, col, row, effects);
                }
            }
        }
        MouseKind::RightDown => {}
    }
}

/// Start a drag confined to the pane under the pointer: the table or the docked dossier.
fn begin_drag(state: &GaugeState, col: u16, row: u16) -> ScreenSelection {
    let pane = state.ui.nav.layout.map_or((0, u16::MAX), |l| l.pane);
    let (pane_start_col, pane_end_col) = if col < pane.1 {
        pane
    } else {
        // Skip the dock divider itself.
        (pane.1.saturating_add(1), u16::MAX)
    };
    ScreenSelection {
        anchor_col: col,
        anchor_row: row,
        focus_col: col,
        focus_row: row,
        pane_start_col,
        pane_end_col,
    }
}

fn select_clicked_row(state: &mut GaugeState, col: u16, row: u16, effects: &mut Vec<GaugeEffect>) {
    let Some(layout) = state.ui.nav.layout else {
        return;
    };
    let Some(rel) = row.checked_sub(layout.top).filter(|&r| r < layout.rows) else {
        return;
    };
    let target = state.ui.scroll.offset.saturating_add(usize::from(rel));
    let in_table = col >= layout.pane.0 && col < layout.pane.1;
    if in_table && state.ui.signal_bar.is_none() && target < state.visible_rows().len() {
        go_to_row(state, target, effects);
    }
}

fn open_clicked_tab(state: &mut GaugeState, col: u16, effects: &mut Vec<GaugeEffect>) {
    let Some(layout) = state.ui.nav.layout else {
        return;
    };
    let hit = GaugeTab::ALL
        .into_iter()
        .zip(layout.tabs)
        .find(|(_, (start, end))| (*start..*end).contains(&col));
    if let Some((tab, _)) = hit.filter(|_| state.ui.signal_bar.is_none()) {
        open_view(state, tab, effects);
    }
}
