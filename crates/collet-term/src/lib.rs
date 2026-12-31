//! Tier 0 pure terminal foundation crate (RFC-0001 §3.1, RFC-0005).
//!
//! Locked at `effects = []` and `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

pub mod bridges;
pub mod caps;
pub mod contrast;
mod palettes;
pub mod prompt;
pub mod redact;
mod redact_ansi;
pub mod sanitize;
pub mod sgr;
pub mod tokens;
pub mod vt_line;
pub mod width;

pub use caps::{ColorTier, TermCaps, TermEnv};
pub use contrast::{
    Ansi16Palette, MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, ansi16_palette_contrast_ok,
    format_hex, format_hex_upper, format_sgr_rgb, relative_luminance_millionths,
    srgb_channel_linear_millionths, wada_palette_audit, wcag_contrast_x100,
};
pub use prompt::{
    PromptBuilder, PromptOutput, RL_PROMPT_END_IGNORE, RL_PROMPT_START_IGNORE,
    strip_readline_ignored,
};
pub use redact::{
    PersistDecision, REDACTED_MARKER, RedactOutcome, decide_persist, is_ignorespace_or_empty,
    is_provider_secret_token, is_sensitive_key_name, redact_ansi_bytes, redact_command,
};
pub use sanitize::{
    is_forbidden_control, sanitize, sanitize_expand_tabs, sanitize_with_placeholder,
};
pub use sgr::{StyleRun, has_ansi_sgr, has_man_overstrike, parse_man_overstrike, parse_safe_sgr};
pub use tokens::{
    AccentTokens, InkTokens, ModeTokens, PaletteId, PlaneTokens, Rgb, SemanticTokens, SgrStyle,
    SyntaxTokens, TermColor, rgb_to_ansi16, rgb_to_ansi256,
};
pub use vt_line::{VtLineProjector, project_vt_lines, strip_vt_bytes};
pub use width::{
    TabWidth, char_cell_width, display_width, display_width_sanitized, display_width_with_tabs,
    grapheme_width, next_tab_stop,
};
