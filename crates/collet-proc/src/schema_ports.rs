//! Schema-locked `#[tauten::persisted]` wire contracts (`TAU-P001`/`TAU-P002`) for
//! `gauge --ports --json` (`gauge.ports.v1`) and `gauge signal` (`gauge.signal.v1`)
//! (Issue #26).

use core::fmt::Write as _;
use std::collections::BTreeMap;

use collet_schema::{JsonEnvelope, Millis, ToolName};
use collet_term::{ColorTier, SemanticTokens, SgrStyle, sanitize};
use serde::{Deserialize, Serialize};

use crate::attribute::assign_group;
use crate::net::{BoundPortRow, SocketProto};
use crate::schema::{
    ComputedFrame, GroupKindWireV1, HostWireV1, SystemSnapshot, TaskStateWireV1,
    project_group_kind, project_host, project_task_state,
};
use crate::types::{ProcessRecord, ProcessRef};

/// Wire kind discriminator for listening/bound ports (`gauge --ports --json`).
pub const KIND_PORTS_V1: &str = "gauge.ports.v1";

/// Wire kind discriminator for single-port JSONL records (`gauge --ports --jsonl`).
pub const KIND_PORT_RECORD_V1: &str = "gauge.port.v1";

/// Wire kind discriminator for single-process JSONL records (`gauge --procs --jsonl`).
pub const KIND_PROC_RECORD_V1: &str = "gauge.proc.v1";

/// Wire kind discriminator for verified `pidfd` signal results (`gauge signal --json`).
pub const KIND_SIGNAL_V1: &str = "gauge.signal.v1";

#[tauten::persisted]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SocketProtoWireV1 {
    Tcp,
    Tcp6,
    Udp,
    Udp6,
}

impl From<SocketProto> for SocketProtoWireV1 {
    fn from(proto: SocketProto) -> Self {
        match proto {
            SocketProto::Tcp => Self::Tcp,
            SocketProto::Tcp6 => Self::Tcp6,
            SocketProto::Udp => Self::Udp,
            SocketProto::Udp6 => Self::Udp6,
        }
    }
}

/// Listening or bound socket row attributed to an optional lifetime `(pid, start_ticks)` (`11` fields <= 12).
#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundPortWireV1 {
    pub proto: SocketProtoWireV1,
    pub local_addr: String,
    pub local_port: u16,
    pub uid: u32,
    pub inode: u64,
    pub pid: Option<u32>,
    pub start_ticks: Option<u64>,
    pub user: Option<String>,
    pub group_kind: Option<GroupKindWireV1>,
    pub group_name: Option<String>,
    pub command: Option<String>,
}

/// Top-level payload for `gauge --ports --json` (`gauge.ports.v1`).
#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GaugePortsV1 {
    pub host: HostWireV1,
    pub ports: Vec<BoundPortWireV1>,
}

/// Flat per-port JSONL record for `gauge --ports --jsonl` (`12` fields <= 12).
///
/// Carries top-level `pid`, `start_ticks`, `local_port`, `comm`, `grove`, and `command`
/// so `gauge --ports --jsonl | stride pick --jsonl --show local_port,comm,grove | gauge signal --stdin-jsonl`
/// composes with zero reshaping (RFC-0010 §5, Issue #44).
#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundPortJsonlV1 {
    pub kind: String,
    pub proto: SocketProtoWireV1,
    pub local_addr: String,
    pub local_port: u16,
    pub pid: Option<u32>,
    pub start_ticks: Option<u64>,
    pub user: Option<String>,
    pub comm: Option<String>,
    pub grove: Option<String>,
    pub command: Option<String>,
    pub uid: u32,
    pub inode: u64,
}

/// Flat per-process JSONL record for `gauge --procs --jsonl` (`12` fields <= 12).
///
/// Carries top-level `pid` and `start_ticks` compatible with `gauge signal --stdin-jsonl`.
#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessJsonlV1 {
    pub kind: String,
    pub pid: u32,
    pub start_ticks: u64,
    pub ppid: Option<u32>,
    pub user: String,
    pub state: TaskStateWireV1,
    pub comm: String,
    pub grove: String,
    pub cpu_bps: Option<u64>,
    pub rss_kib: u64,
    pub threads: u32,
    pub command: String,
}

/// Input JSONL target record for `gauge signal --stdin-jsonl` (`3` fields <= 12).
#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalTargetWireV1 {
    pub pid: u32,
    pub start_ticks: u64,
    #[serde(default)]
    pub sig: Option<String>,
}

/// Per-target verified signal delivery status (`6` fields <= 12).
#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalResultItemV1 {
    pub pid: u32,
    pub start_ticks: u64,
    pub signal: String,
    pub status: String,
    pub delivered: bool,
    pub detail: Option<String>,
}

/// Top-level payload for `gauge signal --json` (`gauge.signal.v1`).
#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GaugeSignalV1 {
    pub sent_count: u32,
    pub failed_count: u32,
    pub results: Vec<SignalResultItemV1>,
}

fn project_port_row(
    row: &BoundPortRow,
    snap: &SystemSnapshot,
    by_ref: &BTreeMap<ProcessRef, &ProcessRecord>,
) -> BoundPortWireV1 {
    let owner_rec = row.owner.and_then(|id| by_ref.get(&id).copied());
    let group_key = owner_rec.map(|rec| assign_group(&rec.cgroup, &snap.tasks.grove_hints));
    BoundPortWireV1 {
        proto: SocketProtoWireV1::from(row.proto),
        local_addr: sanitize(&row.local_addr),
        local_port: row.local_port,
        uid: row.uid,
        inode: row.inode,
        pid: row.owner.map(|o| o.pid.as_u32()),
        start_ticks: row.owner.map(|o| o.start_ticks.as_u64()),
        user: owner_rec.map(|r| sanitize(&r.user)),
        group_kind: group_key.as_ref().map(project_group_kind),
        group_name: group_key.map(|k| sanitize(&k.display_name())),
        command: owner_rec.map(|r| sanitize(&r.command)),
    }
}

/// Build the canonical `gauge.ports.v1` JSON envelope from a scanned [`SystemSnapshot`].
#[must_use]
pub fn build_ports_envelope(snap: &SystemSnapshot) -> JsonEnvelope<GaugePortsV1> {
    let by_ref: BTreeMap<ProcessRef, &ProcessRecord> =
        snap.tasks.processes.iter().map(|r| (r.id, r)).collect();
    let ports: Vec<BoundPortWireV1> = snap
        .tasks
        .ports
        .iter()
        .map(|row| project_port_row(row, snap, &by_ref))
        .collect();
    let payload = GaugePortsV1 {
        host: project_host(&snap.host),
        ports,
    };
    JsonEnvelope::v1(
        ToolName::Gauge,
        KIND_PORTS_V1,
        Millis::new(snap.captured_at_unix_ms),
        payload,
    )
}

/// Build deterministic per-port JSONL records (`gauge --ports --jsonl`).
#[must_use]
pub fn build_ports_jsonl_records(snap: &SystemSnapshot) -> Vec<BoundPortJsonlV1> {
    let by_ref: BTreeMap<ProcessRef, &ProcessRecord> =
        snap.tasks.processes.iter().map(|r| (r.id, r)).collect();
    let mut rows: Vec<BoundPortJsonlV1> = snap
        .tasks
        .ports
        .iter()
        .map(|row| {
            let owner_rec = row.owner.and_then(|id| by_ref.get(&id).copied());
            let grove = owner_rec.map(|rec| {
                sanitize(&assign_group(&rec.cgroup, &snap.tasks.grove_hints).display_name())
            });
            BoundPortJsonlV1 {
                kind: KIND_PORT_RECORD_V1.to_string(),
                proto: SocketProtoWireV1::from(row.proto),
                local_addr: sanitize(&row.local_addr),
                local_port: row.local_port,
                pid: row.owner.map(|o| o.pid.as_u32()),
                start_ticks: row.owner.map(|o| o.start_ticks.as_u64()),
                user: owner_rec.map(|r| sanitize(&r.user)),
                comm: owner_rec.map(|r| sanitize(&r.comm)),
                grove,
                command: owner_rec.map(|r| sanitize(&r.command)),
                uid: row.uid,
                inode: row.inode,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        a.local_port
            .cmp(&b.local_port)
            .then_with(|| a.proto.cmp(&b.proto))
            .then_with(|| a.local_addr.cmp(&b.local_addr))
            .then_with(|| a.inode.cmp(&b.inode))
    });
    rows
}

/// Build deterministic per-process JSONL records (`gauge --procs --jsonl`).
#[must_use]
pub fn build_procs_jsonl_records(
    snap: &SystemSnapshot,
    computed: &ComputedFrame,
) -> Vec<ProcessJsonlV1> {
    let mut rows: Vec<ProcessJsonlV1> = snap
        .tasks
        .processes
        .iter()
        .map(|p| {
            let gk = assign_group(&p.cgroup, &snap.tasks.grove_hints);
            let pr = computed.proc_rates.get(&p.id).copied().unwrap_or_default();
            ProcessJsonlV1 {
                kind: KIND_PROC_RECORD_V1.to_string(),
                pid: p.id.pid.as_u32(),
                start_ticks: p.id.start_ticks.as_u64(),
                ppid: p.ppid.map(|v| v.as_u32()),
                user: sanitize(&p.user),
                state: project_task_state(p.state),
                comm: sanitize(&p.comm),
                grove: sanitize(&gk.display_name()),
                cpu_bps: pr.cpu_bps,
                rss_kib: p.mem.rss_bytes / 1024,
                threads: p.timing.threads,
                command: sanitize(&p.command),
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        a.pid
            .cmp(&b.pid)
            .then_with(|| a.start_ticks.cmp(&b.start_ticks))
    });
    rows
}

/// Build the canonical `gauge.signal.v1` JSON envelope from per-target delivery results.
#[must_use]
pub fn build_signal_envelope(
    captured_at_unix_ms: u64,
    results: Vec<SignalResultItemV1>,
) -> JsonEnvelope<GaugeSignalV1> {
    let mut sent_count: u32 = 0;
    let mut failed_count: u32 = 0;
    for r in &results {
        if r.delivered {
            sent_count = sent_count.saturating_add(1);
        } else {
            failed_count = failed_count.saturating_add(1);
        }
    }
    JsonEnvelope::v1(
        ToolName::Gauge,
        KIND_SIGNAL_V1,
        Millis::new(captured_at_unix_ms),
        GaugeSignalV1 {
            sent_count,
            failed_count,
            results,
        },
    )
}

fn push_styled(out: &mut String, text: &str, style: SgrStyle, tier: ColorTier) {
    if tier == ColorTier::NoColor {
        out.push_str(text);
        return;
    }
    let mut seq = String::new();
    style.write_sgr(tier, &mut seq);
    if seq.is_empty() {
        out.push_str(text);
    } else {
        out.push_str(&seq);
        out.push_str(text);
        out.push_str("\x1b[0m");
    }
}

/// Format a crisp human-readable listening ports table for `gauge --ports`.
#[must_use]
pub fn format_ports_plain(
    snap: &SystemSnapshot,
    color_tier: ColorTier,
    tokens: &SemanticTokens,
) -> String {
    let by_ref: BTreeMap<ProcessRef, &ProcessRecord> =
        snap.tasks.processes.iter().map(|r| (r.id, r)).collect();
    let mut out = String::with_capacity(512);
    let hdr_st = SgrStyle::fg(tokens.inks.secondary).with_bold();
    let port_st = SgrStyle::fg(tokens.accents.focus).with_bold();
    let muted_st = SgrStyle::fg(tokens.inks.muted);

    push_styled(
        &mut out,
        &format!(
            "{:<5} {:>5}  {:<22} {:>7}  {:<10} {:<14} {}\n",
            "PROTO", "PORT", "ADDRESS", "PID", "USER", "GROVE", "COMMAND"
        ),
        hdr_st,
        color_tier,
    );
    if snap.tasks.ports.is_empty() {
        push_styled(
            &mut out,
            "(no listening TCP or bound UDP sockets visible)\n",
            muted_st,
            color_tier,
        );
        return out;
    }
    for row in &snap.tasks.ports {
        let owner_rec = row.owner.and_then(|id| by_ref.get(&id).copied());
        let pid_s = row
            .owner
            .map_or_else(|| "—".to_string(), |o| o.pid.as_u32().to_string());
        let user_s = owner_rec.map_or_else(|| row.uid.to_string(), |r| sanitize(&r.user));
        let grove_s = owner_rec.map_or_else(
            || "—".to_string(),
            |r| sanitize(&assign_group(&r.cgroup, &snap.tasks.grove_hints).display_name()),
        );
        let cmd_s = owner_rec.map_or_else(|| "—".to_string(), |r| sanitize(&r.command));
        let _ = write!(out, "{:<5} ", row.proto.as_str());
        push_styled(
            &mut out,
            &format!("{:>5}", row.local_port),
            port_st,
            color_tier,
        );
        let _ = writeln!(
            out,
            "  {:<22} {:>7}  {:<10} {:<14} {}",
            sanitize(&row.local_addr),
            pid_s,
            user_s,
            grove_s,
            cmd_s
        );
    }
    out
}
