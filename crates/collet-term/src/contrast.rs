//! Pure integer WCAG 2.1 luminance, contrast checking, and ANSI-16 palette contracts
//! (RFC-0005 Law 3, matching `lean/Collet/Term.lean`).
//!
//! Zero floating-point arithmetic (`effects = []`, `#![forbid(unsafe_code)]`).

use crate::tokens::{Rgb, SemanticTokens, TermColor};

/// Minimum WCAG 2.1 AA contrast ratio for normal text (`4.50:1`, scaled `x100`).
pub const MIN_WCAG_CONTRAST_X100: u32 = 450;

/// Minimum WCAG 2.1 contrast ratio for muted/secondary metadata and ANSI slot 8 (`3.00:1`, scaled `x100`).
pub const MIN_MUTED_CONTRAST_X100: u32 = 300;

/// Complete 16-color ANSI palette + terminal defaults for terminal/CLI theme bridges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ansi16Palette {
    pub background: Rgb,
    pub foreground: Rgb,
    pub cursor: Rgb,
    pub selection_bg: Rgb,
    pub slots: [Rgb; 16],
}

impl Ansi16Palette {
    /// Return ANSI-16 color slot `idx` (`0..=15`) without slice indexing.
    #[must_use]
    pub const fn slot(&self, idx: usize) -> Rgb {
        let [
            s0,
            s1,
            s2,
            s3,
            s4,
            s5,
            s6,
            s7,
            s8,
            s9,
            s10,
            s11,
            s12,
            s13,
            s14,
            s15,
        ] = self.slots;
        match idx {
            0 => s0,
            1 => s1,
            2 => s2,
            3 => s3,
            4 => s4,
            5 => s5,
            6 => s6,
            7 => s7,
            8 => s8,
            9 => s9,
            10 => s10,
            11 => s11,
            12 => s12,
            13 => s13,
            14 => s14,
            _ => s15,
        }
    }
}

/// Convert an 8-bit sRGB channel `0..=255` to linearized luminance in millionths (`0..=1_000_000`).
///
/// Mirrors `Collet.Term.srgbChannelLinearMillionths` in `lean/Collet/Term.lean`.
#[must_use]
pub const fn srgb_channel_linear_millionths(c: u8) -> u32 {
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

/// Compute WCAG 2.1 relative luminance scaled to `[0..=1_000_000]`.
#[must_use]
pub const fn relative_luminance_millionths(rgb: Rgb) -> u32 {
    let r = srgb_channel_linear_millionths(rgb.r) as u64;
    let g = srgb_channel_linear_millionths(rgb.g) as u64;
    let b = srgb_channel_linear_millionths(rgb.b) as u64;
    ((2126 * r + 7152 * g + 722 * b) / 10_000) as u32
}

/// Compute symmetric WCAG 2.1 contrast ratio scaled by `100` (e.g., `450` == `4.50:1`).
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

/// Verify the RFC-0005 ANSI-16 contrast contract over `bg`:
/// - Slot `8` (bright black / comment) meets `>= 3.00:1` (`300`).
/// - All foreground slots `1..=7` and `9..=15` meet `>= 4.50:1` (`450`).
///
/// Mirrors `Collet.Term.ansi16PaletteContrastOk` in `lean/Collet/Term.lean`.
#[must_use]
pub const fn ansi16_palette_contrast_ok(bg: Rgb, slots: &[Rgb; 16]) -> bool {
    let [
        _,
        s1,
        s2,
        s3,
        s4,
        s5,
        s6,
        s7,
        s8,
        s9,
        s10,
        s11,
        s12,
        s13,
        s14,
        s15,
    ] = *slots;
    wcag_contrast_x100(bg, s1) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(bg, s2) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(bg, s3) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(bg, s4) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(bg, s5) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(bg, s6) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(bg, s7) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(bg, s8) >= MIN_MUTED_CONTRAST_X100
        && wcag_contrast_x100(bg, s9) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(bg, s10) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(bg, s11) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(bg, s12) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(bg, s13) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(bg, s14) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(bg, s15) >= MIN_WCAG_CONTRAST_X100
}

/// Audit a compiled RGB palette against RFC-0006 Law VII (`Collet.Draw.wadaPaletteAudit`):
/// - `syntax.type_name != accents.focus`
/// - All primary/accent/syntax inks meet `>= 4.50:1` (`450`) over `ground`, `surface`, `cursorline`
/// - `inks.muted` and `syntax.comment` meet `>= 3.00:1` (`300`) over `ground`, `surface`, `cursorline`
/// - `accents.focus` meets `>= 4.50:1` over `planes.raised`
/// - `modes.on_focus` meets `>= 4.50:1` over `focus`, `modes.insert`, `modes.visual`, `modes.pending`
/// - `modes.on_danger` meets `>= 4.50:1` over `accents.danger`
/// - `inks.ink` meets `>= 4.50:1` over `selection`, `pair`, `flash`
#[must_use]
pub const fn wada_palette_audit(tokens: &SemanticTokens) -> bool {
    let (
        TermColor::Rgb(ground),
        TermColor::Rgb(surface),
        TermColor::Rgb(cursorline),
        TermColor::Rgb(raised),
        TermColor::Rgb(selection),
        TermColor::Rgb(pair),
        TermColor::Rgb(flash),
    ) = (
        tokens.planes.ground,
        tokens.planes.surface,
        tokens.planes.cursorline,
        tokens.planes.raised,
        tokens.planes.selection,
        tokens.planes.pair,
        tokens.planes.flash,
    )
    else {
        return false;
    };
    let (
        TermColor::Rgb(ink),
        TermColor::Rgb(secondary),
        TermColor::Rgb(muted),
        TermColor::Rgb(focus),
        TermColor::Rgb(ok),
        TermColor::Rgb(info),
        TermColor::Rgb(warn),
        TermColor::Rgb(danger),
    ) = (
        tokens.inks.ink,
        tokens.inks.secondary,
        tokens.inks.muted,
        tokens.accents.focus,
        tokens.accents.ok,
        tokens.accents.info,
        tokens.accents.warn,
        tokens.accents.danger,
    )
    else {
        return false;
    };
    let (
        TermColor::Rgb(on_focus),
        TermColor::Rgb(on_danger),
        TermColor::Rgb(m_ins),
        TermColor::Rgb(m_vis),
        TermColor::Rgb(m_pend),
    ) = (
        tokens.modes.on_focus,
        tokens.modes.on_danger,
        tokens.modes.insert,
        tokens.modes.visual,
        tokens.modes.pending,
    )
    else {
        return false;
    };
    let (
        TermColor::Rgb(syn_kw),
        TermColor::Rgb(syn_str),
        TermColor::Rgb(syn_ty),
        TermColor::Rgb(syn_fn),
        TermColor::Rgb(syn_const),
        TermColor::Rgb(syn_cmt),
        TermColor::Rgb(syn_op),
    ) = (
        tokens.syntax.keyword,
        tokens.syntax.string,
        tokens.syntax.type_name,
        tokens.syntax.function,
        tokens.syntax.constant,
        tokens.syntax.comment,
        tokens.syntax.operator,
    )
    else {
        return false;
    };
    if syn_ty.r == focus.r && syn_ty.g == focus.g && syn_ty.b == focus.b {
        return false;
    }
    let primary_fgs = [
        ink, secondary, focus, ok, info, warn, danger, syn_kw, syn_str, syn_ty, syn_fn, syn_const,
        syn_op,
    ];
    let mut bi = 0;
    while bi < 3 {
        let bg = match bi {
            0 => ground,
            1 => surface,
            _ => cursorline,
        };
        if !all_rgb_contrast_ok(bg, &primary_fgs, MIN_WCAG_CONTRAST_X100) {
            return false;
        }
        if wcag_contrast_x100(bg, muted) < MIN_MUTED_CONTRAST_X100
            || wcag_contrast_x100(bg, syn_cmt) < MIN_MUTED_CONTRAST_X100
        {
            return false;
        }
        bi += 1;
    }
    wcag_contrast_x100(raised, focus) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(focus, on_focus) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(m_ins, on_focus) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(m_vis, on_focus) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(m_pend, on_focus) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(danger, on_danger) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(selection, ink) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(pair, ink) >= MIN_WCAG_CONTRAST_X100
        && wcag_contrast_x100(flash, ink) >= MIN_WCAG_CONTRAST_X100
}

const fn all_rgb_contrast_ok(bg: Rgb, fgs: &[Rgb; 13], min_x100: u32) -> bool {
    let [f0, f1, f2, f3, f4, f5, f6, f7, f8, f9, f10, f11, f12] = *fgs;
    wcag_contrast_x100(bg, f0) >= min_x100
        && wcag_contrast_x100(bg, f1) >= min_x100
        && wcag_contrast_x100(bg, f2) >= min_x100
        && wcag_contrast_x100(bg, f3) >= min_x100
        && wcag_contrast_x100(bg, f4) >= min_x100
        && wcag_contrast_x100(bg, f5) >= min_x100
        && wcag_contrast_x100(bg, f6) >= min_x100
        && wcag_contrast_x100(bg, f7) >= min_x100
        && wcag_contrast_x100(bg, f8) >= min_x100
        && wcag_contrast_x100(bg, f9) >= min_x100
        && wcag_contrast_x100(bg, f10) >= min_x100
        && wcag_contrast_x100(bg, f11) >= min_x100
        && wcag_contrast_x100(bg, f12) >= min_x100
}

/// Format an [`Rgb`] triple as lowercase `#rrggbb`.
#[must_use]
pub fn format_hex(rgb: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb.r, rgb.g, rgb.b)
}

/// Format an [`Rgb`] triple as uppercase `#RRGGBB`.
#[must_use]
pub fn format_hex_upper(rgb: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb.r, rgb.g, rgb.b)
}

/// Format an [`Rgb`] triple as `R;G;B` for 24-bit SGR sequences.
#[must_use]
pub fn format_sgr_rgb(rgb: Rgb) -> String {
    format!("{};{};{}", rgb.r, rgb.g, rgb.b)
}
