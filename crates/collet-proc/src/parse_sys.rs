//! Total whole-machine, PSI, cgroup v2 controller, and `/etc/passwd` parsers
//! (RFC-0002 §2.2, §2.4).

use std::collections::BTreeMap;

use crate::types::{
    CoreTicks, DiskIoTotals, LoadAvg, MemInfo, ParseError, ProcStatSample, PsiLine, PsiResource,
    UnitBps, ZramStats,
};

fn parse_u64(tok: &str) -> Result<u64, ParseError> {
    tok.parse::<u64>().map_err(|_| ParseError::MalformedField)
}

fn parse_fixed_scaled(tok: &str, frac_digits: u32) -> Result<u64, ParseError> {
    let trimmed = tok.trim();
    if trimmed.is_empty() {
        return Err(ParseError::Empty);
    }
    let scale = 10u64.checked_pow(frac_digits).ok_or(ParseError::Overflow)?;
    let (whole_s, frac_s) = match trimmed.split_once('.') {
        Some((w, f)) => (w, f),
        None => (trimmed, ""),
    };
    let whole = if whole_s.is_empty() {
        0
    } else {
        parse_u64(whole_s)?
    };
    let mut frac: u64 = 0;
    let mut taken: u32 = 0;
    for b in frac_s.bytes() {
        if !b.is_ascii_digit() {
            return Err(ParseError::MalformedField);
        }
        if taken < frac_digits {
            frac = frac
                .checked_mul(10)
                .and_then(|v| v.checked_add(u64::from(b - b'0')))
                .ok_or(ParseError::Overflow)?;
            taken += 1;
        }
    }
    while taken < frac_digits {
        frac = frac.checked_mul(10).ok_or(ParseError::Overflow)?;
        taken += 1;
    }
    whole
        .checked_mul(scale)
        .and_then(|v| v.checked_add(frac))
        .ok_or(ParseError::Overflow)
}

fn parse_core_ticks_line(tokens: &[&str]) -> Result<CoreTicks, ParseError> {
    // /proc/stat fields after label: user nice system idle iowait irq softirq steal [guest guest_nice]
    // Fields 9 & 10 (guest, guest_nice) are intentionally EXCLUDED because Linux already
    // accounts them inside user and nice (kernel/sched/cputime.c).
    let user_raw = parse_u64(tokens.first().ok_or(ParseError::MissingField)?)?;
    let nice = parse_u64(tokens.get(1).ok_or(ParseError::MissingField)?)?;
    let system = parse_u64(tokens.get(2).ok_or(ParseError::MissingField)?)?;
    let idle = parse_u64(tokens.get(3).ok_or(ParseError::MissingField)?)?;
    let iowait = match tokens.get(4) {
        Some(t) => parse_u64(t)?,
        None => 0,
    };
    let irq = match tokens.get(5) {
        Some(t) => parse_u64(t)?,
        None => 0,
    };
    let softirq = match tokens.get(6) {
        Some(t) => parse_u64(t)?,
        None => 0,
    };
    let steal = match tokens.get(7) {
        Some(t) => parse_u64(t)?,
        None => 0,
    };
    let user = user_raw.checked_add(nice).ok_or(ParseError::Overflow)?;
    let sys = system
        .checked_add(irq)
        .and_then(|v| v.checked_add(softirq))
        .and_then(|v| v.checked_add(steal))
        .ok_or(ParseError::Overflow)?;
    Ok(CoreTicks {
        user,
        sys,
        iowait,
        idle,
    })
}

/// Parse `/proc/stat` into aggregate + per-core [`CoreTicks`] without guest double-counting.
pub fn parse_proc_stat(text: &str) -> Result<ProcStatSample, ParseError> {
    let mut aggregate = None;
    let mut per_core = Vec::new();
    for line in text.lines() {
        let mut iter = line.split_whitespace();
        let Some(label) = iter.next() else {
            continue;
        };
        if label == "cpu" {
            let fields: Vec<&str> = iter.collect();
            aggregate = Some(parse_core_ticks_line(&fields)?);
        } else if let Some(rest) = label.strip_prefix("cpu")
            && !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_digit())
        {
            let fields: Vec<&str> = iter.collect();
            per_core.push(parse_core_ticks_line(&fields)?);
        }
    }
    let agg = aggregate.ok_or(ParseError::MissingField)?;
    Ok(ProcStatSample {
        aggregate: agg,
        per_core,
    })
}

fn parse_kib_value(rest: &str) -> Result<u64, ParseError> {
    let mut parts = rest.split_whitespace();
    let raw = parse_u64(parts.next().ok_or(ParseError::MissingField)?)?;
    match parts.next() {
        Some("kB") | Some("KB") | Some("KiB") => raw.checked_mul(1024).ok_or(ParseError::Overflow),
        Some("B") | None => Ok(raw),
        _ => raw.checked_mul(1024).ok_or(ParseError::Overflow),
    }
}

/// Parse `/proc/meminfo` (`MemTotal`, `MemAvailable`, `Cached + SReclaimable`, swap).
pub fn parse_meminfo(text: &str) -> Result<MemInfo, ParseError> {
    let mut total = None;
    let mut avail = None;
    let mut free = None;
    let mut cached: u64 = 0;
    let mut sreclaimable: u64 = 0;
    let mut swap_total = None;
    let mut swap_free = None;

    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        match key.trim() {
            "MemTotal" => total = Some(parse_kib_value(rest)?),
            "MemAvailable" => avail = Some(parse_kib_value(rest)?),
            "MemFree" => free = Some(parse_kib_value(rest)?),
            "Cached" => cached = parse_kib_value(rest)?,
            "SReclaimable" => sreclaimable = parse_kib_value(rest)?,
            "SwapTotal" => swap_total = Some(parse_kib_value(rest)?),
            "SwapFree" => swap_free = Some(parse_kib_value(rest)?),
            _ => {}
        }
    }

    let total_bytes = total.ok_or(ParseError::MissingField)?;
    let available_bytes = avail.or(free).unwrap_or(0).min(total_bytes);
    let used_bytes = total_bytes.saturating_sub(available_bytes);
    let cache_bytes = cached.saturating_add(sreclaimable);
    let (swap_total_bytes, swap_free_bytes, swap_used_bytes) = match (swap_total, swap_free) {
        (Some(st), Some(sf)) if st > 0 => {
            let capped_free = sf.min(st);
            (
                Some(st),
                Some(capped_free),
                Some(st.saturating_sub(capped_free)),
            )
        }
        _ => (None, None, None),
    };

    Ok(MemInfo {
        total_bytes,
        available_bytes,
        used_bytes,
        cache_bytes,
        swap_total_bytes,
        swap_free_bytes,
        swap_used_bytes,
    })
}

/// Parse `/proc/loadavg` into integer `x100` fixed-point load averages (zero floats).
pub fn parse_loadavg(text: &str) -> Result<LoadAvg, ParseError> {
    let mut iter = text.split_whitespace();
    let one_x100 = parse_fixed_scaled(iter.next().ok_or(ParseError::MissingField)?, 2)?;
    let five_x100 = parse_fixed_scaled(iter.next().ok_or(ParseError::MissingField)?, 2)?;
    let fifteen_x100 = parse_fixed_scaled(iter.next().ok_or(ParseError::MissingField)?, 2)?;
    Ok(LoadAvg {
        one_x100,
        five_x100,
        fifteen_x100,
    })
}

/// Parse `/proc/uptime` into monotonic uptime milliseconds (zero floats).
pub fn parse_uptime_ms(text: &str) -> Result<u64, ParseError> {
    let first = text.split_whitespace().next().ok_or(ParseError::Empty)?;
    parse_fixed_scaled(first, 3)
}

/// Return `true` if a `/proc/diskstats` block device name represents a whole physical disk
/// (excluding partitions and virtual loop/ram/zram devices).
#[must_use]
pub fn is_whole_disk_name(name: &str) -> bool {
    if name.is_empty()
        || name.starts_with("loop")
        || name.starts_with("ram")
        || name.starts_with("zram")
    {
        return false;
    }
    if let Some(rest) = name.strip_prefix("nvme") {
        let Some((ctrl, ns)) = rest.split_once('n') else {
            return false;
        };
        return !ctrl.is_empty()
            && ctrl.bytes().all(|b| b.is_ascii_digit())
            && !ns.is_empty()
            && ns.bytes().all(|b| b.is_ascii_digit());
    }
    if let Some(rest) = name.strip_prefix("mmcblk") {
        return !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit());
    }
    for prefix in ["sd", "vd", "xvd", "hd"] {
        if let Some(rest) = name.strip_prefix(prefix) {
            return !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_lowercase());
        }
    }
    false
}

/// Parse `/proc/diskstats` summing 512-byte sectors read/written across whole physical disks.
#[must_use]
pub fn parse_diskstats(text: &str) -> DiskIoTotals {
    let mut read_bytes: u64 = 0;
    let mut write_bytes: u64 = 0;
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let Some(&name) = fields.get(2) else {
            continue;
        };
        if !is_whole_disk_name(name) {
            continue;
        }
        let sectors_read = fields
            .get(5)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let sectors_written = fields
            .get(9)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        read_bytes = read_bytes.saturating_add(sectors_read.saturating_mul(512));
        write_bytes = write_bytes.saturating_add(sectors_written.saturating_mul(512));
    }
    DiskIoTotals {
        read_bytes,
        write_bytes,
    }
}

/// Parse `/sys/block/zram*/mm_stat` (`orig_data_size compr_data_size ...`).
pub fn parse_zram_mm_stat(text: &str) -> Result<ZramStats, ParseError> {
    let mut iter = text.split_whitespace();
    let orig_data_bytes = parse_u64(iter.next().ok_or(ParseError::Empty)?)?;
    let compr_data_bytes = parse_u64(iter.next().ok_or(ParseError::MissingField)?)?;
    Ok(ZramStats {
        orig_data_bytes,
        compr_data_bytes,
    })
}

/// Parse a PSI decimal percentage string (e.g. `"0.40"`, `"100.00"`) into [`UnitBps`].
pub fn parse_psi_avg_bps(token: &str) -> Result<UnitBps, ParseError> {
    let raw = parse_fixed_scaled(token, 2)?;
    Ok(UnitBps::clamped(raw))
}

fn parse_psi_line_fields(rest: &str) -> Result<PsiLine, ParseError> {
    let mut avg10 = None;
    let mut avg60 = None;
    let mut avg300 = None;
    let mut total_us = None;
    for tok in rest.split_whitespace() {
        let Some((k, v)) = tok.split_once('=') else {
            continue;
        };
        match k {
            "avg10" => avg10 = Some(parse_psi_avg_bps(v)?),
            "avg60" => avg60 = Some(parse_psi_avg_bps(v)?),
            "avg300" => avg300 = Some(parse_psi_avg_bps(v)?),
            "total" => total_us = Some(parse_u64(v)?),
            _ => {}
        }
    }
    Ok(PsiLine {
        avg10_bps: avg10.ok_or(ParseError::MissingField)?,
        avg60_bps: avg60.ok_or(ParseError::MissingField)?,
        avg300_bps: avg300.ok_or(ParseError::MissingField)?,
        total_us: total_us.ok_or(ParseError::MissingField)?,
    })
}

/// Parse `/proc/pressure/{cpu,memory,io}` (`some` required, `full` optional).
pub fn parse_psi_resource(text: &str) -> Result<PsiResource, ParseError> {
    let mut some = None;
    let mut full = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("some ") {
            some = Some(parse_psi_line_fields(rest)?);
        } else if let Some(rest) = trimmed.strip_prefix("full ") {
            full = Some(parse_psi_line_fields(rest)?);
        }
    }
    Ok(PsiResource {
        some: some.ok_or(ParseError::MissingField)?,
        full,
    })
}

/// Parse cgroup v2 `memory.max` (`"max"` -> `None`, integer -> `Some(bytes)`).
#[must_use]
pub fn parse_cgroup_memory_max(text: &str) -> Option<u64> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed == "max" {
        return None;
    }
    trimmed.parse::<u64>().ok()
}

/// Parse cgroup v2 `cpu.stat` (`usage_usec <n>`).
#[must_use]
pub fn parse_cgroup_cpu_stat(text: &str) -> Option<u64> {
    for line in text.lines() {
        let mut iter = line.split_whitespace();
        if iter.next() == Some("usage_usec") {
            return iter.next().and_then(|v| v.parse::<u64>().ok());
        }
    }
    None
}

/// Parse cgroup v2 `io.stat` summing `rbytes=` and `wbytes=` across block devices.
#[must_use]
pub fn parse_cgroup_io_stat(text: &str) -> Option<DiskIoTotals> {
    let mut seen = false;
    let mut read_bytes: u64 = 0;
    let mut write_bytes: u64 = 0;
    for line in text.lines() {
        for tok in line.split_whitespace() {
            if let Some(v) = tok.strip_prefix("rbytes=")
                && let Ok(n) = v.parse::<u64>()
            {
                read_bytes = read_bytes.saturating_add(n);
                seen = true;
            } else if let Some(v) = tok.strip_prefix("wbytes=")
                && let Ok(n) = v.parse::<u64>()
            {
                write_bytes = write_bytes.saturating_add(n);
                seen = true;
            }
        }
    }
    if seen {
        Some(DiskIoTotals {
            read_bytes,
            write_bytes,
        })
    } else {
        None
    }
}

/// Parse `/etc/passwd` into a deterministic `uid -> sanitized username` map (static-musl safe).
#[must_use]
pub fn parse_passwd_map(text: &str) -> BTreeMap<u32, String> {
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut cols = trimmed.split(':');
        let Some(name) = cols.next() else { continue };
        let _pw = cols.next();
        let Some(uid_str) = cols.next() else {
            continue;
        };
        if let Ok(uid) = uid_str.parse::<u32>() {
            let clean = collet_term::sanitize(name);
            if !clean.is_empty() {
                map.entry(uid).or_insert(clean);
            }
        }
    }
    map
}
