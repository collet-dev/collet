//! Semantic design tokens, compiled palettes, and deterministic SGR styling (RFC-0001 §3.1).

use core::fmt::Write as _;

use crate::caps::ColorTier;

/// 24-bit sRGB color triple.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// Construct a constant RGB value.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// Terminal color value across capability tiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TermColor {
    /// Terminal default foreground or background.
    #[default]
    Default,
    /// Standard ANSI 16-color index (`0..=15`).
    Ansi16(u8),
    /// Xterm 256-color palette index (`0..=255`).
    Ansi256(u8),
    /// 24-bit truecolor RGB.
    Rgb(Rgb),
}

impl TermColor {
    /// Construct an RGB [`TermColor`].
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::Rgb(Rgb::new(r, g, b))
    }

    /// Deterministically downgrade this color to fit `tier`.
    #[must_use]
    pub const fn downgrade(self, tier: ColorTier) -> Self {
        match tier {
            ColorTier::NoColor => Self::Default,
            ColorTier::TrueColor => self,
            ColorTier::Ansi256 => match self {
                Self::Rgb(rgb) => Self::Ansi256(rgb_to_ansi256(rgb)),
                other => other,
            },
            ColorTier::Ansi16 => match self {
                Self::Rgb(rgb) => Self::Ansi16(rgb_to_ansi16(rgb)),
                Self::Ansi256(idx) => Self::Ansi16(ansi256_to_ansi16(idx)),
                other => other,
            },
        }
    }
}

/// Built-in compiled Collet/Alder/Strop semantic palettes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaletteId {
    ColletDark,
    ColletLight,
    AlderDark,
    AlderLight,
    StropCopper,
    AnsiInherited,
}

/// Background plane tokens (9 fields, within `max_struct_fields = 12`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaneTokens {
    pub ground: TermColor,
    pub surface: TermColor,
    pub raised: TermColor,
    pub selection: TermColor,
    pub diff_add_bg: TermColor,
    pub diff_del_bg: TermColor,
    pub diff_add_word_bg: TermColor,
    pub diff_del_word_bg: TermColor,
    pub hunk_bg: TermColor,
}

/// Foreground ink & hairline tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InkTokens {
    pub ink: TermColor,
    pub secondary: TermColor,
    pub muted: TermColor,
    pub faint: TermColor,
    pub border: TermColor,
}

/// Semantic accent and status role tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccentTokens {
    pub focus: TermColor,
    pub ok: TermColor,
    pub info: TermColor,
    pub warn: TermColor,
    pub danger: TermColor,
}

/// Complete semantic design token bundle shared across all Collet instruments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SemanticTokens {
    pub id: PaletteId,
    pub planes: PlaneTokens,
    pub inks: InkTokens,
    pub accents: AccentTokens,
}

impl SemanticTokens {
    /// Return the compiled token table for `id`.
    #[must_use]
    pub const fn for_palette(id: PaletteId) -> Self {
        match id {
            PaletteId::ColletDark => COLLET_DARK,
            PaletteId::ColletLight => COLLET_LIGHT,
            PaletteId::AlderDark => ALDER_DARK,
            PaletteId::AlderLight => ALDER_LIGHT,
            PaletteId::StropCopper => STROP_COPPER,
            PaletteId::AnsiInherited => ANSI_INHERITED,
        }
    }
}

/// Cell / prompt SGR style attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SgrStyle {
    pub fg: TermColor,
    pub bg: TermColor,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub reverse: bool,
}

impl SgrStyle {
    /// Plain unstyled default attributes.
    pub const PLAIN: Self = Self {
        fg: TermColor::Default,
        bg: TermColor::Default,
        bold: false,
        dim: false,
        italic: false,
        underline: false,
        reverse: false,
    };

    /// Construct a foreground-only style.
    #[must_use]
    pub const fn fg(color: TermColor) -> Self {
        Self {
            fg: color,
            ..Self::PLAIN
        }
    }

    /// Set bold attribute.
    #[must_use]
    pub const fn with_bold(mut self) -> Self {
        self.bold = true;
        self
    }

    /// Set background color.
    #[must_use]
    pub const fn with_bg(mut self, color: TermColor) -> Self {
        self.bg = color;
        self
    }

    /// Set reverse video attribute (also preserved in `NO_COLOR` structural fallback).
    #[must_use]
    pub const fn with_reverse(mut self) -> Self {
        self.reverse = true;
        self
    }

    /// Append an ANSI SGR sequence for this style to `out`, respecting `tier`.
    ///
    /// Under [`ColorTier::NoColor`], color codes are never emitted; only structural
    /// text emphasis (`bold`, `dim`, `underline`, `reverse`) is emitted when requested.
    pub fn write_sgr(self, tier: ColorTier, out: &mut String) {
        let fg = self.fg.downgrade(tier);
        let bg = self.bg.downgrade(tier);
        let has_attrs = self.bold || self.dim || self.italic || self.underline || self.reverse;
        let has_colors = !matches!(fg, TermColor::Default) || !matches!(bg, TermColor::Default);
        if !has_attrs && !has_colors {
            return;
        }
        out.push_str("\x1b[");
        let mut first = true;
        push_flag(self.bold, "1", &mut first, out);
        push_flag(self.dim, "2", &mut first, out);
        push_flag(self.italic, "3", &mut first, out);
        push_flag(self.underline, "4", &mut first, out);
        push_flag(self.reverse, "7", &mut first, out);
        push_color(fg, false, &mut first, out);
        push_color(bg, true, &mut first, out);
        out.push('m');
    }
}

fn push_sep(first: &mut bool, out: &mut String) {
    if *first {
        *first = false;
    } else {
        out.push(';');
    }
}

fn push_flag(enabled: bool, code: &str, first: &mut bool, out: &mut String) {
    if enabled {
        push_sep(first, out);
        out.push_str(code);
    }
}

fn push_color(color: TermColor, is_bg: bool, first: &mut bool, out: &mut String) {
    match color {
        TermColor::Default => {}
        TermColor::Ansi16(idx) => {
            push_sep(first, out);
            let slot = idx & 0x0F;
            let code = match (is_bg, slot >= 8) {
                (false, false) => 30 + slot,
                (false, true) => 90 + (slot - 8),
                (true, false) => 40 + slot,
                (true, true) => 100 + (slot - 8),
            };
            let _ = write!(out, "{code}");
        }
        TermColor::Ansi256(idx) => {
            push_sep(first, out);
            let prefix = if is_bg { 48 } else { 38 };
            let _ = write!(out, "{prefix};5;{idx}");
        }
        TermColor::Rgb(Rgb { r, g, b }) => {
            push_sep(first, out);
            let prefix = if is_bg { 48 } else { 38 };
            let _ = write!(out, "{prefix};2;{r};{g};{b}");
        }
    }
}

/// Deterministic integer nearest-color mapping from sRGB to xterm 256-color index.
#[must_use]
pub const fn rgb_to_ansi256(rgb: Rgb) -> u8 {
    let r = rgb.r as u16;
    let g = rgb.g as u16;
    let b = rgb.b as u16;

    // 6x6x6 cube candidate (indices 16..=231)
    let cr = cube_index(r);
    let cg = cube_index(g);
    let cb = cube_index(b);
    let cube_idx = 16 + 36 * cr + 6 * cg + cb;
    let cube_err = sq_dist(r, g, b, cube_level(cr), cube_level(cg), cube_level(cb));

    // 24-step grayscale ramp candidate (indices 232..=255)
    let avg = (r + g + b) / 3;
    let gray_step = if avg < 8 {
        0
    } else if avg > 238 {
        23
    } else {
        (avg - 8) / 10
    };
    let gray_val = 8 + gray_step * 10;
    let gray_err = sq_dist(r, g, b, gray_val, gray_val, gray_val);

    if gray_err < cube_err {
        (232 + gray_step) as u8
    } else {
        cube_idx as u8
    }
}

const fn cube_index(v: u16) -> u16 {
    if v < 48 {
        0
    } else if v < 115 {
        1
    } else {
        let idx = (v - 35) / 40;
        if idx > 5 { 5 } else { idx }
    }
}

const fn cube_level(idx: u16) -> u16 {
    if idx == 0 { 0 } else { 55 + idx * 40 }
}

const fn sq_dist(r1: u16, g1: u16, b1: u16, r2: u16, g2: u16, b2: u16) -> u32 {
    let dr = r1.abs_diff(r2) as u32;
    let dg = g1.abs_diff(g2) as u32;
    let db = b1.abs_diff(b2) as u32;
    dr * dr + dg * dg + db * db
}

const fn ansi16_rgb(idx: u8) -> (u16, u16, u16) {
    match idx {
        0 => (0, 0, 0),
        1 => (170, 0, 0),
        2 => (0, 170, 0),
        3 => (170, 85, 0),
        4 => (0, 0, 170),
        5 => (170, 0, 170),
        6 => (0, 170, 170),
        7 => (170, 170, 170),
        8 => (85, 85, 85),
        9 => (255, 85, 85),
        10 => (85, 255, 85),
        11 => (255, 255, 85),
        12 => (85, 85, 255),
        13 => (255, 85, 255),
        14 => (85, 255, 255),
        _ => (255, 255, 255),
    }
}

/// Deterministic integer mapping from sRGB to standard ANSI-16 color slot (`0..=15`).
#[must_use]
pub const fn rgb_to_ansi16(rgb: Rgb) -> u8 {
    let mut best_idx: u8 = 0;
    let mut best_err: u32 = u32::MAX;
    let mut i: u8 = 0;
    while i < 16 {
        let (cr, cg, cb) = ansi16_rgb(i);
        let err = sq_dist(rgb.r as u16, rgb.g as u16, rgb.b as u16, cr, cg, cb);
        if err < best_err {
            best_err = err;
            best_idx = i;
        }
        i += 1;
    }
    best_idx
}

const fn ansi256_to_ansi16(idx: u8) -> u8 {
    if idx < 16 {
        return idx;
    }
    if idx >= 232 {
        let v = 8 + (idx - 232) * 10;
        return rgb_to_ansi16(Rgb::new(v, v, v));
    }
    let n = (idx - 16) as u16;
    let r = cube_level(n / 36) as u8;
    let g = cube_level((n / 6) % 6) as u8;
    let b = cube_level(n % 6) as u8;
    rgb_to_ansi16(Rgb::new(r, g, b))
}

const COLLET_DARK: SemanticTokens = SemanticTokens {
    id: PaletteId::ColletDark,
    planes: PlaneTokens {
        ground: TermColor::rgb(0x11, 0x18, 0x1F),
        surface: TermColor::rgb(0x16, 0x20, 0x29),
        raised: TermColor::rgb(0x1C, 0x28, 0x33),
        selection: TermColor::rgb(0x24, 0x34, 0x43),
        diff_add_bg: TermColor::rgb(0x14, 0x2C, 0x26),
        diff_del_bg: TermColor::rgb(0x2F, 0x1A, 0x1C),
        diff_add_word_bg: TermColor::rgb(0x1E, 0x44, 0x39),
        diff_del_word_bg: TermColor::rgb(0x49, 0x25, 0x28),
        hunk_bg: TermColor::rgb(0x19, 0x26, 0x34),
    },
    inks: InkTokens {
        ink: TermColor::rgb(0xEA, 0xE5, 0xDB),
        secondary: TermColor::rgb(0xC6, 0xCC, 0xD2),
        muted: TermColor::rgb(0x84, 0x93, 0xA0),
        faint: TermColor::rgb(0x5D, 0x6C, 0x78),
        border: TermColor::rgb(0x28, 0x37, 0x45),
    },
    accents: AccentTokens {
        focus: TermColor::rgb(0xE3, 0xA5, 0x4B),
        ok: TermColor::rgb(0x57, 0xB8, 0x9F),
        info: TermColor::rgb(0x6A, 0xA9, 0xD4),
        warn: TermColor::rgb(0xE0, 0xB0, 0x4E),
        danger: TermColor::rgb(0xE5, 0x7B, 0x73),
    },
};

const COLLET_LIGHT: SemanticTokens = SemanticTokens {
    id: PaletteId::ColletLight,
    planes: PlaneTokens {
        ground: TermColor::rgb(0xFD, 0xFB, 0xF6),
        surface: TermColor::rgb(0xF3, 0xEF, 0xE6),
        raised: TermColor::rgb(0xE9, 0xE3, 0xD6),
        selection: TermColor::rgb(0xDF, 0xD7, 0xC6),
        diff_add_bg: TermColor::rgb(0xE4, 0xF4, 0xEC),
        diff_del_bg: TermColor::rgb(0xF9, 0xE5, 0xE4),
        diff_add_word_bg: TermColor::rgb(0xC4, 0xE6, 0xD5),
        diff_del_word_bg: TermColor::rgb(0xF0, 0xC6, 0xC3),
        hunk_bg: TermColor::rgb(0xE7, 0xEE, 0xF6),
    },
    inks: InkTokens {
        ink: TermColor::rgb(0x18, 0x22, 0x2B),
        secondary: TermColor::rgb(0x36, 0x45, 0x52),
        muted: TermColor::rgb(0x57, 0x65, 0x72),
        faint: TermColor::rgb(0x7B, 0x87, 0x92),
        border: TermColor::rgb(0xCE, 0xC6, 0xB8),
    },
    accents: AccentTokens {
        focus: TermColor::rgb(0x8E, 0x55, 0x0A),
        ok: TermColor::rgb(0x17, 0x6D, 0x57),
        info: TermColor::rgb(0x1D, 0x5E, 0x8C),
        warn: TermColor::rgb(0x8A, 0x5B, 0x06),
        danger: TermColor::rgb(0xA6, 0x2E, 0x29),
    },
};

const ALDER_DARK: SemanticTokens = SemanticTokens {
    id: PaletteId::AlderDark,
    planes: PlaneTokens {
        ground: TermColor::rgb(0x18, 0x17, 0x15),
        surface: TermColor::rgb(0x21, 0x1F, 0x1C),
        raised: TermColor::rgb(0x2A, 0x27, 0x23),
        selection: TermColor::rgb(0x34, 0x2F, 0x29),
        diff_add_bg: TermColor::rgb(0x1B, 0x2B, 0x21),
        diff_del_bg: TermColor::rgb(0x31, 0x1D, 0x1C),
        diff_add_word_bg: TermColor::rgb(0x27, 0x41, 0x31),
        diff_del_word_bg: TermColor::rgb(0x4B, 0x29, 0x27),
        hunk_bg: TermColor::rgb(0x22, 0x28, 0x2F),
    },
    inks: InkTokens {
        ink: TermColor::rgb(0xEF, 0xEB, 0xE3),
        secondary: TermColor::rgb(0xCA, 0xC4, 0xB9),
        muted: TermColor::rgb(0x94, 0x8E, 0x83),
        faint: TermColor::rgb(0x6D, 0x67, 0x5E),
        border: TermColor::rgb(0x3A, 0x35, 0x2F),
    },
    accents: AccentTokens {
        focus: TermColor::rgb(0xED, 0xA0, 0x6E),
        ok: TermColor::rgb(0x8C, 0xCB, 0xA6),
        info: TermColor::rgb(0x74, 0xA9, 0xCC),
        warn: TermColor::rgb(0xE6, 0xB8, 0x63),
        danger: TermColor::rgb(0xEC, 0x81, 0x79),
    },
};

const ALDER_LIGHT: SemanticTokens = SemanticTokens {
    id: PaletteId::AlderLight,
    planes: PlaneTokens {
        ground: TermColor::rgb(0xFD, 0xFB, 0xF6),
        surface: TermColor::rgb(0xF4, 0xF0, 0xE8),
        raised: TermColor::rgb(0xEA, 0xE4, 0xD9),
        selection: TermColor::rgb(0xDF, 0xD8, 0xCA),
        diff_add_bg: TermColor::rgb(0xE6, 0xF3, 0xEA),
        diff_del_bg: TermColor::rgb(0xF9, 0xE6, 0xE5),
        diff_add_word_bg: TermColor::rgb(0xC9, 0xE5, 0xD2),
        diff_del_word_bg: TermColor::rgb(0xF0, 0xC8, 0xC6),
        hunk_bg: TermColor::rgb(0xE8, 0xEF, 0xF5),
    },
    inks: InkTokens {
        ink: TermColor::rgb(0x1D, 0x1B, 0x18),
        secondary: TermColor::rgb(0x41, 0x3D, 0x37),
        muted: TermColor::rgb(0x63, 0x5E, 0x55),
        faint: TermColor::rgb(0x84, 0x7E, 0x74),
        border: TermColor::rgb(0xD3, 0xCB, 0xBE),
    },
    accents: AccentTokens {
        focus: TermColor::rgb(0x96, 0x4E, 0x1E),
        ok: TermColor::rgb(0x21, 0x6B, 0x43),
        info: TermColor::rgb(0x22, 0x5D, 0x82),
        warn: TermColor::rgb(0x8C, 0x5A, 0x0A),
        danger: TermColor::rgb(0xA6, 0x31, 0x2A),
    },
};

const STROP_COPPER: SemanticTokens = SemanticTokens {
    id: PaletteId::StropCopper,
    planes: PlaneTokens {
        ground: TermColor::rgb(0x15, 0x14, 0x13),
        surface: TermColor::rgb(0x1E, 0x1C, 0x1A),
        raised: TermColor::rgb(0x27, 0x24, 0x21),
        selection: TermColor::rgb(0x33, 0x2D, 0x27),
        diff_add_bg: TermColor::rgb(0x18, 0x29, 0x22),
        diff_del_bg: TermColor::rgb(0x2E, 0x1B, 0x1A),
        diff_add_word_bg: TermColor::rgb(0x23, 0x3F, 0x33),
        diff_del_word_bg: TermColor::rgb(0x47, 0x27, 0x25),
        hunk_bg: TermColor::rgb(0x20, 0x25, 0x2B),
    },
    inks: InkTokens {
        ink: TermColor::rgb(0xF1, 0xEC, 0xE4),
        secondary: TermColor::rgb(0xCC, 0xC4, 0xB8),
        muted: TermColor::rgb(0x95, 0x8D, 0x81),
        faint: TermColor::rgb(0x6D, 0x66, 0x5C),
        border: TermColor::rgb(0x38, 0x32, 0x2C),
    },
    accents: AccentTokens {
        focus: TermColor::rgb(0xE8, 0x99, 0x5E),
        ok: TermColor::rgb(0x6B, 0xC4, 0x9C),
        info: TermColor::rgb(0x78, 0xAD, 0xD2),
        warn: TermColor::rgb(0xE5, 0xB4, 0x58),
        danger: TermColor::rgb(0xE9, 0x7D, 0x74),
    },
};

const ANSI_INHERITED: SemanticTokens = SemanticTokens {
    id: PaletteId::AnsiInherited,
    planes: PlaneTokens {
        ground: TermColor::Default,
        surface: TermColor::Default,
        raised: TermColor::Ansi16(8),
        selection: TermColor::Ansi16(8),
        diff_add_bg: TermColor::Default,
        diff_del_bg: TermColor::Default,
        diff_add_word_bg: TermColor::Ansi16(2),
        diff_del_word_bg: TermColor::Ansi16(1),
        hunk_bg: TermColor::Default,
    },
    inks: InkTokens {
        ink: TermColor::Default,
        secondary: TermColor::Ansi16(7),
        muted: TermColor::Ansi16(8),
        faint: TermColor::Ansi16(8),
        border: TermColor::Ansi16(8),
    },
    accents: AccentTokens {
        focus: TermColor::Ansi16(3),
        ok: TermColor::Ansi16(2),
        info: TermColor::Ansi16(4),
        warn: TermColor::Ansi16(11),
        danger: TermColor::Ansi16(1),
    },
};

#[cfg(test)]
mod tests {
    use super::*;

    fn srgb_channel(c: u8) -> f64 {
        let v = f64::from(c) / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }

    fn relative_luminance(rgb: Rgb) -> f64 {
        0.2126 * srgb_channel(rgb.r) + 0.7152 * srgb_channel(rgb.g) + 0.0722 * srgb_channel(rgb.b)
    }

    fn contrast_ratio(a: TermColor, b: TermColor) -> f64 {
        let (TermColor::Rgb(ra), TermColor::Rgb(rb)) = (a, b) else {
            panic!("expected RGB colors for WCAG check");
        };
        let la = relative_luminance(ra);
        let lb = relative_luminance(rb);
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn all_rgb_palettes_meet_wcag_contrast_targets() {
        let palettes = [
            PaletteId::ColletDark,
            PaletteId::ColletLight,
            PaletteId::AlderDark,
            PaletteId::AlderLight,
            PaletteId::StropCopper,
        ];
        for id in palettes {
            let t = SemanticTokens::for_palette(id);
            for bg in [t.planes.ground, t.planes.surface] {
                for (name, fg) in [
                    ("ink", t.inks.ink),
                    ("secondary", t.inks.secondary),
                    ("focus", t.accents.focus),
                    ("ok", t.accents.ok),
                    ("info", t.accents.info),
                    ("warn", t.accents.warn),
                    ("danger", t.accents.danger),
                ] {
                    let ratio = contrast_ratio(fg, bg);
                    assert!(
                        ratio >= 4.5,
                        "palette {id:?} role {name} contrast {ratio:.2}:1 < 4.5:1"
                    );
                }
                let muted_ratio = contrast_ratio(t.inks.muted, bg);
                assert!(
                    muted_ratio >= 3.0,
                    "palette {id:?} muted contrast {muted_ratio:.2}:1 < 3.0:1"
                );
            }
        }
    }

    #[test]
    fn no_color_suppresses_color_escapes_and_keeps_structural_attrs() {
        let style = SgrStyle::fg(TermColor::rgb(227, 165, 75)).with_bold();
        let mut out = String::new();
        style.write_sgr(ColorTier::NoColor, &mut out);
        assert_eq!(out, "\x1b[1m");

        let mut tc_out = String::new();
        style.write_sgr(ColorTier::TrueColor, &mut tc_out);
        assert_eq!(tc_out, "\x1b[1;38;2;227;165;75m");
    }
}
