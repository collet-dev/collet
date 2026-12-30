//! Priority-ordered Wada Press / Collet prompt layout solver with mandatory
//! Readline `\x01...\x02` framing (RFC-0004 §2.1.3, Law I, Issue #18).

use collet_term::{
    ColorTier, PromptBuilder, PromptOutput, SemanticTokens, SgrStyle, display_width_sanitized,
    sanitize,
};
use collet_tui::{CutMode, cut};

pub use crate::prompt_path::{
    GIT_STATUS_CONFLICTED, GIT_STATUS_DELETED, GIT_STATUS_MODIFIED, GIT_STATUS_STAGED,
    GIT_STATUS_UNTRACKED, format_duration_ms,
};
use crate::prompt_path::{abbreviate_segments, format_git_marks, split_repo_path, tilde_collapse};
use crate::schema::{GitPromptWire, PromptContextWire};
use crate::types::PromptBudgetCols;

/// Prompt layout style (`two-line` Wada Press default or `compact` one-line).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PromptLayout {
    #[default]
    TwoLine,
    Compact,
}

/// Prompt styling and optional metadata knobs (4 fields).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptStyleOpts {
    pub layout: PromptLayout,
    pub stamp_label: Option<String>,
    pub min_duration_ms: u64,
    pub clock_hhmm: Option<String>,
}

impl Default for PromptStyleOpts {
    fn default() -> Self {
        Self {
            layout: PromptLayout::TwoLine,
            stamp_label: None,
            min_duration_ms: 2_000,
            clock_hhmm: None,
        }
    }
}

/// Pure inputs to the prompt layout solver (9 fields <= 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptInputs {
    pub cwd: String,
    pub home_dir: String,
    pub cwd_writable: bool,
    pub exit_code: i32,
    pub duration_ms: u64,
    pub background_jobs: u16,
    pub git: Option<GitPromptWire>,
    pub context: PromptContextWire,
    pub style: PromptStyleOpts,
}

/// Rendered Readline-safe prompt output split into line 1, line 2, and combined `PS1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedPrompt {
    pub line1: PromptOutput,
    pub line2: PromptOutput,
    pub rendered: String,
}

#[derive(Debug, Clone)]
struct StyledSpan {
    text: String,
    style: SgrStyle,
}

impl StyledSpan {
    fn new(text: impl Into<String>, style: SgrStyle) -> Self {
        Self {
            text: sanitize(&text.into()),
            style,
        }
    }

    fn width(&self) -> usize {
        display_width_sanitized(&self.text)
    }
}

/// Fit and render the prompt within `budget` columns, framing all SGR escapes in `\x01...\x02`.
///
/// Guarantees (Collet.Index Law I):
/// 1. `line1.visible_width <= budget.as_u16() as usize`.
/// 2. Every `ESC` byte occurs strictly inside balanced, non-nested `[\x01, \x02]`.
/// 3. When `inp.exit_code != 0`, a non-zero exit signal is always preserved even at 16 cols.
#[must_use]
pub fn fit_prompt(
    budget: PromptBudgetCols,
    inp: &PromptInputs,
    tokens: SemanticTokens,
    tier: ColorTier,
) -> RenderedPrompt {
    let max_cols = usize::from(budget.as_u16());
    let line2 = render_caret_line(inp, tokens, tier);
    let effective_l1_budget = match inp.style.layout {
        PromptLayout::TwoLine => max_cols,
        PromptLayout::Compact => max_cols.saturating_sub(line2.visible_width.saturating_add(1)),
    };
    let line1 = fit_line1(effective_l1_budget.max(12), inp, tokens, tier);
    let rendered = match inp.style.layout {
        PromptLayout::TwoLine => format!("{}\n{}", line1.raw, line2.raw),
        PromptLayout::Compact => {
            if line1.raw.is_empty() {
                line2.raw.clone()
            } else {
                format!("{} {}", line1.raw, line2.raw)
            }
        }
    };
    RenderedPrompt {
        line1,
        line2,
        rendered,
    }
}

fn render_caret_line(inp: &PromptInputs, tokens: SemanticTokens, tier: ColorTier) -> PromptOutput {
    let mut pb = PromptBuilder::new();
    let (glyph, color) = if inp.context.vi_normal_mode {
        ("◂ ", tokens.accents.ok)
    } else if inp.exit_code != 0 {
        ("▸ ", tokens.accents.danger)
    } else {
        ("▸ ", tokens.accents.focus)
    };
    pb.push_styled(glyph, SgrStyle::fg(color).with_bold(), tier);
    pb.finish()
}

fn fit_line1(
    budget: usize,
    inp: &PromptInputs,
    tokens: SemanticTokens,
    tier: ColorTier,
) -> PromptOutput {
    let mut show_clock = inp.style.clock_hhmm.is_some();
    let mut show_duration = inp.duration_ms >= inp.style.min_duration_ms;
    let mut abbrev_before = false;
    let mut abbrev_sub = false;
    let mut show_secondary = true;
    let mut branch_cap: Option<usize> = None;

    for step in 0u8..7 {
        match step {
            1 => show_clock = false,
            2 => abbrev_before = true,
            3 => abbrev_sub = true,
            4 => show_duration = false,
            5 => show_secondary = false,
            6 => branch_cap = Some(16),
            _ => {}
        }
        let left = build_left_spans(
            inp,
            tokens,
            abbrev_before,
            abbrev_sub,
            show_secondary,
            branch_cap,
        );
        let right = build_right_spans(inp, tokens, show_duration, show_clock);
        if let Some(out) = try_assemble_line(&left, &right, budget, tier) {
            return out;
        }
    }
    build_minimal_line1(inp, budget, tokens, tier)
}

fn try_assemble_line(
    left: &[StyledSpan],
    right: &[StyledSpan],
    budget: usize,
    tier: ColorTier,
) -> Option<PromptOutput> {
    let lw = spans_width(left);
    let rw = spans_width(right);
    let gap = if rw == 0 { 0 } else { 2 };
    if lw.saturating_add(rw).saturating_add(gap) > budget {
        return None;
    }
    let mut pb = PromptBuilder::new();
    for sp in left {
        pb.push_styled(&sp.text, sp.style, tier);
    }
    if rw > 0 {
        let pad = budget.saturating_sub(lw).saturating_sub(rw);
        if pad > 0 {
            pb.push_text(&" ".repeat(pad));
        }
        for sp in right {
            pb.push_styled(&sp.text, sp.style, tier);
        }
    }
    Some(pb.finish())
}

fn build_left_spans(
    inp: &PromptInputs,
    tokens: SemanticTokens,
    abbrev_before: bool,
    abbrev_sub: bool,
    show_secondary: bool,
    branch_cap: Option<usize>,
) -> Vec<StyledSpan> {
    let mut spans = Vec::new();
    push_status_badge(&mut spans, inp, tokens);
    push_path_spans(&mut spans, inp, tokens, abbrev_before, abbrev_sub);
    if let Some(git) = &inp.git {
        push_git_spans(&mut spans, git, tokens, branch_cap);
    }
    if show_secondary {
        push_context_chips(&mut spans, inp, tokens);
    }
    spans
}

fn push_status_badge(spans: &mut Vec<StyledSpan>, inp: &PromptInputs, tokens: SemanticTokens) {
    if inp.exit_code != 0 {
        let text = match &inp.style.stamp_label {
            Some(lbl) if !lbl.is_empty() => format!(" {} ", inp.exit_code),
            _ => format!("✗ {}", inp.exit_code),
        };
        let style = match &inp.style.stamp_label {
            Some(lbl) if !lbl.is_empty() => SgrStyle::fg(tokens.planes.ground)
                .with_bg(tokens.accents.danger)
                .with_bold(),
            _ => SgrStyle::fg(tokens.accents.danger).with_bold(),
        };
        spans.push(StyledSpan::new(text, style));
        spans.push(StyledSpan::new(" ", SgrStyle::PLAIN));
    } else if let Some(lbl) = &inp.style.stamp_label
        && !lbl.is_empty()
    {
        let style = SgrStyle::fg(tokens.planes.ground)
            .with_bg(tokens.accents.focus)
            .with_bold();
        spans.push(StyledSpan::new(format!(" {lbl} "), style));
        spans.push(StyledSpan::new(" ", SgrStyle::PLAIN));
    }
}

fn push_path_spans(
    spans: &mut Vec<StyledSpan>,
    inp: &PromptInputs,
    tokens: SemanticTokens,
    abbrev_before: bool,
    abbrev_sub: bool,
) {
    let parts = split_repo_path(
        &inp.cwd,
        &inp.home_dir,
        inp.git.as_ref().map(|g| g.repo_root.as_str()),
        !inp.cwd_writable,
    );
    let before = if abbrev_before {
        abbreviate_segments(&parts.before_root, false)
    } else {
        parts.before_root
    };
    let sub = if abbrev_sub {
        abbreviate_segments(&parts.subpath, true)
    } else {
        parts.subpath
    };
    if !before.is_empty() {
        spans.push(StyledSpan::new(before, SgrStyle::fg(tokens.inks.muted)));
    }
    if !parts.repo_name.is_empty() {
        spans.push(StyledSpan::new(
            parts.repo_name,
            SgrStyle::fg(tokens.inks.ink).with_bold(),
        ));
    }
    if !sub.is_empty() {
        spans.push(StyledSpan::new(sub, SgrStyle::fg(tokens.inks.secondary)));
    }
    if parts.read_only {
        spans.push(StyledSpan::new(
            " [ro]",
            SgrStyle::fg(tokens.accents.danger),
        ));
    }
}

fn push_git_spans(
    spans: &mut Vec<StyledSpan>,
    git: &GitPromptWire,
    tokens: SemanticTokens,
    branch_cap: Option<usize>,
) {
    let clean_branch = sanitize(&git.head_label);
    let branch_text = match branch_cap {
        Some(cap) => cut::fit(CutMode::Middle, cap, &clean_branch),
        None => clean_branch,
    };
    spans.push(StyledSpan::new(" ", SgrStyle::PLAIN));
    spans.push(StyledSpan::new(
        branch_text,
        SgrStyle::fg(tokens.accents.warn),
    ));
    if let Some(op) = &git.operation
        && !op.is_empty()
    {
        spans.push(StyledSpan::new(
            format!("|{}", op.to_ascii_uppercase()),
            SgrStyle::fg(tokens.accents.danger).with_bold(),
        ));
    }
    if (git.status_bits & GIT_STATUS_CONFLICTED) != 0 {
        spans.push(StyledSpan::new(
            "=",
            SgrStyle::fg(tokens.accents.danger).with_bold(),
        ));
    }
    let marks = format_git_marks(git);
    if !marks.is_empty() {
        spans.push(StyledSpan::new(marks, SgrStyle::fg(tokens.accents.focus)));
    }
}

fn push_context_chips(spans: &mut Vec<StyledSpan>, inp: &PromptInputs, tokens: SemanticTokens) {
    if let Some(env_name) = &inp.context.gripsack_env
        && !env_name.is_empty()
    {
        spans.push(StyledSpan::new(" ", SgrStyle::PLAIN));
        spans.push(StyledSpan::new(
            format!(" {env_name} "),
            SgrStyle::fg(tokens.accents.ok).with_bg(tokens.planes.raised),
        ));
    }
    if let Some(grove) = &inp.context.grove_id
        && !grove.is_empty()
    {
        spans.push(StyledSpan::new(" ", SgrStyle::PLAIN));
        spans.push(StyledSpan::new(
            format!("grove:{grove}"),
            SgrStyle::fg(tokens.accents.info),
        ));
    } else if let Some(ctr) = &inp.context.container_runtime
        && !ctr.is_empty()
    {
        spans.push(StyledSpan::new(" ", SgrStyle::PLAIN));
        spans.push(StyledSpan::new(
            format!("ctr:{ctr}"),
            SgrStyle::fg(tokens.accents.info),
        ));
    }
    if let Some(ssh) = &inp.context.ssh_host
        && !ssh.is_empty()
    {
        spans.push(StyledSpan::new(" ", SgrStyle::PLAIN));
        spans.push(StyledSpan::new(
            format!("ssh:{ssh}"),
            SgrStyle::fg(tokens.inks.muted),
        ));
    }
    if inp.background_jobs > 0 {
        spans.push(StyledSpan::new(" ", SgrStyle::PLAIN));
        spans.push(StyledSpan::new(
            format!("⚙ {}", inp.background_jobs),
            SgrStyle::fg(tokens.accents.warn),
        ));
    }
}

fn build_right_spans(
    inp: &PromptInputs,
    tokens: SemanticTokens,
    show_duration: bool,
    show_clock: bool,
) -> Vec<StyledSpan> {
    let mut right = Vec::new();
    let dur_text = if show_duration {
        Some(format_duration_ms(inp.duration_ms))
    } else {
        None
    };
    let clk_text = if show_clock {
        inp.style.clock_hhmm.as_deref().filter(|s| !s.is_empty())
    } else {
        None
    };
    if let Some(dur) = &dur_text {
        right.push(StyledSpan::new(
            dur.clone(),
            SgrStyle::fg(tokens.inks.muted),
        ));
    }
    if let Some(clk) = clk_text {
        if dur_text.is_some() {
            right.push(StyledSpan::new(" · ", SgrStyle::fg(tokens.inks.faint)));
        }
        right.push(StyledSpan::new(clk, SgrStyle::fg(tokens.inks.faint)));
    }
    right
}

fn build_minimal_line1(
    inp: &PromptInputs,
    budget: usize,
    tokens: SemanticTokens,
    tier: ColorTier,
) -> PromptOutput {
    let mut pb = PromptBuilder::new();
    let mut rem = budget;
    if inp.exit_code != 0 {
        let exit_str = format!("✗{}", inp.exit_code);
        let fitted = cut::fit(CutMode::Back, rem, &exit_str);
        pb.push_styled(
            &fitted,
            SgrStyle::fg(tokens.accents.danger).with_bold(),
            tier,
        );
        rem = budget.saturating_sub(pb.visible_width());
        if rem > 1 {
            pb.push_text(" ");
            rem = rem.saturating_sub(1);
        }
    }
    if rem > 0 {
        let display_cwd = tilde_collapse(&inp.cwd, &inp.home_dir);
        let clean = sanitize(&display_cwd);
        let fitted = cut::fit(CutMode::Front, rem, &clean);
        pb.push_styled(&fitted, SgrStyle::fg(tokens.inks.ink).with_bold(), tier);
    }
    pb.finish()
}

fn spans_width(spans: &[StyledSpan]) -> usize {
    spans
        .iter()
        .fold(0usize, |acc, s| acc.saturating_add(s.width()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use collet_term::{PaletteId, strip_readline_ignored};

    fn sample_inputs(exit_code: i32) -> PromptInputs {
        PromptInputs {
            cwd: "/home/tarek/workspace/collet/crates/collet-index".to_string(),
            home_dir: "/home/tarek".to_string(),
            cwd_writable: true,
            exit_code,
            duration_ms: 2_450,
            background_jobs: 1,
            git: Some(GitPromptWire {
                repo_root: "/home/tarek/workspace/collet".to_string(),
                head_label: "feature/very-long-branch-name-for-testing".to_string(),
                operation: None,
                status_bits: GIT_STATUS_MODIFIED | GIT_STATUS_STAGED,
                ahead_count: 2,
                behind_count: 0,
                scan_capped: false,
            }),
            context: PromptContextWire {
                gripsack_env: Some("rust-1.98".to_string()),
                grove_id: Some("alder-dev".to_string()),
                container_runtime: None,
                ssh_host: Some("workstation".to_string()),
                vi_normal_mode: false,
            },
            style: PromptStyleOpts {
                layout: PromptLayout::TwoLine,
                stamp_label: Some("TAREK".to_string()),
                min_duration_ms: 2_000,
                clock_hhmm: Some("14:32".to_string()),
            },
        }
    }

    #[test]
    fn prompt_fits_every_budget_and_preserves_readline_framing_and_exit_signal() {
        let tokens = SemanticTokens::for_palette(PaletteId::AlderDark);
        for cols in [16u16, 24, 40, 60, 80, 120] {
            let budget = PromptBudgetCols::clamped(cols);
            for exit_code in [0, 1, 101] {
                let inp = sample_inputs(exit_code);
                let out = fit_prompt(budget, &inp, tokens, ColorTier::TrueColor);
                assert!(
                    out.line1.visible_width <= usize::from(cols),
                    "cols={cols} exit={exit_code} got={}",
                    out.line1.visible_width
                );
                let vis1 = strip_readline_ignored(&out.line1.raw).expect("valid framing line1");
                let vis2 = strip_readline_ignored(&out.line2.raw).expect("valid framing line2");
                assert_eq!(out.line1.visible_width, display_width_sanitized(&vis1));
                assert_eq!(out.line2.visible_width, display_width_sanitized(&vis2));
                if exit_code != 0 {
                    assert!(
                        vis1.contains(&exit_code.to_string()),
                        "missing exit signal for cols={cols}: {vis1:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn vi_normal_mode_flips_caret_glyph() {
        let tokens = SemanticTokens::for_palette(PaletteId::ColletDark);
        let mut inp = sample_inputs(0);
        let ins = fit_prompt(PromptBudgetCols::DEFAULT, &inp, tokens, ColorTier::NoColor);
        assert!(
            strip_readline_ignored(&ins.line2.raw)
                .expect("l2")
                .contains('▸')
        );
        inp.context.vi_normal_mode = true;
        let norm = fit_prompt(PromptBudgetCols::DEFAULT, &inp, tokens, ColorTier::NoColor);
        assert!(
            strip_readline_ignored(&norm.line2.raw)
                .expect("l2")
                .contains('◂')
        );
    }
}
