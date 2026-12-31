//! Pure row projection, filtering, and sorting for [`crate::state::GaugeState`].

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::attribute::{GroupKey, GroupRollup, assign_group};
use crate::schema::SystemSnapshot;
use crate::state::{GaugeState, GaugeTab, SortColumn, VisibleRow};
use crate::tree::{TreeNode, build_forest, flatten_forest};
use crate::types::{ProcessRecord, ProcessRef};

fn contains_ci(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

fn process_matches_filter(rec: &ProcessRecord, group: &GroupKey, state: &GaugeState) -> bool {
    if !state.view.show_kernel_threads && rec.timing.is_kernel_thread {
        return false;
    }
    if let Some(ref gf) = state.view.grove_filter
        && group != gf
    {
        return false;
    }
    let query = state.ui.filter_field.text().trim();
    if query.is_empty() {
        return true;
    }
    let pid_str = rec.id.pid.as_u32().to_string();
    contains_ci(&rec.command, query)
        || contains_ci(&rec.comm, query)
        || contains_ci(&rec.user, query)
        || contains_ci(&group.display_name(), query)
        || contains_ci(rec.cgroup.as_str(), query)
        || pid_str.contains(query)
}

fn compare_processes(
    a: &ProcessRecord,
    b: &ProcessRecord,
    ga: &GroupKey,
    gb: &GroupKey,
    state: &GaugeState,
) -> Ordering {
    let ra = state
        .computed
        .proc_rates
        .get(&a.id)
        .copied()
        .unwrap_or_default();
    let rb = state
        .computed
        .proc_rates
        .get(&b.id)
        .copied()
        .unwrap_or_default();
    let ord = match state.view.sort_col {
        SortColumn::Cpu => ra.cpu_bps.unwrap_or(0).cmp(&rb.cpu_bps.unwrap_or(0)),
        SortColumn::Mem => a.mem.rss_bytes.cmp(&b.mem.rss_bytes),
        SortColumn::Io => {
            let ia = ra
                .io_read_bytes_per_sec
                .unwrap_or(0)
                .saturating_add(ra.io_write_bytes_per_sec.unwrap_or(0));
            let ib = rb
                .io_read_bytes_per_sec
                .unwrap_or(0)
                .saturating_add(rb.io_write_bytes_per_sec.unwrap_or(0));
            ia.cmp(&ib)
        }
        SortColumn::Pid => a.id.pid.cmp(&b.id.pid),
        SortColumn::Time => a.timing.cpu_ticks.cmp(&b.timing.cpu_ticks),
        SortColumn::Grove => ga.display_name().cmp(&gb.display_name()),
    };
    let oriented = if state.view.sort_desc {
        ord.reverse()
    } else {
        ord
    };
    oriented.then_with(|| a.id.cmp(&b.id))
}

fn compare_groups(a: &GroupRollup, b: &GroupRollup, state: &GaugeState) -> Ordering {
    let ra = state
        .computed
        .group_rates_map
        .get(&a.key)
        .copied()
        .unwrap_or_default();
    let rb = state
        .computed
        .group_rates_map
        .get(&b.key)
        .copied()
        .unwrap_or_default();
    let ord = match state.view.sort_col {
        SortColumn::Mem => a.rss_sum.cmp(&b.rss_sum),
        SortColumn::Io => {
            let ia = ra
                .io_read_bytes_per_sec
                .unwrap_or(0)
                .saturating_add(ra.io_write_bytes_per_sec.unwrap_or(0));
            let ib = rb
                .io_read_bytes_per_sec
                .unwrap_or(0)
                .saturating_add(rb.io_write_bytes_per_sec.unwrap_or(0));
            ia.cmp(&ib)
        }
        _ => ra
            .cpu_bps
            .unwrap_or(0)
            .cmp(&rb.cpu_bps.unwrap_or(0))
            .then_with(|| a.rss_sum.cmp(&b.rss_sum)),
    };
    let oriented = if state.view.sort_desc {
        ord.reverse()
    } else {
        ord
    };
    oriented.then_with(|| a.key.cmp(&b.key))
}

/// Project visible rows in `G` group-by-grove rollup mode.
#[must_use]
pub(crate) fn project_group_rows(state: &GaugeState, curr: &SystemSnapshot) -> Vec<VisibleRow> {
    let query = state.ui.filter_field.text().trim();
    let mut groups: Vec<&GroupRollup> = state
        .computed
        .groups
        .iter()
        .filter(|g| {
            let matches_grove = state
                .view
                .grove_filter
                .as_ref()
                .is_none_or(|gf| &g.key == gf);
            let matches_q = query.is_empty()
                || contains_ci(&g.key.display_name(), query)
                || contains_ci(g.cgroup_path.as_str(), query);
            matches_grove && matches_q
        })
        .collect();
    groups.sort_by(|a, b| compare_groups(a, b, state));

    let by_ref: BTreeMap<ProcessRef, &ProcessRecord> =
        curr.tasks.processes.iter().map(|r| (r.id, r)).collect();
    let mut rows = Vec::new();
    for g in groups {
        let expanded = state.ui.expanded_groups.contains(&g.key);
        rows.push(VisibleRow::GroupHeader {
            key: g.key.clone(),
            expanded,
        });
        if expanded {
            let mut members: Vec<&ProcessRecord> = g
                .members
                .iter()
                .filter_map(|id| by_ref.get(id).copied())
                .collect();
            members.sort_by(|a, b| compare_processes(a, b, &g.key, &g.key, state));
            let last_idx = members.len().saturating_sub(1);
            for (idx, m) in members.into_iter().enumerate() {
                let branch = if idx == last_idx { "└ " } else { "├ " };
                rows.push(VisibleRow::Process {
                    id: m.id,
                    tree_prefix: branch.to_string(),
                    group: g.key.clone(),
                });
            }
        }
    }
    rows
}

/// Project visible rows in flat or `F5` tree mode.
#[must_use]
pub(crate) fn project_process_rows(state: &GaugeState, curr: &SystemSnapshot) -> Vec<VisibleRow> {
    let mut pairs: Vec<(&ProcessRecord, GroupKey)> = curr
        .tasks
        .processes
        .iter()
        .filter_map(|r| {
            let g = assign_group(&r.cgroup, &curr.tasks.grove_hints);
            if process_matches_filter(r, &g, state) {
                Some((r, g))
            } else {
                None
            }
        })
        .collect();
    pairs.sort_by(|(a, ga), (b, gb)| compare_processes(a, b, ga, gb, state));

    if state.view.tab != GaugeTab::Tree {
        return pairs
            .into_iter()
            .map(|(r, g)| VisibleRow::Process {
                id: r.id,
                tree_prefix: String::new(),
                group: g,
            })
            .collect();
    }

    let nodes: Vec<TreeNode> = pairs
        .iter()
        .map(|(r, _)| TreeNode {
            id: r.id,
            ppid: r.ppid,
        })
        .collect();
    let group_map: BTreeMap<ProcessRef, GroupKey> =
        pairs.into_iter().map(|(r, g)| (r.id, g)).collect();
    flatten_forest(&build_forest(&nodes))
        .into_iter()
        .map(|row| VisibleRow::Process {
            id: row.id,
            tree_prefix: row.prefix,
            group: group_map.get(&row.id).cloned().unwrap_or(GroupKey::Host),
        })
        .collect()
}

/// Project visible rows in `F6` listening/bound Ports mode.
#[must_use]
pub(crate) fn project_port_rows(state: &GaugeState, curr: &SystemSnapshot) -> Vec<VisibleRow> {
    let query = state.ui.filter_field.text().trim();
    let by_ref: BTreeMap<ProcessRef, &ProcessRecord> =
        curr.tasks.processes.iter().map(|r| (r.id, r)).collect();
    let mut rows = Vec::new();
    for (idx, p) in curr.tasks.ports.iter().enumerate() {
        let owner_rec = p.owner.and_then(|id| by_ref.get(&id).copied());
        let group = owner_rec.map(|rec| assign_group(&rec.cgroup, &curr.tasks.grove_hints));
        if let Some(ref gf) = state.view.grove_filter
            && group.as_ref() != Some(gf)
        {
            continue;
        }
        if !query.is_empty() {
            let port_s = p.local_port.to_string();
            let pid_s = p
                .owner
                .map_or_else(String::new, |o| o.pid.as_u32().to_string());
            let matches = port_s.contains(query)
                || contains_ci(p.proto.as_str(), query)
                || contains_ci(&p.local_addr, query)
                || pid_s.contains(query)
                || owner_rec.is_some_and(|r| {
                    contains_ci(&r.command, query)
                        || contains_ci(&r.comm, query)
                        || contains_ci(&r.user, query)
                })
                || group
                    .as_ref()
                    .is_some_and(|g| contains_ci(&g.display_name(), query));
            if !matches {
                continue;
            }
        }
        rows.push(VisibleRow::Port {
            port_idx: idx,
            owner: p.owner,
            group,
        });
    }
    rows
}
