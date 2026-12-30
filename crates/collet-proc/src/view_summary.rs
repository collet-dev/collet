//! Formatting helpers and `--summary` 6-line terminal renderer (RFC-0002 §3.3).
//!
//! Pure integer-only formatting (zero `f32`/`f64`) with `ColorTier::NoColor` support.

use core::fmt::Write as _;

use collet_term::{ColorTier, SemanticTokens, SgrStyle};

use crate::attribute::GroupKey;
use crate::rates::ratio_bps;
use crate::schema::{ComputedFrame, SystemSnapshot};

/// Format a byte count into compact binary units (`B`, `K`, `M`, `G`, `T`) with 1 decimal place.
#[must_use]
pub fn format_bytes_compact(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    const GIB: u64 = 1024 * MIB;
    const TIB: u64 = 1024 * GIB;
    if bytes >= TIB {
        format_scaled_1dp(bytes, TIB, "T")
    } else if bytes >= GIB {
        format_scaled_1dp(bytes, GIB, "G")
    } else if bytes >= MIB {
        format_scaled_1dp(bytes, MIB, "M")
    } else if bytes >= KIB {
        format_scaled_1dp(bytes, KIB, "K")
    } else {
        format!("{bytes}B")
    }
}

/// Format a byte count with full IEC unit suffix (`B`, `KiB`, `MiB`, `GiB`, `TiB`).
#[must_use]
pub fn format_bytes_iec(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    const GIB: u64 = 1024 * MIB;
    const TIB: u64 = 1024 * GIB;
    if bytes >= TIB {
        format_scaled_1dp(bytes, TIB, " TiB")
    } else if bytes >= GIB {
        format_scaled_1dp(bytes, GIB, " GiB")
    } else if bytes >= MIB {
        format_scaled_1dp(bytes, MIB, " MiB")
    } else if bytes >= KIB {
        format_scaled_1dp(bytes, KIB, " KiB")
    } else {
        format!("{bytes} B")
    }
}

fn format_scaled_1dp(val: u64, unit: u64, suffix: &str) -> String {
    let tenths = ((val as u128) * 10u128 / (unit as u128)) as u64;
    let whole = tenths / 10;
    let frac = tenths % 10;
    if whole >= 100 {
        format!("{whole}{suffix}")
    } else {
        format!("{whole}.{frac}{suffix}")
    }
}

/// Format basis points (`10_000 == 100.0%`) with one decimal place (`"30.9"`).
#[must_use]
pub fn format_bps_1dp(bps: u64) -> String {
    let tenths = bps / 10;
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// Format fixed-point `x100` load average (`142` -> `"1.42"`).
#[must_use]
pub fn format_x100(val: u64) -> String {
    format!("{}.{:02}", val / 100, val % 100)
}

/// Format uptime milliseconds into `Xd Yh Zm` or `Yh Zm` or `Zm`.
#[must_use]
pub fn format_uptime(uptime_ms: u64) -> String {
    let total_mins = uptime_ms / 60_000;
    let days = total_mins / (24 * 60);
    let hours = (total_mins / 60) % 24;
    let mins = total_mins % 60;
    if days > 0 {
        format!("{days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    }
}

fn push_styled(out: &mut String, text: &str, style: SgrStyle, tier: ColorTier) {
    if tier == ColorTier::NoColor {
        out.push_str(text);
        return;
    }
    let mut sgr = String::new();
    style.write_sgr(tier, &mut sgr);
    if sgr.is_empty() {
        out.push_str(text);
    } else {
        out.push_str(&sgr);
        out.push_str(text);
        out.push_str("\x1b[0m");
    }
}

fn write_label(out: &mut String, label: &str, tokens: &SemanticTokens, tier: ColorTier) {
    let style = SgrStyle::fg(tokens.inks.muted).with_bold();
    push_styled(out, label, style, tier);
}

fn format_cpu_line(snap: &SystemSnapshot, computed: &ComputedFrame) -> String {
    let load = format!(
        "load {} {} {}",
        format_x100(snap.loadavg.one_x100),
        format_x100(snap.loadavg.five_x100),
        format_x100(snap.loadavg.fifteen_x100),
    );
    match (computed.cpu_total_bps, computed.cpu_tri) {
        (Some(tot), Some(tri)) => format!(
            "{}% avg (user {}% · sys {}% · io {}%) · {load}",
            format_bps_1dp(tot.as_u64()),
            format_bps_1dp(tri.user.as_u64()),
            format_bps_1dp(tri.sys.as_u64()),
            format_bps_1dp(tri.iowait.as_u64()),
        ),
        _ => load,
    }
}

fn format_mem_line(snap: &SystemSnapshot) -> String {
    let pct = ratio_bps(snap.mem.used_bytes, snap.mem.total_bytes).as_u64();
    let mut line = format!(
        "{} / {} ({}%)",
        format_bytes_iec(snap.mem.used_bytes),
        format_bytes_iec(snap.mem.total_bytes),
        format_bps_1dp(pct),
    );
    if let (Some(st), Some(su)) = (snap.mem.swap_total_bytes, snap.mem.swap_used_bytes) {
        let _ = write!(
            line,
            " · swap {} / {}",
            format_bytes_iec(su),
            format_bytes_iec(st)
        );
    }
    if let Some(z) = snap.zram {
        if z.orig_data_bytes == 0 {
            line.push_str(" · zram ok");
        } else {
            let _ = write!(line, " · zram {}", format_bytes_compact(z.compr_data_bytes));
        }
    }
    line
}

fn format_disk_line(snap: &SystemSnapshot) -> Option<String> {
    if snap.mounts.is_empty() {
        return None;
    }
    let parts: Vec<String> = snap
        .mounts
        .iter()
        .take(4)
        .map(|m| {
            format!(
                "{} {} / {} ({}%)",
                collet_term::sanitize(&m.mount_point),
                format_bytes_iec(m.used_bytes),
                format_bytes_iec(m.total_bytes),
                format_bps_1dp(m.used_bps.as_u64()),
            )
        })
        .collect();
    Some(parts.join(" · "))
}

fn format_psi_line(snap: &SystemSnapshot, verbose: bool) -> Option<String> {
    if snap.psi.is_unsupported() {
        return if verbose {
            Some("unavailable (CONFIG_PSI disabled)".to_string())
        } else {
            None
        };
    }
    let mut parts = Vec::new();
    if let Some(c) = snap.psi.cpu {
        parts.push(format!(
            "cpu some {}%",
            format_bps_1dp(c.some.avg10_bps.as_u64())
        ));
    }
    if let Some(m) = snap.psi.memory {
        parts.push(format!(
            "mem some {}%",
            format_bps_1dp(m.some.avg10_bps.as_u64())
        ));
    }
    if let Some(io) = snap.psi.io {
        parts.push(format!(
            "io some {}%",
            format_bps_1dp(io.some.avg10_bps.as_u64())
        ));
    }
    Some(parts.join(" · "))
}

fn format_groves_line(computed: &ComputedFrame) -> Option<String> {
    let mut items: Vec<&crate::attribute::GroupRollup> = computed
        .groups
        .iter()
        .filter(|g| matches!(g.key, GroupKey::Grove(_) | GroupKey::Container { .. }))
        .collect();
    if items.is_empty() {
        return None;
    }
    items.sort_by(|a, b| b.rss_sum.cmp(&a.rss_sum).then_with(|| a.key.cmp(&b.key)));
    let parts: Vec<String> = items
        .into_iter()
        .take(6)
        .map(|g| {
            let noun = if g.members.len() == 1 {
                "proc"
            } else {
                "procs"
            };
            format!(
                "{} ({} {noun} · {})",
                g.key.display_name(),
                g.members.len(),
                format_bytes_compact(g.rss_sum),
            )
        })
        .collect();
    Some(parts.join(" · "))
}

/// Render the compact 6-line `gauge --summary` terminal readout (RFC-0002 §3.3).
///
/// Omits `psi` and `groves` lines cleanly when absent on vanilla/WSL2 hosts (unless `verbose`).
#[must_use]
pub fn format_summary(
    snap: &SystemSnapshot,
    computed: &ComputedFrame,
    tier: ColorTier,
    tokens: &SemanticTokens,
    verbose: bool,
) -> String {
    let mut out = String::with_capacity(512);
    let host_val = format!(
        "{} (Linux {} · {} · up {})",
        collet_term::sanitize(&snap.host.hostname),
        collet_term::sanitize(&snap.host.kernel_release),
        collet_term::sanitize(&snap.host.arch),
        format_uptime(snap.host.uptime_ms),
    );
    write_label(&mut out, "host    ", tokens, tier);
    push_styled(
        &mut out,
        &host_val,
        SgrStyle::fg(tokens.inks.ink).with_bold(),
        tier,
    );
    out.push('\n');

    write_label(&mut out, "cpu     ", tokens, tier);
    out.push_str(&format_cpu_line(snap, computed));
    out.push('\n');

    write_label(&mut out, "mem     ", tokens, tier);
    out.push_str(&format_mem_line(snap));
    out.push('\n');

    if let Some(disk_val) = format_disk_line(snap) {
        write_label(&mut out, "disk    ", tokens, tier);
        out.push_str(&disk_val);
        out.push('\n');
    }
    if let Some(psi_val) = format_psi_line(snap, verbose) {
        write_label(&mut out, "psi     ", tokens, tier);
        out.push_str(&psi_val);
        out.push('\n');
    }
    if let Some(groves_val) = format_groves_line(computed) {
        write_label(&mut out, "groves  ", tokens, tier);
        out.push_str(&groves_val);
        out.push('\n');
    }
    out
}
