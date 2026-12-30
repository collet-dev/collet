//! Pure integer WCAG 2.1 contrast clamping (`>= 4.5:1`) for the 7-role syntax
//! hierarchy over diff background washes (RFC-0003 §2.5, Issue #9).

use collet_term::{ColorTier, Rgb, SemanticTokens, SgrStyle, TermColor};

use crate::syntax::SyntaxRole;

/// Minimum WCAG 2.1 contrast ratio (`4.50:1`, represented as `450` in `x100` integer units).
pub const MIN_WCAG_CONTRAST_X100: u32 = 450;

const fn srgb_channel_linear_millionths(c: u8) -> u32 {
    let v = c as u64;
    if v <= 10 {
        return ((v * 1_000_000) / 3295) as u32;
    }
    let x = ((v * 10_000 + 140_250) * 1000) / 269_025;
    let x2 = (x * x) / 10_000;
    let target = x2 * 100_000_000_000;
    let mut r: u64 = 500;
    let mut step = 0;
    while step < 16 {
        let r4 = r * r * r * r;
        let Some(q) = target.checked_div(r4) else {
            break;
        };
        let next = (4 * r + q) / 5;
        if next == r {
            break;
        }
        r = next;
        step += 1;
    }
    ((x2 * r) / 10) as u32
}

/// Compute WCAG 2.1 relative luminance scaled to `[0..1_000_000]`.
#[must_use]
pub const fn relative_luminance_millionths(rgb: Rgb) -> u32 {
    let r = srgb_channel_linear_millionths(rgb.r) as u64;
    let g = srgb_channel_linear_millionths(rgb.g) as u64;
    let b = srgb_channel_linear_millionths(rgb.b) as u64;
    ((2126 * r + 7152 * g + 722 * b) / 10_000) as u32
}

/// Compute WCAG 2.1 contrast ratio scaled by `100` (e.g., `450` == `4.50:1`).
#[must_use]
pub const fn wcag_contrast_x100(a: Rgb, b: Rgb) -> u32 {
    let la = relative_luminance_millionths(a) as u64;
    let lb = relative_luminance_millionths(b) as u64;
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    let num = (hi + 50_000) * 100;
    let den = lo + 50_000;
    match num.checked_div(den) {
        Some(q) => q as u32,
        None => 2100,
    }
}

const fn raw_role_color(role: SyntaxRole, tokens: &SemanticTokens) -> TermColor {
    match role {
        SyntaxRole::Plain => tokens.inks.ink,
        SyntaxRole::Comment => tokens.inks.muted,
        SyntaxRole::String => tokens.accents.ok,
        SyntaxRole::Keyword => tokens.accents.info,
        SyntaxRole::Type => tokens.accents.focus,
        SyntaxRole::FunctionOrMacro => tokens.inks.secondary,
        SyntaxRole::ConstantOrNumber => tokens.accents.warn,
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
