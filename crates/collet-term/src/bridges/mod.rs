//! Pure deterministic presentation bridges (`env_vars`, `terminal`, `cli_configs`)
//! and sentinel-guarded config updates (RFC-0005 §3).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

pub mod cli_configs;
pub mod env_vars;
pub mod terminal;

use crate::contrast::{
    MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, ansi16_palette_contrast_ok, wcag_contrast_x100,
};
use crate::tokens::{Rgb, SemanticTokens, TermColor};

/// Start sentinel for managed line-comment config blocks.
pub const SENTINEL_BEGIN: &str = "# >>> collet-theme managed begin >>>";
/// End sentinel for managed line-comment config blocks.
pub const SENTINEL_END: &str = "# <<< collet-theme managed end <<<";

/// Single generated configuration artifact produced by `stride theme apply`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFile {
    pub rel_path: &'static str,
    pub content: String,
    pub sentinel_guarded: bool,
}

/// Single foreground/background WCAG 2.1 contrast audit row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContrastCheckRow {
    pub role: String,
    pub surface: &'static str,
    pub contrast_x100: u32,
    pub min_required_x100: u32,
    pub passed: bool,
}

/// Complete integer WCAG 2.1 contrast audit report for a palette (`stride theme check`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContrastAuditReport {
    pub palette: &'static str,
    pub type_distinct_from_focus: bool,
    pub ansi16_passed: bool,
    pub all_passed: bool,
    pub checks: Vec<ContrastCheckRow>,
}

/// Idempotently wrap or replace the managed sentinel block inside an existing config file,
/// preserving any user-authored lines outside the sentinels.
#[must_use]
pub fn apply_sentinel_block(existing: Option<&str>, managed_body: &str) -> String {
    let trimmed_body = managed_body.trim_end_matches('\n');
    let block = format!("{SENTINEL_BEGIN}\n{trimmed_body}\n{SENTINEL_END}\n");
    let Some(old) = existing else {
        return block;
    };
    let Some(start) = old.find(SENTINEL_BEGIN) else {
        if old.is_empty() {
            return block;
        }
        let mut out = old.to_string();
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
        out.push_str(&block);
        return out;
    };
    let after_start = old.get(start..).unwrap_or("");
    let Some(end_rel) = after_start.find(SENTINEL_END) else {
        let mut out = old.get(..start).unwrap_or("").to_string();
        out.push_str(&block);
        return out;
    };
    let end_abs = start
        .saturating_add(end_rel)
        .saturating_add(SENTINEL_END.len());
    let rest = old.get(end_abs..).unwrap_or("");
    let tail = rest.strip_prefix('\n').unwrap_or(rest);
    let prefix = old.get(..start).unwrap_or("");
    format!("{prefix}{block}{tail}")
}

/// Build the full set of bridge configuration files for `stride theme apply`.
#[must_use]
pub fn build_all_bridge_files(tokens: &SemanticTokens, config_dir: &str) -> Vec<BridgeFile> {
    vec![
        BridgeFile {
            rel_path: "env.sh",
            content: env_vars::render_env_exports(tokens, config_dir),
            sentinel_guarded: true,
        },
        BridgeFile {
            rel_path: "ripgreprc",
            content: cli_configs::ripgreprc(tokens),
            sentinel_guarded: true,
        },
        BridgeFile {
            rel_path: "eza/theme.yml",
            content: cli_configs::eza_theme_yml(tokens),
            sentinel_guarded: true,
        },
        BridgeFile {
            rel_path: "yazi-theme.toml",
            content: cli_configs::yazi_theme_toml(tokens),
            sentinel_guarded: true,
        },
        BridgeFile {
            rel_path: "tmux-theme.conf",
            content: cli_configs::tmux_theme_conf(tokens),
            sentinel_guarded: true,
        },
        BridgeFile {
            rel_path: "gitconfig-colors",
            content: cli_configs::gitconfig_colors(tokens),
            sentinel_guarded: true,
        },
        BridgeFile {
            rel_path: "glamour.json",
            content: cli_configs::glamour_json(tokens),
            sentinel_guarded: false,
        },
        BridgeFile {
            rel_path: "fastfetch.jsonc",
            content: cli_configs::fastfetch_jsonc(tokens),
            sentinel_guarded: false,
        },
        BridgeFile {
            rel_path: "windows-terminal.json",
            content: terminal::windows_terminal_scheme_json(tokens),
            sentinel_guarded: false,
        },
        BridgeFile {
            rel_path: "ghostty.conf",
            content: terminal::ghostty_theme_conf(tokens),
            sentinel_guarded: true,
        },
        BridgeFile {
            rel_path: "alacritty.toml",
            content: terminal::alacritty_theme_toml(tokens),
            sentinel_guarded: true,
        },
    ]
}

fn push_check(
    checks: &mut Vec<ContrastCheckRow>,
    role: String,
    surface: &'static str,
    fg: Rgb,
    bg: Rgb,
    min_req: u32,
) {
    let ratio = wcag_contrast_x100(fg, bg);
    checks.push(ContrastCheckRow {
        role,
        surface,
        contrast_x100: ratio,
        min_required_x100: min_req,
        passed: ratio >= min_req,
    });
}

/// Run the full integer WCAG 2.1 contrast audit across planes, inks, accents,
/// syntax tokens, and ANSI-16 slots for `tokens`.
#[must_use]
pub fn audit_palette_contrast(tokens: &SemanticTokens) -> ContrastAuditReport {
    let a16 = tokens.ansi16_palette();
    let type_distinct = tokens.syntax.type_name != tokens.accents.focus;
    let ansi16_ok = ansi16_palette_contrast_ok(a16.background, &a16.slots);
    let mut checks = Vec::new();

    if let (TermColor::Rgb(ground), TermColor::Rgb(surface), TermColor::Rgb(cursorline)) = (
        tokens.planes.ground,
        tokens.planes.surface,
        tokens.planes.cursorline,
    ) {
        for (surf_name, bg) in [
            ("ground", ground),
            ("surface", surface),
            ("cursorline", cursorline),
        ] {
            let pairs: [(&str, TermColor, u32); 13] = [
                ("ink", tokens.inks.ink, MIN_WCAG_CONTRAST_X100),
                ("secondary", tokens.inks.secondary, MIN_WCAG_CONTRAST_X100),
                ("muted", tokens.inks.muted, MIN_MUTED_CONTRAST_X100),
                ("focus", tokens.accents.focus, MIN_WCAG_CONTRAST_X100),
                ("ok", tokens.accents.ok, MIN_WCAG_CONTRAST_X100),
                ("info", tokens.accents.info, MIN_WCAG_CONTRAST_X100),
                ("warn", tokens.accents.warn, MIN_WCAG_CONTRAST_X100),
                ("danger", tokens.accents.danger, MIN_WCAG_CONTRAST_X100),
                (
                    "syntax.keyword",
                    tokens.syntax.keyword,
                    MIN_WCAG_CONTRAST_X100,
                ),
                (
                    "syntax.string",
                    tokens.syntax.string,
                    MIN_WCAG_CONTRAST_X100,
                ),
                (
                    "syntax.type_name",
                    tokens.syntax.type_name,
                    MIN_WCAG_CONTRAST_X100,
                ),
                (
                    "syntax.comment",
                    tokens.syntax.comment,
                    MIN_MUTED_CONTRAST_X100,
                ),
                (
                    "syntax.operator",
                    tokens.syntax.operator,
                    MIN_WCAG_CONTRAST_X100,
                ),
            ];
            for (name, color, min_req) in pairs {
                if let TermColor::Rgb(fg) = color {
                    push_check(&mut checks, name.to_string(), surf_name, fg, bg, min_req);
                }
            }
        }
        push_mode_and_wash_checks(&mut checks, tokens);
    }

    for (idx, &slot_rgb) in a16.slots.iter().enumerate().skip(1) {
        let min_req = if idx == 8 {
            MIN_MUTED_CONTRAST_X100
        } else {
            MIN_WCAG_CONTRAST_X100
        };
        push_check(
            &mut checks,
            format!("ansi16[{idx}]"),
            "ansi_bg",
            slot_rgb,
            a16.background,
            min_req,
        );
    }

    let all_rows_ok = checks.iter().all(|c| c.passed);
    ContrastAuditReport {
        palette: tokens.id.canonical_name(),
        type_distinct_from_focus: type_distinct,
        ansi16_passed: ansi16_ok,
        all_passed: type_distinct && ansi16_ok && all_rows_ok,
        checks,
    }
}

fn push_mode_and_wash_checks(checks: &mut Vec<ContrastCheckRow>, tokens: &SemanticTokens) {
    let extra: [(&str, &'static str, TermColor, TermColor); 9] = [
        (
            "focus",
            "raised",
            tokens.accents.focus,
            tokens.planes.raised,
        ),
        (
            "modes.on_focus",
            "focus",
            tokens.modes.on_focus,
            tokens.accents.focus,
        ),
        (
            "modes.on_focus",
            "mode_ins",
            tokens.modes.on_focus,
            tokens.modes.insert,
        ),
        (
            "modes.on_focus",
            "mode_vis",
            tokens.modes.on_focus,
            tokens.modes.visual,
        ),
        (
            "modes.on_focus",
            "mode_pnd",
            tokens.modes.on_focus,
            tokens.modes.pending,
        ),
        (
            "modes.on_danger",
            "danger",
            tokens.modes.on_danger,
            tokens.accents.danger,
        ),
        ("ink", "select", tokens.inks.ink, tokens.planes.selection),
        ("ink", "pair", tokens.inks.ink, tokens.planes.pair),
        ("ink", "flash", tokens.inks.ink, tokens.planes.flash),
    ];
    for (role, surf, fg, bg) in extra {
        if let (TermColor::Rgb(fg_rgb), TermColor::Rgb(bg_rgb)) = (fg, bg) {
            push_check(
                checks,
                role.to_string(),
                surf,
                fg_rgb,
                bg_rgb,
                MIN_WCAG_CONTRAST_X100,
            );
        }
    }
}

/// Resolve an RGB color from `TermColor`, falling back to `fallback` for non-RGB palettes.
#[must_use]
pub(crate) const fn resolve_rgb(color: TermColor, fallback: Rgb) -> Rgb {
    match color {
        TermColor::Rgb(rgb) => rgb,
        _ => fallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::PaletteId;

    #[test]
    fn sentinel_update_is_idempotent_and_preserves_user_lines() {
        let existing = "# user header\nset -g mouse on\n";
        let once = apply_sentinel_block(Some(existing), "set -g status-bg '#201e1c'\n");
        assert!(once.contains("# user header"));
        assert!(once.contains("set -g mouse on"));
        assert!(once.contains(SENTINEL_BEGIN));
        assert!(once.contains(SENTINEL_END));

        let twice = apply_sentinel_block(Some(&once), "set -g status-bg '#201e1c'\n");
        assert_eq!(once, twice);

        let updated = apply_sentinel_block(Some(&twice), "set -g status-bg '#11181f'\n");
        assert!(updated.contains("# user header"));
        assert!(updated.contains("#11181f"));
        assert!(!updated.contains("#201e1c"));
    }

    #[test]
    fn all_compiled_palettes_pass_contrast_audit_and_build_bridges() {
        for id in PaletteId::ALL {
            let tokens = SemanticTokens::for_palette(id);
            let report = audit_palette_contrast(&tokens);
            assert!(report.all_passed, "palette {id:?} failed audit: {report:?}");

            let files = build_all_bridge_files(&tokens, "/tmp/collet-theme");
            assert!(files.len() >= 10);
            let env_out = env_vars::render_env_exports(&tokens, "/tmp/collet-theme");
            assert!(env_out.contains("COLLET_THEME="));
            assert!(env_out.contains("LS_COLORS="));
            assert!(!env_out.contains("ow=34;42"));
            assert!(env_out.contains("ow=34;4"));
            assert!(env_out.contains("JQ_COLORS="));
            assert!(env_out.contains("38;2;"));
            assert!(env_out.contains("BAT_THEME='ansi'"));
            assert!(env_out.contains("PAGER='seam -F'"));
            assert!(env_out.contains("MANPAGER='seam --man'"));
            assert!(env_out.contains("BAT_PAGER='seam -F'"));
            assert!(env_out.contains("SYSTEMD_PAGER='seam -F'"));
            assert!(env_out.contains("GH_PAGER='seam -F'"));

            let osc = terminal::osc_palette_sequences(&tokens);
            assert!(osc.contains("\x1b]4;0;rgb:"));
            assert!(osc.contains("\x1b]4;15;rgb:"));
            assert!(osc.contains("\x1b]10;#"));
            assert!(osc.contains("\x1b]11;#"));
            assert!(osc.contains("\x1b]12;#"));
        }
    }
}
