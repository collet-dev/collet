//! Declarative CLI specification for `seam` (RFC-0003 §7.3, RFC-0011).

use collet_schema::{EXIT_FAILURE, EXIT_NEGATIVE, EXIT_OK, EXIT_SIGINT, EXIT_USAGE};

use crate::model::{
    ArgSpec, CommandSpec, EnvSpec, ExampleSpec, ExitSpec, FlagSpec, HelpGroup, ValueKind, ValueSpec,
};

/// Canonical flag IDs for `seam`.
pub mod seam_flags {
    use crate::model::FlagId;

    pub const SPLIT: FlagId = FlagId(1);
    pub const UNIFIED: FlagId = FlagId(2);
    pub const STAGED: FlagId = FlagId(3);
    pub const UNIFIED_CONTEXT: FlagId = FlagId(4);
    pub const IGNORE_ALL_SPACE: FlagId = FlagId(5);
    pub const IGNORE_CR: FlagId = FlagId(6);
    pub const QUIT_IF_ONE_SCREEN: FlagId = FlagId(7);
    pub const NO_SIDEBAR: FlagId = FlagId(8);
    pub const PAGING: FlagId = FlagId(9);
    pub const HEX: FlagId = FlagId(10);
    pub const EXIT_CODE: FlagId = FlagId(11);
    pub const PICK_HUNK: FlagId = FlagId(12);
    pub const LOCATE: FlagId = FlagId(13);
    pub const JSON: FlagId = FlagId(14);
    pub const JSONL: FlagId = FlagId(15);
    pub const INLINE: FlagId = FlagId(16);
    pub const THEME: FlagId = FlagId(17);
    pub const COLOR: FlagId = FlagId(18);
    pub const NO_COLOR: FlagId = FlagId(19);
    pub const HELP: FlagId = FlagId(20);
    pub const VERSION: FlagId = FlagId(21);
    pub const MAN: FlagId = FlagId(22);
    pub const LENS: FlagId = FlagId(23);
}

const COLOR_VALUES: &[&str] = &["auto", "always", "never"];
const JSON_MODES: &[&str] = &["compact", "full"];
const PAGING_MODES: &[&str] = &["never", "auto", "always"];
const LOCATE_FORMATS: &[&str] = &["text", "nul"];
const LENS_VALUES: &[&str] = &[
    "auto",
    "diff",
    "styled",
    "man",
    "hex",
    "json",
    "loc",
    "rg-json",
    "cargo-json",
    "plain",
];

const SEAM_ARGS: &[ArgSpec] = &[ArgSpec {
    name: "[TARGET...]",
    help: "Git revspec, single file, file pair <A> <B>, or '-' for stdin (use '-- PATH...' for pathspecs)",
    multiple: true,
    required: false,
}];

const SEAM_FLAGS: &[FlagSpec] = &[
    FlagSpec {
        id: seam_flags::SPLIT,
        long: "split",
        short: Some('s'),
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Start in Split diff layout (default when width >= 80)",
        group: HelpGroup::Mode,
    },
    FlagSpec {
        id: seam_flags::UNIFIED,
        long: "unified",
        short: Some('u'),
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Start in Unified diff layout",
        group: HelpGroup::Mode,
    },
    FlagSpec {
        id: seam_flags::STAGED,
        long: "staged",
        short: None,
        aliases: &["cached"],
        value: ValueSpec::None,
        value_name: "",
        help: "Diff .git/index against HEAD in-process (0 forks)",
        group: HelpGroup::Mode,
    },
    FlagSpec {
        id: seam_flags::HEX,
        long: "hex",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Force O(1) 16-byte Hex inspector view",
        group: HelpGroup::Mode,
    },
    FlagSpec {
        id: seam_flags::MAN,
        long: "man",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Format manual page groff overstrike & SGR streams (MANPAGER)",
        group: HelpGroup::Mode,
    },
    FlagSpec {
        id: seam_flags::LENS,
        long: "lens",
        short: None,
        aliases: &[],
        value: ValueSpec::Required(ValueKind::Enum(LENS_VALUES)),
        value_name: "<LENS>",
        help: "Select presentation lens: auto | diff | styled | man | hex | json | loc | rg-json | cargo-json | plain",
        group: HelpGroup::Mode,
    },
    FlagSpec {
        id: seam_flags::PICK_HUNK,
        long: "pick-hunk",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Mark hunks (Space) and emit clean unified patch (Y/Enter) to stdout",
        group: HelpGroup::Mode,
    },
    FlagSpec {
        id: seam_flags::LOCATE,
        long: "locate",
        short: None,
        aliases: &[],
        value: ValueSpec::Optional(ValueKind::Enum(LOCATE_FORMATS)),
        value_name: "text|nul",
        help: "Print location (text path:line:col or NUL path\\0line\\0col\\0) to stdout on Enter/e",
        group: HelpGroup::Mode,
    },
    FlagSpec {
        id: seam_flags::UNIFIED_CONTEXT,
        long: "unified-context",
        short: Some('U'),
        aliases: &[],
        value: ValueSpec::Required(ValueKind::UInt {
            min: 0,
            max: u16::MAX as u64,
        }),
        value_name: "<N>",
        help: "Context lines around hunks [default: 3]",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: seam_flags::IGNORE_ALL_SPACE,
        long: "ignore-all-space",
        short: Some('w'),
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Ignore all ASCII whitespace differences",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: seam_flags::IGNORE_CR,
        long: "ignore-cr",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Ignore trailing CR line-ending differences",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: seam_flags::QUIT_IF_ONE_SCREEN,
        long: "quit-if-one-screen",
        short: Some('F'),
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Print directly without AltScreen if output fits one viewport",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: seam_flags::NO_SIDEBAR,
        long: "no-sidebar",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Start with Changed Files sidebar hidden",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: seam_flags::PAGING,
        long: "paging",
        short: None,
        aliases: &[],
        value: ValueSpec::Required(ValueKind::Enum(PAGING_MODES)),
        value_name: "<MODE>",
        help: "Control pager mode: never | auto | always",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: seam_flags::EXIT_CODE,
        long: "exit-code",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Exit 1 when differences exist, 0 when clean",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: seam_flags::JSON,
        long: "json",
        short: None,
        aliases: &[],
        value: ValueSpec::Optional(ValueKind::Enum(JSON_MODES)),
        value_name: "compact|full",
        help: "Emit deterministic seam.diff.v1 JSON envelope and exit",
        group: HelpGroup::Output,
    },
    FlagSpec {
        id: seam_flags::JSONL,
        long: "jsonl",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Stream deterministic seam.file_diff.v1 JSONL and exit",
        group: HelpGroup::Output,
    },
    FlagSpec {
        id: seam_flags::INLINE,
        long: "inline",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Render directly to stdout without AltScreen or /dev/tty",
        group: HelpGroup::Output,
    },
    FlagSpec {
        id: seam_flags::THEME,
        long: "theme",
        short: None,
        aliases: &["palette"],
        value: ValueSpec::Required(ValueKind::Palette),
        value_name: "<PALETTE>",
        help: "Color palette (strop-copper|alder-olive|alder-dark|collet-dark|alder-light|collet-light|ansi-inherited)",
        group: HelpGroup::Global,
    },
    FlagSpec {
        id: seam_flags::COLOR,
        long: "color",
        short: None,
        aliases: &[],
        value: ValueSpec::Required(ValueKind::Enum(COLOR_VALUES)),
        value_name: "<WHEN>",
        help: "Color output policy: auto | always | never",
        group: HelpGroup::Global,
    },
    FlagSpec {
        id: seam_flags::NO_COLOR,
        long: "no-color",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Disable ANSI color output (alias for --color never)",
        group: HelpGroup::Global,
    },
    FlagSpec {
        id: seam_flags::HELP,
        long: "help",
        short: Some('h'),
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Print help text and exit",
        group: HelpGroup::Global,
    },
    FlagSpec {
        id: seam_flags::VERSION,
        long: "version",
        short: Some('V'),
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Print seam version and exit",
        group: HelpGroup::Global,
    },
];

/// Canonical declarative specification for `seam`.
pub const SEAM_SPEC: CommandSpec = CommandSpec {
    name: "seam",
    about: "Native Rust git diff reviewer, streaming pager & hex/JSON presenter",
    usage: &[
        "seam [OPTIONS] [TARGET...]",
        "seam --staged [-- PATH...]",
        "seam <FILE_A> <FILE_B>",
        "<cmd> | seam [OPTIONS]",
    ],
    flags: SEAM_FLAGS,
    args: SEAM_ARGS,
    subcommands: &[],
    examples: &[
        ExampleSpec {
            cmd: "seam",
            desc: "Review unstaged worktree diff in Split layout",
        },
        ExampleSpec {
            cmd: "seam --pick-hunk | git apply --cached",
            desc: "Interactively stage selected hunks",
        },
        ExampleSpec {
            cmd: "seam HEAD~1..HEAD --jsonl",
            desc: "Stream deterministic JSONL diff records",
        },
    ],
    env_vars: &[
        EnvSpec {
            name: "COLLET_THEME",
            help: "Canonical palette name (overridden by SEAM_THEME or --theme)",
        },
        EnvSpec {
            name: "NO_COLOR",
            help: "Disable ANSI color output when non-empty",
        },
    ],
    exit_codes: &[
        ExitSpec {
            code: EXIT_OK,
            help: "Success (or clean diff with --exit-code)",
        },
        ExitSpec {
            code: EXIT_NEGATIVE,
            help: "Differences exist when --exit-code is set",
        },
        ExitSpec {
            code: EXIT_USAGE,
            help: "Invalid command-line flags or arguments",
        },
        ExitSpec {
            code: EXIT_FAILURE,
            help: "Runtime, file I/O, repository, or revspec failure",
        },
        ExitSpec {
            code: EXIT_SIGINT,
            help: "Cancelled or interrupted by user",
        },
    ],
    completes_git_refs: true,
};
