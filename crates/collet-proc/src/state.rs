//! Pure `GaugeState` reducer implementing `collet_tui::Reducer` (RFC-0002 §3.4, §6.1).
//!
//! Zero filesystem, database, or terminal I/O (`effects = []`). Emits typed [`GaugeEffect`]s
//! for the synchronous `bins/gauge` edge loop.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use collet_tui::{
    InputEvent, LineField, Reducer, ScreenSelection, ScrollState, ViewportHeight, clamp_scroll,
    format_copied_toast,
};

use crate::attribute::{GroupKey, attribute_snapshot};
use crate::nav::{ListNav, TableLayout, handle_mouse, table_rows};
use crate::rates::{byte_rate_per_sec, cpu_unit_bps, group_rates, process_rates, tri_segment_bps};
use crate::schema::{ComputedFrame, InspectorDetail, SystemSnapshot};
use crate::signal::{SignalBarState, SignalKind, SignalOutcome, SignalScope};
use crate::state_keys::handle_key_event;
use crate::state_project::{project_group_rows, project_port_rows, project_process_rows};
use crate::types::{CoreCount, PositiveMicros, ProcessRecord, ProcessRef};

/// Active view (`p` Procs, `t` Tree, `F` Groves, `o` Ports).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GaugeTab {
    #[default]
    Flat,
    Tree,
    Groups,
    Ports,
}

impl GaugeTab {
    /// Every view in masthead order.
    pub const ALL: [Self; 4] = [Self::Flat, Self::Tree, Self::Groups, Self::Ports];

    /// Neighbouring view in masthead order, wrapping around.
    #[must_use]
    pub const fn step(self, forward: bool) -> Self {
        match (self, forward) {
            (Self::Flat, true) | (Self::Groups, false) => Self::Tree,
            (Self::Tree, true) | (Self::Ports, false) => Self::Groups,
            (Self::Groups, true) | (Self::Flat, false) => Self::Ports,
            (Self::Ports, true) | (Self::Tree, false) => Self::Flat,
        }
    }
}

/// Supported process table sort columns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortColumn {
    #[default]
    Cpu,
    Mem,
    Io,
    Pid,
    Time,
    Grove,
}

impl SortColumn {
    /// Next sort column (`>`).
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Cpu => Self::Mem,
            Self::Mem => Self::Io,
            Self::Io => Self::Pid,
            Self::Pid => Self::Time,
            Self::Time => Self::Grove,
            Self::Grove => Self::Cpu,
        }
    }

    /// Previous sort column (`<`).
    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Cpu => Self::Grove,
            Self::Mem => Self::Cpu,
            Self::Io => Self::Mem,
            Self::Pid => Self::Io,
            Self::Time => Self::Pid,
            Self::Grove => Self::Time,
        }
    }
}

/// Interactive display and sampling configuration (`11` fields, within budget).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewConfig {
    pub sort_col: SortColumn,
    pub sort_desc: bool,
    pub tab: GaugeTab,
    pub grove_filter: Option<GroupKey>,
    pub show_threads: bool,
    pub show_kernel_threads: bool,
    pub solaris_mode: bool,
    /// Per-core band choice; `None` shows it whenever the window has room to spare.
    pub core_band: Option<bool>,
    pub frozen: bool,
    pub show_help: bool,
    pub sample_interval_ms: u64,
}

impl Default for ViewConfig {
    fn default() -> Self {
        Self {
            sort_col: SortColumn::Cpu,
            sort_desc: true,
            tab: GaugeTab::Flat,
            grove_filter: None,
            show_threads: false,
            show_kernel_threads: false,
            solaris_mode: false,
            core_band: None,
            frozen: false,
            show_help: false,
            sample_interval_ms: 1000,
        }
    }
}

/// Interactive selection, filter, inspector, and confirmation state (`11` fields).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiState {
    pub pinned_process: Option<ProcessRef>,
    pub pinned_group: Option<GroupKey>,
    pub scroll: ScrollState,
    pub expanded_groups: BTreeSet<GroupKey>,
    pub inspector_open: bool,
    pub inspector_detail: Option<InspectorDetail>,
    pub filter_field: LineField,
    pub filter_editing: bool,
    pub signal_bar: Option<SignalBarState>,
    pub status_banner: Option<String>,
    pub nav: ListNav,
}

/// Maximum rolling sparkline samples retained in [`HistoryState`] (60s at 1.0s cadence).
pub const HISTORY_CAP: usize = 60;

/// Bounded rolling CPU sparkline history for the machine and per-process dossier (`2` fields).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryState {
    pub cpu_bps: VecDeque<u64>,
    pub proc_cpu_bps: BTreeMap<ProcessRef, VecDeque<u64>>,
}

impl HistoryState {
    fn push_capped(buf: &mut VecDeque<u64>, sample: u64) {
        if buf.len() >= HISTORY_CAP {
            let _ = buf.pop_front();
        }
        buf.push_back(sample);
    }

    /// Record aggregate and per-process CPU samples from a newly computed frame,
    /// pruning exited processes so history memory stays strictly bounded.
    pub fn record_frame(&mut self, computed: &ComputedFrame) {
        if let Some(tot) = computed.cpu_total_bps {
            Self::push_capped(&mut self.cpu_bps, tot.as_u64());
        }
        self.proc_cpu_bps
            .retain(|id, _| computed.proc_rates.contains_key(id));
        for (&id, pr) in &computed.proc_rates {
            if let Some(cpu) = pr.cpu_bps {
                let entry = self.proc_cpu_bps.entry(id).or_default();
                Self::push_capped(entry, cpu);
            }
        }
    }
}

/// Pure application state for `gauge` (`10` fields, within budget).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GaugeState {
    pub prev: Option<SystemSnapshot>,
    pub curr: Option<SystemSnapshot>,
    pub computed: ComputedFrame,
    pub history: HistoryState,
    pub view: ViewConfig,
    pub ui: UiState,
    pub marked: BTreeSet<ProcessRef>,
    pub user_hz: u64,
    pub active_grove: Option<String>,
    pub viewport_rows: u16,
}

/// Pure inputs delivered to [`GaugeReducer::reduce`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GaugeEvent {
    Snapshot(Box<SystemSnapshot>),
    Input(InputEvent),
    InspectorLoaded(InspectorDetail),
    SignalCompleted(SignalOutcome),
    /// Table geometry of the frame just painted.
    TableLayout(TableLayout),
    SelectionCopied {
        lines: usize,
        chars: usize,
    },
}

/// Typed synchronous side effects requested by [`GaugeReducer::reduce`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GaugeEffect {
    Quit,
    RequestRescan,
    InspectProcess(ProcessRef),
    SendSignal {
        scope: SignalScope,
        signal: SignalKind,
    },
    SetSampleIntervalMs(u64),
    YankOsc52(String),
    CopyScreenSelection(ScreenSelection),
}

/// Visible table entry projected from [`GaugeState`] for navigation and painting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VisibleRow {
    Process {
        id: ProcessRef,
        tree_prefix: String,
        group: GroupKey,
    },
    GroupHeader {
        key: GroupKey,
        expanded: bool,
    },
    Port {
        port_idx: usize,
        owner: Option<ProcessRef>,
        group: Option<GroupKey>,
    },
}

/// Compute differential machine, per-core, disk, process, and group rates purely from `(prev, curr)`.
#[must_use]
pub fn compute_frame(
    prev: Option<&SystemSnapshot>,
    curr: &SystemSnapshot,
    user_hz: u64,
) -> ComputedFrame {
    let groups = attribute_snapshot(&curr.tasks.processes, &curr.tasks.grove_hints);
    let Some(p) = prev else {
        return ComputedFrame {
            sample_window_ms: 0,
            groups,
            ..ComputedFrame::default()
        };
    };

    let dt_us = PositiveMicros::clamped(curr.sample_window_us);
    let cores = CoreCount::clamped(curr.host.logical_cpus);
    let cpu_total_bps = Some(cpu_unit_bps(p.stat.aggregate, curr.stat.aggregate));
    let cpu_tri = Some(tri_segment_bps(p.stat.aggregate, curr.stat.aggregate));

    let per_core_bps: Vec<Option<_>> = curr
        .stat
        .per_core
        .iter()
        .enumerate()
        .map(|(idx, &next_c)| {
            p.stat
                .per_core
                .get(idx)
                .map(|&prev_c| cpu_unit_bps(prev_c, next_c))
        })
        .collect();

    let (disk_read, disk_write) = match (p.disk_io, curr.disk_io) {
        (Some(pd), Some(cd)) => (
            Some(byte_rate_per_sec(pd.read_bytes, cd.read_bytes, dt_us)),
            Some(byte_rate_per_sec(pd.write_bytes, cd.write_bytes, dt_us)),
        ),
        _ => (None, None),
    };

    let proc_rates = process_rates(
        &p.tasks.processes,
        &curr.tasks.processes,
        user_hz,
        dt_us,
        cores,
    );
    let mut group_rates_map = BTreeMap::new();
    for g in &groups {
        group_rates_map.insert(g.key.clone(), group_rates(&g.members, &proc_rates));
    }

    ComputedFrame {
        sample_window_ms: curr.sample_window_us / 1000,
        cpu_total_bps,
        cpu_tri,
        per_core_bps,
        disk_read_bps_sec: disk_read,
        disk_write_bps_sec: disk_write,
        proc_rates,
        groups,
        group_rates_map,
    }
}

impl GaugeState {
    /// Construct initial pure state from startup context (`user_hz` and optional `$CONTAINER_ID`).
    #[must_use]
    pub fn new(user_hz: u64, active_grove: Option<String>, view: ViewConfig) -> Self {
        Self {
            prev: None,
            curr: None,
            computed: ComputedFrame::default(),
            history: HistoryState::default(),
            view,
            ui: UiState::default(),
            marked: BTreeSet::new(),
            user_hz: user_hz.max(1),
            active_grove,
            viewport_rows: 24,
        }
    }

    /// Compute the currently visible rows (flat, `F5` tree, `G` group rollup, or `F6` ports).
    #[must_use]
    pub fn visible_rows(&self) -> Vec<VisibleRow> {
        let Some(ref curr) = self.curr else {
            return Vec::new();
        };
        match self.view.tab {
            GaugeTab::Groups => project_group_rows(self, curr),
            GaugeTab::Ports => project_port_rows(self, curr),
            GaugeTab::Flat | GaugeTab::Tree => project_process_rows(self, curr),
        }
    }

    /// Look up a `ProcessRecord` by `ProcessRef` in the current snapshot.
    #[must_use]
    pub fn find_process(&self, id: ProcessRef) -> Option<&ProcessRecord> {
        self.curr
            .as_ref()?
            .tasks
            .processes
            .iter()
            .find(|r| r.id == id)
    }

    /// Re-synchronize scroll cursor to stay pinned to the selected `ProcessRef` or `GroupKey`.
    pub fn sync_selection(&mut self) {
        let rows = self.visible_rows();
        let h = ViewportHeight::clamped(table_rows(self));
        if self.view.tab != GaugeTab::Ports {
            if let Some(target) = self.ui.pinned_process
                && let Some(idx) = rows
                    .iter()
                    .position(|r| matches!(r, VisibleRow::Process { id, .. } if *id == target))
            {
                self.ui.scroll.cursor = idx;
            } else if let Some(ref gkey) = self.ui.pinned_group
                && let Some(idx) = rows
                    .iter()
                    .position(|r| matches!(r, VisibleRow::GroupHeader { key, .. } if key == gkey))
            {
                self.ui.scroll.cursor = idx;
            }
        }
        self.ui.scroll = clamp_scroll(self.ui.scroll, rows.len(), h);
        self.pin_cursor_row(&rows);
    }

    fn pin_cursor_row(&mut self, rows: &[VisibleRow]) {
        match rows.get(self.ui.scroll.cursor) {
            Some(VisibleRow::Process { id, .. }) => {
                self.ui.pinned_process = Some(*id);
                self.ui.pinned_group = None;
            }
            Some(VisibleRow::GroupHeader { key, .. }) => {
                self.ui.pinned_group = Some(key.clone());
                self.ui.pinned_process = None;
            }
            Some(VisibleRow::Port { owner, .. }) => {
                self.ui.pinned_process = *owner;
                self.ui.pinned_group = None;
            }
            None => {
                self.ui.pinned_process = None;
                self.ui.pinned_group = None;
            }
        }
    }

    pub(crate) fn move_cursor(&mut self, delta: isize, effects: &mut Vec<GaugeEffect>) {
        self.ui.nav.row_chosen = true;
        let rows = self.visible_rows();
        if rows.is_empty() {
            self.ui.scroll = ScrollState::default();
            return;
        }
        let next_idx = if delta < 0 {
            self.ui.scroll.cursor.saturating_sub(delta.unsigned_abs())
        } else {
            self.ui.scroll.cursor.saturating_add(delta.unsigned_abs())
        };
        let h = ViewportHeight::clamped(table_rows(self));
        let next = ScrollState {
            offset: self.ui.scroll.offset,
            cursor: next_idx,
        };
        self.ui.scroll = clamp_scroll(next, rows.len(), h);
        self.pin_cursor_row(&rows);
        if self.ui.inspector_open
            && let Some(id) = self.ui.pinned_process
        {
            effects.push(GaugeEffect::InspectProcess(id));
        }
    }
}

fn format_signal_outcome(outcome: &SignalOutcome) -> String {
    match outcome {
        SignalOutcome::Sent {
            sent_count,
            gone_count,
        } if *gone_count > 0 => {
            format!("signal delivered to {sent_count} task(s) ({gone_count} already exited)")
        }
        SignalOutcome::Sent { sent_count, .. } => {
            format!("signal delivered to {sent_count} task(s)")
        }
        SignalOutcome::Gone => "process already exited or PID recycled — 0 signals sent".into(),
        SignalOutcome::PermissionDenied => "permission denied (EPERM) signaling target".into(),
        SignalOutcome::ProtectedCgroup => "refused cgroup.kill on protected system slice".into(),
        SignalOutcome::Failed(msg) => format!("signal failed: {}", collet_term::sanitize(msg)),
    }
}

/// Pure `collet_tui::Reducer` implementation for `gauge`.
pub struct GaugeReducer;

impl Reducer for GaugeReducer {
    type State = GaugeState;
    type Event = GaugeEvent;
    type Action = GaugeEffect;

    fn reduce(mut state: Self::State, event: Self::Event) -> (Self::State, Vec<Self::Action>) {
        let mut effects = Vec::new();
        match event {
            GaugeEvent::Snapshot(snap) if !state.view.frozen => {
                let prev_snap = state.curr.take();
                state.computed = compute_frame(prev_snap.as_ref(), &snap, state.user_hz);
                state.history.record_frame(&state.computed);
                state.prev = prev_snap;
                state.curr = Some(*snap);
                if !state.ui.nav.row_chosen && state.view.tab == GaugeTab::Flat {
                    state.ui.scroll = ScrollState::default();
                    state.ui.pinned_process = None;
                    state.ui.pinned_group = None;
                }
                state.sync_selection();
                if state.ui.inspector_open
                    && let Some(id) = state.ui.pinned_process
                {
                    effects.push(GaugeEffect::InspectProcess(id));
                }
            }
            GaugeEvent::Snapshot(_) => {}
            GaugeEvent::Input(InputEvent::Key { code, mods }) => {
                handle_key_event(&mut state, code, mods, &mut effects);
            }
            GaugeEvent::Input(InputEvent::Mouse { kind, col, row, .. }) => {
                handle_mouse(&mut state, kind, col, row, &mut effects);
            }
            GaugeEvent::Input(InputEvent::Resize { rows, .. }) => {
                state.viewport_rows = rows.max(1);
                state.ui.nav.layout = None;
                state.ui.nav.drag = None;
                state.sync_selection();
            }
            GaugeEvent::Input(InputEvent::Paste(text)) if state.ui.filter_editing => {
                let _ = state.ui.filter_field.insert_str(&text);
                state.sync_selection();
            }
            GaugeEvent::Input(InputEvent::Paste(_)) => {}
            GaugeEvent::InspectorLoaded(detail)
                if state.ui.inspector_open && state.ui.pinned_process == Some(detail.id) =>
            {
                state.ui.inspector_detail = Some(detail);
            }
            GaugeEvent::InspectorLoaded(_) => {}
            GaugeEvent::TableLayout(layout) => {
                state.ui.nav.layout = Some(layout);
                state.sync_selection();
            }
            GaugeEvent::SelectionCopied { lines, chars } => {
                state.ui.nav.toast = Some(format_copied_toast(lines, chars));
            }
            GaugeEvent::SignalCompleted(outcome) => {
                state.ui.status_banner = Some(format_signal_outcome(&outcome));
                effects.push(GaugeEffect::RequestRescan);
            }
        }
        (state, effects)
    }
}
