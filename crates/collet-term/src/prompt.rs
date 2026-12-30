//! Readline `\x01...\x02` non-printing prompt framing with exact visible width tracking
//! (RFC-0001 §3.1, §4.4).

use crate::caps::ColorTier;
use crate::sanitize::sanitize;
use crate::tokens::SgrStyle;
use crate::width::display_width_sanitized;

/// Readline `RL_PROMPT_START_IGNORE` byte (`\x01`).
pub const RL_PROMPT_START_IGNORE: char = '\x01';
/// Readline `RL_PROMPT_END_IGNORE` byte (`\x02`).
pub const RL_PROMPT_END_IGNORE: char = '\x02';

/// Completed Bash prompt string paired with its exact visible terminal column width.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptOutput {
    /// Raw prompt string ready for `PS1`, with all SGR escapes wrapped in `\x01...\x02`.
    pub raw: String,
    /// Exact printable display width excluding non-printing Readline spans.
    pub visible_width: usize,
}

/// Typed Readline prompt builder guaranteeing balanced, non-nested `\x01...\x02` framing.
#[derive(Debug, Clone, Default)]
pub struct PromptBuilder {
    buf: String,
    visible_width: usize,
}

impl PromptBuilder {
    /// Create an empty prompt builder.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            buf: String::new(),
            visible_width: 0,
        }
    }

    /// Sanitize `text` and append it as visible prompt content.
    pub fn push_text(&mut self, text: &str) {
        let clean = sanitize(text);
        self.visible_width = self
            .visible_width
            .saturating_add(display_width_sanitized(&clean));
        self.buf.push_str(&clean);
    }

    /// Append a non-printing escape sequence strictly wrapped in `\x01...\x02`.
    ///
    /// Any embedded `\x01` or `\x02` bytes in `seq` are stripped so framing can never
    /// become unbalanced or nested.
    pub fn push_raw_escape(&mut self, seq: &str) {
        let mut filtered = String::with_capacity(seq.len());
        for ch in seq.chars() {
            if ch != RL_PROMPT_START_IGNORE && ch != RL_PROMPT_END_IGNORE {
                filtered.push(ch);
            }
        }
        if filtered.is_empty() {
            return;
        }
        self.buf.push(RL_PROMPT_START_IGNORE);
        self.buf.push_str(&filtered);
        self.buf.push(RL_PROMPT_END_IGNORE);
    }

    /// Append an SGR style sequence wrapped in `\x01...\x02` according to `tier`.
    pub fn push_sgr(&mut self, style: SgrStyle, tier: ColorTier) {
        let mut seq = String::new();
        style.write_sgr(tier, &mut seq);
        self.push_raw_escape(&seq);
    }

    /// Append an SGR reset (`\x1b[0m`) wrapped in `\x01...\x02`.
    pub fn push_reset(&mut self, tier: ColorTier) {
        if tier != ColorTier::NoColor {
            self.push_raw_escape("\x1b[0m");
        }
    }

    /// Append sanitized `text` wrapped in `style` and followed by a reset.
    pub fn push_styled(&mut self, text: &str, style: SgrStyle, tier: ColorTier) {
        let mut seq = String::new();
        style.write_sgr(tier, &mut seq);
        let styled = !seq.is_empty();
        if styled {
            self.push_raw_escape(&seq);
        }
        self.push_text(text);
        if styled {
            self.push_raw_escape("\x1b[0m");
        }
    }

    /// Current accumulated printable column width.
    #[must_use]
    pub const fn visible_width(&self) -> usize {
        self.visible_width
    }

    /// Consume the builder and return the framed prompt and its exact visible width.
    #[must_use]
    pub fn finish(self) -> PromptOutput {
        PromptOutput {
            raw: self.buf,
            visible_width: self.visible_width,
        }
    }
}

/// Strip `\x01...\x02` Readline non-printing spans, validating framing integrity.
///
/// Returns `None` if `\x01`/`\x02` delimiters are unbalanced or nested, or if an
/// `ESC` (`\x1b`) character appears outside a `[\x01, \x02]` span.
#[must_use]
pub fn strip_readline_ignored(raw: &str) -> Option<String> {
    let mut visible = String::with_capacity(raw.len());
    let mut in_ignore = false;
    for ch in raw.chars() {
        if ch == RL_PROMPT_START_IGNORE {
            if in_ignore {
                return None;
            }
            in_ignore = true;
        } else if ch == RL_PROMPT_END_IGNORE {
            if !in_ignore {
                return None;
            }
            in_ignore = false;
        } else if !in_ignore {
            if ch == '\x1b' {
                return None;
            }
            visible.push(ch);
        }
    }
    if in_ignore { None } else { Some(visible) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::{PaletteId, SemanticTokens};

    #[test]
    fn prompt_builder_balances_escapes_and_tracks_exact_width() {
        let tokens = SemanticTokens::for_palette(PaletteId::ColletDark);
        let mut pb = PromptBuilder::new();
        pb.push_styled(
            "collet",
            SgrStyle::fg(tokens.accents.focus).with_bold(),
            ColorTier::TrueColor,
        );
        pb.push_text(" 漢字\x1b[31m ");
        pb.push_styled("❯ ", SgrStyle::fg(tokens.accents.ok), ColorTier::TrueColor);
        let out = pb.finish();
        let stripped = strip_readline_ignored(&out.raw).expect("balanced framing");
        assert_eq!(stripped, "collet 漢字 ❯ ");
        assert_eq!(out.visible_width, display_width_sanitized(&stripped));
        assert_eq!(out.visible_width, 6 + 1 + 4 + 1 + 2);
    }

    #[test]
    fn strip_rejects_unframed_esc_and_unbalanced_markers() {
        assert!(strip_readline_ignored("\x1b[31mhi").is_none());
        assert!(strip_readline_ignored("\x01\x1b[31m").is_none());
        assert!(strip_readline_ignored("\x01\x01\x02\x02").is_none());
        assert!(strip_readline_ignored("ok\x02").is_none());
    }
}
