//! Canonical Collet command specifications and completion export (RFC-0011 §2.1, §2.8).

use crate::model::CommandSpec;

pub use crate::spec_gauge::{GAUGE_SPEC, gauge_flags};
pub use crate::spec_reel::{REEL_SPEC, reel_flags};
pub use crate::spec_seam::{SEAM_SPEC, seam_flags};
pub use crate::spec_stride::{STRIDE_SPEC, stride_flags};

/// All declarative Tier 1 Collet specifications shipped in `collet-cli`.
pub const ALL_SPECS: &[&CommandSpec] = &[&GAUGE_SPEC, &SEAM_SPEC, &STRIDE_SPEC, &REEL_SPEC];

/// One generated completion candidate label and description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionEntry {
    pub label: String,
    pub desc: &'static str,
}

/// Generated completion specification derived directly from a [`CommandSpec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedCompletionSpec {
    pub name: &'static str,
    pub subcommands: Vec<CompletionEntry>,
    pub flags: Vec<CompletionEntry>,
    pub completes_git_refs: bool,
}

/// Look up a canonical Collet [`CommandSpec`] by binary name.
#[must_use]
pub fn lookup_command_spec(name: &str) -> Option<&'static CommandSpec> {
    match name {
        "gauge" => Some(&GAUGE_SPEC),
        "seam" => Some(&SEAM_SPEC),
        "stride" => Some(&STRIDE_SPEC),
        "reel" => Some(&REEL_SPEC),
        _ => None,
    }
}

/// Generate completion specifications for every Collet instrument directly from [`ALL_SPECS`].
#[must_use]
pub fn to_completion_specs() -> Vec<GeneratedCompletionSpec> {
    ALL_SPECS
        .iter()
        .map(|spec| completion_from_spec(spec))
        .collect()
}

pub(crate) struct LiteSub {
    pub name: &'static str,
    pub about: &'static str,
    pub flag_groups: &'static [&'static [crate::model::FlagSpec]],
}

/// Lightweight completion lookup projecting directly off `const` flag slices so `libstride.so`
/// dead-strips unused `CommandSpec` help sections (`usage`, `examples`, `env_vars`, `exit_codes`).
#[must_use]
pub fn completion_for_command(name: &str) -> Option<GeneratedCompletionSpec> {
    match name {
        "gauge" => Some(build_completion_lite(
            "gauge",
            crate::spec_gauge::GAUGE_COMPLETION_SUBS,
            GAUGE_SPEC.flags,
            GAUGE_SPEC.completes_git_refs,
        )),
        "seam" => Some(build_completion_lite(
            "seam",
            &[],
            SEAM_SPEC.flags,
            SEAM_SPEC.completes_git_refs,
        )),
        "stride" => Some(build_completion_lite(
            "stride",
            crate::spec_stride::STRIDE_COMPLETION_SUBS,
            STRIDE_SPEC.flags,
            STRIDE_SPEC.completes_git_refs,
        )),
        "reel" => Some(build_completion_lite(
            "reel",
            crate::spec_reel::REEL_COMPLETION_SUBS,
            REEL_SPEC.flags,
            REEL_SPEC.completes_git_refs,
        )),
        _ => None,
    }
}

fn build_completion_lite(
    name: &'static str,
    subs: &'static [LiteSub],
    top_flags: &'static [crate::model::FlagSpec],
    completes_git_refs: bool,
) -> GeneratedCompletionSpec {
    let subcommands: Vec<CompletionEntry> = subs
        .iter()
        .map(|s| CompletionEntry {
            label: s.name.to_string(),
            desc: s.about,
        })
        .collect();
    let mut flags = Vec::new();
    push_unique_flags(top_flags, &mut flags);
    for sub in subs {
        for grp in sub.flag_groups {
            push_unique_flags(grp, &mut flags);
        }
    }
    GeneratedCompletionSpec {
        name,
        subcommands,
        flags,
        completes_git_refs,
    }
}

/// Build completion entries for a specific [`CommandSpec`] (aggregating unique flags across
/// the command and its subcommands so top-level and subcommand flags stay complete).
#[must_use]
pub fn completion_from_spec(spec: &CommandSpec) -> GeneratedCompletionSpec {
    build_completion(
        spec.name,
        spec.subcommands,
        spec.flags,
        spec.completes_git_refs,
    )
}

fn build_completion(
    name: &'static str,
    subs: &'static [CommandSpec],
    top_flags: &'static [crate::model::FlagSpec],
    completes_git_refs: bool,
) -> GeneratedCompletionSpec {
    let subcommands: Vec<CompletionEntry> = subs
        .iter()
        .map(|s| CompletionEntry {
            label: s.name.to_string(),
            desc: s.about,
        })
        .collect();

    let mut flags = Vec::new();
    push_unique_flags(top_flags, &mut flags);
    for sub in subs {
        collect_flags_recursive(sub, &mut flags);
    }

    GeneratedCompletionSpec {
        name,
        subcommands,
        flags,
        completes_git_refs,
    }
}

fn push_unique_flags(flags: &'static [crate::model::FlagSpec], out: &mut Vec<CompletionEntry>) {
    for f in flags {
        if !out
            .iter()
            .any(|e| e.label.strip_prefix("--") == Some(f.long))
        {
            let mut label = String::with_capacity(f.long.len().saturating_add(2));
            label.push_str("--");
            label.push_str(f.long);
            out.push(CompletionEntry {
                label,
                desc: f.help,
            });
        }
    }
}

fn collect_flags_recursive(spec: &CommandSpec, out: &mut Vec<CompletionEntry>) {
    push_unique_flags(spec.flags, out);
    for sub in spec.subcommands {
        collect_flags_recursive(sub, out);
    }
}

#[cfg(test)]
mod tests {
    use collet_term::{ColorTier, PaletteId, SemanticTokens};

    use super::*;
    use crate::help::render_help_path;
    use crate::model::check_spec;

    #[test]
    fn all_collet_specs_pass_check_spec_and_cover_help_and_completions() {
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let generated = to_completion_specs();
        assert_eq!(generated.len(), ALL_SPECS.len());

        for spec in ALL_SPECS {
            assert_eq!(
                completion_for_command(spec.name),
                Some(completion_from_spec(spec)),
                "lite completion projection drifted from {} CommandSpec",
                spec.name
            );
            assert_eq!(
                check_spec(spec),
                Ok(()),
                "spec '{}' failed check_spec",
                spec.name
            );
            let help_plain = render_help_path(spec, &[], 80, &tokens, ColorTier::NoColor);
            assert!(
                !help_plain.contains('\x1b'),
                "NoColor help leaked ANSI for '{}'",
                spec.name
            );
            for f in spec.flags {
                let long_needle = format!("--{}", f.long);
                assert!(
                    help_plain.contains(&long_needle),
                    "flag {long_needle} missing from {} --help",
                    spec.name
                );
            }
            for sub in spec.subcommands {
                assert!(
                    help_plain.contains(sub.name),
                    "subcommand {} missing from {} --help",
                    sub.name,
                    spec.name
                );
                let sub_help = render_help_path(spec, &[sub.name], 80, &tokens, ColorTier::NoColor);
                for f in sub.flags {
                    let long_needle = format!("--{}", f.long);
                    assert!(
                        sub_help.contains(&long_needle),
                        "flag {long_needle} missing from {} {} --help",
                        spec.name,
                        sub.name
                    );
                }
            }
        }
    }
}
