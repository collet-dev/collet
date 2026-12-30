//! Monotonic clamped integer-only fixed-point rate calculus (RFC-0002 §2.3, Law Group I).
//!
//! Zero floating-point arithmetic (`u64` / `u128` intermediates). Mirrors `lean/Collet/Proc.lean`
//! and is differentially verified against `collet-calc proc rates`.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::types::{CoreCount, CoreTicks, PositiveMicros, ProcessRecord, ProcessRef, UnitBps};

/// Clamped integer basis-point ratio `floor(min(num, den) * 10_000 / den)` (`0` when `den == 0`).
#[must_use]
pub const fn ratio_bps(num: u64, den: u64) -> UnitBps {
    if den == 0 {
        return UnitBps::ZERO;
    }
    let capped = if num > den { den } else { num };
    let bps = ((capped as u128) * 10_000u128) / (den as u128);
    UnitBps::clamped(bps as u64)
}

/// Machine or per-core CPU utilization in basis points (`0..=10_000`).
///
/// Returns `UnitBps::ZERO` on counter regression (`next.total <= prev.total` or
/// `next.busy <= prev.busy`).
#[must_use]
pub const fn cpu_unit_bps(prev: CoreTicks, next: CoreTicks) -> UnitBps {
    let prev_total = prev.total();
    let next_total = next.total();
    let prev_busy = prev.busy();
    let next_busy = next.busy();
    if next_total <= prev_total || next_busy <= prev_busy {
        return UnitBps::ZERO;
    }
    ratio_bps(next_busy - prev_busy, next_total - prev_total)
}

/// Stacked `(user_bps, sys_bps, iowait_bps)` breakdown guaranteed to satisfy
/// `user_bps + sys_bps + iowait_bps <= 10_000`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriSegmentBps {
    pub user: UnitBps,
    pub sys: UnitBps,
    pub iowait: UnitBps,
}

impl Default for TriSegmentBps {
    fn default() -> Self {
        Self {
            user: UnitBps::ZERO,
            sys: UnitBps::ZERO,
            iowait: UnitBps::ZERO,
        }
    }
}

/// Compute stacked `(user, sys, iowait)` basis points clamped so their sum never exceeds `10_000`.
#[must_use]
pub const fn tri_segment_bps(prev: CoreTicks, next: CoreTicks) -> TriSegmentBps {
    let prev_total = prev.total();
    let next_total = next.total();
    if next_total <= prev_total {
        return TriSegmentBps {
            user: UnitBps::ZERO,
            sys: UnitBps::ZERO,
            iowait: UnitBps::ZERO,
        };
    }
    let dt = next_total - prev_total;
    let du = next.user.saturating_sub(prev.user);
    let ds = next.sys.saturating_sub(prev.sys);
    let dio = next.iowait.saturating_sub(prev.iowait);

    let u = ratio_bps(du, dt).as_u64();
    let s_rem = 10_000u64.saturating_sub(u);
    let s_raw = ratio_bps(ds, dt).as_u64();
    let s = if s_raw > s_rem { s_rem } else { s_raw };
    let io_rem = 10_000u64.saturating_sub(u).saturating_sub(s);
    let io_raw = ratio_bps(dio, dt).as_u64();
    let io = if io_raw > io_rem { io_rem } else { io_raw };

    TriSegmentBps {
        user: UnitBps::clamped(u),
        sys: UnitBps::clamped(s),
        iowait: UnitBps::clamped(io),
    }
}

/// Per-process Irix-mode CPU load in basis points (`10_000 == 100.00%` of one core),
/// clamped at `10_000 * cores`.
#[must_use]
pub const fn proc_cpu_bps(
    prev_ticks: u64,
    next_ticks: u64,
    user_hz: u64,
    dt_us: PositiveMicros,
    cores: CoreCount,
) -> u64 {
    if user_hz == 0 || next_ticks <= prev_ticks {
        return 0;
    }
    let d_ticks = (next_ticks - prev_ticks) as u128;
    let cpu_us = (d_ticks * 1_000_000u128) / (user_hz as u128);
    let raw = (cpu_us * 10_000u128) / (dt_us.as_u64() as u128);
    let cap = 10_000u128 * (cores.as_u64() as u128);
    if raw > cap { cap as u64 } else { raw as u64 }
}

/// Convert Irix-mode process CPU basis points to Solaris-mode (`0..=10_000`) across all cores.
#[must_use]
pub const fn irix_to_solaris_bps(irix_bps: u64, cores: CoreCount) -> UnitBps {
    UnitBps::clamped(irix_bps / cores.as_u64())
}

/// Integer byte throughput per second (`0` on counter regression).
#[must_use]
pub const fn byte_rate_per_sec(prev_bytes: u64, next_bytes: u64, dt_us: PositiveMicros) -> u64 {
    if next_bytes <= prev_bytes {
        return 0;
    }
    let delta = (next_bytes - prev_bytes) as u128;
    let rate = (delta * 1_000_000u128) / (dt_us.as_u64() as u128);
    if rate > u64::MAX as u128 {
        u64::MAX
    } else {
        rate as u64
    }
}

/// Minimal tick entry used for identity-safe rate merge-joins (and Lean differential checks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcTickEntry {
    pub id: ProcessRef,
    pub cpu_ticks: u64,
}

/// Computed differential CPU and disk I/O rates for a single live `ProcessRef`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProcessRates {
    pub cpu_bps: Option<u64>,
    pub io_read_bytes_per_sec: Option<u64>,
    pub io_write_bytes_per_sec: Option<u64>,
}

/// Identity-safe $O(|prev| + |next|)$ two-pointer merge-join computing per-process CPU bps.
///
/// Requires `prev` and `next` to be sorted strictly by `ProcessRef = (ValidPid, StartTicks)`.
/// Recycled PIDs with different `StartTicks` never match their predecessor (`None`).
#[must_use]
pub fn process_tick_rates_sorted(
    prev: &[ProcTickEntry],
    next: &[ProcTickEntry],
    user_hz: u64,
    dt_us: PositiveMicros,
    cores: CoreCount,
) -> Vec<(ProcessRef, Option<u64>)> {
    let mut out = Vec::with_capacity(next.len());
    let mut i: usize = 0;
    for entry in next {
        while let Some(p) = prev.get(i) {
            match p.id.cmp(&entry.id) {
                Ordering::Less => i += 1,
                Ordering::Equal | Ordering::Greater => break,
            }
        }
        let rate = match prev.get(i) {
            Some(p) if p.id == entry.id => Some(proc_cpu_bps(
                p.cpu_ticks,
                entry.cpu_ticks,
                user_hz,
                dt_us,
                cores,
            )),
            _ => None,
        };
        out.push((entry.id, rate));
    }
    out
}

/// Compute per-process CPU and I/O differential rates between two sorted `ProcessRecord` slices.
#[must_use]
pub fn process_rates(
    prev: &[ProcessRecord],
    next: &[ProcessRecord],
    user_hz: u64,
    dt_us: PositiveMicros,
    cores: CoreCount,
) -> BTreeMap<ProcessRef, ProcessRates> {
    let mut out = BTreeMap::new();
    let mut i: usize = 0;
    for curr in next {
        while let Some(p) = prev.get(i) {
            match p.id.cmp(&curr.id) {
                Ordering::Less => i += 1,
                Ordering::Equal | Ordering::Greater => break,
            }
        }
        let rates = match prev.get(i) {
            Some(p) if p.id == curr.id => {
                let cpu_bps = Some(proc_cpu_bps(
                    p.timing.cpu_ticks,
                    curr.timing.cpu_ticks,
                    user_hz,
                    dt_us,
                    cores,
                ));
                let (io_read, io_write) = match (p.io, curr.io) {
                    (Some(pio), Some(cio)) => (
                        Some(byte_rate_per_sec(pio.read_bytes, cio.read_bytes, dt_us)),
                        Some(byte_rate_per_sec(pio.write_bytes, cio.write_bytes, dt_us)),
                    ),
                    _ => (None, None),
                };
                ProcessRates {
                    cpu_bps,
                    io_read_bytes_per_sec: io_read,
                    io_write_bytes_per_sec: io_write,
                }
            }
            _ => ProcessRates::default(),
        };
        out.insert(curr.id, rates);
    }
    out
}

/// Sum differential CPU and I/O rates across a group's member `ProcessRef`s.
#[must_use]
pub fn group_rates(
    members: &[ProcessRef],
    rates: &BTreeMap<ProcessRef, ProcessRates>,
) -> ProcessRates {
    let mut cpu_sum: Option<u64> = None;
    let mut io_r_sum: Option<u64> = None;
    let mut io_w_sum: Option<u64> = None;
    for id in members {
        let Some(r) = rates.get(id) else {
            continue;
        };
        if let Some(c) = r.cpu_bps {
            cpu_sum = Some(cpu_sum.unwrap_or(0).saturating_add(c));
        }
        if let Some(rb) = r.io_read_bytes_per_sec {
            io_r_sum = Some(io_r_sum.unwrap_or(0).saturating_add(rb));
        }
        if let Some(wb) = r.io_write_bytes_per_sec {
            io_w_sum = Some(io_w_sum.unwrap_or(0).saturating_add(wb));
        }
    }
    ProcessRates {
        cpu_bps: cpu_sum,
        io_read_bytes_per_sec: io_r_sum,
        io_write_bytes_per_sec: io_w_sum,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{StartTicks, ValidPid};

    #[test]
    fn cpu_and_tri_segment_rates_clamp_and_handle_regression() {
        let prev = CoreTicks {
            user: 1000,
            sys: 200,
            iowait: 50,
            idle: 5000,
        };
        let next = CoreTicks {
            user: 1250,
            sys: 250,
            iowait: 60,
            idle: 5690,
        };
        // dt = 1000, busy delta = 300 -> 3000 bps
        assert_eq!(cpu_unit_bps(prev, next).as_u64(), 3000);
        let tri = tri_segment_bps(prev, next);
        assert_eq!(tri.user.as_u64(), 2500);
        assert_eq!(tri.sys.as_u64(), 500);
        assert_eq!(tri.iowait.as_u64(), 100);
        assert!(tri.user.as_u64() + tri.sys.as_u64() + tri.iowait.as_u64() <= 10_000);

        // Regression returns 0
        assert_eq!(cpu_unit_bps(next, prev).as_u64(), 0);
        assert_eq!(tri_segment_bps(next, prev), TriSegmentBps::default());
    }

    #[test]
    fn recycled_pid_does_not_inherit_predecessor_rate() {
        let old = ProcTickEntry {
            id: ProcessRef::new(ValidPid::clamped(42), StartTicks(700)),
            cpu_ticks: 500,
        };
        let recycled = ProcTickEntry {
            id: ProcessRef::new(ValidPid::clamped(42), StartTicks(815)),
            cpu_ticks: 520,
        };
        let joined = process_tick_rates_sorted(
            &[old],
            &[recycled],
            100,
            PositiveMicros::clamped(1_000_000),
            CoreCount::clamped(4),
        );
        assert_eq!(joined, vec![(recycled.id, None)]);
    }
}
