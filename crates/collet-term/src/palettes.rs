//! Compiled Sanzo Wada & Carbon Canon palettes and calibrated ANSI-16 tables
//! (RFC-0005, RFC-0006 §2).
//!
//! - `STROP_COPPER` matches Sanzo Wada Plate 263 (`strop-core::COPPER`).
//! - `ALDER_OLIVE` matches Sanzo Wada Plate 268 (`strop-core::ALDER`).
//! - `ALDER_LIGHT` matches Sanzo Wada Plate 343 (`strop-core::COPPER_LIGHT`) with
//!   WCAG-calibrated light-ground ANSI-16 slots `0/7/8/15`.
//!
//! Every RGB palette keeps `syntax.type_name != accents.focus` and satisfies both
//! `wada_palette_audit` and `ansi16_palette_contrast_ok`.

use crate::contrast::Ansi16Palette;
use crate::tokens::{
    AccentTokens, InkTokens, ModeTokens, PaletteId, PlaneTokens, Rgb, SemanticTokens, SyntaxTokens,
    TermColor,
};

/// Sanzo Wada Plate 263 (*Burnt Sienna · Turquoise Green · Slate Color · Pinkish Cinnamon*).
pub(crate) const STROP_COPPER: SemanticTokens = SemanticTokens {
    id: PaletteId::StropCopper,
    planes: PlaneTokens {
        ground: TermColor::rgb(0x20, 0x1E, 0x1C),
        surface: TermColor::rgb(0x2A, 0x28, 0x26),
        raised: TermColor::rgb(0x35, 0x32, 0x2F),
        cursorline: TermColor::rgb(0x26, 0x24, 0x22),
        selection: TermColor::rgb(0x2F, 0x41, 0x49),
        pair: TermColor::rgb(0x2A, 0x3E, 0x3A),
        flash: TermColor::rgb(0x68, 0x53, 0x29),
        diff_add_bg: TermColor::rgb(0x24, 0x35, 0x30),
        diff_del_bg: TermColor::rgb(0x3F, 0x2A, 0x24),
        diff_add_word_bg: TermColor::rgb(0x2F, 0x4F, 0x45),
        diff_del_word_bg: TermColor::rgb(0x66, 0x35, 0x27),
        hunk_bg: TermColor::rgb(0x27, 0x2C, 0x32),
    },
    inks: InkTokens {
        ink: TermColor::rgb(0xEF, 0xEB, 0xE3),
        secondary: TermColor::rgb(0xD0, 0xCA, 0xBF),
        muted: TermColor::rgb(0x96, 0x8F, 0x85),
        faint: TermColor::rgb(0x77, 0x71, 0x69),
        border: TermColor::rgb(0x40, 0x3D, 0x39),
    },
    accents: AccentTokens {
        focus: TermColor::rgb(0xE8, 0x98, 0x5F),
        ok: TermColor::rgb(0xA4, 0xD3, 0xBD),
        info: TermColor::rgb(0xA9, 0xC3, 0xCF),
        warn: TermColor::rgb(0xEE, 0xB4, 0x80),
        danger: TermColor::rgb(0xEF, 0x95, 0x84),
    },
    modes: ModeTokens {
        on_focus: TermColor::rgb(0x1F, 0x13, 0x0B),
        on_danger: TermColor::rgb(0x1F, 0x13, 0x0B),
        insert: TermColor::rgb(0xB5, 0xDE, 0xCC),
        visual: TermColor::rgb(0xA9, 0xC3, 0xCF),
        pending: TermColor::rgb(0xEE, 0xB4, 0x80),
    },
    syntax: SyntaxTokens {
        keyword: TermColor::rgb(0xA9, 0xC3, 0xCF),
        string: TermColor::rgb(0xB9, 0xCF, 0x9B),
        type_name: TermColor::rgb(0xB5, 0xDE, 0xCC),
        function: TermColor::rgb(0xEF, 0xEB, 0xE3),
        constant: TermColor::rgb(0xB9, 0xCF, 0x9B),
        comment: TermColor::rgb(0x96, 0x8F, 0x85),
        operator: TermColor::rgb(0xD0, 0xCA, 0xBF),
    },
};

/// Sanzo Wada Plate 268 (*Deep Slate Olive · Raw Sienna · Nile Blue · Light Brown Drab*).
pub(crate) const ALDER_OLIVE: SemanticTokens = SemanticTokens {
    id: PaletteId::AlderOlive,
    planes: PlaneTokens {
        ground: TermColor::rgb(0x1A, 0x20, 0x19),
        surface: TermColor::rgb(0x23, 0x2B, 0x21),
        raised: TermColor::rgb(0x2F, 0x38, 0x2C),
        cursorline: TermColor::rgb(0x20, 0x27, 0x1E),
        selection: TermColor::rgb(0x34, 0x42, 0x3B),
        pair: TermColor::rgb(0x2C, 0x3F, 0x37),
        flash: TermColor::rgb(0x5F, 0x4A, 0x22),
        diff_add_bg: TermColor::rgb(0x21, 0x35, 0x27),
        diff_del_bg: TermColor::rgb(0x3D, 0x2A, 0x24),
        diff_add_word_bg: TermColor::rgb(0x2F, 0x52, 0x38),
        diff_del_word_bg: TermColor::rgb(0x66, 0x38, 0x2A),
        hunk_bg: TermColor::rgb(0x25, 0x31, 0x29),
    },
    inks: InkTokens {
        ink: TermColor::rgb(0xEC, 0xE9, 0xDC),
        secondary: TermColor::rgb(0xC9, 0xCB, 0xBA),
        muted: TermColor::rgb(0xB2, 0xB6, 0xA3),
        faint: TermColor::rgb(0x79, 0x82, 0x70),
        border: TermColor::rgb(0x37, 0x40, 0x2F),
    },
    accents: AccentTokens {
        focus: TermColor::rgb(0xE2, 0x9A, 0x52),
        ok: TermColor::rgb(0xB4, 0xCF, 0x86),
        info: TermColor::rgb(0xBC, 0xE4, 0xE5),
        warn: TermColor::rgb(0xE0, 0xB2, 0x5E),
        danger: TermColor::rgb(0xF0, 0x99, 0x8A),
    },
    modes: ModeTokens {
        on_focus: TermColor::rgb(0x1C, 0x12, 0x06),
        on_danger: TermColor::rgb(0x1C, 0x12, 0x06),
        insert: TermColor::rgb(0xBC, 0xE4, 0xE5),
        visual: TermColor::rgb(0xD3, 0xB2, 0xB1),
        pending: TermColor::rgb(0xE0, 0xB2, 0x5E),
    },
    syntax: SyntaxTokens {
        keyword: TermColor::rgb(0xDC, 0xAB, 0x9F),
        string: TermColor::rgb(0xB4, 0xCF, 0x86),
        type_name: TermColor::rgb(0xBC, 0xE4, 0xE5),
        function: TermColor::rgb(0xEC, 0xE9, 0xDC),
        constant: TermColor::rgb(0xB4, 0xCF, 0x86),
        comment: TermColor::rgb(0xB2, 0xB6, 0xA3),
        operator: TermColor::rgb(0xC9, 0xCB, 0xBA),
    },
};

pub(crate) const ALDER_DARK: SemanticTokens = SemanticTokens {
    id: PaletteId::AlderDark,
    planes: PlaneTokens {
        ground: TermColor::rgb(0x18, 0x17, 0x15),
        surface: TermColor::rgb(0x21, 0x1F, 0x1C),
        raised: TermColor::rgb(0x2A, 0x27, 0x23),
        cursorline: TermColor::rgb(0x1E, 0x1C, 0x19),
        selection: TermColor::rgb(0x29, 0x38, 0x40),
        pair: TermColor::rgb(0x26, 0x38, 0x34),
        flash: TermColor::rgb(0x5D, 0x48, 0x24),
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
    modes: ModeTokens {
        on_focus: TermColor::rgb(0x18, 0x14, 0x10),
        on_danger: TermColor::rgb(0x1C, 0x12, 0x11),
        insert: TermColor::rgb(0x8C, 0xCB, 0xA6),
        visual: TermColor::rgb(0x74, 0xA9, 0xCC),
        pending: TermColor::rgb(0xE6, 0xB8, 0x63),
    },
    syntax: SyntaxTokens {
        keyword: TermColor::rgb(0x74, 0xA9, 0xCC),
        string: TermColor::rgb(0x8C, 0xCB, 0xA6),
        type_name: TermColor::rgb(0xC0, 0xA3, 0xE8),
        function: TermColor::rgb(0xEF, 0xEB, 0xE3),
        constant: TermColor::rgb(0xE6, 0xB8, 0x63),
        comment: TermColor::rgb(0x94, 0x8E, 0x83),
        operator: TermColor::rgb(0xAD, 0xA6, 0x9B),
    },
};

pub(crate) const COLLET_DARK: SemanticTokens = SemanticTokens {
    id: PaletteId::ColletDark,
    planes: PlaneTokens {
        ground: TermColor::rgb(0x11, 0x18, 0x1F),
        surface: TermColor::rgb(0x16, 0x20, 0x29),
        raised: TermColor::rgb(0x1C, 0x28, 0x33),
        cursorline: TermColor::rgb(0x15, 0x1E, 0x27),
        selection: TermColor::rgb(0x24, 0x34, 0x43),
        pair: TermColor::rgb(0x1D, 0x33, 0x38),
        flash: TermColor::rgb(0x57, 0x46, 0x20),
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
    modes: ModeTokens {
        on_focus: TermColor::rgb(0x11, 0x16, 0x1C),
        on_danger: TermColor::rgb(0x1C, 0x12, 0x12),
        insert: TermColor::rgb(0x57, 0xB8, 0x9F),
        visual: TermColor::rgb(0x6A, 0xA9, 0xD4),
        pending: TermColor::rgb(0xE0, 0xB0, 0x4E),
    },
    syntax: SyntaxTokens {
        keyword: TermColor::rgb(0x6A, 0xA9, 0xD4),
        string: TermColor::rgb(0x57, 0xB8, 0x9F),
        type_name: TermColor::rgb(0xB6, 0x9D, 0xE8),
        function: TermColor::rgb(0xEA, 0xE5, 0xDB),
        constant: TermColor::rgb(0xE0, 0xB0, 0x4E),
        comment: TermColor::rgb(0x84, 0x93, 0xA0),
        operator: TermColor::rgb(0x9E, 0xAD, 0xBA),
    },
};

/// Sanzo Wada Plate 343 (*Warm Washi Paper · Burnt Sienna · Vandar Poel Blue*).
pub(crate) const ALDER_LIGHT: SemanticTokens = SemanticTokens {
    id: PaletteId::AlderLight,
    planes: PlaneTokens {
        ground: TermColor::rgb(0xF7, 0xF4, 0xED),
        surface: TermColor::rgb(0xEF, 0xEB, 0xE1),
        raised: TermColor::rgb(0xE2, 0xDD, 0xD1),
        cursorline: TermColor::rgb(0xF1, 0xED, 0xE4),
        selection: TermColor::rgb(0xE3, 0xC9, 0x93),
        pair: TermColor::rgb(0xCF, 0xE0, 0xDC),
        flash: TermColor::rgb(0xE9, 0xBE, 0x6C),
        diff_add_bg: TermColor::rgb(0xE0, 0xEB, 0xDF),
        diff_del_bg: TermColor::rgb(0xF4, 0xDF, 0xDA),
        diff_add_word_bg: TermColor::rgb(0xBB, 0xD8, 0xC4),
        diff_del_word_bg: TermColor::rgb(0xEE, 0xBC, 0xB4),
        hunk_bg: TermColor::rgb(0xE8, 0xEF, 0xF5),
    },
    inks: InkTokens {
        ink: TermColor::rgb(0x1D, 0x23, 0x20),
        secondary: TermColor::rgb(0x42, 0x49, 0x43),
        muted: TermColor::rgb(0x4E, 0x54, 0x48),
        faint: TermColor::rgb(0x7E, 0x7A, 0x71),
        border: TermColor::rgb(0xD3, 0xCB, 0xBE),
    },
    accents: AccentTokens {
        focus: TermColor::rgb(0x8D, 0x3F, 0x16),
        ok: TermColor::rgb(0x28, 0x58, 0x3F),
        info: TermColor::rgb(0x06, 0x4F, 0x6E),
        warn: TermColor::rgb(0x60, 0x47, 0x0C),
        danger: TermColor::rgb(0x8F, 0x2E, 0x25),
    },
    modes: ModeTokens {
        on_focus: TermColor::rgb(0xFF, 0xFF, 0xFF),
        on_danger: TermColor::rgb(0xFF, 0xFF, 0xFF),
        insert: TermColor::rgb(0x28, 0x58, 0x3F),
        visual: TermColor::rgb(0x06, 0x4F, 0x6E),
        pending: TermColor::rgb(0x60, 0x47, 0x0C),
    },
    syntax: SyntaxTokens {
        keyword: TermColor::rgb(0x06, 0x4F, 0x6E),
        string: TermColor::rgb(0x3D, 0x56, 0x26),
        type_name: TermColor::rgb(0x0D, 0x5C, 0x74),
        function: TermColor::rgb(0x1D, 0x23, 0x20),
        constant: TermColor::rgb(0x3D, 0x56, 0x26),
        comment: TermColor::rgb(0x4E, 0x54, 0x48),
        operator: TermColor::rgb(0x42, 0x49, 0x43),
    },
};

pub(crate) const COLLET_LIGHT: SemanticTokens = SemanticTokens {
    id: PaletteId::ColletLight,
    planes: PlaneTokens {
        ground: TermColor::rgb(0xFD, 0xFB, 0xF6),
        surface: TermColor::rgb(0xF3, 0xEF, 0xE6),
        raised: TermColor::rgb(0xE9, 0xE3, 0xD6),
        cursorline: TermColor::rgb(0xF6, 0xF2, 0xEA),
        selection: TermColor::rgb(0xDF, 0xD7, 0xC6),
        pair: TermColor::rgb(0xD3, 0xE4, 0xDF),
        flash: TermColor::rgb(0xE8, 0xC4, 0x76),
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
    modes: ModeTokens {
        on_focus: TermColor::rgb(0xFF, 0xFF, 0xFF),
        on_danger: TermColor::rgb(0xFF, 0xFF, 0xFF),
        insert: TermColor::rgb(0x17, 0x6D, 0x57),
        visual: TermColor::rgb(0x1D, 0x5E, 0x8C),
        pending: TermColor::rgb(0x8A, 0x5B, 0x06),
    },
    syntax: SyntaxTokens {
        keyword: TermColor::rgb(0x1D, 0x5E, 0x8C),
        string: TermColor::rgb(0x17, 0x6D, 0x57),
        type_name: TermColor::rgb(0x5B, 0x3E, 0x96),
        function: TermColor::rgb(0x18, 0x22, 0x2B),
        constant: TermColor::rgb(0x8A, 0x5B, 0x06),
        comment: TermColor::rgb(0x57, 0x65, 0x72),
        operator: TermColor::rgb(0x46, 0x54, 0x61),
    },
};

pub(crate) const ANSI_INHERITED: SemanticTokens = SemanticTokens {
    id: PaletteId::AnsiInherited,
    planes: PlaneTokens {
        ground: TermColor::Default,
        surface: TermColor::Default,
        raised: TermColor::Ansi16(8),
        cursorline: TermColor::Default,
        selection: TermColor::Ansi16(8),
        pair: TermColor::Ansi16(8),
        flash: TermColor::Ansi16(3),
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
    modes: ModeTokens {
        on_focus: TermColor::Ansi16(0),
        on_danger: TermColor::Ansi16(0),
        insert: TermColor::Ansi16(2),
        visual: TermColor::Ansi16(4),
        pending: TermColor::Ansi16(3),
    },
    syntax: SyntaxTokens {
        keyword: TermColor::Ansi16(4),
        string: TermColor::Ansi16(2),
        type_name: TermColor::Ansi16(5),
        function: TermColor::Ansi16(7),
        constant: TermColor::Ansi16(11),
        comment: TermColor::Ansi16(8),
        operator: TermColor::Ansi16(7),
    },
};

/// Return the WCAG-calibrated 16-slot ANSI palette for `id`.
#[must_use]
pub const fn ansi16_palette_for(id: PaletteId) -> Ansi16Palette {
    match id {
        PaletteId::StropCopper => Ansi16Palette {
            background: Rgb::new(0x20, 0x1E, 0x1C),
            foreground: Rgb::new(0xEF, 0xEB, 0xE3),
            cursor: Rgb::new(0xE8, 0x98, 0x5F),
            selection_bg: Rgb::new(0x2F, 0x41, 0x49),
            slots: [
                Rgb::new(0x2B, 0x29, 0x26),
                Rgb::new(0xEF, 0x95, 0x84),
                Rgb::new(0xA4, 0xD3, 0xBD),
                Rgb::new(0xEE, 0xB4, 0x80),
                Rgb::new(0xA9, 0xC3, 0xCF),
                Rgb::new(0xC9, 0xB2, 0xC4),
                Rgb::new(0x8F, 0xC7, 0xC4),
                Rgb::new(0xCF, 0xC9, 0xBD),
                Rgb::new(0x7B, 0x76, 0x6E),
                Rgb::new(0xF0, 0x9C, 0x8C),
                Rgb::new(0xB5, 0xDE, 0xCC),
                Rgb::new(0xF3, 0xC7, 0x9C),
                Rgb::new(0xBC, 0xD2, 0xDC),
                Rgb::new(0xD7, 0xC4, 0xD3),
                Rgb::new(0xA6, 0xD6, 0xD3),
                Rgb::new(0xF3, 0xEF, 0xE7),
            ],
        },
        PaletteId::AlderOlive => Ansi16Palette {
            background: Rgb::new(0x1A, 0x20, 0x19),
            foreground: Rgb::new(0xEC, 0xE9, 0xDC),
            cursor: Rgb::new(0xE2, 0x9A, 0x52),
            selection_bg: Rgb::new(0x34, 0x42, 0x3B),
            slots: [
                Rgb::new(0x20, 0x27, 0x1E),
                Rgb::new(0xEA, 0x8A, 0x76),
                Rgb::new(0xB3, 0xC4, 0x9D),
                Rgb::new(0xE0, 0xB2, 0x5E),
                Rgb::new(0x9C, 0xC7, 0xD0),
                Rgb::new(0xD3, 0xB2, 0xB1),
                Rgb::new(0xBC, 0xE4, 0xE5),
                Rgb::new(0xC5, 0xC7, 0xB6),
                Rgb::new(0x7A, 0x82, 0x70),
                Rgb::new(0xF0, 0xA1, 0x90),
                Rgb::new(0xC4, 0xD3, 0xB0),
                Rgb::new(0xEA, 0xC6, 0x83),
                Rgb::new(0xB4, 0xD8, 0xDF),
                Rgb::new(0xE0, 0xC8, 0xC7),
                Rgb::new(0xD0, 0xEE, 0xEE),
                Rgb::new(0xF2, 0xF0, 0xE6),
            ],
        },
        PaletteId::ColletDark | PaletteId::AnsiInherited => Ansi16Palette {
            background: Rgb::new(0x11, 0x18, 0x1F),
            foreground: Rgb::new(0xEA, 0xE5, 0xDB),
            cursor: Rgb::new(0xE3, 0xA5, 0x4B),
            selection_bg: Rgb::new(0x24, 0x34, 0x43),
            slots: [
                Rgb::new(0x1C, 0x28, 0x33),
                Rgb::new(0xE5, 0x7B, 0x73),
                Rgb::new(0x57, 0xB8, 0x9F),
                Rgb::new(0xE0, 0xB0, 0x4E),
                Rgb::new(0x6A, 0xA9, 0xD4),
                Rgb::new(0xB6, 0x9D, 0xE8),
                Rgb::new(0x64, 0xC2, 0xC8),
                Rgb::new(0xC6, 0xCC, 0xD2),
                Rgb::new(0x84, 0x93, 0xA0),
                Rgb::new(0xF0, 0x95, 0x8D),
                Rgb::new(0x78, 0xCE, 0xB8),
                Rgb::new(0xEE, 0xC4, 0x6D),
                Rgb::new(0x8A, 0xC1, 0xE6),
                Rgb::new(0xCA, 0xB5, 0xF2),
                Rgb::new(0x86, 0xD8, 0xDD),
                Rgb::new(0xEA, 0xE5, 0xDB),
            ],
        },
        PaletteId::ColletLight => Ansi16Palette {
            background: Rgb::new(0xFD, 0xFB, 0xF6),
            foreground: Rgb::new(0x18, 0x22, 0x2B),
            cursor: Rgb::new(0x8E, 0x55, 0x0A),
            selection_bg: Rgb::new(0xDF, 0xD7, 0xC6),
            slots: [
                Rgb::new(0xE9, 0xE3, 0xD6),
                Rgb::new(0xA6, 0x2E, 0x29),
                Rgb::new(0x17, 0x6D, 0x57),
                Rgb::new(0x8A, 0x5B, 0x06),
                Rgb::new(0x1D, 0x5E, 0x8C),
                Rgb::new(0x5B, 0x3E, 0x96),
                Rgb::new(0x15, 0x6B, 0x73),
                Rgb::new(0x36, 0x45, 0x52),
                Rgb::new(0x57, 0x65, 0x72),
                Rgb::new(0x8F, 0x22, 0x1E),
                Rgb::new(0x10, 0x5C, 0x48),
                Rgb::new(0x75, 0x4B, 0x04),
                Rgb::new(0x14, 0x4E, 0x78),
                Rgb::new(0x4C, 0x30, 0x85),
                Rgb::new(0x0E, 0x5B, 0x63),
                Rgb::new(0x18, 0x22, 0x2B),
            ],
        },
        PaletteId::AlderDark => Ansi16Palette {
            background: Rgb::new(0x18, 0x17, 0x15),
            foreground: Rgb::new(0xEF, 0xEB, 0xE3),
            cursor: Rgb::new(0xED, 0xA0, 0x6E),
            selection_bg: Rgb::new(0x29, 0x38, 0x40),
            slots: [
                Rgb::new(0x2A, 0x27, 0x23),
                Rgb::new(0xEC, 0x81, 0x79),
                Rgb::new(0x8C, 0xCB, 0xA6),
                Rgb::new(0xE6, 0xB8, 0x63),
                Rgb::new(0x74, 0xA9, 0xCC),
                Rgb::new(0xC0, 0xA3, 0xE8),
                Rgb::new(0x73, 0xC4, 0xC8),
                Rgb::new(0xCA, 0xC4, 0xB9),
                Rgb::new(0x94, 0x8E, 0x83),
                Rgb::new(0xF5, 0x9B, 0x94),
                Rgb::new(0xA4, 0xDC, 0xBA),
                Rgb::new(0xF2, 0xCB, 0x7E),
                Rgb::new(0x92, 0xC0, 0xDF),
                Rgb::new(0xD2, 0xBA, 0xF2),
                Rgb::new(0x93, 0xD9, 0xDC),
                Rgb::new(0xEF, 0xEB, 0xE3),
            ],
        },
        PaletteId::AlderLight => Ansi16Palette {
            background: Rgb::new(0xF7, 0xF4, 0xED),
            foreground: Rgb::new(0x1D, 0x23, 0x20),
            cursor: Rgb::new(0x8D, 0x3F, 0x16),
            selection_bg: Rgb::new(0xE3, 0xC9, 0x93),
            slots: [
                Rgb::new(0xE2, 0xDD, 0xD1), // 0: raised
                Rgb::new(0xA3, 0x3A, 0x30), // 1: red
                Rgb::new(0x2F, 0x65, 0x48), // 2: green
                Rgb::new(0x6F, 0x53, 0x12), // 3: yellow
                Rgb::new(0x06, 0x4F, 0x6E), // 4: blue
                Rgb::new(0x57, 0x44, 0x8A), // 5: magenta
                Rgb::new(0x1F, 0x5F, 0x73), // 6: cyan
                Rgb::new(0x42, 0x49, 0x43), // 7: secondary (inverted light slot)
                Rgb::new(0x4E, 0x54, 0x48), // 8: muted (inverted light slot)
                Rgb::new(0x8F, 0x2E, 0x25), // 9: bright red (danger)
                Rgb::new(0x28, 0x58, 0x3F), // 10: bright green (ok)
                Rgb::new(0x60, 0x47, 0x0C), // 11: bright yellow (warn)
                Rgb::new(0x0D, 0x5C, 0x74), // 12: bright blue (type_name)
                Rgb::new(0x4B, 0x38, 0x7E), // 13: bright magenta
                Rgb::new(0x14, 0x54, 0x6A), // 14: bright cyan
                Rgb::new(0x1D, 0x23, 0x20), // 15: ink (inverted light slot)
            ],
        },
    }
}
