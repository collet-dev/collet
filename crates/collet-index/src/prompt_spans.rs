//! Styled span builders for `R1` Wada Kiln Stamp and `R2` Minimal Hairline prompts.

use collet_term::{SemanticTokens, SgrStyle, display_width_sanitized, sanitize};
use collet_tui::{CutMode, cut};

use crate::prompt::{PromptInputs, PromptStyle};
use crate::prompt_path::{
    GIT_STATUS_CONFLICTED, abbreviate_segments, format_duration_ms, format_git_marks,
    split_repo_path, tilde_collapse,
};
use crate::schema::GitPromptWire;

#[derive(Debug, Clone)]
pub(crate) struct StyledSpan {
    pub text: String,
    pub style: SgrStyle,
    pub is_focus_hanko: bool,
}

impl StyledSpan {
    pub(crate) fn new(text: impl Into<String>, style: SgrStyle) -> Self {
        Self {
            text: sanitize(&text.into()),
            style,
            is_focus_hanko: false,
        }
    }

    pub(crate) fn hanko(text: impl Into<String>, style: SgrStyle) -> Self {
        Self {
            text: sanitize(&text.into()),
            style,
            is_focus_hanko: true,
        }
    }

    pub(crate) fn width(&self) -> usize {
        display_width_sanitized(&self.text)
    }
}

pub(crate) fn spans_width(spans: &[StyledSpan]) -> usize {
    spans
        .iter()
        .fold(0usize, |acc, s| acc.saturating_add(s.width()))
}

pub(crate) fn build_caret_spans(inp: &PromptInputs, tokens: SemanticTokens) -> Vec<StyledSpan> {
    let (glyph, color) = if inp.context.vi_normal_mode {
        ("◂ ", tokens.modes.insert)
    } else if inp.exit_code != 0 {
        ("▸ ", tokens.accents.danger)
    } else {
        ("▸ ", tokens.accents.focus)
    };
    vec![StyledSpan::new(glyph, SgrStyle::fg(color).with_bold())]
}

pub(crate) fn build_hairline_spans(
    budget: usize,
    inp: &PromptInputs,
    tokens: SemanticTokens,
    show_duration: bool,
    show_clock: bool,
) -> Vec<StyledSpan> {
    let right = build_hairline_right_spans(inp, tokens, show_duration, show_clock);
    let rw = spans_width(&right);
    let rule_style = SgrStyle::fg(tokens.inks.border);
    if rw == 0 || rw.saturating_add(4) > budget {
        return vec![StyledSpan::new("─".repeat(budget), rule_style)];
    }
    let rule_w = budget.saturating_sub(rw).saturating_sub(1);
    let mut out = Vec::with_capacity(right.len().saturating_add(2));
    out.push(StyledSpan::new("─".repeat(rule_w), rule_style));
    out.push(StyledSpan::new(" ", SgrStyle::PLAIN));
    out.extend(right);
    out
}

fn build_hairline_right_spans(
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
    let meta_style = if inp.exit_code != 0 {
        SgrStyle::fg(tokens.accents.danger)
    } else {
        SgrStyle::fg(tokens.inks.faint).with_dim()
    };
    if let Some(dur) = &dur_text {
        right.push(StyledSpan::new(dur.clone(), meta_style));
    }
    if let Some(clk) = clk_text {
        if dur_text.is_some() {
            right.push(StyledSpan::new(" · ", SgrStyle::fg(tokens.inks.border)));
        }
        right.push(StyledSpan::new(clk, meta_style));
    }
    right
}

pub(crate) fn build_left_spans(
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
        push_git_spans(&mut spans, git, inp.style.style, tokens, branch_cap);
    }
    if show_secondary {
        push_context_chips(&mut spans, inp, tokens);
    }
    spans
}

fn push_status_badge(spans: &mut Vec<StyledSpan>, inp: &PromptInputs, tokens: SemanticTokens) {
    let is_hairline = inp.style.style == PromptStyle::Hairline;
    if inp.exit_code != 0 {
        if is_hairline {
            let style = SgrStyle::fg(tokens.accents.danger).with_bold();
            spans.push(StyledSpan::new(format!("✗ {}  ", inp.exit_code), style));
        } else {
            let style = SgrStyle::fg(tokens.modes.on_danger)
                .with_bg(tokens.accents.danger)
                .with_bold();
            spans.push(StyledSpan::new(format!(" {} ", inp.exit_code), style));
            spans.push(StyledSpan::new(" ", SgrStyle::PLAIN));
        }
    } else if !is_hairline
        && let Some(lbl) = &inp.style.stamp_label
        && !lbl.is_empty()
    {
        let style = SgrStyle::fg(tokens.modes.on_focus)
            .with_bg(tokens.accents.focus)
            .with_bold();
        spans.push(StyledSpan::hanko(format!(" {lbl} "), style));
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
    style_kind: PromptStyle,
    tokens: SemanticTokens,
    branch_cap: Option<usize>,
) {
    let clean_branch = sanitize(&git.head_label);
    let branch_text = match branch_cap {
        Some(cap) => cut::fit(CutMode::Middle, cap, &clean_branch),
        None => clean_branch,
    };
    if style_kind == PromptStyle::Hairline {
        spans.push(StyledSpan::new("  ·  ", SgrStyle::fg(tokens.inks.border)));
    } else {
        spans.push(StyledSpan::new("  ", SgrStyle::PLAIN));
    }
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
        spans.push(StyledSpan::new(
            format!(" {marks}"),
            SgrStyle::fg(tokens.accents.focus),
        ));
    }
}

fn push_context_chips(spans: &mut Vec<StyledSpan>, inp: &PromptInputs, tokens: SemanticTokens) {
    let is_hairline = inp.style.style == PromptStyle::Hairline;
    if let Some(env_name) = &inp.context.gripsack_env
        && !env_name.is_empty()
    {
        if is_hairline {
            spans.push(StyledSpan::new("  ·  ", SgrStyle::fg(tokens.inks.border)));
            spans.push(StyledSpan::new(
                env_name.clone(),
                SgrStyle::fg(tokens.accents.ok),
            ));
        } else {
            spans.push(StyledSpan::new("  ", SgrStyle::PLAIN));
            spans.push(StyledSpan::new(
                format!(" {env_name} "),
                SgrStyle::fg(tokens.accents.ok).with_bg(tokens.planes.raised),
            ));
        }
    }
    if let Some(grove) = &inp.context.grove_id
        && !grove.is_empty()
    {
        if is_hairline {
            spans.push(StyledSpan::new("  ·  ", SgrStyle::fg(tokens.inks.border)));
            spans.push(StyledSpan::new(
                grove.clone(),
                SgrStyle::fg(tokens.accents.info),
            ));
        } else {
            spans.push(StyledSpan::new("  ", SgrStyle::PLAIN));
            spans.push(StyledSpan::new(
                format!("grove:{grove}"),
                SgrStyle::fg(tokens.accents.info),
            ));
        }
    } else if let Some(ctr) = &inp.context.container_runtime
        && !ctr.is_empty()
    {
        spans.push(StyledSpan::new("  ", SgrStyle::PLAIN));
        spans.push(StyledSpan::new(
            format!("ctr:{ctr}"),
            SgrStyle::fg(tokens.accents.info),
        ));
    }
    if let Some(ssh) = &inp.context.ssh_host
        && !ssh.is_empty()
    {
        spans.push(StyledSpan::new("  ", SgrStyle::PLAIN));
        spans.push(StyledSpan::new(
            format!("ssh:{ssh}"),
            SgrStyle::fg(tokens.inks.muted),
        ));
    }
    if inp.background_jobs > 0 {
        spans.push(StyledSpan::new("  ", SgrStyle::PLAIN));
        spans.push(StyledSpan::new(
            format!("⚙ {}", inp.background_jobs),
            SgrStyle::fg(tokens.accents.warn),
        ));
    }
}

pub(crate) fn build_right_spans(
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
        let dur_fg = if inp.exit_code != 0 {
            tokens.accents.danger
        } else {
            tokens.inks.muted
        };
        right.push(StyledSpan::new(dur.clone(), SgrStyle::fg(dur_fg)));
    }
    if let Some(clk) = clk_text {
        if dur_text.is_some() {
            right.push(StyledSpan::new(" · ", SgrStyle::fg(tokens.inks.border)));
        }
        right.push(StyledSpan::new(
            clk,
            SgrStyle::fg(tokens.inks.faint).with_dim(),
        ));
    }
    right
}

pub(crate) fn build_minimal_spans(
    inp: &PromptInputs,
    budget: usize,
    tokens: SemanticTokens,
) -> Vec<StyledSpan> {
    let mut spans = Vec::new();
    let mut rem = budget;
    if inp.exit_code != 0 {
        let is_hairline = inp.style.style == PromptStyle::Hairline;
        let (exit_str, style) = if is_hairline {
            (
                format!("✗{}", inp.exit_code),
                SgrStyle::fg(tokens.accents.danger).with_bold(),
            )
        } else {
            (
                format!(" {} ", inp.exit_code),
                SgrStyle::fg(tokens.modes.on_danger)
                    .with_bg(tokens.accents.danger)
                    .with_bold(),
            )
        };
        let fitted = cut::fit(CutMode::Back, rem, &exit_str);
        let sp = StyledSpan::new(fitted, style);
        rem = rem.saturating_sub(sp.width());
        spans.push(sp);
        if rem > 1 {
            spans.push(StyledSpan::new(" ", SgrStyle::PLAIN));
            rem = rem.saturating_sub(1);
        }
    }
    if rem > 0 {
        let display_cwd = tilde_collapse(&inp.cwd, &inp.home_dir);
        let clean = sanitize(&display_cwd);
        let fitted = cut::fit(CutMode::Front, rem, &clean);
        spans.push(StyledSpan::new(
            fitted,
            SgrStyle::fg(tokens.inks.ink).with_bold(),
        ));
    }
    spans
}
