//! Pure terminal emulator theme emitters (Windows Terminal, Ghostty, Alacritty,
//! and live `OSC 4/10/11/12` dynamic palette sequences; RFC-0005 §3).

use core::fmt::Write as _;

use crate::contrast::{format_hex, format_hex_upper};
use crate::tokens::SemanticTokens;

/// Emit a Windows Terminal `schemes` JSON object for `tokens`.
#[must_use]
pub fn windows_terminal_scheme_json(tokens: &SemanticTokens) -> String {
    let a16 = tokens.ansi16_palette();
    let name = format!("Collet ({})", tokens.id.canonical_name());
    format!(
        "{{\n\
         \x20 \"name\": \"{name}\",\n\
         \x20 \"background\": \"{}\",\n\
         \x20 \"foreground\": \"{}\",\n\
         \x20 \"cursorColor\": \"{}\",\n\
         \x20 \"selectionBackground\": \"{}\",\n\
         \x20 \"black\": \"{}\",\n\
         \x20 \"red\": \"{}\",\n\
         \x20 \"green\": \"{}\",\n\
         \x20 \"yellow\": \"{}\",\n\
         \x20 \"blue\": \"{}\",\n\
         \x20 \"purple\": \"{}\",\n\
         \x20 \"cyan\": \"{}\",\n\
         \x20 \"white\": \"{}\",\n\
         \x20 \"brightBlack\": \"{}\",\n\
         \x20 \"brightRed\": \"{}\",\n\
         \x20 \"brightGreen\": \"{}\",\n\
         \x20 \"brightYellow\": \"{}\",\n\
         \x20 \"brightBlue\": \"{}\",\n\
         \x20 \"brightPurple\": \"{}\",\n\
         \x20 \"brightCyan\": \"{}\",\n\
         \x20 \"brightWhite\": \"{}\"\n\
         }}\n",
        format_hex_upper(a16.background),
        format_hex_upper(a16.foreground),
        format_hex_upper(a16.cursor),
        format_hex_upper(a16.selection_bg),
        format_hex_upper(a16.slot(0)),
        format_hex_upper(a16.slot(1)),
        format_hex_upper(a16.slot(2)),
        format_hex_upper(a16.slot(3)),
        format_hex_upper(a16.slot(4)),
        format_hex_upper(a16.slot(5)),
        format_hex_upper(a16.slot(6)),
        format_hex_upper(a16.slot(7)),
        format_hex_upper(a16.slot(8)),
        format_hex_upper(a16.slot(9)),
        format_hex_upper(a16.slot(10)),
        format_hex_upper(a16.slot(11)),
        format_hex_upper(a16.slot(12)),
        format_hex_upper(a16.slot(13)),
        format_hex_upper(a16.slot(14)),
        format_hex_upper(a16.slot(15)),
    )
}

/// Emit a Ghostty theme configuration snippet for `tokens`.
#[must_use]
pub fn ghostty_theme_conf(tokens: &SemanticTokens) -> String {
    let a16 = tokens.ansi16_palette();
    let mut out = String::with_capacity(512);
    let _ = writeln!(
        out,
        "# Collet Ghostty theme ({})",
        tokens.id.canonical_name()
    );
    let _ = writeln!(out, "background = {}", format_hex(a16.background));
    let _ = writeln!(out, "foreground = {}", format_hex(a16.foreground));
    let _ = writeln!(out, "cursor-color = {}", format_hex(a16.cursor));
    let _ = writeln!(
        out,
        "selection-background = {}",
        format_hex(a16.selection_bg)
    );
    let _ = writeln!(out, "selection-foreground = {}", format_hex(a16.foreground));
    for (idx, &rgb) in a16.slots.iter().enumerate() {
        let _ = writeln!(out, "palette = {idx}={}", format_hex(rgb));
    }
    out
}

/// Emit an Alacritty TOML color table snippet for `tokens`.
#[must_use]
pub fn alacritty_theme_toml(tokens: &SemanticTokens) -> String {
    let a16 = tokens.ansi16_palette();
    format!(
        "# Collet Alacritty theme ({})\n\
         [colors.primary]\n\
         background = \"{}\"\n\
         foreground = \"{}\"\n\n\
         [colors.cursor]\n\
         text = \"{}\"\n\
         cursor = \"{}\"\n\n\
         [colors.selection]\n\
         text = \"{}\"\n\
         background = \"{}\"\n\n\
         [colors.normal]\n\
         black = \"{}\"\n\
         red = \"{}\"\n\
         green = \"{}\"\n\
         yellow = \"{}\"\n\
         blue = \"{}\"\n\
         magenta = \"{}\"\n\
         cyan = \"{}\"\n\
         white = \"{}\"\n\n\
         [colors.bright]\n\
         black = \"{}\"\n\
         red = \"{}\"\n\
         green = \"{}\"\n\
         yellow = \"{}\"\n\
         blue = \"{}\"\n\
         magenta = \"{}\"\n\
         cyan = \"{}\"\n\
         white = \"{}\"\n",
        tokens.id.canonical_name(),
        format_hex(a16.background),
        format_hex(a16.foreground),
        format_hex(a16.background),
        format_hex(a16.cursor),
        format_hex(a16.foreground),
        format_hex(a16.selection_bg),
        format_hex(a16.slot(0)),
        format_hex(a16.slot(1)),
        format_hex(a16.slot(2)),
        format_hex(a16.slot(3)),
        format_hex(a16.slot(4)),
        format_hex(a16.slot(5)),
        format_hex(a16.slot(6)),
        format_hex(a16.slot(7)),
        format_hex(a16.slot(8)),
        format_hex(a16.slot(9)),
        format_hex(a16.slot(10)),
        format_hex(a16.slot(11)),
        format_hex(a16.slot(12)),
        format_hex(a16.slot(13)),
        format_hex(a16.slot(14)),
        format_hex(a16.slot(15)),
    )
}

/// Emit live `OSC 4` (slots `0..=15`), `OSC 10` (fg), `OSC 11` (bg), and `OSC 12` (cursor)
/// escape sequences to dynamically apply the palette in compatible terminals.
#[must_use]
pub fn osc_palette_sequences(tokens: &SemanticTokens) -> String {
    let a16 = tokens.ansi16_palette();
    let mut out = String::with_capacity(512);
    for (idx, &rgb) in a16.slots.iter().enumerate() {
        let _ = write!(
            out,
            "\x1b]4;{idx};rgb:{:02x}/{:02x}/{:02x}\x07",
            rgb.r, rgb.g, rgb.b
        );
    }
    let _ = write!(out, "\x1b]10;{}\x07", format_hex(a16.foreground));
    let _ = write!(out, "\x1b]11;{}\x07", format_hex(a16.background));
    let _ = write!(out, "\x1b]12;{}\x07", format_hex(a16.cursor));
    out
}
