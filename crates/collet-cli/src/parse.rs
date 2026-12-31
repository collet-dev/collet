//! Pure zero-panic CLI argument parser, Levenshtein typo suggester, and canonical argv
//! round-tripper (RFC-0011 §2.2, §2.5, §3).

use crate::error::{UsageError, cmd_path_label, unknown_command_err, unknown_option_err};
use crate::model::{
    CommandSpec, FlagId, FlagSpec, ValueKind, ValueSpec, find_subcommand, is_valid_palette,
};

/// Top-level outcome of [`parse`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseAction {
    /// Execute command with typed parsed arguments.
    Run(Parsed),
    /// Print help for the resolved subcommand path (empty = top-level) and exit `0`.
    Help(Vec<&'static str>),
    /// Print `<tool> <version>` and exit `0`.
    Version,
}

/// Parsed flags, subcommand path, positionals, and post-`--` arguments (`4` fields <= 12).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    subcommand_path: Vec<&'static str>,
    flags: Vec<(FlagId, Option<String>)>,
    positionals: Vec<String>,
    after_dashdash: Vec<String>,
}

impl Parsed {
    /// Return the first subcommand name, if any.
    #[must_use]
    pub fn subcommand(&self) -> Option<&'static str> {
        self.subcommand_path.first().copied()
    }

    /// Return the full matched subcommand path (e.g. `["jump", "query"]`).
    #[must_use]
    pub fn subcommand_path(&self) -> &[&'static str] {
        &self.subcommand_path
    }

    /// Check whether `id` was provided at least once.
    #[must_use]
    pub fn has(&self, id: FlagId) -> bool {
        self.flags.iter().any(|(fid, _)| *fid == id)
    }

    /// Return the last string value supplied for `id`, if any.
    #[must_use]
    pub fn value(&self, id: FlagId) -> Option<&str> {
        self.flags
            .iter()
            .rev()
            .find(|(fid, _)| *fid == id)
            .and_then(|(_, v)| v.as_deref())
    }

    /// Return all values supplied for `id` in argv order.
    #[must_use]
    pub fn values(&self, id: FlagId) -> Vec<&str> {
        self.flags
            .iter()
            .filter(|(fid, _)| *fid == id)
            .filter_map(|(_, v)| v.as_deref())
            .collect()
    }

    /// Parse the last value for `id` as `u64`.
    #[must_use]
    pub fn u64_val(&self, id: FlagId) -> Option<u64> {
        self.value(id).and_then(|s| s.parse::<u64>().ok())
    }

    /// Parse the last value for `id` as `i64`.
    #[must_use]
    pub fn i64_val(&self, id: FlagId) -> Option<i64> {
        self.value(id).and_then(|s| s.parse::<i64>().ok())
    }

    /// Parse the last value for `id` as `i32`.
    #[must_use]
    pub fn i32_val(&self, id: FlagId) -> Option<i32> {
        self.value(id).and_then(|s| s.parse::<i32>().ok())
    }

    /// Parse the last value for `id` as `u32`.
    #[must_use]
    pub fn u32_val(&self, id: FlagId) -> Option<u32> {
        self.value(id).and_then(|s| s.parse::<u32>().ok())
    }

    /// Parse the last value for `id` as `u16`.
    #[must_use]
    pub fn u16_val(&self, id: FlagId) -> Option<u16> {
        self.value(id).and_then(|s| s.parse::<u16>().ok())
    }

    /// Parse the last value for `id` as `usize`.
    #[must_use]
    pub fn usize_val(&self, id: FlagId) -> Option<usize> {
        self.value(id).and_then(|s| s.parse::<usize>().ok())
    }

    /// Return positional arguments collected before `--`.
    #[must_use]
    pub fn positionals(&self) -> &[String] {
        &self.positionals
    }

    /// Return trailing arguments collected after `--`.
    #[must_use]
    pub fn after_dashdash(&self) -> &[String] {
        &self.after_dashdash
    }

    /// Render this [`Parsed`] back into canonical `argv` tokens (RFC-0011 §3 round-trip check).
    #[must_use]
    pub fn to_canonical_argv(&self, root: &CommandSpec) -> Vec<String> {
        let mut out = Vec::new();
        for &sub in &self.subcommand_path {
            out.push(sub.to_string());
        }
        let active = find_subcommand(root, &self.subcommand_path).unwrap_or(root);
        for (fid, val) in &self.flags {
            if let Some(fspec) = active.flags.iter().find(|f| f.id == *fid) {
                match (fspec.value, val) {
                    (ValueSpec::Optional(_), Some(v)) => out.push(format!("--{}={v}", fspec.long)),
                    (ValueSpec::Required(_), Some(v)) => {
                        out.push(format!("--{}", fspec.long));
                        out.push(v.clone());
                    }
                    _ => out.push(format!("--{}", fspec.long)),
                }
            }
        }
        out.extend(self.positionals.iter().cloned());
        if !self.after_dashdash.is_empty() {
            out.push("--".to_string());
            out.extend(self.after_dashdash.iter().cloned());
        }
        out
    }
}

fn validate_value(
    bin: &'static str,
    flag_display: &str,
    val: &str,
    kind: ValueKind,
) -> Result<(), UsageError> {
    let ok = match kind {
        ValueKind::Int { min, max } => val.parse::<i64>().is_ok_and(|n| n >= min && n <= max),
        ValueKind::UInt { min, max } => val.parse::<u64>().is_ok_and(|n| n >= min && n <= max),
        ValueKind::Enum(allowed) => allowed.contains(&val),
        ValueKind::Palette => is_valid_palette(val),
        ValueKind::Path | ValueKind::Text => true,
    };
    if ok {
        Ok(())
    } else {
        Err(UsageError::new(
            bin,
            format!(
                "invalid value '{val}' for '{flag_display}' (expected {})",
                kind.expected_label()
            ),
        ))
    }
}

fn match_long<'a>(name: &str, flags: &'a [FlagSpec]) -> Option<&'a FlagSpec> {
    flags
        .iter()
        .find(|f| f.long == name || f.aliases.contains(&name))
}

fn match_short(ch: char, flags: &[FlagSpec]) -> Option<&FlagSpec> {
    flags.iter().find(|f| f.short == Some(ch))
}

fn handle_help_subcommand(
    spec: &CommandSpec,
    path: &[&'static str],
    rest: &[String],
) -> Result<ParseAction, UsageError> {
    let mut target_path = path.to_vec();
    let mut cur = find_subcommand(spec, path).unwrap_or(spec);
    for tok in rest {
        if tok == "-h" || tok == "--help" {
            continue;
        }
        if let Some(sub) = cur.subcommands.iter().find(|s| s.name == tok) {
            target_path.push(sub.name);
            cur = sub;
        } else {
            return Err(unknown_command_err(
                spec.name,
                &target_path,
                tok,
                cur.subcommands,
            ));
        }
    }
    Ok(ParseAction::Help(target_path))
}

enum StepOutcome {
    Continue(usize),
    Action(ParseAction),
}

fn parse_long_token(
    bin: &'static str,
    active: &CommandSpec,
    argv: &[String],
    idx: usize,
    tok: &str,
    parsed: &mut Parsed,
) -> Result<StepOutcome, UsageError> {
    let body = tok.strip_prefix("--").unwrap_or("");
    let (name, attached) = match body.split_once('=') {
        Some((k, v)) => (k, Some(v)),
        None => (body, None),
    };
    if name == "help" && attached.is_none() {
        return Ok(StepOutcome::Action(ParseAction::Help(
            parsed.subcommand_path.clone(),
        )));
    }
    if name == "version" && attached.is_none() && parsed.subcommand_path.is_empty() {
        return Ok(StepOutcome::Action(ParseAction::Version));
    }
    let Some(fspec) = match_long(name, active.flags) else {
        return Err(unknown_option_err(
            bin,
            &parsed.subcommand_path,
            &format!("--{name}"),
            active.flags,
        ));
    };
    let flag_display = format!("--{}", fspec.long);
    match fspec.value {
        ValueSpec::None => {
            if attached.is_some() {
                return Err(UsageError::new(
                    bin,
                    format!("unexpected value for '{flag_display}'"),
                ));
            }
            parsed.flags.push((fspec.id, None));
            Ok(StepOutcome::Continue(idx.saturating_add(1)))
        }
        ValueSpec::Optional(kind) => {
            if let Some(v) = attached {
                validate_value(bin, &flag_display, v, kind)?;
                parsed.flags.push((fspec.id, Some(v.to_string())));
            } else {
                parsed.flags.push((fspec.id, None));
            }
            Ok(StepOutcome::Continue(idx.saturating_add(1)))
        }
        ValueSpec::Required(kind) => {
            let (val, next_i) = if let Some(v) = attached {
                (v.to_string(), idx.saturating_add(1))
            } else {
                let next_tok = argv.get(idx.saturating_add(1)).ok_or_else(|| {
                    UsageError::new(bin, format!("missing value for '{flag_display}'"))
                })?;
                (next_tok.clone(), idx.saturating_add(2))
            };
            validate_value(bin, &flag_display, &val, kind)?;
            parsed.flags.push((fspec.id, Some(val)));
            Ok(StepOutcome::Continue(next_i))
        }
    }
}

fn parse_short_cluster(
    bin: &'static str,
    active: &CommandSpec,
    argv: &[String],
    idx: usize,
    tok: &str,
    parsed: &mut Parsed,
) -> Result<StepOutcome, UsageError> {
    let body = tok.strip_prefix('-').unwrap_or("");
    let chars: Vec<(usize, char)> = body.char_indices().collect();
    for (pos, &(byte_idx, ch)) in chars.iter().enumerate() {
        if ch == 'h' {
            return Ok(StepOutcome::Action(ParseAction::Help(
                parsed.subcommand_path.clone(),
            )));
        }
        if ch == 'V'
            && parsed.subcommand_path.is_empty()
            && match_short('V', active.flags).is_some()
        {
            return Ok(StepOutcome::Action(ParseAction::Version));
        }
        let Some(fspec) = match_short(ch, active.flags) else {
            return Err(unknown_option_err(
                bin,
                &parsed.subcommand_path,
                &format!("-{ch}"),
                active.flags,
            ));
        };
        let flag_display = format!("-{ch}");
        match fspec.value {
            ValueSpec::None | ValueSpec::Optional(_) => {
                parsed.flags.push((fspec.id, None));
            }
            ValueSpec::Required(kind) => {
                let rest_start = byte_idx.saturating_add(ch.len_utf8());
                let attached = body.get(rest_start..).unwrap_or("");
                let (val, next_i) = if !attached.is_empty() {
                    (attached.to_string(), idx.saturating_add(1))
                } else if pos.saturating_add(1) == chars.len() {
                    let next_tok = argv.get(idx.saturating_add(1)).ok_or_else(|| {
                        UsageError::new(bin, format!("missing value for '{flag_display}'"))
                    })?;
                    (next_tok.clone(), idx.saturating_add(2))
                } else {
                    return Err(UsageError::new(
                        bin,
                        format!("missing value for '{flag_display}'"),
                    ));
                };
                validate_value(bin, &flag_display, &val, kind)?;
                parsed.flags.push((fspec.id, Some(val)));
                return Ok(StepOutcome::Continue(next_i));
            }
        }
    }
    Ok(StepOutcome::Continue(idx.saturating_add(1)))
}

fn push_positional(
    bin: &'static str,
    active: &CommandSpec,
    tok: &str,
    parsed: &mut Parsed,
) -> Result<(), UsageError> {
    if active.args.is_empty() {
        if !active.subcommands.is_empty() {
            return Err(unknown_command_err(
                bin,
                &parsed.subcommand_path,
                tok,
                active.subcommands,
            ));
        }
        let cmd = cmd_path_label(bin, &parsed.subcommand_path);
        return Err(UsageError::with_hint(
            bin,
            format!("unexpected argument '{tok}'"),
            format!("see '{cmd} --help'."),
        ));
    }
    let allows_many = active.args.iter().any(|a| a.multiple);
    if !allows_many && parsed.positionals.len() >= active.args.len() {
        let cmd = cmd_path_label(bin, &parsed.subcommand_path);
        return Err(UsageError::with_hint(
            bin,
            format!("unexpected argument '{tok}'"),
            format!("see '{cmd} --help'."),
        ));
    }
    parsed.positionals.push(tok.to_string());
    Ok(())
}

fn parse_bare_token<'a>(
    spec: &'a CommandSpec,
    active: &mut &'a CommandSpec,
    argv: &[String],
    idx: usize,
    tok: &str,
    parsed: &mut Parsed,
) -> Result<StepOutcome, UsageError> {
    if parsed.positionals.is_empty() && !active.subcommands.is_empty() {
        if tok == "help" {
            let rest = argv.get(idx.saturating_add(1)..).unwrap_or(&[]);
            return handle_help_subcommand(spec, &parsed.subcommand_path, rest)
                .map(StepOutcome::Action);
        }
        if let Some(sub) = active.subcommands.iter().find(|s| s.name == tok) {
            parsed.subcommand_path.push(sub.name);
            *active = sub;
            return Ok(StepOutcome::Continue(idx.saturating_add(1)));
        }
    }
    push_positional(spec.name, active, tok, parsed)?;
    Ok(StepOutcome::Continue(idx.saturating_add(1)))
}

fn is_negative_int_positional(active: &CommandSpec, tok: &str) -> bool {
    if active.args.is_empty() {
        return false;
    }
    let Some(rest) = tok.strip_prefix('-') else {
        return false;
    };
    let Some(first_ch) = rest.chars().next() else {
        return false;
    };
    rest.bytes().all(|b| b.is_ascii_digit()) && match_short(first_ch, active.flags).is_none()
}

/// Parse `argv` (excluding `argv[0]`) against declarative `spec`.
///
/// Never panics for any `argv` input (RFC-0011 §3 Totality).
pub fn parse(spec: &CommandSpec, argv: &[String]) -> Result<ParseAction, UsageError> {
    let mut parsed = Parsed::default();
    let mut active = spec;
    let mut idx: usize = 0;

    while let Some(tok) = argv.get(idx) {
        if tok == "--" {
            parsed.after_dashdash.extend(
                argv.get(idx.saturating_add(1)..)
                    .unwrap_or(&[])
                    .iter()
                    .cloned(),
            );
            break;
        }
        let step = if tok.starts_with("--") {
            parse_long_token(spec.name, active, argv, idx, tok, &mut parsed)?
        } else if tok.starts_with('-') && tok.len() > 1 && !is_negative_int_positional(active, tok)
        {
            parse_short_cluster(spec.name, active, argv, idx, tok, &mut parsed)?
        } else {
            parse_bare_token(spec, &mut active, argv, idx, tok, &mut parsed)?
        };
        match step {
            StepOutcome::Continue(next_i) => idx = next_i,
            StepOutcome::Action(act) => return Ok(act),
        }
    }

    Ok(ParseAction::Run(parsed))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::error::levenshtein;
    use crate::specs::{ALL_SPECS, GAUGE_SPEC, REEL_SPEC, SEAM_SPEC, STRIDE_SPEC};

    fn args(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn levenshtein_and_typo_hints_work_accurately() {
        assert_eq!(levenshtein("hex", "hex"), 0);
        assert_eq!(levenshtein("hxe", "hex"), 2);
        assert_eq!(levenshtein("staged", "stged"), 1);

        let err = parse(&SEAM_SPEC, &args(&["--stged"])).expect_err("typo error");
        let rendered = err.format_cli();
        assert!(rendered.contains("seam: unknown option '--stged'"));
        assert!(rendered.contains("did you mean '--staged'"));

        let sub_err = parse(&STRIDE_SPEC, &args(&["pik"])).expect_err("subcommand typo");
        let sub_txt = sub_err.format_cli();
        assert!(sub_txt.contains("stride: unknown command 'pik'"));
        assert!(sub_txt.contains("did you mean 'pick'"));
    }

    #[test]
    fn subcommand_help_works_at_every_level_including_help_subcommand() {
        assert_eq!(
            parse(&STRIDE_SPEC, &args(&["pick", "--help"])),
            Ok(ParseAction::Help(vec!["pick"]))
        );
        assert_eq!(
            parse(&STRIDE_SPEC, &args(&["help", "pick"])),
            Ok(ParseAction::Help(vec!["pick"]))
        );
        assert_eq!(
            parse(&STRIDE_SPEC, &args(&["jump", "query", "-h"])),
            Ok(ParseAction::Help(vec!["jump", "query"]))
        );
        assert_eq!(
            parse(&GAUGE_SPEC, &args(&["signal", "--help"])),
            Ok(ParseAction::Help(vec!["signal"]))
        );
        assert_eq!(parse(&SEAM_SPEC, &args(&["-V"])), Ok(ParseAction::Version));
    }

    #[test]
    fn round_trip_canonical_argv_preserves_parsed_values() {
        let cases: &[(&CommandSpec, &[&str])] = &[
            (
                &GAUGE_SPEC,
                &["--ports", "--json", "--theme", "strop-copper", "--no-color"],
            ),
            (
                &GAUGE_SPEC,
                &[
                    "signal",
                    "--pid",
                    "42",
                    "--start-ticks",
                    "999",
                    "--sig",
                    "KILL",
                ],
            ),
            (
                &SEAM_SPEC,
                &[
                    "-swF",
                    "--json=full",
                    "-U5",
                    "HEAD~1..HEAD",
                    "--",
                    "src/lib.rs",
                ],
            ),
            (
                &STRIDE_SPEC,
                &[
                    "pick", "--multi", "--query", "foo", "--height", "12", "--json",
                ],
            ),
            (&STRIDE_SPEC, &["jump", "query", "collet", "--json"]),
            (&REEL_SPEC, &["out", "-2", "--raw"]),
            (&REEL_SPEC, &["last", "-n", "3", "--strip"]),
        ];

        for &(spec, raw) in cases {
            let ParseAction::Run(first) = parse(spec, &args(raw)).expect("initial parse") else {
                panic!("expected Run");
            };
            let canonical = first.to_canonical_argv(spec);
            let ParseAction::Run(second) = parse(spec, &canonical).expect("round-trip parse")
            else {
                panic!("expected Run on round-trip");
            };
            assert_eq!(first, second, "round-trip mismatch for {raw:?}");
        }
    }

    proptest! {
        #[test]
        fn parser_is_total_and_never_panics_on_arbitrary_argv(
            tokens in prop::collection::vec(".*", 0..12)
        ) {
            for spec in ALL_SPECS {
                let _ = parse(spec, &tokens);
            }
        }
    }
}
