//! Semantic design tokens, compiled palettes, and deterministic SGR styling (RFC-0001 §3.1, RFC-0005).

use core::fmt::Write as _;

use crate::caps::ColorTier;
use crate::contrast::Ansi16Palette;
use crate::palettes::{
    ALDER_DARK, ALDER_LIGHT, ANSI_INHERITED, COLLET_DARK, COLLET_LIGHT, STROP_COPPER,
    ansi16_palette_for,
};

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

    /// Extract underlying [`Rgb`] when this color is truecolor.
    #[must_use]
    pub const fn as_rgb(self) -> Option<Rgb> {
        match self {
            Self::Rgb(rgb) => Some(rgb),
            _ => None,
        }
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

impl PaletteId {
    /// All compiled palette identifiers in canonical order.
    pub const ALL: [Self; 6] = [
        Self::StropCopper,
        Self::ColletDark,
        Self::ColletLight,
        Self::AlderDark,
        Self::AlderLight,
        Self::AnsiInherited,
    ];

    /// Resolve a palette name or alias case-insensitively (RFC-0005 Law 4).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let trimmed = name.trim();
        if trimmed.eq_ignore_ascii_case("strop-copper")
            || trimmed.eq_ignore_ascii_case("copper")
            || trimmed.eq_ignore_ascii_case("strop")
        {
            Some(Self::StropCopper)
        } else if trimmed.eq_ignore_ascii_case("alder-dark")
            || trimmed.eq_ignore_ascii_case("alder")
        {
            Some(Self::AlderDark)
        } else if trimmed.eq_ignore_ascii_case("alder-light")
            || trimmed.eq_ignore_ascii_case("light")
        {
            Some(Self::AlderLight)
        } else if trimmed.eq_ignore_ascii_case("collet-dark")
            || trimmed.eq_ignore_ascii_case("carbide")
        {
            Some(Self::ColletDark)
        } else if trimmed.eq_ignore_ascii_case("collet-light") {
            Some(Self::ColletLight)
        } else if trimmed.eq_ignore_ascii_case("ansi")
            || trimmed.eq_ignore_ascii_case("ansi-inherited")
            || trimmed.eq_ignore_ascii_case("inherited")
        {
            Some(Self::AnsiInherited)
        } else {
            None
        }
    }

    /// Canonical kebab-case palette identifier.
    #[must_use]
    pub const fn canonical_name(self) -> &'static str {
        match self {
            Self::ColletDark => "collet-dark",
            Self::ColletLight => "collet-light",
            Self::AlderDark => "alder-dark",
            Self::AlderLight => "alder-light",
            Self::StropCopper => "strop-copper",
            Self::AnsiInherited => "ansi-inherited",
        }
    }

    /// Whether this palette uses a light ground plane.
    #[must_use]
    pub const fn is_light(self) -> bool {
        matches!(self, Self::ColletLight | Self::AlderLight)
    }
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

/// Semantic syntax highlighting tokens (RFC-0005 Law 2: `type_name` is strictly distinct from `focus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntaxTokens {
    pub keyword: TermColor,
    pub string: TermColor,
    pub type_name: TermColor,
    pub function: TermColor,
    pub constant: TermColor,
    pub comment: TermColor,
    pub operator: TermColor,
}

/// Complete semantic design token bundle shared across all Collet instruments (`5` fields).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SemanticTokens {
    pub id: PaletteId,
    pub planes: PlaneTokens,
    pub inks: InkTokens,
    pub accents: AccentTokens,
    pub syntax: SyntaxTokens,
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

    /// Return the calibrated 16-slot ANSI palette associated with this token set.
    #[must_use]
    pub const fn ansi16_palette(&self) -> Ansi16Palette {
        ansi16_palette_for(self.id)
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

    let cr = cube_index(r);
    let cg = cube_index(g);
    let cb = cube_index(b);
    let cube_idx = 16 + 36 * cr + 6 * cg + cb;
    let cube_err = sq_dist(r, g, b, cube_level(cr), cube_level(cg), cube_level(cb));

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contrast::{
        MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, ansi16_palette_contrast_ok,
        wcag_contrast_x100,
    };

    #[test]
    fn palette_from_name_resolves_all_aliases_and_strop_planes_exact() {
        assert_eq!(
            PaletteId::from_name("strop-copper"),
            Some(PaletteId::StropCopper)
        );
        assert_eq!(PaletteId::from_name("copper"), Some(PaletteId::StropCopper));
        assert_eq!(PaletteId::from_name("strop"), Some(PaletteId::StropCopper));
        assert_eq!(PaletteId::from_name("carbide"), Some(PaletteId::ColletDark));
        assert_eq!(
            PaletteId::from_name("collet-dark"),
            Some(PaletteId::ColletDark)
        );
        assert_eq!(
            PaletteId::from_name("collet-light"),
            Some(PaletteId::ColletLight)
        );
        assert_eq!(
            PaletteId::from_name("alder-dark"),
            Some(PaletteId::AlderDark)
        );
        assert_eq!(
            PaletteId::from_name("alder-light"),
            Some(PaletteId::AlderLight)
        );
        assert_eq!(PaletteId::from_name("ansi"), Some(PaletteId::AnsiInherited));
        assert_eq!(
            PaletteId::from_name("ansi-inherited"),
            Some(PaletteId::AnsiInherited)
        );
        assert_eq!(PaletteId::from_name("nonexistent"), None);

        let strop = SemanticTokens::for_palette(PaletteId::StropCopper);
        assert_eq!(strop.planes.ground, TermColor::rgb(0x20, 0x1E, 0x1C));
        assert_eq!(strop.planes.surface, TermColor::rgb(0x2A, 0x28, 0x26));
        assert_eq!(strop.planes.raised, TermColor::rgb(0x35, 0x32, 0x2F));
    }

    #[test]
    fn all_rgb_palettes_meet_wcag_and_distinct_type_name_and_ansi16() {
        let palettes = [
            PaletteId::ColletDark,
            PaletteId::ColletLight,
            PaletteId::AlderDark,
            PaletteId::AlderLight,
            PaletteId::StropCopper,
        ];
        for id in palettes {
            let t = SemanticTokens::for_palette(id);
            assert_ne!(
                t.syntax.type_name, t.accents.focus,
                "palette {id:?}: syntax.type_name must be distinct from accents.focus"
            );
            for bg in [t.planes.ground, t.planes.surface] {
                let TermColor::Rgb(bg_rgb) = bg else {
                    panic!("expected RGB ground/surface");
                };
                for (name, fg) in [
                    ("ink", t.inks.ink),
                    ("secondary", t.inks.secondary),
                    ("focus", t.accents.focus),
                    ("ok", t.accents.ok),
                    ("info", t.accents.info),
                    ("warn", t.accents.warn),
                    ("danger", t.accents.danger),
                    ("syntax.type_name", t.syntax.type_name),
                    ("syntax.keyword", t.syntax.keyword),
                    ("syntax.string", t.syntax.string),
                    ("syntax.constant", t.syntax.constant),
                ] {
                    let TermColor::Rgb(fg_rgb) = fg else {
                        panic!("expected RGB fg");
                    };
                    let ratio = wcag_contrast_x100(fg_rgb, bg_rgb);
                    assert!(
                        ratio >= MIN_WCAG_CONTRAST_X100,
                        "palette {id:?} role {name} contrast {ratio} < 450"
                    );
                }
                let TermColor::Rgb(muted_rgb) = t.inks.muted else {
                    panic!("expected RGB muted");
                };
                assert!(wcag_contrast_x100(muted_rgb, bg_rgb) >= MIN_MUTED_CONTRAST_X100);
            }
            let a16 = t.ansi16_palette();
            assert!(
                ansi16_palette_contrast_ok(a16.background, &a16.slots),
                "palette {id:?} ANSI-16 slots failed contrast contract"
            );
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
