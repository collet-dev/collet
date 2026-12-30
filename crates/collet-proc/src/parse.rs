//! Total adversary-safe Linux `/proc/<pid>/*` parsers (RFC-0002 §2.2).
//!
//! Zero panics, zero slice indexing, zero `unsafe`. Re-exports whole-machine, PSI,
//! cgroup v2 controller, and `/etc/passwd` parsers from [`crate::parse_sys`].

pub use crate::parse_sys::{
    is_whole_disk_name, parse_cgroup_cpu_stat, parse_cgroup_io_stat, parse_cgroup_memory_max,
    parse_diskstats, parse_loadavg, parse_meminfo, parse_passwd_map, parse_proc_stat,
    parse_psi_avg_bps, parse_psi_resource, parse_uptime_ms, parse_zram_mm_stat,
};

use crate::types::{
    CgroupPath, ParseError, SmapsRollup, StartTicks, TaskIo, TaskStat, TaskState, TaskStatm,
    TaskStatus, ValidPid,
};

fn parse_u64_tok(tokens: &[&str], idx: usize) -> Result<u64, ParseError> {
    tokens
        .get(idx)
        .ok_or(ParseError::MissingField)?
        .parse::<u64>()
        .map_err(|_| ParseError::MalformedField)
}

fn parse_u32_tok(tokens: &[&str], idx: usize) -> Result<u32, ParseError> {
    tokens
        .get(idx)
        .ok_or(ParseError::MissingField)?
        .parse::<u32>()
        .map_err(|_| ParseError::MalformedField)
}

fn parse_i32_tok(tokens: &[&str], idx: usize) -> Result<i32, ParseError> {
    tokens
        .get(idx)
        .ok_or(ParseError::MissingField)?
        .parse::<i32>()
        .map_err(|_| ParseError::MalformedField)
}

fn parse_kib_status_line(rest: &str) -> Option<u64> {
    let mut parts = rest.split_whitespace();
    let val = parts.next()?.parse::<u64>().ok()?;
    match parts.next() {
        Some("kB") | Some("KB") | Some("KiB") => val.checked_mul(1024),
        Some("B") | None => Some(val),
        _ => val.checked_mul(1024),
    }
}

/// Adversary-safe `/proc/<pid>/stat` parser using first `'('` and last `')'` framing.
///
/// Correctly handles task `comm` names containing spaces, newlines, ANSI escapes, and
/// nested or unbalanced parentheses.
pub fn parse_task_stat(text: &str) -> Result<TaskStat, ParseError> {
    let open = text.find('(').ok_or(ParseError::MalformedField)?;
    let close = text.rfind(')').ok_or(ParseError::MalformedField)?;
    if open >= close {
        return Err(ParseError::MalformedField);
    }
    let pid_raw = text
        .get(..open)
        .ok_or(ParseError::MalformedField)?
        .trim()
        .parse::<u32>()
        .map_err(|_| ParseError::InvalidPid)?;
    let pid = ValidPid::try_new(pid_raw).ok_or(ParseError::InvalidPid)?;
    let raw_comm = text
        .get(open + 1..close)
        .ok_or(ParseError::MalformedField)?;
    let comm = collet_term::sanitize(raw_comm);

    let after = text.get(close + 1..).ok_or(ParseError::MissingField)?;
    let tail: Vec<&str> = after.split_whitespace().collect();
    if tail.len() < 22 {
        return Err(ParseError::MissingField);
    }

    let state_ch = tail
        .first()
        .and_then(|s| s.chars().next())
        .ok_or(ParseError::MissingField)?;
    let state = TaskState::from_proc_char(state_ch);

    let ppid_raw = parse_u32_tok(&tail, 1)?;
    let ppid = if ppid_raw == 0 {
        None
    } else {
        Some(ValidPid::try_new(ppid_raw).ok_or(ParseError::InvalidPid)?)
    };
    let pgrp = parse_u32_tok(&tail, 2)?;
    let utime = parse_u64_tok(&tail, 11)?;
    let stime = parse_u64_tok(&tail, 12)?;
    let cpu_ticks = utime.checked_add(stime).ok_or(ParseError::Overflow)?;
    let nice = parse_i32_tok(&tail, 16)?;
    let num_threads = parse_u32_tok(&tail, 17)?;
    let start_ticks = StartTicks(parse_u64_tok(&tail, 19)?);
    let vsize_bytes = parse_u64_tok(&tail, 20)?;
    let rss_pages = parse_u64_tok(&tail, 21)?;

    Ok(TaskStat {
        pid,
        comm,
        state,
        ppid,
        pgrp,
        cpu_ticks,
        nice,
        num_threads,
        start_ticks,
        vsize_bytes,
        rss_pages,
    })
}

/// Parse `/proc/<pid>/statm` (`size resident shared ...` in pages).
pub fn parse_task_statm(text: &str) -> Result<TaskStatm, ParseError> {
    let mut iter = text.split_whitespace();
    let size_pages = iter
        .next()
        .ok_or(ParseError::Empty)?
        .parse::<u64>()
        .map_err(|_| ParseError::MalformedField)?;
    let resident_pages = iter
        .next()
        .ok_or(ParseError::MissingField)?
        .parse::<u64>()
        .map_err(|_| ParseError::MalformedField)?;
    let shared_pages = iter
        .next()
        .ok_or(ParseError::MissingField)?
        .parse::<u64>()
        .map_err(|_| ParseError::MalformedField)?;
    Ok(TaskStatm {
        size_pages,
        resident_pages,
        shared_pages,
    })
}

/// Parse `/proc/<pid>/status` (`Uid`, `VmRSS`, `VmSwap`, `Threads`).
#[must_use]
pub fn parse_task_status(text: &str) -> TaskStatus {
    let mut status = TaskStatus::default();
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        match key.trim() {
            "Uid" => {
                // Real UID is the first column.
                status.uid = rest.split_whitespace().next().and_then(|s| s.parse().ok());
            }
            "VmRSS" => status.vm_rss_bytes = parse_kib_status_line(rest),
            "VmSwap" => status.vm_swap_bytes = parse_kib_status_line(rest),
            "Threads" => {
                status.threads = rest.split_whitespace().next().and_then(|s| s.parse().ok());
            }
            _ => {}
        }
    }
    status
}

/// Parse `/proc/<pid>/io` (`read_bytes:` and `write_bytes:`).
pub fn parse_task_io(text: &str) -> Result<TaskIo, ParseError> {
    let mut read_bytes = None;
    let mut write_bytes = None;
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let trimmed = rest.trim();
        match key.trim() {
            "read_bytes" => {
                read_bytes = Some(
                    trimmed
                        .parse::<u64>()
                        .map_err(|_| ParseError::MalformedField)?,
                );
            }
            "write_bytes" => {
                write_bytes = Some(
                    trimmed
                        .parse::<u64>()
                        .map_err(|_| ParseError::MalformedField)?,
                );
            }
            _ => {}
        }
    }
    Ok(TaskIo {
        read_bytes: read_bytes.ok_or(ParseError::MissingField)?,
        write_bytes: write_bytes.ok_or(ParseError::MissingField)?,
    })
}

/// Parse `/proc/<pid>/cgroup` unified v2 hierarchy line (`0::/<path>`), stripping `" (deleted)"`.
#[must_use]
pub fn parse_task_cgroup(text: &str) -> CgroupPath {
    for line in text.lines() {
        if let Some(path) = line.trim().strip_prefix("0::") {
            return CgroupPath::parse(path);
        }
    }
    CgroupPath::root()
}

/// Parse NUL-separated `/proc/<pid>/cmdline` bytes, sanitizing untrusted terminal escapes.
///
/// Returns `(command, is_kernel_thread)`. Empty `cmdline` (kernel threads) falls back to
/// `"[<sanitized_comm>]"`.
#[must_use]
pub fn parse_task_cmdline(bytes: &[u8], fallback_comm: &str) -> (String, bool) {
    let mut parts: Vec<String> = Vec::new();
    for chunk in bytes.split(|&b| b == 0) {
        if chunk.is_empty() {
            continue;
        }
        let lossy = String::from_utf8_lossy(chunk);
        let clean = collet_term::sanitize(&lossy);
        if !clean.is_empty() {
            parts.push(clean);
        }
    }
    if parts.is_empty() {
        let clean_comm = collet_term::sanitize(fallback_comm);
        return (format!("[{clean_comm}]"), true);
    }
    (parts.join(" "), false)
}

/// Parse lazy single-PID `/proc/<pid>/smaps_rollup` memory counters.
pub fn parse_smaps_rollup(text: &str) -> Result<SmapsRollup, ParseError> {
    let mut pss = None;
    let mut out = SmapsRollup::default();
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let Some(val) = parse_kib_status_line(rest) else {
            continue;
        };
        match key.trim() {
            "Pss" => {
                pss = Some(val);
                out.pss_bytes = val;
            }
            "Private_Clean" => out.private_clean_bytes = val,
            "Private_Dirty" => out.private_dirty_bytes = val,
            "Shared_Clean" => out.shared_clean_bytes = val,
            "Shared_Dirty" => out.shared_dirty_bytes = val,
            "Referenced" => out.referenced_bytes = val,
            _ => {}
        }
    }
    let _ = pss.ok_or(ParseError::MissingField)?;
    Ok(out)
}

/// Parse `/proc/self/fdinfo/<pidfd>` `Pid:` line for sub-jiffy `pidfd` verification.
///
/// Returns `None` if the process has been reaped (`Pid:\t-1` or `0`) or if missing/malformed.
#[must_use]
pub fn parse_fdinfo_pid(text: &str) -> Option<ValidPid> {
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        if key.trim() == "Pid" {
            let raw = rest.trim().parse::<u32>().ok()?;
            return ValidPid::try_new(raw);
        }
    }
    None
}

/// Extract a single sanitized environment variable from NUL-delimited `/proc/<pid>/environ` bytes.
#[must_use]
pub fn parse_environ_var(bytes: &[u8], key: &str) -> Option<String> {
    let key_bytes = key.as_bytes();
    for entry in bytes.split(|&b| b == 0) {
        let Some(rest) = entry.strip_prefix(key_bytes) else {
            continue;
        };
        let Some(val_bytes) = rest.strip_prefix(b"=") else {
            continue;
        };
        let lossy = String::from_utf8_lossy(val_bytes);
        let clean = collet_term::sanitize(lossy.trim());
        if !clean.is_empty() {
            return Some(clean);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::types::UnitBps;

    #[test]
    fn task_stat_handles_spaces_newlines_and_nested_parens() {
        let stat = "4821 (Web Content (1)\n\x1b[31m) S 1402 1400 1400 0 -1 4194304 100 0 0 0 120 35 0 0 20 0 8 0 948120 4820000000 356000 18446744073709551615\n";
        let parsed = parse_task_stat(stat).expect("valid stat");
        assert_eq!(parsed.pid.as_u32(), 4821);
        assert_eq!(parsed.comm, "Web Content (1)");
        assert_eq!(parsed.state, TaskState::Sleeping);
        assert_eq!(parsed.ppid.map(ValidPid::as_u32), Some(1402));
        assert_eq!(parsed.pgrp, 1400);
        assert_eq!(parsed.cpu_ticks, 155);
        assert_eq!(parsed.nice, 0);
        assert_eq!(parsed.num_threads, 8);
        assert_eq!(parsed.start_ticks, StartTicks(948_120));
        assert_eq!(parsed.vsize_bytes, 4_820_000_000);
        assert_eq!(parsed.rss_pages, 356_000);
    }

    #[test]
    fn proc_stat_excludes_guest_double_counting() {
        // user=100 nice=10 sys=20 idle=500 iowait=30 irq=4 softirq=6 steal=5 guest=90 guest_nice=5
        let text = "\
cpu  100 10 20 500 30 4 6 5 90 5
cpu0 50 5 10 250 15 2 3 2 45 2
cpu1 50 5 10 250 15 2 3 3 45 3
intr 12345
";
        let sample = parse_proc_stat(text).expect("valid proc/stat");
        assert_eq!(sample.aggregate.user, 110);
        assert_eq!(sample.aggregate.sys, 35);
        assert_eq!(sample.aggregate.iowait, 30);
        assert_eq!(sample.aggregate.idle, 500);
        assert_eq!(sample.aggregate.total(), 675);
        assert_eq!(sample.per_core.len(), 2);
    }

    #[test]
    fn meminfo_and_psi_and_cgroup_parsers_handle_real_fixtures() {
        let mem = "\
MemTotal:       32768000 kB
MemFree:         4000000 kB
MemAvailable:   20000000 kB
Cached:          8000000 kB
SReclaimable:    1000000 kB
SwapTotal:       8388608 kB
SwapFree:        8388608 kB
";
        let info = parse_meminfo(mem).expect("meminfo");
        assert_eq!(info.total_bytes, 32_768_000 * 1024);
        assert_eq!(info.used_bytes, 12_768_000 * 1024);
        assert_eq!(info.cache_bytes, 9_000_000 * 1024);
        assert_eq!(info.swap_used_bytes, Some(0));

        let psi_cpu = "some avg10=0.40 avg60=0.18 avg300=0.05 total=18492014\n";
        let parsed_psi = parse_psi_resource(psi_cpu).expect("psi cpu without full");
        assert_eq!(parsed_psi.some.avg10_bps, UnitBps::clamped(40));
        assert!(parsed_psi.full.is_none());

        let cg =
            parse_task_cgroup("0::/user.slice/user-1000.slice/libpod-8f3c1a9e.scope (deleted)\n");
        assert_eq!(
            cg.as_str(),
            "/user.slice/user-1000.slice/libpod-8f3c1a9e.scope"
        );
        assert_eq!(
            parse_task_cmdline(b"rustc\0\x1b]52;c;evil\x07--crate-name\0collet\0", "rustc"),
            ("rustc --crate-name collet".to_string(), false)
        );
        assert_eq!(
            parse_task_cmdline(b"", "kworker/0:1"),
            ("[kworker/0:1]".into(), true)
        );
        assert_eq!(
            parse_fdinfo_pid("pos:\t0\nPid:\t1842\n").map(ValidPid::as_u32),
            Some(1842)
        );
        assert_eq!(parse_fdinfo_pid("pos:\t0\nPid:\t-1\n"), None);
        assert_eq!(
            parse_environ_var(
                b"HOME=/root\0CONTAINER_ID=alder-dev\0PATH=/bin\0",
                "CONTAINER_ID"
            ),
            Some("alder-dev".to_string())
        );
    }

    #[test]
    fn diskstats_whole_disk_filter_and_sum() {
        assert!(is_whole_disk_name("sda"));
        assert!(!is_whole_disk_name("sda1"));
        assert!(is_whole_disk_name("nvme0n1"));
        assert!(!is_whole_disk_name("nvme0n1p1"));
        assert!(!is_whole_disk_name("loop0"));
        assert!(!is_whole_disk_name("zram0"));
        let sample = "\
   8 0 sda 1 0 100 0 2 0 200 0 0 0 0
   8 1 sda1 1 0 100 0 2 0 200 0 0 0 0
 259 0 nvme0n1 1 0 50 0 2 0 60 0 0 0 0
 259 1 nvme0n1p1 1 0 50 0 2 0 60 0 0 0 0
";
        let totals = parse_diskstats(sample);
        assert_eq!(totals.read_bytes, 150 * 512);
        assert_eq!(totals.write_bytes, 260 * 512);
    }

    proptest! {
        #[test]
        fn fuzz_all_text_parsers_never_panic(s in ".*") {
            let _ = parse_task_stat(&s);
            let _ = parse_task_statm(&s);
            let _ = parse_task_status(&s);
            let _ = parse_task_io(&s);
            let _ = parse_task_cgroup(&s);
            let _ = parse_smaps_rollup(&s);
            let _ = parse_fdinfo_pid(&s);
            let _ = parse_proc_stat(&s);
            let _ = parse_meminfo(&s);
            let _ = parse_loadavg(&s);
            let _ = parse_uptime_ms(&s);
            let _ = parse_diskstats(&s);
            let _ = parse_zram_mm_stat(&s);
            let _ = parse_psi_avg_bps(&s);
            let _ = parse_psi_resource(&s);
            let _ = parse_cgroup_memory_max(&s);
            let _ = parse_cgroup_cpu_stat(&s);
            let _ = parse_cgroup_io_stat(&s);
            let _ = parse_passwd_map(&s);
        }

        #[test]
        fn fuzz_byte_parsers_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..256)) {
            let (cmd, _) = parse_task_cmdline(&bytes, "fallback");
            prop_assert!(cmd.chars().all(|c| !collet_term::is_forbidden_control(c)));
            let _ = parse_environ_var(&bytes, "CONTAINER_ID");
        }
    }
}
