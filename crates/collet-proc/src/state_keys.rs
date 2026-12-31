//! Pure Key Canon & signal-bar input transition helpers for [`crate::state::GaugeReducer`]
//! (RFC-0009 §4.3–§4.4, Issue #41).

use collet_tui::{
    CANON_FOCUS_NEXT, CANON_FOCUS_PREV, CountPrefix, FieldKeyOutcome, Intent, KeyCode, KeyPress,
    Modifiers, Resolution, handle_field_key,
};

use crate::attribute::GroupKey;
use crate::keymap::{
    ACT_CORES, ACT_FASTER, ACT_FREEZE, ACT_GROVE_FOCUS, ACT_GROVE_FOLD, ACT_KERNEL_THREADS,
    ACT_PORTS, ACT_PROCS, ACT_SIGNAL, ACT_SLOWER, ACT_SOLARIS, ACT_SORT_CPU, ACT_SORT_IO,
    ACT_SORT_MEM, ACT_SORT_NEXT, ACT_SORT_PREV, ACT_SORT_REVERSE, ACT_SORT_TIME, ACT_THREADS,
    ACT_TREE, GAUGE_KEYMAP, gauge_mode_for,
};
use crate::nav::{CoreBandState, dispatch_nav};
use crate::signal::{SignalBarMode, SignalBarState, SignalKind, SignalScope, validate_cgroup_kill};
use crate::state::{GaugeEffect, GaugeState, GaugeTab, SortColumn, VisibleRow};

fn handle_filter_key(state: &mut GaugeState, code: KeyCode, mods: Modifiers) {
    if !mods.ctrl && !mods.alt {
        match code {
            KeyCode::Enter => {
                state.ui.filter_editing = false;
                state.sync_selection();
                return;
            }
            KeyCode::Escape => {
                state.ui.filter_editing = false;
                state.ui.filter_field.clear();
                state.sync_selection();
                return;
            }
            _ => {}
        }
    }
    if handle_field_key(&mut state.ui.filter_field, code, mods) == FieldKeyOutcome::Changed {
        state.sync_selection();
    }
}

fn build_confirmed_signal(state: &GaugeState, bar: &SignalBarState) -> GaugeEffect {
    let procs = state
        .curr
        .as_ref()
        .map(|c| c.tasks.processes.as_slice())
        .unwrap_or(&[]);
    let scope = match bar.mode {
        SignalBarMode::Process => {
            if !bar.marked_targets.is_empty() {
                SignalScope::Marked(bar.marked_targets.clone())
            } else {
                SignalScope::Process(bar.target)
            }
        }
        SignalBarMode::ProcessGroup => {
            let members: Vec<_> = procs
                .iter()
                .filter(|p| p.pgid == bar.pgid)
                .map(|p| p.id)
                .collect();
            SignalScope::ProcessGroup {
                pgid: bar.pgid,
                members: if members.is_empty() {
                    vec![bar.target]
                } else {
                    members
                },
            }
        }
        SignalBarMode::CgroupKill => {
            let fallback: Vec<_> = procs
                .iter()
                .filter(|p| p.cgroup.starts_with_path(&bar.cgroup))
                .map(|p| p.id)
                .collect();
            SignalScope::CgroupKill {
                path: bar.cgroup.clone(),
                fallback_members: if fallback.is_empty() {
                    vec![bar.target]
                } else {
                    fallback
                },
            }
        }
    };
    let signal = if matches!(bar.mode, SignalBarMode::CgroupKill) {
        SignalKind::Kill
    } else {
        bar.signal
    };
    GaugeEffect::SendSignal { scope, signal }
}

fn handle_signal_bar_key(state: &mut GaugeState, code: KeyCode, effects: &mut Vec<GaugeEffect>) {
    let Some(mut bar) = state.ui.signal_bar.take() else {
        return;
    };
    match code {
        KeyCode::Escape => return,
        KeyCode::Enter => {
            effects.push(build_confirmed_signal(state, &bar));
            if !bar.marked_targets.is_empty() {
                state.marked.clear();
            }
            return;
        }
        KeyCode::Left => bar.signal = bar.signal.prev(),
        KeyCode::Right | KeyCode::Tab => bar.signal = bar.signal.next(),
        KeyCode::Char('1') => bar.signal = SignalKind::Hup,
        KeyCode::Char('2') => bar.signal = SignalKind::Int,
        KeyCode::Char('9') => bar.signal = SignalKind::Kill,
        KeyCode::Char('5') => bar.signal = SignalKind::Term,
        KeyCode::Char('p') => bar.toggle_pgid(),
        KeyCode::Char('c') if validate_cgroup_kill(&bar.cgroup) => bar.toggle_cgroup_kill(),
        _ => {}
    }
    state.ui.signal_bar = Some(bar);
}

fn toggle_current_grove_filter(state: &mut GaugeState) {
    if state.view.grove_filter.is_some() {
        state.view.grove_filter = None;
    } else if let Some(ref g) = state.active_grove {
        state.view.grove_filter = Some(GroupKey::Grove(g.clone()));
    } else if let Some(row) = state.visible_rows().get(state.ui.scroll.cursor) {
        state.view.grove_filter = match row {
            VisibleRow::Process { group, .. } => Some(group.clone()),
            VisibleRow::GroupHeader { key, .. } => Some(key.clone()),
            VisibleRow::Port { group, .. } => group.clone(),
        };
    }
    state.sync_selection();
}

fn handle_enter_key(state: &mut GaugeState, effects: &mut Vec<GaugeEffect>) {
    match state.visible_rows().get(state.ui.scroll.cursor) {
        Some(VisibleRow::GroupHeader { key, .. }) => {
            if !state.ui.expanded_groups.remove(key) {
                state.ui.expanded_groups.insert(key.clone());
            }
            state.sync_selection();
        }
        Some(VisibleRow::Process { id, .. })
        | Some(VisibleRow::Port {
            owner: Some(id), ..
        }) => {
            state.ui.inspector_open = !state.ui.inspector_open;
            if state.ui.inspector_open {
                effects.push(GaugeEffect::InspectProcess(*id));
            } else {
                state.ui.inspector_detail = None;
            }
        }
        Some(VisibleRow::Port { owner: None, .. }) | None => {}
    }
}

fn step_interval_ms(cur: u64, faster: bool) -> u64 {
    const STEPS: [u64; 5] = [250, 500, 1000, 2000, 5000];
    let idx = STEPS.iter().position(|&v| v >= cur).unwrap_or(2);
    let next = if faster {
        idx.saturating_sub(1)
    } else {
        (idx + 1).min(STEPS.len() - 1)
    };
    STEPS.get(next).copied().unwrap_or(1000)
}

fn set_sort(state: &mut GaugeState, col: SortColumn) {
    if state.view.sort_col == col {
        state.view.sort_desc = !state.view.sort_desc;
    } else {
        state.view.sort_col = col;
        state.view.sort_desc = !matches!(col, SortColumn::Pid | SortColumn::Grove);
    }
    state.sync_selection();
}

fn open_signal_bar(state: &mut GaugeState) {
    if !state.marked.is_empty() {
        let targets: Vec<_> = state.marked.iter().copied().collect();
        let primary = targets.first().copied().or(state.ui.pinned_process);
        if let Some(target) = primary
            && let Some(rec) = state.find_process(target).cloned()
        {
            state.ui.signal_bar = Some(SignalBarState::open_marked(
                rec.id, rec.comm, rec.pgid, rec.cgroup, targets,
            ));
        }
        return;
    }
    if let Some(target) = state.ui.pinned_process
        && let Some(rec) = state.find_process(target).cloned()
    {
        state.ui.signal_bar = Some(SignalBarState::open(rec.id, rec.comm, rec.pgid, rec.cgroup));
    }
}

/// Unwind strictly one dismissible modal layer per `Esc` press (Law C-V, RFC-0009 §4.4).
fn handle_back(state: &mut GaugeState) {
    if state.view.show_help {
        state.view.show_help = false;
    } else if state.ui.nav.unwind() {
        // Pending count or chord dropped.
    } else if state.ui.status_banner.is_some() {
        state.ui.status_banner = None;
    } else if state.ui.inspector_open {
        state.ui.inspector_open = false;
        state.ui.inspector_detail = None;
    } else if !state.marked.is_empty() {
        state.marked.clear();
    } else if state.view.grove_filter.is_some() {
        state.view.grove_filter = None;
        state.sync_selection();
    } else if !state.ui.filter_field.text().is_empty() {
        state.ui.filter_field.clear();
        state.sync_selection();
    } else if state.view.tab != GaugeTab::Flat {
        state.view.tab = GaugeTab::Flat;
        state.sync_selection();
    }
}

fn toggle_mark_current(state: &mut GaugeState, effects: &mut Vec<GaugeEffect>) {
    if let Some(target) = state.ui.pinned_process {
        if !state.marked.remove(&target) {
            state.marked.insert(target);
        }
        state.move_cursor(1, effects);
    }
}

/// Open `tab`. Opening the open view again keeps it, so a view key never surprises.
pub(crate) fn open_view(state: &mut GaugeState, tab: GaugeTab, effects: &mut Vec<GaugeEffect>) {
    if state.view.tab == tab {
        return;
    }
    state.view.tab = tab;
    state.sync_selection();
    if tab == GaugeTab::Ports {
        effects.push(GaugeEffect::RequestRescan);
    }
}

fn toggle_core_band(state: &mut GaugeState) {
    match state.ui.nav.layout.map(|l| l.cores).unwrap_or_default() {
        CoreBandState::Shown => state.view.core_band = Some(false),
        CoreBandState::Hidden => state.view.core_band = Some(true),
        CoreBandState::Unavailable => {
            let why = if matches!(state.view.tab, GaugeTab::Flat | GaugeTab::Tree) {
                "no room for the core band; it needs 48 columns and 20 rows"
            } else {
                "the core band shows in Procs and Tree"
            };
            state.ui.nav.toast = Some(why.to_string());
        }
    }
}

fn apply_local_intent(state: &mut GaugeState, id: u8, effects: &mut Vec<GaugeEffect>) {
    match id {
        ACT_SIGNAL => open_signal_bar(state),
        ACT_GROVE_FOCUS => toggle_current_grove_filter(state),
        ACT_PROCS => open_view(state, GaugeTab::Flat, effects),
        ACT_TREE => open_view(state, GaugeTab::Tree, effects),
        ACT_GROVE_FOLD => open_view(state, GaugeTab::Groups, effects),
        ACT_PORTS => open_view(state, GaugeTab::Ports, effects),
        CANON_FOCUS_NEXT => open_view(state, state.view.tab.step(true), effects),
        CANON_FOCUS_PREV => open_view(state, state.view.tab.step(false), effects),
        ACT_FREEZE => state.view.frozen = !state.view.frozen,
        ACT_SORT_CPU => set_sort(state, SortColumn::Cpu),
        ACT_SORT_MEM => set_sort(state, SortColumn::Mem),
        ACT_SORT_IO => set_sort(state, SortColumn::Io),
        ACT_SORT_TIME => set_sort(state, SortColumn::Time),
        ACT_SORT_PREV => set_sort(state, state.view.sort_col.prev()),
        ACT_SORT_NEXT => set_sort(state, state.view.sort_col.next()),
        ACT_SORT_REVERSE => {
            state.view.sort_desc = !state.view.sort_desc;
            state.sync_selection();
        }
        ACT_THREADS => {
            state.view.show_threads = !state.view.show_threads;
            effects.push(GaugeEffect::RequestRescan);
        }
        ACT_KERNEL_THREADS => {
            state.view.show_kernel_threads = !state.view.show_kernel_threads;
            state.sync_selection();
        }
        ACT_SOLARIS => state.view.solaris_mode = !state.view.solaris_mode,
        ACT_CORES => toggle_core_band(state),
        ACT_FASTER | ACT_SLOWER => {
            let next = step_interval_ms(state.view.sample_interval_ms, id == ACT_FASTER);
            state.view.sample_interval_ms = next;
            effects.push(GaugeEffect::SetSampleIntervalMs(next));
        }
        _ => {}
    }
}

pub(crate) fn handle_key_event(
    state: &mut GaugeState,
    code: KeyCode,
    mods: Modifiers,
    effects: &mut Vec<GaugeEffect>,
) {
    if mods.ctrl && code == KeyCode::Char('c') {
        effects.push(GaugeEffect::Quit);
        return;
    }
    if state.ui.filter_editing {
        handle_filter_key(state, code, mods);
        return;
    }
    if state.ui.signal_bar.is_some() {
        handle_signal_bar_key(state, code, effects);
        return;
    }
    state.ui.nav.drag = None;
    let key = KeyPress::new(code, mods);
    if key == KeyPress::plain(KeyCode::Escape) {
        state.ui.nav.toast = None;
        handle_back(state);
        return;
    }
    resolve_key(state, key, effects);
}

fn resolve_key(state: &mut GaugeState, key: KeyPress, effects: &mut Vec<GaugeEffect>) {
    let pending = state.ui.nav.prefix.take();
    if pending.is_none() {
        state.ui.nav.toast = None;
        if key.mods == Modifiers::NONE
            && let Some(digit) = state.ui.nav.count.accepts(key.code)
        {
            state.ui.nav.count = state.ui.nav.count.push_digit(digit);
            return;
        }
    }
    let mode = gauge_mode_for(state.view.tab, state.ui.inspector_open);
    let intent = match GAUGE_KEYMAP.resolve(mode, pending, key) {
        Resolution::Pending => {
            state.ui.nav.prefix = Some(key);
            return;
        }
        Resolution::Unbound => {
            state.ui.nav.count = CountPrefix::NONE;
            return;
        }
        Resolution::Intent(intent) => intent,
    };
    let count = core::mem::take(&mut state.ui.nav.count);
    if dispatch_nav(state, intent, count, effects) {
        return;
    }
    if matches!(
        intent,
        Intent::Mark | Intent::Confirm | Intent::Local(ACT_SIGNAL)
    ) {
        state.ui.nav.row_chosen = true;
    }
    match intent {
        Intent::Search => state.ui.filter_editing = true,
        Intent::Mark => toggle_mark_current(state, effects),
        Intent::Confirm => handle_enter_key(state, effects),
        Intent::Back => handle_back(state),
        Intent::Help => state.view.show_help = !state.view.show_help,
        Intent::Quit => effects.push(GaugeEffect::Quit),
        Intent::Local(id) => apply_local_intent(state, id, effects),
        // List motions and yanks were consumed by `dispatch_nav`; `n` / `N` are unbound here.
        _ => {}
    }
}
