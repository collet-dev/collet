//! Pure integer WCAG 2.1 contrast clamping (`>= 4.5:1`) for the 7-role syntax
//! hierarchy over diff background washes (RFC-0003 §2.5, RFC-0005 Law 2).

use collet_term::{ColorTier, SemanticTokens, SgrStyle, TermColor};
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

/// Resolve an [`SgrStyle`] for `role` over background `bg`, clamping any RGB foreground
/// below WCAG `4.5:1` contrast (e.g. over diff washes) to primary high-contrast `ink`.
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
    let mut fg = raw_role_color(role, tokens);
    let eff_bg = match bg {
        TermColor::Default => tokens.planes.ground,
        other => other,
    };
    if let (TermColor::Rgb(fg_rgb), TermColor::Rgb(bg_rgb)) = (fg, eff_bg)
        && wcag_contrast_x100(fg_rgb, bg_rgb) < MIN_WCAG_CONTRAST_X100
    {
        fg = tokens.inks.ink;
        if let TermColor::Rgb(ink_rgb) = fg
            && wcag_contrast_x100(ink_rgb, bg_rgb) < MIN_WCAG_CONTRAST_X100
        {
            let bg_lum = relative_luminance_millionths(bg_rgb);
            fg = if bg_lum > 500_000 {
                TermColor::rgb(0x11, 0x11, 0x11)
            } else {
                TermColor::rgb(0xFF, 0xFF, 0xFF)
            };
        }
    }
    SgrStyle {
        fg,
        bg,
        italic,
        ..SgrStyle::PLAIN
    }
}
