//! Pure terminal capability and color-tier resolution (RFC-0001 §3.1).
//!
//! Edge binaries capture environment facts into [`TermEnv`] at `#[tauten::startup]`
//! and pass them into [`TermCaps::detect`], keeping `collet-term` strictly `effects = []`.

use crate::tokens::PaletteId;

/// Resolved terminal color capability tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ColorTier {
    /// `NO_COLOR` set, `TERM=dumb`, or non-TTY output.
    NoColor,
    /// Standard 16-color ANSI palette.
    Ansi16,
    /// 256-color xterm indexed palette.
    Ansi256,
    /// 24-bit RGB truecolor (`COLORTERM=truecolor` or `24bit`).
    TrueColor,
}

/// Plain environment snapshot supplied by a `#[tauten::startup]` edge binary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TermEnv<'a> {
    /// Whether `NO_COLOR` is present and non-empty (per `no-color.org`).
    pub no_color: bool,
    /// Value of `TERM`, if set.
    pub term: Option<&'a str>,
    /// Value of `COLORTERM`, if set.
    pub colorterm: Option<&'a str>,
    /// Whether the target terminal output is an interactive TTY.
    pub is_tty: bool,
    /// Optional theme hint (`ALDER_THEME` or `COLLET_THEME`).
    pub alder_theme: Option<&'a str>,
}

/// Detected terminal presentation capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermCaps {
    /// Resolved ANSI color tier.
    pub color_tier: ColorTier,
    /// Whether output targets an interactive TTY.
    pub is_tty: bool,
    /// Whether `DECSET 2026` synchronized updates are safe to emit.
    pub sync_output: bool,
    /// Whether Kitty CSI-u keyboard protocol decoding is expected.
    pub kitty_keyboard: bool,
    /// Preferred semantic palette for this terminal environment.
    pub preferred_palette: PaletteId,
}

fn eq_ascii_ignore_case(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn contains_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || n.len() > h.len() {
        return n.is_empty();
    }
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

fn detect_color_tier(env: &TermEnv<'_>) -> ColorTier {
    if env.no_color || !env.is_tty {
        return ColorTier::NoColor;
    }
    if let Some(term) = env.term
        && (eq_ascii_ignore_case(term, "dumb") || term.is_empty())
    {
        return ColorTier::NoColor;
    }
    if let Some(ct) = env.colorterm
        && (contains_ascii_ignore_case(ct, "truecolor") || contains_ascii_ignore_case(ct, "24bit"))
    {
        return ColorTier::TrueColor;
    }
    if let Some(term) = env.term
        && (contains_ascii_ignore_case(term, "256color")
            || contains_ascii_ignore_case(term, "direct"))
    {
        return ColorTier::Ansi256;
    }
    ColorTier::Ansi16
}

fn detect_palette(env: &TermEnv<'_>, tier: ColorTier) -> PaletteId {
    if let Some(hint) = env.alder_theme {
        if eq_ascii_ignore_case(hint, "alder-light") || eq_ascii_ignore_case(hint, "light") {
            return PaletteId::AlderLight;
        }
        if eq_ascii_ignore_case(hint, "alder-dark") || eq_ascii_ignore_case(hint, "alder") {
            return PaletteId::AlderDark;
        }
        if eq_ascii_ignore_case(hint, "collet-light") {
            return PaletteId::ColletLight;
        }
        if eq_ascii_ignore_case(hint, "strop") || eq_ascii_ignore_case(hint, "copper") {
            return PaletteId::StropCopper;
        }
        if eq_ascii_ignore_case(hint, "ansi") || eq_ascii_ignore_case(hint, "inherited") {
            return PaletteId::AnsiInherited;
        }
    }
    match tier {
        ColorTier::TrueColor | ColorTier::Ansi256 => PaletteId::ColletDark,
        ColorTier::Ansi16 | ColorTier::NoColor => PaletteId::AnsiInherited,
    }
}

fn supports_kitty_kb(term: Option<&str>) -> bool {
    match term {
        Some(t) => {
            contains_ascii_ignore_case(t, "kitty")
                || contains_ascii_ignore_case(t, "ghostty")
                || contains_ascii_ignore_case(t, "wezterm")
                || contains_ascii_ignore_case(t, "foot")
                || contains_ascii_ignore_case(t, "alacritty")
        }
        None => false,
    }
}

impl TermCaps {
    /// Detect terminal capabilities purely from an edge-supplied [`TermEnv`].
    #[must_use]
    pub fn detect(env: &TermEnv<'_>) -> Self {
        let color_tier = detect_color_tier(env);
        let preferred_palette = detect_palette(env, color_tier);
        let dumb = env.term.is_some_and(|t| eq_ascii_ignore_case(t, "dumb"));
        Self {
            color_tier,
            is_tty: env.is_tty,
            sync_output: env.is_tty && !dumb,
            kitty_keyboard: env.is_tty && supports_kitty_kb(env.term),
            preferred_palette,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_color_and_dumb_force_no_color() {
        let caps = TermCaps::detect(&TermEnv {
            no_color: true,
            term: Some("xterm-256color"),
            colorterm: Some("truecolor"),
            is_tty: true,
            alder_theme: None,
        });
        assert_eq!(caps.color_tier, ColorTier::NoColor);

        let dumb = TermCaps::detect(&TermEnv {
            no_color: false,
            term: Some("dumb"),
            colorterm: Some("truecolor"),
            is_tty: true,
            alder_theme: None,
        });
        assert_eq!(dumb.color_tier, ColorTier::NoColor);
        assert!(!dumb.sync_output);
    }

    #[test]
    fn detects_truecolor_256_and_16_tiers() {
        let tc = TermCaps::detect(&TermEnv {
            no_color: false,
            term: Some("xterm-ghostty"),
            colorterm: Some("truecolor"),
            is_tty: true,
            alder_theme: Some("alder-dark"),
        });
        assert_eq!(tc.color_tier, ColorTier::TrueColor);
        assert_eq!(tc.preferred_palette, PaletteId::AlderDark);
        assert!(tc.kitty_keyboard);

        let c256 = TermCaps::detect(&TermEnv {
            no_color: false,
            term: Some("tmux-256color"),
            colorterm: None,
            is_tty: true,
            alder_theme: None,
        });
        assert_eq!(c256.color_tier, ColorTier::Ansi256);

        let c16 = TermCaps::detect(&TermEnv {
            no_color: false,
            term: Some("linux"),
            colorterm: None,
            is_tty: true,
            alder_theme: None,
        });
        assert_eq!(c16.color_tier, ColorTier::Ansi16);
        assert_eq!(c16.preferred_palette, PaletteId::AnsiInherited);
    }
}
