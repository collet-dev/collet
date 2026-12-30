//! Zero-coupling deepest-prefix Grove, Container, App, and Systemd Unit attribution
//! (RFC-0002 §2.5, Law Group III).
//!
//! Mirrors `lean/Collet/Proc.lean` and is differentially verified against `collet-calc proc attribute`.

use crate::types::{CgroupPath, ProcessRecord, ProcessRef};

/// Recognized container runtime identifier extracted purely from cgroup v2 path segments.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ContainerRuntime {
    Podman,
    Docker,
    Lxc,
}

impl ContainerRuntime {
    /// Short lowercase display prefix.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Podman => "podman",
            Self::Docker => "docker",
            Self::Lxc => "lxc",
        }
    }
}

/// Total, mutually exclusive workload attribution key for every live process.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GroupKey {
    /// Named Alder Grove or Distrobox rootless container (e.g., `alder-dev`, `work-wsl`).
    Grove(String),
    /// Standard OCI/LXC container without grove metadata (`podman:<8hex>`, `docker:<8hex>`).
    Container {
        runtime: ContainerRuntime,
        id: String,
    },
    /// Freedesktop / systemd XDG application scope (`app-*.scope`).
    App(String),
    /// Systemd service or user session unit (`systemd-journald.service`, `tmux-spawn-*.scope`).
    Unit(String),
    /// Uncategorized host processes, `init.scope`, and kernel threads.
    Host,
}

impl GroupKey {
    /// Compact human-readable group display label.
    #[must_use]
    pub fn display_name(&self) -> String {
        match self {
            Self::Grove(name) => name.clone(),
            Self::Container { runtime, id } => format!("{}:{id}", runtime.as_str()),
            Self::App(name) => name.clone(),
            Self::Unit(name) => name.clone(),
            Self::Host => "host".to_string(),
        }
    }

    /// Short kind label for `G` rollup views (`grove`, `container`, `app`, `unit`, `host`).
    #[must_use]
    pub const fn kind_label(&self) -> &'static str {
        match self {
            Self::Grove(_) => "grove",
            Self::Container { .. } => "container",
            Self::App(_) => "app",
            Self::Unit(_) => "unit",
            Self::Host => "host",
        }
    }
}

/// Cached cgroup-prefix hint discovered from a container scope leader's `CONTAINER_ID`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroveHint {
    pub path: CgroupPath,
    pub key: GroupKey,
}

/// Minimal attribution input record (also used by Lean differential tests).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttrProc {
    pub id: ProcessRef,
    pub cgroup: CgroupPath,
    pub rss_bytes: u64,
}

/// Mutually exclusive group bucket produced by [`attribute_snapshot`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupRollup {
    pub key: GroupKey,
    pub cgroup_path: CgroupPath,
    pub members: Vec<ProcessRef>,
    pub rss_sum: u64,
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Unescape systemd `\xNN` hex escape sequences in unit/app names (sanitized output).
#[must_use]
pub fn unescape_systemd_name(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i: usize = 0;
    while i < bytes.len() {
        let cur = bytes.get(i).copied().unwrap_or(0);
        if cur == b'\\'
            && bytes.get(i + 1) == Some(&b'x')
            && let (Some(hi), Some(lo)) = (
                bytes.get(i + 2).copied().and_then(hex_nibble),
                bytes.get(i + 3).copied().and_then(hex_nibble),
            )
        {
            out.push((hi << 4) | lo);
            i += 4;
            continue;
        }
        out.push(cur);
        i += 1;
    }
    collet_term::sanitize(&String::from_utf8_lossy(&out))
}

fn short_id(s: &str) -> String {
    s.chars().take(8).collect()
}

fn classify_container_seg(seg: &str) -> Option<GroupKey> {
    if let Some(rest) = seg.strip_prefix("libpod-") {
        let body = rest.strip_suffix(".scope").unwrap_or(rest);
        return Some(GroupKey::Container {
            runtime: ContainerRuntime::Podman,
            id: short_id(body),
        });
    }
    if let Some(rest) = seg.strip_prefix("docker-") {
        let body = rest.strip_suffix(".scope").unwrap_or(rest);
        return Some(GroupKey::Container {
            runtime: ContainerRuntime::Docker,
            id: short_id(body),
        });
    }
    if let Some(rest) = seg.strip_prefix("grove-") {
        let body = rest.strip_suffix(".scope").unwrap_or(rest);
        return Some(GroupKey::Grove(body.to_string()));
    }
    if let Some(rest) = seg.strip_prefix("lxc.payload.") {
        return Some(GroupKey::Container {
            runtime: ContainerRuntime::Lxc,
            id: rest.to_string(),
        });
    }
    None
}

/// Fallback cgroup classifier when no explicit `GroveHint` matches `cgroup`.
///
/// Mirrors `Collet.Proc.classifyCgroupFallback` segment-for-segment.
#[must_use]
pub fn classify_cgroup_fallback(cgroup: &CgroupPath) -> GroupKey {
    let segs = cgroup.segments();
    for seg in segs.iter().rev() {
        if let Some(k) = classify_container_seg(seg) {
            return k;
        }
    }
    let Some(leaf) = segs.last() else {
        return GroupKey::Host;
    };
    if let Some(rest) = leaf.strip_prefix("app-") {
        let body = rest.strip_suffix(".scope").unwrap_or(rest);
        return GroupKey::App(body.to_string());
    }
    let is_unit = leaf.ends_with(".service") || leaf.ends_with(".scope");
    if is_unit && leaf != "init.scope" && !leaf.starts_with("user@") {
        return GroupKey::Unit(leaf.clone());
    }
    GroupKey::Host
}

/// Select the deepest matching `GroveHint` prefix for `cgroup`.
#[must_use]
pub fn best_hint<'a>(cgroup: &CgroupPath, hints: &'a [GroveHint]) -> Option<&'a GroveHint> {
    let mut best: Option<&'a GroveHint> = None;
    for hint in hints {
        if !cgroup.starts_with_path(&hint.path) {
            continue;
        }
        let deeper = match best {
            None => true,
            Some(cur) => hint.path.segments().len() > cur.path.segments().len(),
        };
        if deeper {
            best = Some(hint);
        }
    }
    best
}

/// Assign a single cgroup path to its unique [`GroupKey`] via deepest-prefix precedence.
#[must_use]
pub fn assign_group(cgroup: &CgroupPath, hints: &[GroveHint]) -> GroupKey {
    match best_hint(cgroup, hints) {
        Some(h) => h.key.clone(),
        None => classify_cgroup_fallback(cgroup),
    }
}

fn insert_group_member(
    groups: &mut Vec<GroupRollup>,
    key: GroupKey,
    cgroup_path: CgroupPath,
    id: ProcessRef,
    rss_bytes: u64,
) {
    for g in groups.iter_mut() {
        if g.key == key {
            g.members.push(id);
            g.rss_sum = g.rss_sum.saturating_add(rss_bytes);
            return;
        }
    }
    groups.push(GroupRollup {
        key,
        cgroup_path,
        members: vec![id],
        rss_sum: rss_bytes,
    });
}

/// Partition raw [`AttrProc`] entries into mutually exclusive [`GroupRollup`] buckets.
///
/// Matches `Collet.Proc.attributeSnapshot` exactly in bucket order, membership, and RSS sum.
#[must_use]
pub fn attribute_attr_procs(procs: &[AttrProc], hints: &[GroveHint]) -> Vec<GroupRollup> {
    let mut groups: Vec<GroupRollup> = Vec::new();
    for p in procs {
        let (key, representative_path) = match best_hint(&p.cgroup, hints) {
            Some(h) => (h.key.clone(), h.path.clone()),
            None => (classify_cgroup_fallback(&p.cgroup), p.cgroup.clone()),
        };
        insert_group_member(&mut groups, key, representative_path, p.id, p.rss_bytes);
    }
    groups
}

/// Partition a live snapshot of [`ProcessRecord`]s into mutually exclusive [`GroupRollup`] buckets.
#[must_use]
pub fn attribute_snapshot(records: &[ProcessRecord], hints: &[GroveHint]) -> Vec<GroupRollup> {
    let mut groups: Vec<GroupRollup> = Vec::new();
    for r in records {
        let (key, representative_path) = match best_hint(&r.cgroup, hints) {
            Some(h) => (h.key.clone(), h.path.clone()),
            None => (classify_cgroup_fallback(&r.cgroup), r.cgroup.clone()),
        };
        insert_group_member(&mut groups, key, representative_path, r.id, r.mem.rss_bytes);
    }
    groups
}

/// Return the enclosing container scope prefix (if any) for `cgroup` so `bins/gauge`
/// can memoize `CONTAINER_ID` hints once per scope.
#[must_use]
pub fn container_scope_prefix(cgroup: &CgroupPath) -> Option<CgroupPath> {
    let segs = cgroup.segments();
    for (idx, seg) in segs.iter().enumerate().rev() {
        if seg.starts_with("libpod-") || seg.starts_with("grove-") {
            let prefix_segs = segs.get(..=idx)?.to_vec();
            return Some(CgroupPath::from_segments(prefix_segs));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{StartTicks, ValidPid};

    #[test]
    fn deepest_prefix_hint_beats_shallower_hint_and_app_scope() {
        let hints = vec![
            GroveHint {
                path: CgroupPath::parse("/user.slice/user-1000.slice"),
                key: GroupKey::Grove("outer".into()),
            },
            GroveHint {
                path: CgroupPath::parse(
                    "/user.slice/user-1000.slice/user@1000.service/libpod-8f3c1a9e.scope",
                ),
                key: GroupKey::Grove("alder-dev".into()),
            },
        ];
        let nested = CgroupPath::parse(
            "/user.slice/user-1000.slice/user@1000.service/libpod-8f3c1a9e.scope/app-org.gnome.Terminal.scope",
        );
        assert_eq!(
            assign_group(&nested, &hints),
            GroupKey::Grove("alder-dev".into())
        );
    }

    #[test]
    fn unescapes_systemd_hex_sequences_safely() {
        assert_eq!(
            unescape_systemd_name(r"app-org\x2dgnome\x2dTerminal.scope"),
            "app-org-gnome-Terminal.scope"
        );
        assert_eq!(unescape_systemd_name(r"bad\x1b[31mseq"), "badseq");
    }

    #[test]
    fn attribution_conserves_count_and_rss() {
        let procs = vec![
            AttrProc {
                id: ProcessRef::new(ValidPid::clamped(10), StartTicks(1)),
                cgroup: CgroupPath::parse("/user.slice/libpod-1234567890abcdef.scope/container"),
                rss_bytes: 1000,
            },
            AttrProc {
                id: ProcessRef::new(ValidPid::clamped(11), StartTicks(2)),
                cgroup: CgroupPath::parse("/system.slice/systemd-journald.service"),
                rss_bytes: 2500,
            },
            AttrProc {
                id: ProcessRef::new(ValidPid::clamped(12), StartTicks(3)),
                cgroup: CgroupPath::parse("/init.scope"),
                rss_bytes: 500,
            },
        ];
        let groups = attribute_attr_procs(&procs, &[]);
        let count: usize = groups.iter().map(|g| g.members.len()).sum();
        let rss: u64 = groups.iter().map(|g| g.rss_sum).sum();
        assert_eq!(count, 3);
        assert_eq!(rss, 4000);
        assert_eq!(
            groups[0].key,
            GroupKey::Container {
                runtime: ContainerRuntime::Podman,
                id: "12345678".into()
            }
        );
        assert_eq!(
            groups[1].key,
            GroupKey::Unit("systemd-journald.service".into())
        );
        assert_eq!(groups[2].key, GroupKey::Host);
    }
}
