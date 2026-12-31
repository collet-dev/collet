//! Unified Carbon Canon `--help` and `--version` renderer (RFC-0011 §2.4).
//!
//! Pure (`effects = []`), zero panics, zero indexing; fits cleanly inside 80 columns
//! and drops all color escapes when `tier == ColorTier::NoColor`.

use collet_term::{ColorTier, SemanticTokens, SgrStyle};

use crate::model::{CommandSpec, FlagSpec, HelpGroup, ValueSpec, find_subcommand};

/// Render `<tool> <version>\n` for `-V` / `--version`.
#[must_use]
pub fn render_version(spec: &CommandSpec) -> String {
    format!("{} {}\n", spec.name, env!("CARGO_PKG_VERSION"))
}

/// Render unified `--help` text for `spec` (optionally scoped to a direct `subcommand`).
#[must_use]
pub fn render_help(
    spec: &CommandSpec,
    subcommand: Option<&str>,
    cols: u16,
    tokens: &SemanticTokens,
    tier: ColorTier,
) -> String {
    match subcommand {
        Some(sub) => render_help_path(spec, &[sub], cols, tokens, tier),
        None => render_help_path(spec, &[], cols, tokens, tier),
    }
}

/// Render unified `--help` text for a nested subcommand path (e.g. `&["jump", "query"]`).
#[must_use]
pub fn render_help_path(
    spec: &CommandSpec,
    path: &[&str],
    cols: u16,
    tokens: &SemanticTokens,
    tier: ColorTier,
) -> String {
    let target = find_subcommand(spec, path).unwrap_or(spec);
    let full_name = if path.is_empty() {
        spec.name.to_string()
    } else {
        format!("{} {}", spec.name, path.join(" "))
    };
    let width = usize::from(cols.max(40));
    let mut out = String::with_capacity(1024);

    // Header: `<tool> <version> — <about>`
    let heading_style = SgrStyle::fg(tokens.inks.ink).with_bold();
    let muted_style = SgrStyle::fg(tokens.inks.muted);
    let flag_style = SgrStyle::fg(tokens.accents.info);

    push_styled(&mut out, &full_name, heading_style, tier);
    out.push(' ');
    push_styled(&mut out, env!("CARGO_PKG_VERSION"), muted_style, tier);
    out.push_str(" — ");
    out.push_str(target.about);
    out.push('\n');

    render_usage_section(&mut out, target, heading_style, tier);
    render_commands_section(&mut out, target, width, heading_style, flag_style, tier);
    render_args_section(&mut out, target, width, heading_style, flag_style, tier);

    for (title, group) in [
        ("MODES", HelpGroup::Mode),
        ("OPTIONS", HelpGroup::Option),
        ("OUTPUT", HelpGroup::Output),
        ("GLOBAL OPTIONS", HelpGroup::Global),
    ] {
        render_flag_group(
            &mut out,
            title,
            target.flags,
            group,
            width,
            heading_style,
            flag_style,
            tier,
        );
    }

    render_env_section(&mut out, target, width, heading_style, flag_style, tier);
    render_exit_section(&mut out, target, width, heading_style, flag_style, tier);
    render_examples_section(&mut out, target, width, heading_style, flag_style, tier);

    out
}

fn push_styled(out: &mut String, text: &str, style: SgrStyle, tier: ColorTier) {
    if tier == ColorTier::NoColor {
        out.push_str(text);
        return;
    }
    style.write_sgr(tier, out);
    out.push_str(text);
    out.push_str("\x1b[0m");
}

fn push_heading(out: &mut String, title: &str, style: SgrStyle, tier: ColorTier) {
    out.push('\n');
    push_styled(out, title, style, tier);
    out.push('\n');
}

fn render_usage_section(
    out: &mut String,
    target: &CommandSpec,
    heading_style: SgrStyle,
    tier: ColorTier,
) {
    if target.usage.is_empty() {
        return;
    }
    push_heading(out, "USAGE", heading_style, tier);
    for line in target.usage {
        out.push_str("  ");
        out.push_str(line);
        out.push('\n');
    }
}

fn render_commands_section(
    out: &mut String,
    target: &CommandSpec,
    width: usize,
    heading_style: SgrStyle,
    flag_style: SgrStyle,
    tier: ColorTier,
) {
    if target.subcommands.is_empty() {
        return;
    }
    push_heading(out, "COMMANDS", heading_style, tier);
    let rows: Vec<(String, &str)> = target
        .subcommands
        .iter()
        .map(|s| (s.name.to_string(), s.about))
        .collect();
    render_aligned_rows(out, &rows, width, flag_style, tier);
}

fn render_args_section(
    out: &mut String,
    target: &CommandSpec,
    width: usize,
    heading_style: SgrStyle,
    flag_style: SgrStyle,
    tier: ColorTier,
) {
    if target.args.is_empty() {
        return;
    }
    push_heading(out, "ARGUMENTS", heading_style, tier);
    let rows: Vec<(String, &str)> = target
        .args
        .iter()
        .map(|a| (a.name.to_string(), a.help))
        .collect();
    render_aligned_rows(out, &rows, width, flag_style, tier);
}

#[allow(clippy::too_many_arguments)]
fn render_flag_group(
    out: &mut String,
    title: &str,
    flags: &[FlagSpec],
    group: HelpGroup,
    width: usize,
    heading_style: SgrStyle,
    flag_style: SgrStyle,
    tier: ColorTier,
) {
    let rows: Vec<(String, &str)> = flags
        .iter()
        .filter(|f| f.group == group)
        .map(|f| (format_flag_label(f), f.help))
        .collect();
    if rows.is_empty() {
        return;
    }
    push_heading(out, title, heading_style, tier);
    render_aligned_rows(out, &rows, width, flag_style, tier);
}

fn format_flag_label(f: &FlagSpec) -> String {
    let mut label = String::new();
    if let Some(sh) = f.short {
        label.push('-');
        label.push(sh);
        label.push_str(", ");
    } else {
        label.push_str("    ");
    }
    label.push_str("--");
    label.push_str(f.long);
    match f.value {
        ValueSpec::None => {}
        ValueSpec::Required(_) => {
            if !f.value_name.is_empty() {
                label.push(' ');
                label.push_str(f.value_name);
            }
        }
        ValueSpec::Optional(_) => {
            if !f.value_name.is_empty() {
                label.push_str("[=");
                label.push_str(f.value_name);
                label.push(']');
            }
        }
    }
    label
}

fn render_env_section(
    out: &mut String,
    target: &CommandSpec,
    width: usize,
    heading_style: SgrStyle,
    flag_style: SgrStyle,
    tier: ColorTier,
) {
    if target.env_vars.is_empty() {
        return;
    }
    push_heading(out, "ENVIRONMENT", heading_style, tier);
    let rows: Vec<(String, &str)> = target
        .env_vars
        .iter()
        .map(|e| (e.name.to_string(), e.help))
        .collect();
    render_aligned_rows(out, &rows, width, flag_style, tier);
}

fn render_exit_section(
    out: &mut String,
    target: &CommandSpec,
    width: usize,
    heading_style: SgrStyle,
    flag_style: SgrStyle,
    tier: ColorTier,
) {
    if target.exit_codes.is_empty() {
        return;
    }
    push_heading(out, "EXIT STATUS", heading_style, tier);
    let rows: Vec<(String, &str)> = target
        .exit_codes
        .iter()
        .map(|e| (e.code.to_string(), e.help))
        .collect();
    render_aligned_rows(out, &rows, width, flag_style, tier);
}

fn render_examples_section(
    out: &mut String,
    target: &CommandSpec,
    width: usize,
    heading_style: SgrStyle,
    flag_style: SgrStyle,
    tier: ColorTier,
) {
    if target.examples.is_empty() {
        return;
    }
    push_heading(out, "EXAMPLES", heading_style, tier);
    let rows: Vec<(String, &str)> = target
        .examples
        .iter()
        .map(|e| (e.cmd.to_string(), e.desc))
        .collect();
    render_aligned_rows(out, &rows, width, flag_style, tier);
}

fn render_aligned_rows(
    out: &mut String,
    rows: &[(String, &str)],
    width: usize,
    label_style: SgrStyle,
    tier: ColorTier,
) {
    let max_label = rows
        .iter()
        .map(|(l, _)| l.chars().count())
        .max()
        .unwrap_or(0);
    let col_w = max_label.min(28);
    let desc_start = col_w.saturating_add(4);
    let desc_budget = width.saturating_sub(desc_start).max(20);

    for (label, desc) in rows {
        out.push_str("  ");
        push_styled(out, label, label_style, tier);
        let label_len = label.chars().count();
        let wrapped = wrap_words(desc, desc_budget);
        let mut lines = wrapped.iter();
        if let Some(first) = lines.next() {
            if label_len <= col_w {
                let pad = col_w.saturating_sub(label_len).saturating_add(2);
                for _ in 0..pad {
                    out.push(' ');
                }
                out.push_str(first);
                out.push('\n');
            } else {
                out.push('\n');
                push_indent(out, desc_start);
                out.push_str(first);
                out.push('\n');
            }
        } else {
            out.push('\n');
        }
        for cont in lines {
            push_indent(out, desc_start);
            out.push_str(cont);
            out.push('\n');
        }
    }
}

fn push_indent(out: &mut String, spaces: usize) {
    for _ in 0..spaces {
        out.push(' ');
    }
}

fn wrap_words(text: &str, max_width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let wlen = word.chars().count();
        if cur.is_empty() {
            cur.push_str(word);
        } else if cur.chars().count().saturating_add(1).saturating_add(wlen) <= max_width {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(cur);
            cur = word.to_string();
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}
