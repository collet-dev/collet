//! Declarative CLI specification for `reel` and all subcommands (RFC-0013 §6, RFC-0011).

use collet_schema::{EXIT_FAILURE, EXIT_NEGATIVE, EXIT_OK, EXIT_SIGINT, EXIT_USAGE};

use crate::model::{
    ArgSpec, CommandSpec, EnvSpec, ExampleSpec, ExitSpec, FlagId, FlagSpec, HelpGroup, ValueKind,
    ValueSpec,
};

/// Canonical flag IDs shared across `reel` subcommands.
pub mod reel_flags {
    use crate::model::FlagId;

    pub const HELP: FlagId = FlagId(1);
    pub const VERSION: FlagId = FlagId(2);
    pub const JSON: FlagId = FlagId(3);
    pub const JSONL: FlagId = FlagId(4);
    pub const THEME: FlagId = FlagId(5);
    pub const COLOR: FlagId = FlagId(6);
    pub const NO_COLOR: FlagId = FlagId(7);

    pub const NTH: FlagId = FlagId(10);
    pub const RAW: FlagId = FlagId(11);
    pub const STRIP: FlagId = FlagId(12);
    pub const STDIN_JSONL: FlagId = FlagId(13);
    pub const LIMIT: FlagId = FlagId(14);
}

const COLOR_VALUES: &[&str] = &["auto", "always", "never"];

#[allow(clippy::too_many_arguments)]
const fn fl(
    id: FlagId,
    long: &'static str,
    short: Option<char>,
    aliases: &'static [&'static str],
    value: ValueSpec,
    value_name: &'static str,
    help: &'static str,
    group: HelpGroup,
) -> FlagSpec {
    FlagSpec {
        id,
        long,
        short,
        aliases,
        value,
        value_name,
        help,
        group,
    }
}

const F_HELP: FlagSpec = fl(
    reel_flags::HELP,
    "help",
    Some('h'),
    &[],
    ValueSpec::None,
    "",
    "Print help text and exit",
    HelpGroup::Global,
);
const F_VERSION: FlagSpec = fl(
    reel_flags::VERSION,
    "version",
    Some('V'),
    &[],
    ValueSpec::None,
    "",
    "Print reel version and exit",
    HelpGroup::Global,
);
const F_JSON: FlagSpec = fl(
    reel_flags::JSON,
    "json",
    None,
    &[],
    ValueSpec::None,
    "",
    "Emit canonical Collet v1 JSON envelope",
    HelpGroup::Output,
);
const F_JSONL: FlagSpec = fl(
    reel_flags::JSONL,
    "jsonl",
    None,
    &[],
    ValueSpec::None,
    "",
    "Emit streaming newline-delimited Collet v1 JSONL records",
    HelpGroup::Output,
);
const F_THEME: FlagSpec = fl(
    reel_flags::THEME,
    "theme",
    None,
    &["palette"],
    ValueSpec::Required(ValueKind::Palette),
    "<PALETTE>",
    "Color palette (strop-copper|alder-olive|alder-dark|collet-dark|alder-light|collet-light|ansi-inherited)",
    HelpGroup::Global,
);
const F_COLOR: FlagSpec = fl(
    reel_flags::COLOR,
    "color",
    None,
    &[],
    ValueSpec::Required(ValueKind::Enum(COLOR_VALUES)),
    "<WHEN>",
    "Color output policy: auto | always | never",
    HelpGroup::Global,
);
const F_NO_COLOR: FlagSpec = fl(
    reel_flags::NO_COLOR,
    "no-color",
    None,
    &[],
    ValueSpec::None,
    "",
    "Disable ANSI color output (alias for --color never)",
    HelpGroup::Global,
);
const F_NTH: FlagSpec = fl(
    reel_flags::NTH,
    "nth",
    Some('n'),
    &[],
    ValueSpec::Required(ValueKind::UInt { min: 1, max: 256 }),
    "<K>",
    "Select the K-th most recent block (1..=256, default: 1)",
    HelpGroup::Option,
);
const F_RAW: FlagSpec = fl(
    reel_flags::RAW,
    "raw",
    None,
    &[],
    ValueSpec::None,
    "",
    "Emit raw recorded bytes preserving ANSI SGR escapes",
    HelpGroup::Output,
);
const F_STRIP: FlagSpec = fl(
    reel_flags::STRIP,
    "strip",
    None,
    &[],
    ValueSpec::None,
    "",
    "Collapse VT overwrites and strip ANSI escapes via collet-term::vt_line",
    HelpGroup::Output,
);
const F_STDIN_JSONL: FlagSpec = fl(
    reel_flags::STDIN_JSONL,
    "stdin-jsonl",
    None,
    &[],
    ValueSpec::None,
    "",
    "Read reel.block.v1 JSONL records from stdin and emit their outputs",
    HelpGroup::Mode,
);
const F_LIMIT: FlagSpec = fl(
    reel_flags::LIMIT,
    "limit",
    Some('n'),
    &[],
    ValueSpec::Required(ValueKind::UInt { min: 1, max: 256 }),
    "<N>",
    "Maximum recent blocks to list (1..=256)",
    HelpGroup::Option,
);

const EXEC_FLAGS: &[FlagSpec] = &[F_HELP];
const LAST_FLAGS: &[FlagSpec] = &[F_NTH, F_RAW, F_STRIP, F_HELP];
const OUT_FLAGS: &[FlagSpec] = &[F_STDIN_JSONL, F_RAW, F_STRIP, F_HELP];
const LIST_FLAGS: &[FlagSpec] = &[
    F_LIMIT, F_JSON, F_JSONL, F_THEME, F_COLOR, F_NO_COLOR, F_HELP,
];
const LOCS_FLAGS: &[FlagSpec] = &[F_NTH, F_JSONL, F_JSON, F_HELP];
const STATUS_FLAGS: &[FlagSpec] = &[F_JSON, F_THEME, F_COLOR, F_NO_COLOR, F_HELP];
const REEL_FLAGS: &[FlagSpec] = &[F_THEME, F_COLOR, F_NO_COLOR, F_HELP, F_VERSION];

const REEL_SUBCOMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "exec",
        about: "Run opt-in transparent PTY transcript relay wrapping $SHELL or a command",
        usage: &["reel exec [-- <CMD...>]"],
        flags: EXEC_FLAGS,
        args: &[ArgSpec {
            name: "[CMD...]",
            help: "Optional shell or command to run inside the relay (defaults to $SHELL)",
            multiple: true,
            required: false,
        }],
        subcommands: &[],
        examples: &[ExampleSpec {
            cmd: "reel exec -- /bin/bash -i",
            desc: "Wrap an interactive Bash session in a zero-emulation PTY relay",
        }],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "last",
        about: "Emit the last (or K-th previous) recorded command output to stdout",
        usage: &["reel last [-n <K>] [--raw | --strip]"],
        flags: LAST_FLAGS,
        args: &[],
        subcommands: &[],
        examples: &[ExampleSpec {
            cmd: "reel last --raw | seam",
            desc: "Inspect the previous command output with ANSI styling in seam",
        }],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "out",
        about: "Emit output of block SEQ, relative offset -K, or --stdin-jsonl selection",
        usage: &[
            "reel out <SEQ | -K> [--raw | --strip]",
            "reel out --stdin-jsonl [--raw | --strip]",
        ],
        flags: OUT_FLAGS,
        args: &[ArgSpec {
            name: "[TARGET]",
            help: "Block sequence number SEQ or relative offset -K (1..=256)",
            multiple: false,
            required: false,
        }],
        subcommands: &[],
        examples: &[ExampleSpec {
            cmd: "seam <(reel out -2) <(reel out -1)",
            desc: "Diff the outputs of the last two commands without re-running",
        }],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "list",
        about: "List recorded command blocks in the current PTY ring",
        usage: &["reel list [-n <N>] [--jsonl | --json]"],
        flags: LIST_FLAGS,
        args: &[],
        subcommands: &[],
        examples: &[ExampleSpec {
            cmd: "reel list --jsonl | stride pick --jsonl --show seq,exit,cmd | reel out --stdin-jsonl --raw | seam",
            desc: "Pick any prior command block and view its output in seam",
        }],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "locs",
        about: "Extract file:line[:col] locations from a recorded block as collet.loc.v1",
        usage: &["reel locs [-n <K>] [--jsonl | --json]"],
        flags: LOCS_FLAGS,
        args: &[],
        subcommands: &[],
        examples: &[ExampleSpec {
            cmd: "reel locs --jsonl | stride pick --jsonl --show path,line,text",
            desc: "Pick a compiler diagnostic location from the previous command",
        }],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "status",
        about: "Show active PTY transcript relay status and ring telemetry",
        usage: &["reel status [--json]"],
        flags: STATUS_FLAGS,
        args: &[],
        subcommands: &[],
        examples: &[ExampleSpec {
            cmd: "reel status --json",
            desc: "Inspect active ring telemetry in machine-readable JSON",
        }],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
];

pub(crate) const REEL_COMPLETION_SUBS: &[crate::specs::LiteSub] = &[
    crate::specs::LiteSub {
        name: "exec",
        about: "Run opt-in transparent PTY transcript relay wrapping $SHELL or a command",
        flag_groups: &[EXEC_FLAGS],
    },
    crate::specs::LiteSub {
        name: "last",
        about: "Emit the last (or K-th previous) recorded command output to stdout",
        flag_groups: &[LAST_FLAGS],
    },
    crate::specs::LiteSub {
        name: "out",
        about: "Emit output of block SEQ, relative offset -K, or --stdin-jsonl selection",
        flag_groups: &[OUT_FLAGS],
    },
    crate::specs::LiteSub {
        name: "list",
        about: "List recorded command blocks in the current PTY ring",
        flag_groups: &[LIST_FLAGS],
    },
    crate::specs::LiteSub {
        name: "locs",
        about: "Extract file:line[:col] locations from a recorded block as collet.loc.v1",
        flag_groups: &[LOCS_FLAGS],
    },
    crate::specs::LiteSub {
        name: "status",
        about: "Show active PTY transcript relay status and ring telemetry",
        flag_groups: &[STATUS_FLAGS],
    },
];

/// Canonical declarative specification for `reel`.
pub const REEL_SPEC: CommandSpec = CommandSpec {
    name: "reel",
    about: "Above-shell zero-emulation PTY transcript relay & command output recall",
    usage: &[
        "reel exec [-- <CMD...>]",
        "reel last [-n <K>] [--raw | --strip]",
        "reel out <SEQ | -K | --stdin-jsonl> [--raw | --strip]",
        "reel list [-n <N>] [--jsonl | --json]",
        "reel locs [-n <K>] [--jsonl | --json]",
        "reel status [--json]",
    ],
    flags: REEL_FLAGS,
    args: &[],
    subcommands: REEL_SUBCOMMANDS,
    examples: &[
        ExampleSpec {
            cmd: "reel last --raw | seam",
            desc: "Inspect the last command's output in seam",
        },
        ExampleSpec {
            cmd: "seam <(reel out -2) <(reel out -1)",
            desc: "Diff the last two command outputs without re-running",
        },
        ExampleSpec {
            cmd: "reel locs --jsonl | stride pick --jsonl --show path,line,text",
            desc: "Jump to a diagnostic path:line from the previous build",
        },
    ],
    env_vars: &[
        EnvSpec {
            name: "COLLET_REEL",
            help: "Set to 1 to opt in to automatic reel relay wrapping in interactive shells",
        },
        EnvSpec {
            name: "COLLET_NO_REEL",
            help: "Hard kill switch: set to 1 to bypass reel PTY relay unconditionally",
        },
        EnvSpec {
            name: "COLLET_REEL_KEY",
            help: "Active PTY ring key (<tty_nr>-<start_ticks>) propagated into pipelines",
        },
        EnvSpec {
            name: "COLLET_REEL_NONCE",
            help: "Per-session OSC 133 nonce isolating local marks from remote ssh output",
        },
        EnvSpec {
            name: "XDG_RUNTIME_DIR",
            help: "Volatile tmpfs root for 0700 session rings (never written to persistent disk)",
        },
    ],
    exit_codes: &[
        ExitSpec {
            code: EXIT_OK,
            help: "Success",
        },
        ExitSpec {
            code: EXIT_NEGATIVE,
            help: "Requested block not found or zero locations extracted",
        },
        ExitSpec {
            code: EXIT_USAGE,
            help: "Invalid command-line flags or target selector",
        },
        ExitSpec {
            code: EXIT_FAILURE,
            help: "No active reel session, nested relay, or runtime I/O failure",
        },
        ExitSpec {
            code: EXIT_SIGINT,
            help: "Interrupted by user",
        },
    ],
    completes_git_refs: false,
};
