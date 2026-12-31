//! Pure wire schema, multiplexer-neutral scoring, and Carbon Canon table renderer
//! for `stride doctor [--json]` (RFC-0012, Issue #43).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, `#[tauten::persisted]`,
//! zero panics, zero indexing.

use core::fmt::Write as _;

use collet_schema::{JsonEnvelope, Millis, ToolName};
use collet_term::{ColorTier, SemanticTokens, SgrStyle, TermColor};
use serde::{Deserialize, Serialize};

/// Canonical wire kind for `stride doctor --json` (`schema_version = 1`).
pub const KIND_DOCTOR_V1: &str = "stride.doctor.v1";

/// Check status emitted by `stride doctor`.
#[tauten::persisted]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DoctorStatus {
    Ok,
    Warn,
    Fail,
    Skip,
}

impl DoctorStatus {
    /// Short badge symbol + label for terminal rendering.
    #[must_use]
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Ok => "✓ ok  ",
            Self::Warn => "▲ warn",
            Self::Fail => "✗ fail",
            Self::Skip => "· skip",
        }
    }

    /// Semantic foreground color for this status badge.
    #[must_use]
    pub const fn color(self, tokens: &SemanticTokens) -> TermColor {
        match self {
            Self::Ok => tokens.accents.ok,
            Self::Warn => tokens.accents.warn,
            Self::Fail => tokens.accents.danger,
            Self::Skip => tokens.inks.muted,
        }
    }
}

/// Bridge adoption mechanism class (RFC-0012 §2.1).
#[tauten::persisted]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AdoptionClass {
    Env,
    Slot,
    Include,
    Native,
}

impl AdoptionClass {
    /// Canonical lowercase label for tables and `stride theme adopt`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Env => "env",
            Self::Slot => "slot",
            Self::Include => "include",
            Self::Native => "native",
        }
    }
}

/// Single workstation audit check inside `stride.doctor.v1` (`6` fields <= 12).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorCheckV1 {
    pub id: String,
    pub group: String,
    pub adoption: AdoptionClass,
    pub status: DoctorStatus,
    pub detail: String,
    pub hint: Option<String>,
}

/// Multiplexer-neutral aggregate summary (`skip` excluded from denominator, `6` fields <= 12).
#[tauten::persisted]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorSummaryV1 {
    pub ok: u32,
    pub warn: u32,
    pub fail: u32,
    pub skip: u32,
    pub applicable: u32,
    pub conformance_pct: u8,
}

/// Top-level payload for `stride.doctor.v1` (`3` fields <= 12).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorReportV1 {
    pub palette: String,
    pub summary: DoctorSummaryV1,
    pub checks: Vec<DoctorCheckV1>,
}

/// Pure multiplexer-neutral scorer: counts `ok`/`warn`/`fail`/`skip` and excludes `Skip`
/// from the conformance denominator so absent optional tools never penalize conformance.
#[must_use]
pub fn score_doctor_checks(checks: &[DoctorCheckV1]) -> DoctorSummaryV1 {
    let mut ok = 0u32;
    let mut warn = 0u32;
    let mut fail = 0u32;
    let mut skip = 0u32;
    for check in checks {
        match check.status {
            DoctorStatus::Ok => ok = ok.saturating_add(1),
            DoctorStatus::Warn => warn = warn.saturating_add(1),
            DoctorStatus::Fail => fail = fail.saturating_add(1),
            DoctorStatus::Skip => skip = skip.saturating_add(1),
        }
    }
    let applicable = ok.saturating_add(warn).saturating_add(fail);
    let conformance_pct = ok
        .saturating_mul(100)
        .checked_div(applicable)
        .and_then(|v| u8::try_from(v).ok())
        .unwrap_or(100);
    DoctorSummaryV1 {
        ok,
        warn,
        fail,
        skip,
        applicable,
        conformance_pct,
    }
}

/// Build a canonical v1 JSON envelope for `stride.doctor.v1` (`schema_version = 1`).
#[must_use]
pub fn build_doctor_envelope(
    report: DoctorReportV1,
    generated_at_unix_ms: u64,
) -> JsonEnvelope<DoctorReportV1> {
    JsonEnvelope::v1(
        ToolName::Stride,
        KIND_DOCTOR_V1,
        Millis::new(generated_at_unix_ms),
        report,
    )
}

fn push_styled(out: &mut String, style: SgrStyle, tier: ColorTier, text: &str) {
    if tier == ColorTier::NoColor {
        out.push_str(text);
        return;
    }
    let before = out.len();
    style.write_sgr(tier, out);
    let emitted = out.len() > before;
    out.push_str(text);
    if emitted {
        out.push_str("\x1b[0m");
    }
}

/// Render a Carbon Canon workstation conformance table with semantic status badges,
/// summary score line, and 1-line actionable fix hints.
#[must_use]
pub fn render_doctor_report(
    report: &DoctorReportV1,
    tokens: &SemanticTokens,
    tier: ColorTier,
) -> String {
    let mut out = String::with_capacity(1024);
    let heading_style = SgrStyle::fg(tokens.accents.focus).with_bold();
    let muted_style = SgrStyle::fg(tokens.inks.muted);
    let ink_style = SgrStyle::fg(tokens.inks.ink);

    push_styled(&mut out, heading_style, tier, "stride doctor");
    let _ = writeln!(out, "  palette={}", report.palette);
    push_styled(
        &mut out,
        muted_style,
        tier,
        "STATUS  CHECK             CLASS    DETAIL\n",
    );

    for check in &report.checks {
        let badge_style = SgrStyle::fg(check.status.color(tokens)).with_bold();
        push_styled(&mut out, badge_style, tier, check.status.badge());
        out.push_str("  ");
        let id_col = format!("{:<16}", check.id);
        push_styled(&mut out, ink_style, tier, &id_col);
        out.push_str("  ");
        let cls_col = format!("{:<7}", check.adoption.label());
        push_styled(&mut out, muted_style, tier, &cls_col);
        out.push_str("  ");
        out.push_str(&check.detail);
        out.push('\n');
        if let Some(ref hint) = check.hint {
            out.push_str("        ");
            push_styled(&mut out, muted_style, tier, "fix: ");
            out.push_str(hint);
            out.push('\n');
        }
    }

    let s = report.summary;
    let summary_color = if s.fail > 0 {
        tokens.accents.danger
    } else if s.warn > 0 {
        tokens.accents.warn
    } else {
        tokens.accents.ok
    };
    let summary_line = format!(
        "summary: {} ok, {} warn, {} fail, {} skip (conformance: {}/{} = {}%)",
        s.ok, s.warn, s.fail, s.skip, s.ok, s.applicable, s.conformance_pct
    );
    push_styled(
        &mut out,
        SgrStyle::fg(summary_color).with_bold(),
        tier,
        &summary_line,
    );
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use collet_schema::to_canonical_json;
    use collet_term::PaletteId;

    use super::*;

    fn mk(id: &str, status: DoctorStatus, hint: Option<&str>) -> DoctorCheckV1 {
        DoctorCheckV1 {
            id: id.to_string(),
            group: "shell".to_string(),
            adoption: AdoptionClass::Env,
            status,
            detail: format!("{id} detail"),
            hint: hint.map(str::to_string),
        }
    }

    #[test]
    fn score_excludes_skips_from_conformance_denominator() {
        let checks = vec![
            mk("stride_init", DoctorStatus::Ok, None),
            mk("theme_dir", DoctorStatus::Ok, None),
            mk("tmux_conf", DoctorStatus::Skip, None),
            mk("ghostty", DoctorStatus::Skip, None),
            mk("alacritty", DoctorStatus::Skip, None),
        ];
        let summary = score_doctor_checks(&checks);
        assert_eq!(summary.ok, 2);
        assert_eq!(summary.warn, 0);
        assert_eq!(summary.fail, 0);
        assert_eq!(summary.skip, 3);
        assert_eq!(summary.applicable, 2);
        assert_eq!(summary.conformance_pct, 100);
    }

    #[test]
    fn score_handles_all_skips_and_mixed_statuses() {
        let empty = score_doctor_checks(&[mk("tmux_conf", DoctorStatus::Skip, None)]);
        assert_eq!(empty.applicable, 0);
        assert_eq!(empty.conformance_pct, 100);

        let mixed = score_doctor_checks(&[
            mk("a", DoctorStatus::Ok, None),
            mk("b", DoctorStatus::Warn, Some("fix b")),
            mk("c", DoctorStatus::Fail, Some("fix c")),
            mk("d", DoctorStatus::Skip, None),
        ]);
        assert_eq!(mixed.applicable, 3);
        assert_eq!(mixed.conformance_pct, 33);
    }

    #[test]
    fn render_and_envelope_are_deterministic_and_respect_no_color() {
        let checks = vec![
            mk("stride_init", DoctorStatus::Ok, None),
            mk("yazi_theme", DoctorStatus::Fail, Some("replace #e08a52")),
            mk("ghostty", DoctorStatus::Skip, None),
        ];
        let report = DoctorReportV1 {
            palette: "strop-copper".to_string(),
            summary: score_doctor_checks(&checks),
            checks,
        };
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let plain = render_doctor_report(&report, &tokens, ColorTier::NoColor);
        assert!(!plain.contains('\x1b'));
        assert!(plain.contains("✓ ok"));
        assert!(plain.contains("✗ fail"));
        assert!(plain.contains("· skip"));
        assert!(plain.contains("fix: replace #e08a52"));
        assert!(plain.contains("1/2 = 50%"));

        let colored = render_doctor_report(&report, &tokens, ColorTier::TrueColor);
        assert!(colored.contains("\x1b["));

        let env = build_doctor_envelope(report, 1_700_000_000_000);
        let json = to_canonical_json(&env).expect("serialize");
        assert!(json.contains("\"kind\":\"stride.doctor.v1\""));
        assert!(json.contains("\"schema_version\":1"));
        assert!(json.contains("\"conformance_pct\":50"));
    }
}
