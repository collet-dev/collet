//! Pure deterministic CLI configuration bridges for borrowed workstation tools:
//! `ripgreprc`, `eza/theme.yml`, `yazi-theme.toml`, `tmux-theme.conf`, `gitconfig-colors`,
//! `glamour.json`, and `fastfetch.jsonc` (RFC-0005 §3).

use crate::bridges::resolve_rgb;
use crate::contrast::format_hex;
use crate::tokens::{Rgb, SemanticTokens};

fn rgb_csv(rgb: Rgb) -> String {
    format!("{},{},{}", rgb.r, rgb.g, rgb.b)
}

/// Emit `ripgreprc` styling paths, line numbers, and match highlights.
#[must_use]
pub fn ripgreprc(tokens: &SemanticTokens) -> String {
    let a16 = tokens.ansi16_palette();
    let path = rgb_csv(resolve_rgb(tokens.accents.info, a16.slot(4)));
    let line = rgb_csv(resolve_rgb(tokens.inks.muted, a16.slot(8)));
    let focus = rgb_csv(resolve_rgb(tokens.accents.focus, a16.cursor));
    format!(
        "# Collet Carbon Canon ripgrep config ({})\n\
         --smart-case\n\
         --colors=path:fg:{path}\n\
         --colors=path:style:bold\n\
         --colors=line:fg:{line}\n\
         --colors=column:fg:{line}\n\
         --colors=match:fg:{focus}\n\
         --colors=match:style:bold\n",
        tokens.id.canonical_name()
    )
}

/// Emit `eza/theme.yml` matching Carbon Canon inks and accents.
#[must_use]
pub fn eza_theme_yml(tokens: &SemanticTokens) -> String {
    let a16 = tokens.ansi16_palette();
    let ink = format_hex(resolve_rgb(tokens.inks.ink, a16.foreground));
    let muted = format_hex(resolve_rgb(tokens.inks.muted, a16.slot(8)));
    let ok = format_hex(resolve_rgb(tokens.accents.ok, a16.slot(2)));
    let info = format_hex(resolve_rgb(tokens.accents.info, a16.slot(4)));
    let warn = format_hex(resolve_rgb(tokens.accents.warn, a16.slot(3)));
    let danger = format_hex(resolve_rgb(tokens.accents.danger, a16.slot(1)));
    let focus = format_hex(resolve_rgb(tokens.accents.focus, a16.cursor));
    let typ = format_hex(resolve_rgb(tokens.syntax.type_name, a16.slot(5)));

    format!(
        "# Collet Carbon Canon eza theme ({})\n\
         colourful: true\n\
         filekinds:\n\
         \x20 normal: {{foreground: \"{ink}\"}}\n\
         \x20 directory: {{foreground: \"{info}\", is_bold: true}}\n\
         \x20 symlink: {{foreground: \"{typ}\"}}\n\
         \x20 executable: {{foreground: \"{ok}\", is_bold: true}}\n\
         perms:\n\
         \x20 user_read: {{foreground: \"{ok}\"}}\n\
         \x20 user_write: {{foreground: \"{warn}\"}}\n\
         \x20 user_execute_file: {{foreground: \"{focus}\"}}\n\
         git:\n\
         \x20 new: {{foreground: \"{ok}\"}}\n\
         \x20 modified: {{foreground: \"{warn}\"}}\n\
         \x20 deleted: {{foreground: \"{danger}\"}}\n\
         \x20 renamed: {{foreground: \"{info}\"}}\n\
         \x20 ignored: {{foreground: \"{muted}\"}}\n\
         date: {{foreground: \"{muted}\"}}\n\
         size:\n\
         \x20 number_byte: {{foreground: \"{ink}\"}}\n\
         \x20 unit_byte: {{foreground: \"{muted}\"}}\n",
        tokens.id.canonical_name()
    )
}

/// Emit `yazi-theme.toml` matching Carbon Canon planes and singular focus accent.
#[must_use]
pub fn yazi_theme_toml(tokens: &SemanticTokens) -> String {
    let a16 = tokens.ansi16_palette();
    let ground = format_hex(resolve_rgb(tokens.planes.ground, a16.background));
    let surface = format_hex(resolve_rgb(tokens.planes.surface, a16.slot(0)));
    let sel = format_hex(resolve_rgb(tokens.planes.selection, a16.selection_bg));
    let ink = format_hex(resolve_rgb(tokens.inks.ink, a16.foreground));
    let muted = format_hex(resolve_rgb(tokens.inks.muted, a16.slot(8)));
    let border = format_hex(resolve_rgb(tokens.inks.border, a16.slot(8)));
    let focus = format_hex(resolve_rgb(tokens.accents.focus, a16.cursor));
    let info = format_hex(resolve_rgb(tokens.accents.info, a16.slot(4)));

    format!(
        "# Collet Carbon Canon Yazi theme ({})\n\
         [mgr]\n\
         cwd = {{ fg = \"{info}\", bold = true }}\n\
         hovered = {{ fg = \"{ink}\", bg = \"{sel}\", bold = true }}\n\
         border_symbol = \"│\"\n\
         border_style = {{ fg = \"{border}\" }}\n\n\
         [status]\n\
         overall = {{ fg = \"{ink}\", bg = \"{surface}\" }}\n\
         sep_left = {{ open = \"\", close = \"\" }}\n\
         sep_right = {{ open = \"\", close = \"\" }}\n\n\
         [mode]\n\
         normal_main = {{ fg = \"{ground}\", bg = \"{focus}\", bold = true }}\n\
         normal_alt = {{ fg = \"{muted}\", bg = \"{surface}\" }}\n",
        tokens.id.canonical_name()
    )
}

/// Emit `tmux-theme.conf` with hairline borders and calm surface status bar.
#[must_use]
pub fn tmux_theme_conf(tokens: &SemanticTokens) -> String {
    let a16 = tokens.ansi16_palette();
    let ground = format_hex(resolve_rgb(tokens.planes.ground, a16.background));
    let surface = format_hex(resolve_rgb(tokens.planes.surface, a16.slot(0)));
    let ink = format_hex(resolve_rgb(tokens.inks.ink, a16.foreground));
    let muted = format_hex(resolve_rgb(tokens.inks.muted, a16.slot(8)));
    let border = format_hex(resolve_rgb(tokens.inks.border, a16.slot(8)));
    let focus = format_hex(resolve_rgb(tokens.accents.focus, a16.cursor));

    format!(
        "# Collet Carbon Canon tmux theme ({})\n\
         set -g status-style \"bg={surface},fg={ink}\"\n\
         set -g pane-border-style \"fg={border}\"\n\
         set -g pane-active-border-style \"fg={focus}\"\n\
         set -g message-style \"bg={surface},fg={focus},bold\"\n\
         set -g window-status-style \"fg={muted},bg={surface}\"\n\
         set -g window-status-current-style \"fg={ground},bg={focus},bold\"\n",
        tokens.id.canonical_name()
    )
}

/// Emit `gitconfig-colors` (`[color]` section for `git` CLI and `seam` pager handoff).
#[must_use]
pub fn gitconfig_colors(tokens: &SemanticTokens) -> String {
    let a16 = tokens.ansi16_palette();
    let ok = format_hex(resolve_rgb(tokens.accents.ok, a16.slot(2)));
    let danger = format_hex(resolve_rgb(tokens.accents.danger, a16.slot(1)));
    let info = format_hex(resolve_rgb(tokens.accents.info, a16.slot(4)));
    let warn = format_hex(resolve_rgb(tokens.accents.warn, a16.slot(3)));
    let focus = format_hex(resolve_rgb(tokens.accents.focus, a16.cursor));
    let muted = format_hex(resolve_rgb(tokens.inks.muted, a16.slot(8)));

    format!(
        "# Collet Carbon Canon git colors ({})\n\
         [color \"diff\"]\n\
         \tmeta = \"{muted}\"\n\
         \tfrag = \"{info} bold\"\n\
         \told = \"{danger}\"\n\
         \tnew = \"{ok}\"\n\
         [color \"status\"]\n\
         \tadded = \"{ok}\"\n\
         \tchanged = \"{warn}\"\n\
         \tuntracked = \"{focus}\"\n\
         [color \"branch\"]\n\
         \tcurrent = \"{focus} bold\"\n\
         \tlocal = \"{info}\"\n\
         \tremote = \"{ok}\"\n",
        tokens.id.canonical_name()
    )
}

/// Emit `glamour.json` markdown stylesheet for `gh` / `glow`.
#[must_use]
pub fn glamour_json(tokens: &SemanticTokens) -> String {
    let a16 = tokens.ansi16_palette();
    let ink = format_hex(resolve_rgb(tokens.inks.ink, a16.foreground));
    let muted = format_hex(resolve_rgb(tokens.inks.muted, a16.slot(8)));
    let focus = format_hex(resolve_rgb(tokens.accents.focus, a16.cursor));
    let info = format_hex(resolve_rgb(tokens.accents.info, a16.slot(4)));
    let ok = format_hex(resolve_rgb(tokens.accents.ok, a16.slot(2)));
    let typ = format_hex(resolve_rgb(tokens.syntax.type_name, a16.slot(5)));

    format!(
        "{{\n\
         \x20 \"document\": {{ \"color\": \"{ink}\", \"margin\": 2 }},\n\
         \x20 \"heading\": {{ \"color\": \"{focus}\", \"bold\": true }},\n\
         \x20 \"h1\": {{ \"color\": \"{focus}\", \"bold\": true }},\n\
         \x20 \"h2\": {{ \"color\": \"{info}\", \"bold\": true }},\n\
         \x20 \"h3\": {{ \"color\": \"{typ}\", \"bold\": true }},\n\
         \x20 \"code\": {{ \"color\": \"{ok}\" }},\n\
         \x20 \"link\": {{ \"color\": \"{info}\", \"underline\": true }},\n\
         \x20 \"block_quote\": {{ \"color\": \"{muted}\", \"indent\": 2 }}\n\
         }}\n"
    )
}

/// Emit `fastfetch.jsonc` display color configuration.
#[must_use]
pub fn fastfetch_jsonc(tokens: &SemanticTokens) -> String {
    let a16 = tokens.ansi16_palette();
    let focus = format_hex(resolve_rgb(tokens.accents.focus, a16.cursor));
    let info = format_hex(resolve_rgb(tokens.accents.info, a16.slot(4)));
    let muted = format_hex(resolve_rgb(tokens.inks.muted, a16.slot(8)));
    format!(
        "// Collet Carbon Canon fastfetch config ({})\n\
         {{\n\
         \x20 \"display\": {{\n\
         \x20   \"separator\": \" │ \",\n\
         \x20   \"color\": {{\n\
         \x20     \"keys\": \"{focus}\",\n\
         \x20     \"title\": \"{info}\",\n\
         \x20     \"separator\": \"{muted}\"\n\
         \x20   }}\n\
         \x20 }}\n\
         }}\n",
        tokens.id.canonical_name()
    )
}
