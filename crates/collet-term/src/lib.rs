//! Tier 0 pure terminal foundation crate (RFC-0001 §3.1).
//!
//! Locked at `effects = []` and `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

pub mod caps;
pub mod prompt;
pub mod sanitize;
pub mod tokens;
pub mod width;

pub use caps::{ColorTier, TermCaps, TermEnv};
pub use prompt::{
    PromptBuilder, PromptOutput, RL_PROMPT_END_IGNORE, RL_PROMPT_START_IGNORE,
    strip_readline_ignored,
};
pub use sanitize::{
    is_forbidden_control, sanitize, sanitize_expand_tabs, sanitize_with_placeholder,
};
pub use tokens::{
    AccentTokens, InkTokens, PaletteId, PlaneTokens, Rgb, SemanticTokens, SgrStyle, TermColor,
    rgb_to_ansi16, rgb_to_ansi256,
};
pub use width::{
    TabWidth, char_cell_width, display_width, display_width_sanitized, display_width_with_tabs,
    grapheme_width, next_tab_stop,
};
