//! Pure deterministic shell environment variable bridge (`stride theme env`, RFC-0005 §3).
//!
//! Emits POSIX/Bash `export` statements for `COLLET_THEME`, `LS_COLORS` (stripping hostile
//! WSL2 `ow`/`tw` green background fills), `EZA_COLORS`, 24-bit `JQ_COLORS`, `BAT_THEME`,
//! `RIPGREP_CONFIG_PATH`, `GH_PAGER`, and `GLAMOUR_STYLE`.

use core::fmt::Write as _;

use crate::bridges::resolve_rgb;
use crate::contrast::format_sgr_rgb;
use crate::tokens::SemanticTokens;

fn shell_single_quote(val: &str) -> String {
    let mut out = String::with_capacity(val.len() + 2);
    out.push('\'');
    for ch in val.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Build `LS_COLORS` with Carbon Canon truecolor semantics and zero WSL2 `ow`/`tw`
/// green background fills (`ow=34;4:tw=34;4`).
#[must_use]
pub fn ls_colors(tokens: &SemanticTokens) -> String {
    let a16 = tokens.ansi16_palette();
    let dir_rgb = format_sgr_rgb(resolve_rgb(tokens.accents.info, a16.slot(4)));
    let exec_rgb = format_sgr_rgb(resolve_rgb(tokens.accents.ok, a16.slot(2)));
    let link_rgb = format_sgr_rgb(resolve_rgb(tokens.syntax.type_name, a16.slot(5)));
    let warn_rgb = format_sgr_rgb(resolve_rgb(tokens.accents.warn, a16.slot(3)));
    let err_rgb = format_sgr_rgb(resolve_rgb(tokens.accents.danger, a16.slot(1)));
    let muted_rgb = format_sgr_rgb(resolve_rgb(tokens.inks.muted, a16.slot(8)));
    let focus_rgb = format_sgr_rgb(resolve_rgb(tokens.accents.focus, a16.cursor));

    format!(
        "rs=0:\
         di=1;38;2;{dir_rgb}:\
         ln=38;2;{link_rgb}:\
         ex=1;38;2;{exec_rgb}:\
         pi=38;2;{warn_rgb}:\
         so=38;2;{link_rgb}:\
         bd=1;38;2;{warn_rgb}:\
         cd=1;38;2;{warn_rgb}:\
         or=1;38;2;{err_rgb}:\
         mi=1;38;2;{err_rgb}:\
         su=1;38;2;{focus_rgb}:\
         sg=1;38;2;{focus_rgb}:\
         st=38;2;{dir_rgb}:\
         ow=34;4:\
         tw=34;4:\
         *.tar=38;2;{warn_rgb}:\
         *.gz=38;2;{warn_rgb}:\
         *.zst=38;2;{warn_rgb}:\
         *.zip=38;2;{warn_rgb}:\
         *.lock=38;2;{muted_rgb}:\
         *.log=38;2;{muted_rgb}"
    )
}

/// Build `EZA_COLORS` mapping file metadata, permissions, and git indicators to Carbon Canon.
#[must_use]
pub fn eza_colors(tokens: &SemanticTokens) -> String {
    let a16 = tokens.ansi16_palette();
    let ink = format_sgr_rgb(resolve_rgb(tokens.inks.ink, a16.foreground));
    let muted = format_sgr_rgb(resolve_rgb(tokens.inks.muted, a16.slot(8)));
    let ok = format_sgr_rgb(resolve_rgb(tokens.accents.ok, a16.slot(2)));
    let info = format_sgr_rgb(resolve_rgb(tokens.accents.info, a16.slot(4)));
    let warn = format_sgr_rgb(resolve_rgb(tokens.accents.warn, a16.slot(3)));
    let danger = format_sgr_rgb(resolve_rgb(tokens.accents.danger, a16.slot(1)));
    let focus = format_sgr_rgb(resolve_rgb(tokens.accents.focus, a16.cursor));

    format!(
        "uu=38;2;{muted}:\
         gu=38;2;{muted}:\
         ur=38;2;{ok}:\
         uw=38;2;{warn}:\
         ux=38;2;{focus}:\
         ue=38;2;{focus}:\
         gr=38;2;{muted}:\
         gw=38;2;{muted}:\
         gx=38;2;{muted}:\
         tr=38;2;{muted}:\
         tw=38;2;{muted}:\
         tx=38;2;{muted}:\
         sn=38;2;{ink}:\
         sb=38;2;{muted}:\
         da=38;2;{muted}:\
         ga=38;2;{ok}:\
         gm=38;2;{warn}:\
         gd=38;2;{danger}:\
         gv=38;2;{info}:\
         gt=38;2;{info}"
    )
}

/// Build 24-bit `JQ_COLORS` (`null:false:true:numbers:strings:arrays:objects:keys`).
#[must_use]
pub fn jq_colors(tokens: &SemanticTokens) -> String {
    let a16 = tokens.ansi16_palette();
    let muted = format_sgr_rgb(resolve_rgb(tokens.inks.muted, a16.slot(8)));
    let danger = format_sgr_rgb(resolve_rgb(tokens.accents.danger, a16.slot(1)));
    let ok = format_sgr_rgb(resolve_rgb(tokens.accents.ok, a16.slot(2)));
    let constant = format_sgr_rgb(resolve_rgb(tokens.syntax.constant, a16.slot(3)));
    let string = format_sgr_rgb(resolve_rgb(tokens.syntax.string, a16.slot(2)));
    let secondary = format_sgr_rgb(resolve_rgb(tokens.inks.secondary, a16.slot(7)));
    let key = format_sgr_rgb(resolve_rgb(tokens.syntax.keyword, a16.slot(4)));

    format!(
        "38;2;{muted}:\
         38;2;{danger}:\
         38;2;{ok}:\
         38;2;{constant}:\
         38;2;{string}:\
         1;38;2;{secondary}:\
         1;38;2;{secondary}:\
         1;38;2;{key}"
    )
}

/// Render shell `export` lines for `eval "$(stride theme env)"`.
#[must_use]
pub fn render_env_exports(tokens: &SemanticTokens, config_dir: &str) -> String {
    let theme_name = tokens.id.canonical_name();
    let base = config_dir.trim_end_matches('/');
    let rg_path = format!("{base}/ripgreprc");
    let glamour_path = format!("{base}/glamour.json");

    let vars: [(&str, String); 12] = [
        ("COLLET_THEME", theme_name.to_string()),
        ("LS_COLORS", ls_colors(tokens)),
        ("EZA_COLORS", eza_colors(tokens)),
        ("JQ_COLORS", jq_colors(tokens)),
        ("BAT_THEME", "ansi".to_string()),
        ("RIPGREP_CONFIG_PATH", rg_path),
        ("PAGER", "seam -F".to_string()),
        ("MANPAGER", "seam --man".to_string()),
        ("BAT_PAGER", "seam -F".to_string()),
        ("SYSTEMD_PAGER", "seam -F".to_string()),
        ("GH_PAGER", "seam -F".to_string()),
        ("GLAMOUR_STYLE", glamour_path),
    ];

    let mut out = String::with_capacity(1024);
    let _ = writeln!(out, "# Collet Carbon Canon environment ({theme_name})");
    for (key, val) in vars {
        let _ = writeln!(out, "export {key}={}", shell_single_quote(&val));
    }
    out
}
