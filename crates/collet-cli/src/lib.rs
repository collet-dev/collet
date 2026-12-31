//! Pure declarative CLI grammar, argument parser, Carbon Canon help renderer,
//! and generated completion specification provider for Collet instruments (RFC-0011, ADR-0002).
//!
//! Locked at `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

#![forbid(unsafe_code)]

pub mod error;
pub mod help;
pub mod model;
pub mod parse;
pub mod spec_gauge;
pub mod spec_reel;
pub mod spec_seam;
pub mod spec_stride;
pub mod specs;

pub use error::{UsageError, levenshtein};
pub use help::{render_help, render_help_path, render_version};
pub use model::{
    ArgSpec, ColorChoice, CommandSpec, EnvSpec, ExampleSpec, ExitSpec, FlagId, FlagSpec, HelpGroup,
    PALETTE_HELP_LIST, SpecDefect, SubcommandSpec, ValueKind, ValueSpec, check_spec,
    find_subcommand, resolve_env_theme,
};
pub use parse::{ParseAction, Parsed, parse};
pub use specs::{
    ALL_SPECS, CompletionEntry, GAUGE_SPEC, GeneratedCompletionSpec, REEL_SPEC, SEAM_SPEC,
    STRIDE_SPEC, gauge_flags, lookup_command_spec, reel_flags, seam_flags, stride_flags,
    to_completion_specs,
};
