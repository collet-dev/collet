//! Formatting helpers and `G3c` 6-line `--summary` specimen renderer (RFC-0002 §3.3, RFC-0006 §3.1).
//!
//! Pure integer-only formatting (zero `f32`/`f64`) with `SGR 39/49` inline ground inheritance
//! and clean `ColorTier::NoColor` degradation.

use core::fmt::Write as _;

use collet_term::{ColorTier, SemanticTokens, SgrStyle};
use collet_tui::{FractionalBar, StackedBar, StackedSegment};

use crate::attribute::{GroupKey, GroupRollup};
use crate::rates::ratio_bps;
use crate::schema::{ComputedFrame, SystemSnapshot};

pub(crate) const SUMMARY_BAR_WIDTH: u16 = 14;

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
    push_styled(
        out,
        label,
        SgrStyle::fg(tokens.inks.muted).with_bold(),
        tier,
    );
}

pub(crate) fn sorted_groves(computed: &ComputedFrame) -> Vec<&GroupRollup> {
    let mut items: Vec<&GroupRollup> = computed
        .groups
        .iter()
        .filter(|g| matches!(g.key, GroupKey::Grove(_) | GroupKey::Container { .. }))
        .collect();
    items.sort_by(|a, b| b.rss_sum.cmp(&a.rss_sum).then_with(|| a.key.cmp(&b.key)));
    items
}

pub(crate) fn mem_segment_bps(snap: &SystemSnapshot, computed: &ComputedFrame) -> [u64; 3] {
    let grove_rss = computed
        .groups
        .iter()
        .filter(|g| matches!(g.key, GroupKey::Grove(_) | GroupKey::Container { .. }))
        .fold(0u64, |acc, g| acc.saturating_add(g.rss_sum))
        .min(snap.mem.used_bytes);
    let apps = snap.mem.used_bytes.saturating_sub(grove_rss);
    [
        ratio_bps(grove_rss, snap.mem.total_bytes).as_u64(),
        ratio_bps(apps, snap.mem.total_bytes).as_u64(),
        ratio_bps(snap.mem.cache_bytes, snap.mem.total_bytes).as_u64(),
    ]
}

pub(crate) fn format_zram_tail(snap: &SystemSnapshot) -> String {
    let Some(z) = snap.zram else {
        return String::new();
    };
    if z.orig_data_bytes == 0 || z.compr_data_bytes == 0 {
        return " · zram ok".to_string();
    }
    let tenths = ((z.orig_data_bytes as u128) * 10u128 / (z.compr_data_bytes as u128)) as u64;
    format!(" · zram {}.{}:1", tenths / 10, tenths % 10)
}

fn write_cpu_summary(
    out: &mut String,
    snap: &SystemSnapshot,
    computed: &ComputedFrame,
    tier: ColorTier,
    tokens: &SemanticTokens,
) {
    let tri = computed.cpu_tri.unwrap_or_default();
    let segs = [
        StackedSegment {
            bps: tri.user.as_u64(),
            style: SgrStyle::fg(tokens.accents.ok),
        },
        StackedSegment {
            bps: tri.sys.as_u64(),
            style: SgrStyle::fg(tokens.accents.info),
        },
        StackedSegment {
            bps: tri.iowait.as_u64(),
            style: SgrStyle::fg(tokens.accents.warn),
        },
    ];
    StackedBar::new(SUMMARY_BAR_WIDTH, &segs, SgrStyle::fg(tokens.inks.border))
        .render_inline(tier, out);

    let load = format!(
        "load {} {} {}",
        format_x100(snap.loadavg.one_x100),
        format_x100(snap.loadavg.five_x100),
        format_x100(snap.loadavg.fifteen_x100),
    );
    match (computed.cpu_total_bps, computed.cpu_tri) {
        (Some(tot), Some(t)) => {
            out.push(' ');
            push_styled(
                out,
                &format!("{}% avg", format_bps_1dp(tot.as_u64())),
                SgrStyle::fg(tokens.inks.ink).with_bold(),
                tier,
            );
            let rest = format!(
                " (usr {}% · sys {}% · io {}%) · {load}",
                format_bps_1dp(t.user.as_u64()),
                format_bps_1dp(t.sys.as_u64()),
                format_bps_1dp(t.iowait.as_u64()),
            );
            push_styled(out, &rest, SgrStyle::fg(tokens.inks.secondary), tier);
        }
        _ => {
            out.push(' ');
            push_styled(out, &load, SgrStyle::fg(tokens.inks.secondary), tier);
        }
    }
}

fn write_mem_summary(
    out: &mut String,
    snap: &SystemSnapshot,
    computed: &ComputedFrame,
    tier: ColorTier,
    tokens: &SemanticTokens,
) {
    let [g_bps, a_bps, c_bps] = mem_segment_bps(snap, computed);
    let segs = [
        StackedSegment {
            bps: g_bps,
            style: SgrStyle::fg(tokens.accents.ok),
        },
        StackedSegment {
            bps: a_bps,
            style: SgrStyle::fg(tokens.accents.info),
        },
        StackedSegment {
            bps: c_bps,
            style: SgrStyle::fg(tokens.syntax.string),
        },
    ];
    StackedBar::new(SUMMARY_BAR_WIDTH, &segs, SgrStyle::fg(tokens.inks.border))
        .render_inline(tier, out);

    let pct = ratio_bps(snap.mem.used_bytes, snap.mem.total_bytes).as_u64();
    let main = format!(
        " {} / {} ({}%)",
        format_bytes_iec(snap.mem.used_bytes),
        format_bytes_iec(snap.mem.total_bytes),
        format_bps_1dp(pct),
    );
    push_styled(out, &main, SgrStyle::fg(tokens.inks.ink), tier);

    let mut tail = String::new();
    if let (Some(st), Some(su)) = (snap.mem.swap_total_bytes, snap.mem.swap_used_bytes) {
        let _ = write!(
            tail,
            " · swap {} / {}",
            format_bytes_iec(su),
            format_bytes_iec(st)
        );
    }
    tail.push_str(&format_zram_tail(snap));
    if !tail.is_empty() {
        push_styled(out, &tail, SgrStyle::fg(tokens.inks.muted), tier);
    }
}

fn write_disk_summary(
    out: &mut String,
    snap: &SystemSnapshot,
    tier: ColorTier,
    tokens: &SemanticTokens,
) {
    let Some(first) = snap.mounts.first() else {
        return;
    };
    FractionalBar::new(
        SUMMARY_BAR_WIDTH,
        first.used_bps.as_u64(),
        SgrStyle::fg(tokens.inks.secondary),
        SgrStyle::fg(tokens.inks.border),
    )
    .render_inline(tier, out);
    let primary = format!(
        " {}  {} / {} ({}%)",
        collet_term::sanitize(&first.mount_point),
        format_bytes_iec(first.used_bytes),
        format_bytes_iec(first.total_bytes),
        format_bps_1dp(first.used_bps.as_u64()),
    );
    push_styled(out, &primary, SgrStyle::fg(tokens.inks.secondary), tier);

    let mut extra = String::new();
    for m in snap.mounts.iter().skip(1).take(3) {
        let _ = write!(
            extra,
            " · {} {} / {} ({}%)",
            collet_term::sanitize(&m.mount_point),
            format_bytes_iec(m.used_bytes),
            format_bytes_iec(m.total_bytes),
            format_bps_1dp(m.used_bps.as_u64()),
        );
    }
    if !extra.is_empty() {
        push_styled(out, &extra, SgrStyle::fg(tokens.inks.muted), tier);
    }
}

fn write_psi_summary(
    out: &mut String,
    snap: &SystemSnapshot,
    verbose: bool,
    tier: ColorTier,
    tokens: &SemanticTokens,
) {
    if snap.psi.is_unsupported() {
        if verbose {
            push_styled(
                out,
                "unavailable (CONFIG_PSI disabled)",
                SgrStyle::fg(tokens.inks.muted),
                tier,
            );
        }
        return;
    }
    let mut first = true;
    let items: [(&str, Option<u64>, bool); 3] = [
        (
            "cpu some ",
            snap.psi.cpu.map(|r| r.some.avg10_bps.as_u64()),
            true,
        ),
        (
            "mem some ",
            snap.psi.memory.map(|r| r.some.avg10_bps.as_u64()),
            false,
        ),
        (
            "io some ",
            snap.psi.io.map(|r| r.some.avg10_bps.as_u64()),
            false,
        ),
    ];
    for (lbl, val_opt, ok_tint) in items {
        let Some(bps) = val_opt else {
            continue;
        };
        if !first {
            push_styled(out, " · ", SgrStyle::fg(tokens.inks.muted), tier);
        }
        first = false;
        push_styled(out, lbl, SgrStyle::fg(tokens.inks.muted), tier);
        let val_fg = if bps >= 2_000 {
            tokens.accents.danger
        } else if bps >= 500 {
            tokens.accents.warn
        } else if ok_tint {
            tokens.accents.ok
        } else {
            tokens.inks.secondary
        };
        push_styled(
            out,
            &format!("{}%", format_bps_1dp(bps)),
            SgrStyle::fg(val_fg),
            tier,
        );
    }
}

fn write_groves_summary(
    out: &mut String,
    computed: &ComputedFrame,
    tier: ColorTier,
    tokens: &SemanticTokens,
) {
    for (idx, g) in sorted_groves(computed).into_iter().take(6).enumerate() {
        if idx > 0 {
            push_styled(out, " · ", SgrStyle::fg(tokens.inks.muted), tier);
        }
        let fg = if idx % 2 == 0 {
            tokens.accents.ok
        } else {
            tokens.accents.info
        };
        push_styled(
            out,
            &format!("● {}", g.key.display_name()),
            SgrStyle::fg(fg).with_bold(),
            tier,
        );
        let noun = if g.members.len() == 1 {
            "proc"
        } else {
            "procs"
        };
        push_styled(
            out,
            &format!(
                " ({} {noun} · {})",
                g.members.len(),
                format_bytes_compact(g.rss_sum)
            ),
            SgrStyle::fg(tokens.inks.secondary),
            tier,
        );
    }
}

/// Render the crisp `G3c` 6-line `gauge --summary` specimen readout with `SGR 39/49`
/// inline ground inheritance and zero ANSI color leaks under `ColorTier::NoColor`.
#[must_use]
pub fn format_summary(
    snap: &SystemSnapshot,
    computed: &ComputedFrame,
    tier: ColorTier,
    tokens: &SemanticTokens,
    verbose: bool,
) -> String {
    let mut out = String::with_capacity(768);
    write_label(&mut out, "host    ", tokens, tier);
    push_styled(
        &mut out,
        &collet_term::sanitize(&snap.host.hostname),
        SgrStyle::fg(tokens.inks.ink).with_bold(),
        tier,
    );
    let host_meta = format!(
        " · Linux {} · {} · up {}",
        collet_term::sanitize(&snap.host.kernel_release),
        collet_term::sanitize(&snap.host.arch),
        format_uptime(snap.host.uptime_ms),
    );
    push_styled(
        &mut out,
        &host_meta,
        SgrStyle::fg(tokens.inks.secondary),
        tier,
    );
    out.push('\n');

    write_label(&mut out, "cpu     ", tokens, tier);
    write_cpu_summary(&mut out, snap, computed, tier, tokens);
    out.push('\n');

    write_label(&mut out, "mem     ", tokens, tier);
    write_mem_summary(&mut out, snap, computed, tier, tokens);
    out.push('\n');

    if !snap.mounts.is_empty() {
        write_label(&mut out, "disk    ", tokens, tier);
        write_disk_summary(&mut out, snap, tier, tokens);
        out.push('\n');
    }
    if !snap.psi.is_unsupported() || verbose {
        write_label(&mut out, "psi     ", tokens, tier);
        write_psi_summary(&mut out, snap, verbose, tier, tokens);
        out.push('\n');
    }
    if !sorted_groves(computed).is_empty() {
        write_label(&mut out, "groves  ", tokens, tier);
        write_groves_summary(&mut out, computed, tier, tokens);
        out.push('\n');
    }
    out
}
