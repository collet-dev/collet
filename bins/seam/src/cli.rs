//! Declarative CLI argument parser and invocation mode resolver for `seam`
//! backed by `collet-cli` (RFC-0003 §7.3, RFC-0011).

use collet_cli::{ColorChoice, ParseAction, SEAM_SPEC, UsageError, parse, seam_flags};
use collet_diff::{ContextRadius, LocateFormat, ViewMode, WhitespaceMode};

/// Machine or inline output format selection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OutputMode {
    #[default]
    Interactive,
    Inline,
    JsonCompact,
    JsonFull,
    Jsonl,
}

/// Resolved CLI configuration (`12` fields <= 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliConfig {
    pub show_help: bool,
    pub show_version: bool,
    pub output_mode: OutputMode,
    pub initial_mode: ViewMode,
    pub staged: bool,
    pub context_radius: ContextRadius,
    pub whitespace: WhitespaceMode,
    pub quit_if_one_screen: bool,
    pub flags: CliFlags,
    pub theme: Option<String>,
    pub targets: Vec<String>,
    pub pathspecs: Vec<String>,
}

/// Explicit lens override (`--lens=<name>`, `--man`, `--hex`, RFC-0010 §2.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LensChoice {
    #[default]
    Auto,
    Diff,
    Styled,
    Man,
    Hex,
    Json,
    Loc,
    RgJson,
    CargoJson,
    Plain,
}

impl LensChoice {
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "auto" => Some(Self::Auto),
            "diff" => Some(Self::Diff),
            "styled" => Some(Self::Styled),
            "man" => Some(Self::Man),
            "hex" => Some(Self::Hex),
            "json" => Some(Self::Json),
            "loc" => Some(Self::Loc),
            "rg-json" => Some(Self::RgJson),
            "cargo-json" => Some(Self::CargoJson),
            "plain" => Some(Self::Plain),
            _ => None,
        }
    }
}

/// Auxiliary CLI switches (`8` fields <= 12).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CliFlags {
    pub no_sidebar: bool,
    pub no_color: bool,
    pub color: ColorChoice,
    pub exit_code: bool,
    pub pick_hunk: bool,
    pub hex: bool,
    pub locate: Option<LocateFormat>,
    pub lens: LensChoice,
}

impl Default for CliConfig {
    fn default() -> Self {
        Self {
            show_help: false,
            show_version: false,
            output_mode: OutputMode::Interactive,
            initial_mode: ViewMode::Split,
            staged: false,
            context_radius: ContextRadius::DEFAULT,
            whitespace: WhitespaceMode::Exact,
            quit_if_one_screen: false,
            flags: CliFlags::default(),
            theme: None,
            targets: Vec::new(),
            pathspecs: Vec::new(),
        }
    }
}

/// Parse CLI arguments (`argv[1..]`) into [`CliConfig`].
pub fn parse_args(args: &[String]) -> Result<CliConfig, UsageError> {
    let mut cfg = CliConfig::default();
    let parsed = match parse(&SEAM_SPEC, args)? {
        ParseAction::Help(_) => {
            cfg.show_help = true;
            return Ok(cfg);
        }
        ParseAction::Version => {
            cfg.show_version = true;
            return Ok(cfg);
        }
        ParseAction::Run(p) => p,
    };

    if parsed.has(seam_flags::SPLIT) {
        cfg.initial_mode = ViewMode::Split;
    }
    if parsed.has(seam_flags::UNIFIED) {
        cfg.initial_mode = ViewMode::Unified;
    }
    cfg.staged = parsed.has(seam_flags::STAGED);
    if let Some(n) = parsed.u16_val(seam_flags::UNIFIED_CONTEXT) {
        cfg.context_radius = ContextRadius::clamped(n);
    }
    if parsed.has(seam_flags::IGNORE_ALL_SPACE) {
        cfg.whitespace = WhitespaceMode::IgnoreAll;
    } else if parsed.has(seam_flags::IGNORE_CR) {
        cfg.whitespace = WhitespaceMode::IgnoreCr;
    }
    cfg.quit_if_one_screen = parsed.has(seam_flags::QUIT_IF_ONE_SCREEN);
    cfg.flags.no_sidebar = parsed.has(seam_flags::NO_SIDEBAR);
    cfg.flags.no_color = parsed.has(seam_flags::NO_COLOR);
    cfg.flags.color = parsed
        .value(seam_flags::COLOR)
        .and_then(ColorChoice::from_name)
        .unwrap_or(ColorChoice::Auto);
    cfg.flags.exit_code = parsed.has(seam_flags::EXIT_CODE);
    cfg.flags.pick_hunk = parsed.has(seam_flags::PICK_HUNK);
    cfg.flags.hex = parsed.has(seam_flags::HEX);
    cfg.flags.locate = if parsed.has(seam_flags::LOCATE) {
        Some(match parsed.value(seam_flags::LOCATE) {
            Some("nul") => LocateFormat::Nul,
            _ => LocateFormat::Text,
        })
    } else {
        None
    };
    if cfg.flags.hex {
        cfg.flags.lens = LensChoice::Hex;
    }
    if parsed.has(seam_flags::MAN) {
        cfg.flags.lens = LensChoice::Man;
    }
    if let Some(lens_name) = parsed.value(seam_flags::LENS)
        && let Some(choice) = LensChoice::from_name(lens_name)
    {
        cfg.flags.lens = choice;
        if choice == LensChoice::Hex {
            cfg.flags.hex = true;
        }
    }
    cfg.theme = parsed.value(seam_flags::THEME).map(str::to_string);

    apply_output_mode(&parsed, &mut cfg);
    cfg.targets = parsed.positionals().to_vec();
    cfg.pathspecs = parsed.after_dashdash().to_vec();
    Ok(cfg)
}

fn apply_output_mode(parsed: &collet_cli::Parsed, cfg: &mut CliConfig) {
    if let Some(paging) = parsed.value(seam_flags::PAGING) {
        match paging {
            "never" => cfg.output_mode = OutputMode::Inline,
            "auto" => cfg.quit_if_one_screen = true,
            "always" => cfg.output_mode = OutputMode::Interactive,
            _ => {}
        }
    }
    if parsed.has(seam_flags::INLINE) {
        cfg.output_mode = OutputMode::Inline;
    }
    if parsed.has(seam_flags::JSONL) {
        cfg.output_mode = OutputMode::Jsonl;
    }
    if parsed.has(seam_flags::JSON) {
        cfg.output_mode = match parsed.value(seam_flags::JSON) {
            Some("full") => OutputMode::JsonFull,
            _ => OutputMode::JsonCompact,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seam_spec_is_valid_and_flags_parse_cleanly() {
        assert_eq!(collet_cli::check_spec(&SEAM_SPEC), Ok(()));

        let cfg = parse_args(&[
            "--staged".into(),
            "-U5".into(),
            "--json=full".into(),
            "--exit-code".into(),
            "--".into(),
            "src/lib.rs".into(),
        ])
        .expect("parse seam");
        assert!(cfg.staged);
        assert_eq!(cfg.context_radius.get(), 5);
        assert_eq!(cfg.output_mode, OutputMode::JsonFull);
        assert!(cfg.flags.exit_code);
        assert_eq!(cfg.pathspecs, vec!["src/lib.rs"]);

        let help = parse_args(&["--help".into()]).expect("seam help");
        assert!(help.show_help);

        let man = parse_args(&["--man".into()]).expect("seam --man");
        assert_eq!(man.flags.lens, LensChoice::Man);

        let styled = parse_args(&["--lens=styled".into()]).expect("seam --lens=styled");
        assert_eq!(styled.flags.lens, LensChoice::Styled);

        let loc_nul = parse_args(&["--lens=loc".into(), "--locate=nul".into()])
            .expect("seam --lens=loc --locate=nul");
        assert_eq!(loc_nul.flags.lens, LensChoice::Loc);
        assert_eq!(loc_nul.flags.locate, Some(LocateFormat::Nul));

        let loc_default = parse_args(&["--locate".into()]).expect("seam --locate");
        assert_eq!(loc_default.flags.locate, Some(LocateFormat::Text));
    }
}
