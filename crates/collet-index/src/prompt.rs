//! Priority-ordered Sanzo Wada Kiln Stamp (`R1`) and Minimal Hairline (`R2`) prompt
//! layout solver with mandatory Readline `\x01...\x02` framing (RFC-0004 §2.1.3,
//! RFC-0006 §3.3, Law I, Issues #18 & #28).

use collet_term::{ColorTier, PromptBuilder, PromptOutput, SemanticTokens, SgrStyle};

pub use crate::prompt_path::{
    GIT_STATUS_CONFLICTED, GIT_STATUS_DELETED, GIT_STATUS_MODIFIED, GIT_STATUS_STAGED,
    GIT_STATUS_UNTRACKED, format_duration_ms,
};
use crate::prompt_spans::{
    StyledSpan, build_caret_spans, build_hairline_spans, build_left_spans, build_minimal_spans,
    build_right_spans, spans_width,
};
use crate::schema::{GitPromptWire, PromptContextWire};
use crate::types::PromptBudgetCols;

/// Semantic terminal prompt-start mark (`OSC 133;A`, RFC-0009 §7.2, Issue #42).
pub const OSC_133_PROMPT_START: &str = "\x1b]133;A\x1b\\";
/// Semantic terminal command-input-start mark (`OSC 133;B`, RFC-0009 §7.2, Issue #42).
pub const OSC_133_PROMPT_END: &str = "\x1b]133;B\x1b\\";

/// Maximum readable typographic measure in columns for `stride` prompts, Vi strips, and drawers
/// on ultrawide monitors (`min(cols - 1, 124)`).
pub const STRIDE_MAX_MEASURE_COLS: u16 = 124;

/// Compute the readable typographic measure for `cols`: `min(cols - 1, 124)` when `cols > 16`,
/// keeping exact `<= cols` so Lean Law I holds unconditionally.
#[must_use]
pub const fn stride_measure_cols(cols: u16) -> u16 {
    if cols <= 16 {
        cols
    } else {
        let with_margin = cols.saturating_sub(1);
        if with_margin > STRIDE_MAX_MEASURE_COLS {
            STRIDE_MAX_MEASURE_COLS
        } else {
            with_margin
        }
    }
}

/// Prompt layout style (`two-line` Wada Press default or `compact` one-line).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PromptLayout {
    #[default]
    TwoLine,
    Compact,
}

/// Visual prompt presentation style (`R1` Wada Kiln Stamp vs `R2` Minimal Hairline).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PromptStyle {
    /// Default `R1` Wada Kiln Stamp: solid hanko/error stamp + raised gripsack chip.
    #[default]
    KilnStamp,
    /// Optional `R2` Minimal Hairline (`STRIDE_STYLE=hairline`): full-width `─` rule,
    /// right-embedded `duration · clock`, unstamped metadata row.
    Hairline,
}

impl PromptStyle {
    /// Parse a user-facing prompt style string (`kiln`, `stamp`, `hairline`, `minimal`).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "kiln" | "kiln-stamp" | "stamp" | "r1" | "default" => Some(Self::KilnStamp),
            "hairline" | "minimal" | "r2" => Some(Self::Hairline),
            _ => None,
        }
    }
}

/// Prompt styling and optional metadata knobs (`5` fields <= 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptStyleOpts {
    pub layout: PromptLayout,
    pub style: PromptStyle,
    pub stamp_label: Option<String>,
    pub min_duration_ms: u64,
    pub clock_hhmm: Option<String>,
}

impl Default for PromptStyleOpts {
    fn default() -> Self {
        Self {
            layout: PromptLayout::TwoLine,
            style: PromptStyle::KilnStamp,
            stamp_label: None,
            min_duration_ms: 2_000,
            clock_hhmm: None,
        }
    }
}

/// Pure inputs to the prompt layout solver (`9` fields <= 12).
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

/// Rendered Readline-safe prompt output split into optional hairline, line 1, line 2, and `PS1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedPrompt {
    pub hairline: Option<PromptOutput>,
    pub line1: PromptOutput,
    pub line2: PromptOutput,
    pub rendered: String,
}

/// Solved span lines shared between Readline `PS1` serialization and `CellGrid` plate rendering.
pub(crate) struct SolvedPromptLines {
    pub hairline: Option<Vec<StyledSpan>>,
    pub line1: Vec<StyledSpan>,
    pub line2: Vec<StyledSpan>,
}

/// Fit and render the prompt within `budget` columns, framing all SGR and `OSC 133;A/B`
/// escapes in Readline `\x01...\x02`.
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
    let solved = solve_prompt_lines(usize::from(budget.as_u16()), inp, tokens);
    let has_hairline = solved.hairline.is_some();
    let l1_has_start =
        !has_hairline && (inp.style.layout == PromptLayout::TwoLine || !solved.line1.is_empty());
    let l2_has_start = !has_hairline && !l1_has_start;

    let hairline = solved
        .hairline
        .as_deref()
        .map(|s| spans_to_prompt_output(s, tier, Some(OSC_133_PROMPT_START), None));
    let line1 = spans_to_prompt_output(
        &solved.line1,
        tier,
        if l1_has_start {
            Some(OSC_133_PROMPT_START)
        } else {
            None
        },
        None,
    );
    let line2 = spans_to_prompt_output(
        &solved.line2,
        tier,
        if l2_has_start {
            Some(OSC_133_PROMPT_START)
        } else {
            None
        },
        Some(OSC_133_PROMPT_END),
    );
    let rendered = match inp.style.layout {
        PromptLayout::TwoLine => match &hairline {
            Some(hl) => format!("{}\n{}\n{}", hl.raw, line1.raw, line2.raw),
            None => format!("{}\n{}", line1.raw, line2.raw),
        },
        PromptLayout::Compact => {
            if solved.line1.is_empty() {
                line2.raw.clone()
            } else {
                format!("{} {}", line1.raw, line2.raw)
            }
        }
    };
    RenderedPrompt {
        hairline,
        line1,
        line2,
        rendered,
    }
}

pub(crate) fn solve_prompt_lines(
    max_cols: usize,
    inp: &PromptInputs,
    tokens: SemanticTokens,
) -> SolvedPromptLines {
    let measure = usize::from(stride_measure_cols(
        u16::try_from(max_cols).unwrap_or(u16::MAX),
    ));
    let line2 = build_caret_spans(inp, tokens);
    let l2_w = spans_width(&line2);
    let effective_l1_budget = match inp.style.layout {
        PromptLayout::TwoLine => measure,
        PromptLayout::Compact => measure.saturating_sub(l2_w.saturating_add(1)),
    }
    .max(12);

    let (line1, show_dur, show_clk) = solve_line1_spans(effective_l1_budget, inp, tokens);
    let hairline =
        if inp.style.style == PromptStyle::Hairline && inp.style.layout == PromptLayout::TwoLine {
            Some(build_hairline_spans(
                measure, inp, tokens, show_dur, show_clk,
            ))
        } else {
            None
        };

    SolvedPromptLines {
        hairline,
        line1,
        line2,
    }
}

fn spans_to_prompt_output(
    spans: &[StyledSpan],
    tier: ColorTier,
    leading_mark: Option<&str>,
    trailing_mark: Option<&str>,
) -> PromptOutput {
    let mut pb = PromptBuilder::new();
    if let Some(mark) = leading_mark {
        pb.push_raw_escape(mark);
    }
    for sp in spans {
        pb.push_styled(&sp.text, sp.style, tier);
    }
    if let Some(mark) = trailing_mark {
        pb.push_raw_escape(mark);
    }
    pb.finish()
}

fn solve_line1_spans(
    budget: usize,
    inp: &PromptInputs,
    tokens: SemanticTokens,
) -> (Vec<StyledSpan>, bool, bool) {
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
        let right = if inp.style.style == PromptStyle::Hairline
            && inp.style.layout == PromptLayout::TwoLine
        {
            Vec::new()
        } else {
            build_right_spans(inp, tokens, show_duration, show_clock)
        };
        if let Some(assembled) = try_assemble_spans(&left, &right, budget) {
            return (assembled, show_duration, show_clock);
        }
    }
    (build_minimal_spans(inp, budget, tokens), false, false)
}

fn try_assemble_spans(
    left: &[StyledSpan],
    right: &[StyledSpan],
    budget: usize,
) -> Option<Vec<StyledSpan>> {
    let lw = spans_width(left);
    let rw = spans_width(right);
    let gap = if rw == 0 { 0 } else { 2 };
    if lw.saturating_add(rw).saturating_add(gap) > budget {
        return None;
    }
    let mut out = Vec::with_capacity(left.len().saturating_add(right.len()).saturating_add(1));
    out.extend_from_slice(left);
    if rw > 0 {
        let pad = budget.saturating_sub(lw).saturating_sub(rw);
        if pad > 0 {
            out.push(StyledSpan::new(" ".repeat(pad), SgrStyle::PLAIN));
        }
        out.extend_from_slice(right);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use collet_term::{PaletteId, display_width_sanitized, strip_readline_ignored};

    fn sample_inputs(exit_code: i32, style: PromptStyle) -> PromptInputs {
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
                style,
                stamp_label: Some("TAREK".to_string()),
                min_duration_ms: 2_000,
                clock_hhmm: Some("14:32".to_string()),
            },
        }
    }

    #[test]
    fn prompt_fits_every_budget_and_preserves_readline_framing_and_exit_signal() {
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        for style in [PromptStyle::KilnStamp, PromptStyle::Hairline] {
            for cols in [16u16, 24, 40, 48, 60, 80, 120, 180] {
                let budget = PromptBudgetCols::clamped(cols);
                for exit_code in [0, 1, 127] {
                    let inp = sample_inputs(exit_code, style);
                    let out = fit_prompt(budget, &inp, tokens, ColorTier::TrueColor);
                    let expected_cap = usize::from(stride_measure_cols(cols));
                    assert!(
                        out.line1.visible_width <= expected_cap
                            && out.line1.visible_width <= usize::from(cols),
                        "style={style:?} cols={cols} exit={exit_code} got={}",
                        out.line1.visible_width
                    );
                    if let Some(ref hl) = out.hairline {
                        assert!(hl.visible_width <= expected_cap);
                        let vis_hl = strip_readline_ignored(&hl.raw).expect("valid framing hl");
                        assert_eq!(hl.visible_width, display_width_sanitized(&vis_hl));
                    }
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
    }

    #[test]
    fn vi_normal_mode_flips_caret_glyph() {
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let mut inp = sample_inputs(0, PromptStyle::KilnStamp);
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

    #[test]
    fn prompt_emits_readline_framed_osc133_a_and_b_with_zero_phantom_width() {
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let framed_a = format!("\x01{OSC_133_PROMPT_START}\x02");
        let framed_b = format!("\x01{OSC_133_PROMPT_END}\x02");
        for style in [PromptStyle::KilnStamp, PromptStyle::Hairline] {
            for layout in [PromptLayout::TwoLine, PromptLayout::Compact] {
                for tier in [ColorTier::TrueColor, ColorTier::NoColor] {
                    let mut inp = sample_inputs(0, style);
                    inp.style.layout = layout;
                    let out = fit_prompt(PromptBudgetCols::DEFAULT, &inp, tokens, tier);
                    assert!(
                        out.rendered.starts_with(&framed_a),
                        "missing framed OSC 133;A for {style:?}/{layout:?}/{tier:?}"
                    );
                    assert!(
                        out.rendered.ends_with(&framed_b),
                        "missing framed OSC 133;B for {style:?}/{layout:?}/{tier:?}"
                    );
                    let vis = strip_readline_ignored(&out.rendered).expect("valid framing");
                    assert!(!vis.contains("133;"), "OSC 133 leaked into visible text");
                    let vis1 = strip_readline_ignored(&out.line1.raw).expect("valid line1");
                    let vis2 = strip_readline_ignored(&out.line2.raw).expect("valid line2");
                    assert_eq!(out.line1.visible_width, display_width_sanitized(&vis1));
                    assert_eq!(out.line2.visible_width, display_width_sanitized(&vis2));
                }
            }
        }
    }
}
