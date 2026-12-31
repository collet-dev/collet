//! Declarative CLI specification data model, validation, and theme/color precedence helpers
//! (RFC-0011 §2.1, §2.3, §2.7; ADR-0002).

use std::collections::BTreeSet;

use collet_term::{ColorTier, PaletteId};

/// Canonical palette names list matching [`PaletteId::ALL`] in exact order.
pub const PALETTE_HELP_LIST: &str =
    "strop-copper|alder-olive|alder-dark|collet-dark|alder-light|collet-light|ansi-inherited";

/// Unique per-command flag identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FlagId(pub u16);

/// Help section grouping for flags (RFC-0011 §2.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HelpGroup {
    Mode,
    Option,
    Output,
    Global,
}

/// Closed set of typed value validators supported by `collet-cli`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    Int { min: i64, max: i64 },
    UInt { min: u64, max: u64 },
    Enum(&'static [&'static str]),
    Path,
    Text,
    Palette,
}

impl ValueKind {
    /// Human-readable expectation phrase used in invalid-value diagnostics.
    #[must_use]
    pub fn expected_label(self) -> String {
        match self {
            Self::Int { min, max } => {
                if min == i64::MIN && max == i64::MAX {
                    "an integer".to_string()
                } else {
                    format!("integer in {min}..={max}")
                }
            }
            Self::UInt { min, max } => {
                if min == 0 && max == u64::MAX {
                    "a non-negative integer".to_string()
                } else {
                    format!("integer in {min}..={max}")
                }
            }
            Self::Enum(vals) => vals.join("|"),
            Self::Path => "a file path".to_string(),
            Self::Text => "a text value".to_string(),
            Self::Palette => PALETTE_HELP_LIST.to_string(),
        }
    }
}

/// Whether a flag takes no value, a required value, or an `=`-attached optional value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueSpec {
    None,
    Required(ValueKind),
    Optional(ValueKind),
}

/// Declarative specification for one CLI flag (`8` fields <= 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagSpec {
    pub id: FlagId,
    pub long: &'static str,
    pub short: Option<char>,
    pub aliases: &'static [&'static str],
    pub value: ValueSpec,
    pub value_name: &'static str,
    pub help: &'static str,
    pub group: HelpGroup,
}

/// Declarative specification for one positional argument (`4` fields <= 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArgSpec {
    pub name: &'static str,
    pub help: &'static str,
    pub multiple: bool,
    pub required: bool,
}

/// One usage example line rendered in `EXAMPLES`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExampleSpec {
    pub cmd: &'static str,
    pub desc: &'static str,
}

/// One environment variable documented in `ENVIRONMENT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnvSpec {
    pub name: &'static str,
    pub help: &'static str,
}

/// One exit status code documented in `EXIT STATUS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitSpec {
    pub code: i32,
    pub help: &'static str,
}

/// Declarative specification for a command or subcommand (`10` fields <= 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
    pub name: &'static str,
    pub about: &'static str,
    pub usage: &'static [&'static str],
    pub flags: &'static [FlagSpec],
    pub args: &'static [ArgSpec],
    pub subcommands: &'static [CommandSpec],
    pub examples: &'static [ExampleSpec],
    pub env_vars: &'static [EnvSpec],
    pub exit_codes: &'static [ExitSpec],
    pub completes_git_refs: bool,
}

/// Alias for recursive subcommand specifications.
pub type SubcommandSpec = CommandSpec;

/// Color output policy for `--color <auto|always|never>` and `--no-color`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ColorChoice {
    #[default]
    Auto,
    Always,
    Never,
}

impl ColorChoice {
    /// Parse `--color` value (`auto | always | never`).
    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(Self::Auto),
            "always" => Some(Self::Always),
            "never" => Some(Self::Never),
            _ => None,
        }
    }

    /// Resolve final [`ColorTier`] from `--color`, `--no-color`, and detected terminal tier.
    #[must_use]
    pub const fn resolve_tier(self, no_color_flag: bool, detected: ColorTier) -> ColorTier {
        if no_color_flag || matches!(self, Self::Never) {
            ColorTier::NoColor
        } else if matches!(self, Self::Always) && matches!(detected, ColorTier::NoColor) {
            ColorTier::Ansi256
        } else {
            detected
        }
    }
}

/// Resolve theme environment precedence (RFC-0011 §2.7, ADR-0002):
/// tool-specific env > `COLLET_THEME` > deprecated `COLLET_PALETTE` > `ALDER_THEME`.
#[must_use]
pub fn resolve_env_theme<'a>(
    tool_theme: Option<&'a str>,
    collet_theme: Option<&'a str>,
    collet_palette: Option<&'a str>,
    alder_theme: Option<&'a str>,
) -> Option<&'a str> {
    tool_theme
        .filter(|s| !s.is_empty())
        .or_else(|| collet_theme.filter(|s| !s.is_empty()))
        .or_else(|| collet_palette.filter(|s| !s.is_empty()))
        .or_else(|| alder_theme.filter(|s| !s.is_empty()))
}

/// Resolve a nested subcommand specification by name path (empty path returns `spec`).
#[must_use]
pub fn find_subcommand<'a>(spec: &'a CommandSpec, path: &[&str]) -> Option<&'a CommandSpec> {
    let mut cur = spec;
    for &seg in path {
        cur = cur.subcommands.iter().find(|s| s.name == seg)?;
    }
    Some(cur)
}

/// Structural defect caught by [`check_spec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecDefect {
    DuplicateFlagId { cmd: String, id: FlagId },
    DuplicateLong { cmd: String, name: String },
    DuplicateShort { cmd: String, short: char },
    DuplicateSubcommand { cmd: String, name: String },
    EmptyHelp { cmd: String, flag: String },
    AliasCollision { cmd: String, alias: String },
}

/// Validate a [`CommandSpec`] tree for duplicate IDs, names, shorts, alias collisions, and empty help.
pub fn check_spec(spec: &CommandSpec) -> Result<(), SpecDefect> {
    check_spec_with_prefix(spec, spec.name)
}

fn check_spec_with_prefix(spec: &CommandSpec, prefix: &str) -> Result<(), SpecDefect> {
    let mut ids = BTreeSet::new();
    let mut longs = BTreeSet::new();
    let mut shorts = BTreeSet::new();

    for f in spec.flags {
        if f.help.trim().is_empty() {
            return Err(SpecDefect::EmptyHelp {
                cmd: prefix.to_string(),
                flag: f.long.to_string(),
            });
        }
        if !ids.insert(f.id) {
            return Err(SpecDefect::DuplicateFlagId {
                cmd: prefix.to_string(),
                id: f.id,
            });
        }
        if !longs.insert(f.long) {
            return Err(SpecDefect::DuplicateLong {
                cmd: prefix.to_string(),
                name: f.long.to_string(),
            });
        }
        if let Some(sh) = f.short
            && !shorts.insert(sh)
        {
            return Err(SpecDefect::DuplicateShort {
                cmd: prefix.to_string(),
                short: sh,
            });
        }
    }

    for f in spec.flags {
        for &alias in f.aliases {
            if !longs.insert(alias) {
                return Err(SpecDefect::AliasCollision {
                    cmd: prefix.to_string(),
                    alias: alias.to_string(),
                });
            }
        }
    }

    let mut sub_names = BTreeSet::new();
    for sub in spec.subcommands {
        if !sub_names.insert(sub.name) {
            return Err(SpecDefect::DuplicateSubcommand {
                cmd: prefix.to_string(),
                name: sub.name.to_string(),
            });
        }
        let child_prefix = format!("{prefix} {}", sub.name);
        check_spec_with_prefix(sub, &child_prefix)?;
    }
    Ok(())
}

/// Verify that a palette string is accepted by [`PaletteId::from_name`].
#[must_use]
pub fn is_valid_palette(val: &str) -> bool {
    PaletteId::from_name(val).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_help_list_matches_palette_id_all_exactly() {
        let joined: Vec<&str> = PaletteId::ALL.iter().map(|p| p.canonical_name()).collect();
        assert_eq!(PALETTE_HELP_LIST, joined.join("|"));
        for name in joined {
            assert!(is_valid_palette(name), "help palette '{name}' rejected");
        }
    }

    #[test]
    fn env_theme_precedence_prefers_tool_then_collet_theme_then_legacy_palette() {
        assert_eq!(
            resolve_env_theme(Some("a"), Some("b"), Some("c"), Some("d")),
            Some("a")
        );
        assert_eq!(
            resolve_env_theme(None, Some("b"), Some("c"), Some("d")),
            Some("b")
        );
        assert_eq!(
            resolve_env_theme(None, Some(""), Some("c"), Some("d")),
            Some("c")
        );
        assert_eq!(resolve_env_theme(None, None, None, Some("d")), Some("d"));
        assert_eq!(resolve_env_theme(None, None, None, None), None);
    }
}
