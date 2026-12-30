//! Pure keyboard and signal-bar input transition helpers for [`crate::state::GaugeReducer`].

use collet_tui::{KeyCode, Modifiers};

use crate::attribute::GroupKey;
use crate::signal::{SignalBarMode, SignalBarState, SignalKind, SignalScope, validate_cgroup_kill};
use crate::state::{GaugeEffect, GaugeState, GaugeTab, SortColumn, VisibleRow};

fn handle_filter_key(state: &mut GaugeState, code: KeyCode) {
    match code {
        KeyCode::Enter => state.ui.filter_editing = false,
        KeyCode::Escape => {
            state.ui.filter_editing = false;
            state.ui.filter_text.clear();
        }
        KeyCode::Backspace => {
            state.ui.filter_text.pop();
        }
        KeyCode::Char(c) if !collet_term::is_forbidden_control(c) => state.ui.filter_text.push(c),
        _ => {}
    }
    state.sync_selection();
}

fn build_confirmed_signal(state: &GaugeState, bar: &SignalBarState) -> GaugeEffect {
    let procs = state
        .curr
        .as_ref()
        .map(|c| c.tasks.processes.as_slice())
        .unwrap_or(&[]);
    let scope = match bar.mode {
        SignalBarMode::Process => SignalScope::Process(bar.target),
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
        Some(VisibleRow::Process { id, .. }) => {
            state.ui.inspector_open = !state.ui.inspector_open;
            if state.ui.inspector_open {
                effects.push(GaugeEffect::InspectProcess(*id));
            } else {
                state.ui.inspector_detail = None;
            }
        }
        Some(VisibleRow::Port {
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
    if let Some(target) = state.ui.pinned_process
        && let Some(rec) = state.find_process(target).cloned()
    {
        state.ui.signal_bar = Some(SignalBarState::open(rec.id, rec.comm, rec.pgid, rec.cgroup));
    }
}

fn handle_char_shortcut(state: &mut GaugeState, ch: char, effects: &mut Vec<GaugeEffect>) {
    match ch {
        'q' => effects.push(GaugeEffect::Quit),
        '/' => state.ui.filter_editing = true,
        't' => {
            state.view.tab = if state.view.tab == GaugeTab::Tree {
                GaugeTab::Flat
            } else {
                GaugeTab::Tree
            };
            state.sync_selection();
        }
        'G' => {
            state.view.tab = if state.view.tab == GaugeTab::Groups {
                GaugeTab::Flat
            } else {
                GaugeTab::Groups
            };
            state.sync_selection();
        }
        'g' => toggle_current_grove_filter(state),
        'H' => {
            state.view.show_threads = !state.view.show_threads;
            effects.push(GaugeEffect::RequestRescan);
        }
        'K' => {
            state.view.show_kernel_threads = !state.view.show_kernel_threads;
            state.sync_selection();
        }
        'k' => open_signal_bar(state),
        ' ' => state.view.frozen = !state.view.frozen,
        'P' => set_sort(state, SortColumn::Cpu),
        'M' => set_sort(state, SortColumn::Mem),
        'I' | 'i' => set_sort(state, SortColumn::Io),
        'N' => set_sort(state, SortColumn::Pid),
        'T' => set_sort(state, SortColumn::Time),
        'r' => {
            state.view.sort_desc = !state.view.sort_desc;
            state.sync_selection();
        }
        'S' => state.view.solaris_mode = !state.view.solaris_mode,
        'C' | '1' => state.view.expand_cores = !state.view.expand_cores,
        '+' | '-' => {
            let next = step_interval_ms(state.view.sample_interval_ms, ch == '+');
            state.view.sample_interval_ms = next;
            effects.push(GaugeEffect::SetSampleIntervalMs(next));
        }
        '?' => state.view.show_help = !state.view.show_help,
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
        handle_filter_key(state, code);
        return;
    }
    if state.ui.signal_bar.is_some() {
        handle_signal_bar_key(state, code, effects);
        return;
    }
    let page = state.viewport_rows.saturating_sub(10).max(1) as isize;
    if mods.ctrl {
        match code {
            KeyCode::Char('p') => state.move_cursor(-1, effects),
            KeyCode::Char('n') => state.move_cursor(1, effects),
            KeyCode::Char('u') => state.move_cursor(-(page / 2).max(1), effects),
            KeyCode::Char('d') => state.move_cursor((page / 2).max(1), effects),
            _ => {}
        }
        return;
    }
    match code {
        KeyCode::Up => state.move_cursor(-1, effects),
        KeyCode::Down => state.move_cursor(1, effects),
        KeyCode::PageUp => state.move_cursor(-page, effects),
        KeyCode::PageDown => state.move_cursor(page, effects),
        KeyCode::Home => state.move_cursor(isize::MIN / 2, effects),
        KeyCode::End => state.move_cursor(isize::MAX / 2, effects),
        KeyCode::Enter => handle_enter_key(state, effects),
        KeyCode::F(5) => {
            state.view.tab = if state.view.tab == GaugeTab::Tree {
                GaugeTab::Flat
            } else {
                GaugeTab::Tree
            };
            state.sync_selection();
        }
        KeyCode::F(6) => {
            state.view.tab = if state.view.tab == GaugeTab::Ports {
                GaugeTab::Flat
            } else {
                GaugeTab::Ports
            };
            state.sync_selection();
            if state.view.tab == GaugeTab::Ports {
                effects.push(GaugeEffect::RequestRescan);
            }
        }
        KeyCode::F(9) => open_signal_bar(state),
        KeyCode::F(1) => state.view.show_help = !state.view.show_help,
        KeyCode::F(10) => effects.push(GaugeEffect::Quit),
        KeyCode::Escape => {
            state.view.show_help = false;
            state.ui.inspector_open = false;
            state.ui.inspector_detail = None;
            state.ui.status_banner = None;
        }
        KeyCode::Char(ch) => handle_char_shortcut(state, ch, effects),
        _ => {}
    }
}
