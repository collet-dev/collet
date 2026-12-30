//! Pure integer WCAG 2.1 contrast clamping (`>= 4.5:1` primary, `>= 3.0:1` muted) for syntax
//! roles and UI accents over diff/selection/surface background washes (RFC-0003 §2.5, RFC-0006 §2).

use collet_term::{ColorTier, MIN_MUTED_CONTRAST_X100, SemanticTokens, SgrStyle, TermColor};
pub use collet_term::{MIN_WCAG_CONTRAST_X100, relative_luminance_millionths, wcag_contrast_x100};

use crate::syntax::SyntaxRole;

const fn raw_role_color(role: SyntaxRole, tokens: &SemanticTokens) -> TermColor {
    match role {
        SyntaxRole::Plain => tokens.inks.ink,
        SyntaxRole::Comment => tokens.syntax.comment,
        SyntaxRole::String => tokens.syntax.string,
        SyntaxRole::Keyword => tokens.syntax.keyword,
        SyntaxRole::Type => tokens.syntax.type_name,
        SyntaxRole::FunctionOrMacro => tokens.syntax.function,
        SyntaxRole::ConstantOrNumber => tokens.syntax.constant,
    }
}

/// Clamp any semantic foreground `fg` over `bg` so that RGB contrast meets `min_contrast`,
/// falling back strictly to mapped semantic tokens (`ink` -> `on_focus`) to keep `.plate`
/// serialization 100% token-clean across all 7 palettes.
#[must_use]
pub fn clamp_fg_for_bg(
    fg: TermColor,
    bg: TermColor,
    tokens: &SemanticTokens,
    min_contrast: u32,
) -> TermColor {
    let eff_bg = match bg {
        TermColor::Default => tokens.planes.ground,
        other => other,
    };
    let (TermColor::Rgb(fg_rgb), TermColor::Rgb(bg_rgb)) = (fg, eff_bg) else {
        return fg;
    };
    if wcag_contrast_x100(fg_rgb, bg_rgb) >= min_contrast {
        return fg;
    }
    if let TermColor::Rgb(sec_rgb) = tokens.inks.secondary
        && min_contrast <= MIN_MUTED_CONTRAST_X100
        && wcag_contrast_x100(sec_rgb, bg_rgb) >= MIN_WCAG_CONTRAST_X100
    {
        return tokens.inks.secondary;
    }
    if let TermColor::Rgb(ink_rgb) = tokens.inks.ink
        && wcag_contrast_x100(ink_rgb, bg_rgb) >= MIN_WCAG_CONTRAST_X100
    {
        return tokens.inks.ink;
    }
    if let TermColor::Rgb(on_rgb) = tokens.modes.on_focus
        && wcag_contrast_x100(on_rgb, bg_rgb) >= MIN_WCAG_CONTRAST_X100
    {
        return tokens.modes.on_focus;
    }
    tokens.inks.ink
}

/// Resolve an [`SgrStyle`] for `role` over background `bg`, clamping any RGB foreground
/// below WCAG `4.5:1` contrast (or `3.0:1` for comments) to a high-contrast semantic token.
#[must_use]
pub fn role_style(
    role: SyntaxRole,
    tokens: &SemanticTokens,
    bg: TermColor,
    tier: ColorTier,
) -> SgrStyle {
    let italic = role == SyntaxRole::Comment;
    if tier == ColorTier::NoColor {
        return SgrStyle {
            italic,
            ..SgrStyle::PLAIN
        };
    }
    let raw = raw_role_color(role, tokens);
    let fg = clamp_fg_for_bg(raw, bg, tokens, MIN_WCAG_CONTRAST_X100);
    SgrStyle {
        fg,
        bg,
        italic,
        ..SgrStyle::PLAIN
    }
}
