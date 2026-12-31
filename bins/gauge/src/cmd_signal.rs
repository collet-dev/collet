//! Race-free 3-step `pidfd` CLI signaling subcommand (`gauge signal`, Issue #26).
//!
//! Strictly reuses [`crate::pidfd::deliver_signal`] (`pidfd_open` + `/proc/<pid>/stat`
//! `start_ticks` + `/proc/self/fdinfo/<fd>` `Pid:` check) — zero raw `kill(2)` fallback.

use std::io::{self, BufRead};

use collet_proc::{
    ProcessRef, SignalKind, SignalOutcome, SignalResultItemV1, SignalScope, SignalTargetWireV1,
    StartTicks, ValidPid, build_signal_envelope,
};
use collet_schema::{EXIT_FAILURE, EXIT_OK, to_canonical_json};

use crate::cli::SignalCliArgs;
use crate::event_loop::{GaugeClock, write_stdout_epipe_safe};
use crate::pidfd::{PidfdPort, deliver_signal};

fn deliver_one(
    port: &impl PidfdPort,
    raw_pid: u32,
    start_ticks: u64,
    sig: SignalKind,
) -> SignalResultItemV1 {
    let Some(pid) = ValidPid::try_new(raw_pid) else {
        return SignalResultItemV1 {
            pid: raw_pid,
            start_ticks,
            signal: sig.label().to_string(),
            status: "invalid_pid".to_string(),
            delivered: false,
            detail: Some("PID outside valid Linux range 1..=4194304".to_string()),
        };
    };
    let target = ProcessRef::new(pid, StartTicks(start_ticks));
    let outcome = deliver_signal(port, &SignalScope::Process(target), sig);
    match outcome {
        SignalOutcome::Sent { .. } => SignalResultItemV1 {
            pid: raw_pid,
            start_ticks,
            signal: sig.label().to_string(),
            status: "sent".to_string(),
            delivered: true,
            detail: None,
        },
        SignalOutcome::Gone => SignalResultItemV1 {
            pid: raw_pid,
            start_ticks,
            signal: sig.label().to_string(),
            status: "gone".to_string(),
            delivered: false,
            detail: Some("process exited or start_ticks mismatch (0 signals sent)".to_string()),
        },
        SignalOutcome::PermissionDenied => SignalResultItemV1 {
            pid: raw_pid,
            start_ticks,
            signal: sig.label().to_string(),
            status: "permission_denied".to_string(),
            delivered: false,
            detail: Some("EPERM signaling target".to_string()),
        },
        SignalOutcome::ProtectedCgroup => SignalResultItemV1 {
            pid: raw_pid,
            start_ticks,
            signal: sig.label().to_string(),
            status: "protected_cgroup".to_string(),
            delivered: false,
            detail: Some("protected cgroup".to_string()),
        },
        SignalOutcome::Failed(msg) => SignalResultItemV1 {
            pid: raw_pid,
            start_ticks,
            signal: sig.label().to_string(),
            status: "failed".to_string(),
            delivered: false,
            detail: Some(collet_term::sanitize(&msg)),
        },
    }
}

fn parse_signal_target_line(trimmed: &str) -> io::Result<SignalTargetWireV1> {
    let val: serde_json::Value = serde_json::from_str(trimmed).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid JSONL signal target: {e}"),
        )
    })?;
    if val.get("pid").is_some() {
        return serde_json::from_value::<SignalTargetWireV1>(val).map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid JSONL signal target: {e}"),
            )
        });
    }
    if let Some(inner) = val.get("data") {
        return serde_json::from_value::<SignalTargetWireV1>(inner.clone()).map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid envelope JSONL signal target: {e}"),
            )
        });
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid JSONL signal target: missing pid/start_ticks",
    ))
}

fn collect_targets(cfg: SignalCliArgs) -> io::Result<Vec<(u32, u64, SignalKind)>> {
    if !cfg.stdin_jsonl {
        let pid = cfg.pid.unwrap_or(0);
        let st = cfg.start_ticks.unwrap_or(0);
        return Ok(vec![(pid, st, cfg.signal)]);
    }
    let stdin = io::stdin().lock();
    let mut targets = Vec::new();
    for line_res in stdin.lines() {
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed = parse_signal_target_line(trimmed)?;
        let sig = match parsed.sig.as_deref() {
            Some(name) => SignalKind::from_name(name).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("unknown signal '{name}' in JSONL"),
                )
            })?,
            None => cfg.signal,
        };
        targets.push((parsed.pid, parsed.start_ticks, sig));
    }
    Ok(targets)
}

/// Execute `gauge signal` via 3-step verified `pidfd` delivery and return process exit code.
pub fn run_signal_cmd(
    cfg: SignalCliArgs,
    port: &impl PidfdPort,
    clock: GaugeClock,
) -> io::Result<i32> {
    let targets = collect_targets(cfg)?;
    let mut results = Vec::with_capacity(targets.len());
    for (pid, start_ticks, sig) in targets {
        results.push(deliver_one(port, pid, start_ticks, sig));
    }
    let any_failed = results.iter().any(|r| !r.delivered);
    let output = if cfg.json {
        let env = build_signal_envelope(clock.now_unix_ms(), results);
        let mut s = to_canonical_json(&env)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        s.push('\n');
        s
    } else {
        let mut s = String::new();
        for r in &results {
            let tail = r
                .detail
                .as_deref()
                .map_or(String::new(), |d| format!(" ({d})"));
            s.push_str(&format!(
                "pid={} start_ticks={} sig={} status={}{tail}\n",
                r.pid, r.start_ticks, r.signal, r.status
            ));
        }
        s
    };
    let _ = write_stdout_epipe_safe(output.as_bytes())?;
    Ok(if any_failed { EXIT_FAILURE } else { EXIT_OK })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_signal_target_accepts_flat_and_envelope_jsonl() {
        let flat = r#"{"kind":"gauge.port.v1","local_port":8080,"pid":4242,"start_ticks":987654,"comm":"node","grove":"host"}"#;
        let t1 = parse_signal_target_line(flat).expect("flat port jsonl");
        assert_eq!(t1.pid, 4242);
        assert_eq!(t1.start_ticks, 987654);
        assert_eq!(t1.sig, None);

        let wrapped = r#"{"schema_version":1,"tool":"gauge","kind":"gauge.port.v1","data":{"pid":5150,"start_ticks":112233,"sig":"INT"}}"#;
        let t2 = parse_signal_target_line(wrapped).expect("envelope jsonl");
        assert_eq!(t2.pid, 5150);
        assert_eq!(t2.start_ticks, 112233);
        assert_eq!(t2.sig.as_deref(), Some("INT"));
    }
}
