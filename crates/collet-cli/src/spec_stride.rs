//! Declarative CLI specification for `stride` and all subcommands (RFC-0004 §6, RFC-0011).

use collet_schema::{EXIT_FAILURE, EXIT_NEGATIVE, EXIT_OK, EXIT_SIGINT, EXIT_USAGE};

use crate::model::{
    ArgSpec, CommandSpec, EnvSpec, ExampleSpec, ExitSpec, FlagId, FlagSpec, HelpGroup, ValueKind,
    ValueSpec,
};

/// Canonical flag IDs shared across `stride` subcommands.
pub mod stride_flags {
    use crate::model::FlagId;

    pub const JSON: FlagId = FlagId(1);
    pub const JSONL: FlagId = FlagId(2);
    pub const THEME: FlagId = FlagId(3);
    pub const COLOR: FlagId = FlagId(4);
    pub const NO_COLOR: FlagId = FlagId(5);
    pub const HELP: FlagId = FlagId(6);
    pub const VERSION: FlagId = FlagId(7);

    // prompt / hook / record
    pub const STATUS: FlagId = FlagId(10);
    pub const DURATION_MS: FlagId = FlagId(11);
    pub const JOBS: FlagId = FlagId(12);
    pub const CWD: FlagId = FlagId(13);
    pub const COLS: FlagId = FlagId(14);
    pub const VI_NORMAL: FlagId = FlagId(15);
    pub const COMPACT: FlagId = FlagId(16);
    pub const STYLE: FlagId = FlagId(17);
    pub const STAMP: FlagId = FlagId(18);
    pub const CLOCK: FlagId = FlagId(19);
    pub const GIT_BUDGET_US: FlagId = FlagId(20);
    pub const CMD: FlagId = FlagId(21);
    pub const SESSION: FlagId = FlagId(22);
    pub const MAX_EVENTS: FlagId = FlagId(23);

    // history / search / pick / jump / complete
    pub const QUERY: FlagId = FlagId(30);
    pub const SCOPE: FlagId = FlagId(31);
    pub const EXIT_ZERO: FlagId = FlagId(32);
    pub const LIMIT: FlagId = FlagId(33);
    pub const INLINE: FlagId = FlagId(34);
    pub const HEIGHT: FlagId = FlagId(35);
    pub const MULTI: FlagId = FlagId(36);
    pub const FILTER: FlagId = FlagId(37);
    pub const SELECT_ONE: FlagId = FlagId(38);
    pub const LINE: FlagId = FlagId(39);
    pub const CURSOR: FlagId = FlagId(40);
    pub const DELIMITER: FlagId = FlagId(41);
    pub const SHOW: FlagId = FlagId(42);
    pub const EMIT: FlagId = FlagId(43);
    pub const READ0: FlagId = FlagId(44);
    pub const PRINT0: FlagId = FlagId(45);

    // init / import / theme
    pub const WITH_Z: FlagId = FlagId(50);
    pub const BASH: FlagId = FlagId(51);
    pub const ATUIN: FlagId = FlagId(52);
    pub const DIR: FlagId = FlagId(53);
    pub const DRY_RUN: FlagId = FlagId(54);
    pub const WRITE: FlagId = FlagId(55);
    pub const VERBS: FlagId = FlagId(56);
}

const COLOR_VALUES: &[&str] = &["auto", "always", "never"];
const SCOPE_VALUES: &[&str] = &["global", "all", "cwd", "dir", "repo", "git", "session"];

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
    stride_flags::HELP,
    "help",
    Some('h'),
    &[],
    ValueSpec::None,
    "",
    "Print help text and exit",
    HelpGroup::Global,
);
const F_VERSION: FlagSpec = fl(
    stride_flags::VERSION,
    "version",
    Some('V'),
    &[],
    ValueSpec::None,
    "",
    "Print stride version and exit",
    HelpGroup::Global,
);
const F_THEME: FlagSpec = fl(
    stride_flags::THEME,
    "theme",
    None,
    &["palette"],
    ValueSpec::Required(ValueKind::Palette),
    "<PALETTE>",
    "Color palette (strop-copper|alder-olive|alder-dark|collet-dark|alder-light|collet-light|ansi-inherited)",
    HelpGroup::Global,
);
const F_THEME_SHORT: FlagSpec = fl(
    stride_flags::THEME,
    "theme",
    Some('t'),
    &["palette"],
    ValueSpec::Required(ValueKind::Palette),
    "<PALETTE>",
    "Color palette (strop-copper|alder-olive|alder-dark|collet-dark|alder-light|collet-light|ansi-inherited)",
    HelpGroup::Global,
);
const F_COLOR: FlagSpec = fl(
    stride_flags::COLOR,
    "color",
    None,
    &[],
    ValueSpec::Required(ValueKind::Enum(COLOR_VALUES)),
    "<WHEN>",
    "Color output policy: auto | always | never",
    HelpGroup::Global,
);
const F_NO_COLOR: FlagSpec = fl(
    stride_flags::NO_COLOR,
    "no-color",
    None,
    &[],
    ValueSpec::None,
    "",
    "Disable ANSI color output (alias for --color never)",
    HelpGroup::Global,
);
const F_JSON: FlagSpec = fl(
    stride_flags::JSON,
    "json",
    None,
    &[],
    ValueSpec::None,
    "",
    "Emit canonical Collet v1 JSON envelope",
    HelpGroup::Output,
);
const F_JSONL: FlagSpec = fl(
    stride_flags::JSONL,
    "jsonl",
    None,
    &[],
    ValueSpec::None,
    "",
    "Emit streaming Collet v1 JSONL records",
    HelpGroup::Output,
);

const PROMPT_FLAGS: &[FlagSpec] = &[
    fl(
        stride_flags::STATUS,
        "status",
        None,
        &[],
        ValueSpec::Required(ValueKind::Int {
            min: i32::MIN as i64,
            max: i32::MAX as i64,
        }),
        "<CODE>",
        "Previous command exit code",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::DURATION_MS,
        "duration-ms",
        None,
        &[],
        ValueSpec::Required(ValueKind::UInt {
            min: 0,
            max: u64::MAX,
        }),
        "<MS>",
        "Previous command duration in milliseconds",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::JOBS,
        "jobs",
        None,
        &[],
        ValueSpec::Required(ValueKind::UInt {
            min: 0,
            max: u16::MAX as u64,
        }),
        "<N>",
        "Active background job count",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::CWD,
        "cwd",
        None,
        &[],
        ValueSpec::Required(ValueKind::Path),
        "<DIR>",
        "Override current working directory",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::COLS,
        "cols",
        None,
        &[],
        ValueSpec::Required(ValueKind::UInt {
            min: 1,
            max: u16::MAX as u64,
        }),
        "<COLS>",
        "Override terminal width in columns",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::VI_NORMAL,
        "vi-normal",
        None,
        &[],
        ValueSpec::None,
        "",
        "Render prompt in Vi Normal mode indicator",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::COMPACT,
        "compact",
        None,
        &[],
        ValueSpec::None,
        "",
        "Single-line compact prompt layout",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::STYLE,
        "style",
        None,
        &[],
        ValueSpec::Required(ValueKind::Text),
        "<STYLE>",
        "Prompt style: kiln | hairline",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::STAMP,
        "stamp",
        None,
        &[],
        ValueSpec::Required(ValueKind::Text),
        "<LABEL>",
        "Kiln hanko stamp label",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::CLOCK,
        "clock",
        None,
        &[],
        ValueSpec::Required(ValueKind::Text),
        "<HH:MM>",
        "Zero-fork wall clock stamp",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::GIT_BUDGET_US,
        "git-budget-us",
        None,
        &[],
        ValueSpec::Required(ValueKind::UInt {
            min: 0,
            max: u64::MAX,
        }),
        "<US>",
        "Git probe time budget in microseconds",
        HelpGroup::Option,
    ),
    F_JSON,
    F_THEME,
    F_COLOR,
    F_NO_COLOR,
    F_HELP,
];

const HOOK_FLAGS: &[FlagSpec] = &[
    fl(
        stride_flags::CMD,
        "cmd",
        None,
        &[],
        ValueSpec::Required(ValueKind::Text),
        "<COMMAND>",
        "Command line text to record into SQLite WAL",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::SESSION,
        "session",
        None,
        &[],
        ValueSpec::Required(ValueKind::UInt {
            min: 0,
            max: u64::MAX,
        }),
        "<ID>",
        "Shell session identifier (typically $$)",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::MAX_EVENTS,
        "max-events",
        None,
        &[],
        ValueSpec::Required(ValueKind::UInt {
            min: 1,
            max: u64::MAX,
        }),
        "<N>",
        "Maximum history events retained in WAL",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::STATUS,
        "status",
        None,
        &[],
        ValueSpec::Required(ValueKind::Int {
            min: i32::MIN as i64,
            max: i32::MAX as i64,
        }),
        "<CODE>",
        "Previous command exit code",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::DURATION_MS,
        "duration-ms",
        None,
        &[],
        ValueSpec::Required(ValueKind::UInt {
            min: 0,
            max: u64::MAX,
        }),
        "<MS>",
        "Previous command duration in milliseconds",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::JOBS,
        "jobs",
        None,
        &[],
        ValueSpec::Required(ValueKind::UInt {
            min: 0,
            max: u16::MAX as u64,
        }),
        "<N>",
        "Active background job count",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::CWD,
        "cwd",
        None,
        &[],
        ValueSpec::Required(ValueKind::Path),
        "<DIR>",
        "Override current working directory",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::COLS,
        "cols",
        None,
        &[],
        ValueSpec::Required(ValueKind::UInt {
            min: 1,
            max: u16::MAX as u64,
        }),
        "<COLS>",
        "Override terminal width in columns",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::VI_NORMAL,
        "vi-normal",
        None,
        &[],
        ValueSpec::None,
        "",
        "Render prompt in Vi Normal mode indicator",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::COMPACT,
        "compact",
        None,
        &[],
        ValueSpec::None,
        "",
        "Single-line compact prompt layout",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::STYLE,
        "style",
        None,
        &[],
        ValueSpec::Required(ValueKind::Text),
        "<STYLE>",
        "Prompt style: kiln | hairline",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::STAMP,
        "stamp",
        None,
        &[],
        ValueSpec::Required(ValueKind::Text),
        "<LABEL>",
        "Kiln hanko stamp label",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::CLOCK,
        "clock",
        None,
        &[],
        ValueSpec::Required(ValueKind::Text),
        "<HH:MM>",
        "Zero-fork wall clock stamp",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::GIT_BUDGET_US,
        "git-budget-us",
        None,
        &[],
        ValueSpec::Required(ValueKind::UInt {
            min: 0,
            max: u64::MAX,
        }),
        "<US>",
        "Git probe time budget in microseconds",
        HelpGroup::Option,
    ),
    F_JSON,
    F_THEME,
    F_COLOR,
    F_NO_COLOR,
    F_HELP,
];

const HISTORY_FLAGS: &[FlagSpec] = &[
    fl(
        stride_flags::INLINE,
        "inline",
        None,
        &[],
        ValueSpec::None,
        "",
        "Open interactive Ctrl-R inline fuzzy drawer on /dev/tty",
        HelpGroup::Mode,
    ),
    fl(
        stride_flags::QUERY,
        "query",
        Some('q'),
        &[],
        ValueSpec::Required(ValueKind::Text),
        "<TEXT>",
        "Initial fuzzy filter query",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::SCOPE,
        "scope",
        None,
        &[],
        ValueSpec::Required(ValueKind::Enum(SCOPE_VALUES)),
        "<SCOPE>",
        "History scope: global | cwd | repo | session",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::EXIT_ZERO,
        "exit-zero",
        None,
        &[],
        ValueSpec::None,
        "",
        "Filter to exit-0 commands only",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::SESSION,
        "session",
        None,
        &[],
        ValueSpec::Required(ValueKind::UInt {
            min: 0,
            max: u64::MAX,
        }),
        "<ID>",
        "Filter to a specific shell session ID",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::LIMIT,
        "limit",
        Some('n'),
        &[],
        ValueSpec::Required(ValueKind::UInt {
            min: 1,
            max: 100_000,
        }),
        "<N>",
        "Maximum history rows returned [default: 50]",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::HEIGHT,
        "height",
        None,
        &[],
        ValueSpec::Required(ValueKind::UInt { min: 3, max: 60 }),
        "<ROWS>",
        "Inline drawer height in rows [default: 10]",
        HelpGroup::Option,
    ),
    F_JSON,
    F_JSONL,
    F_THEME,
    F_COLOR,
    F_NO_COLOR,
    F_HELP,
];

const PICK_FLAGS: &[FlagSpec] = &[
    fl(
        stride_flags::MULTI,
        "multi",
        Some('m'),
        &[],
        ValueSpec::None,
        "",
        "Enable multi-select (Tab to mark items)",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::FILTER,
        "filter",
        None,
        &[],
        ValueSpec::Optional(ValueKind::Text),
        "QUERY",
        "Non-interactive batch filter mode (no /dev/tty)",
        HelpGroup::Mode,
    ),
    fl(
        stride_flags::SELECT_ONE,
        "select-1",
        Some('1'),
        &[],
        ValueSpec::None,
        "",
        "Auto-select immediately when exactly 1 candidate matches",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::QUERY,
        "query",
        Some('q'),
        &[],
        ValueSpec::Required(ValueKind::Text),
        "<TEXT>",
        "Initial fuzzy filter query",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::JSONL,
        "jsonl",
        None,
        &[],
        ValueSpec::None,
        "",
        "Parse stdin as JSONL records, emitting byte-exact original lines",
        HelpGroup::Mode,
    ),
    fl(
        stride_flags::DELIMITER,
        "delimiter",
        Some('d'),
        &[],
        ValueSpec::Required(ValueKind::Text),
        "<STR>",
        "Split delimited stdin records by delimiter string",
        HelpGroup::Mode,
    ),
    fl(
        stride_flags::SHOW,
        "show",
        None,
        &[],
        ValueSpec::Required(ValueKind::Text),
        "<FIELDS>",
        "Comma-separated JSONL field paths or 1-based delimited columns to display/match",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::EMIT,
        "emit",
        None,
        &[],
        ValueSpec::Required(ValueKind::Text),
        "<COLS>",
        "Comma-separated 1-based delimited columns to emit (or 'all' for full line)",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::READ0,
        "read0",
        None,
        &[],
        ValueSpec::None,
        "",
        "Split stdin records on NUL (\\0) bytes instead of newlines",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::PRINT0,
        "print0",
        None,
        &[],
        ValueSpec::None,
        "",
        "Terminate emitted records with NUL (\\0) bytes instead of newlines",
        HelpGroup::Output,
    ),
    fl(
        stride_flags::HEIGHT,
        "height",
        None,
        &[],
        ValueSpec::Required(ValueKind::UInt { min: 3, max: 60 }),
        "<ROWS>",
        "Inline drawer height in rows [default: 10]",
        HelpGroup::Option,
    ),
    F_JSON,
    F_THEME,
    F_COLOR,
    F_NO_COLOR,
    F_HELP,
];

const COMPLETE_FLAGS: &[FlagSpec] = &[
    fl(
        stride_flags::LINE,
        "line",
        None,
        &[],
        ValueSpec::Required(ValueKind::Text),
        "<LINE>",
        "Command line buffer (defaults to COMP_LINE)",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::CURSOR,
        "cursor",
        None,
        &[],
        ValueSpec::Required(ValueKind::UInt {
            min: 0,
            max: usize::MAX as u64,
        }),
        "<BYTE>",
        "Cursor byte offset (defaults to COMP_POINT)",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::LIMIT,
        "limit",
        Some('n'),
        &[],
        ValueSpec::Required(ValueKind::UInt {
            min: 1,
            max: 10_000,
        }),
        "<N>",
        "Maximum completion candidates [default: 50]",
        HelpGroup::Option,
    ),
    F_JSON,
    F_HELP,
];

const IMPORT_FLAGS: &[FlagSpec] = &[
    fl(
        stride_flags::BASH,
        "bash",
        None,
        &[],
        ValueSpec::Required(ValueKind::Path),
        "<FILE>",
        "Import history entries from a bash_history file",
        HelpGroup::Mode,
    ),
    fl(
        stride_flags::ATUIN,
        "atuin",
        None,
        &[],
        ValueSpec::Required(ValueKind::Path),
        "<DB>",
        "Import history entries from an Atuin SQLite database",
        HelpGroup::Mode,
    ),
    F_HELP,
];

const INIT_FLAGS: &[FlagSpec] = &[
    fl(
        stride_flags::WITH_Z,
        "with-z",
        None,
        &[],
        ValueSpec::None,
        "",
        "Emit z / zi frecency directory jumper shell functions",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::VERBS,
        "verbs",
        None,
        &[],
        ValueSpec::None,
        "",
        "Emit opt-in shell verbs (seame, rgs, cks, gls), __collet_edit_loc, and Ctrl-T/Alt-C bindings",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::CMD,
        "cmd",
        None,
        &[],
        ValueSpec::Required(ValueKind::Text),
        "<NAME>",
        "Emit a cd wrapper function with the given name",
        HelpGroup::Option,
    ),
    F_HELP,
];

const JUMP_SUBCOMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "add",
        about: "Record a directory visit in the frecency table",
        usage: &["stride jump add <DIR>"],
        flags: &[F_HELP],
        args: &[ArgSpec {
            name: "<DIR>",
            help: "Directory path to record",
            multiple: false,
            required: true,
        }],
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "query",
        about: "Resolve the best matching directory by frecency terms",
        usage: &["stride jump query [TERMS...] [--json]"],
        flags: &[F_JSON, F_HELP],
        args: &[ArgSpec {
            name: "[TERMS...]",
            help: "Subsequence query terms",
            multiple: true,
            required: false,
        }],
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "list",
        about: "List tracked directories ordered by frecency",
        usage: &["stride jump list [--limit <N>] [--json]"],
        flags: &[
            fl(
                stride_flags::LIMIT,
                "limit",
                Some('n'),
                &[],
                ValueSpec::Required(ValueKind::UInt {
                    min: 1,
                    max: 100_000,
                }),
                "<N>",
                "Maximum directories returned [default: 50]",
                HelpGroup::Option,
            ),
            F_JSON,
            F_HELP,
        ],
        args: &[],
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "interactive",
        about: "Open interactive inline directory jumper drawer (zi)",
        usage: &["stride jump interactive [--query <TEXT>] [--height <ROWS>] [QUERY...]"],
        flags: &[
            fl(
                stride_flags::QUERY,
                "query",
                Some('q'),
                &[],
                ValueSpec::Required(ValueKind::Text),
                "<TEXT>",
                "Initial fuzzy filter query",
                HelpGroup::Option,
            ),
            fl(
                stride_flags::HEIGHT,
                "height",
                None,
                &[],
                ValueSpec::Required(ValueKind::UInt { min: 3, max: 60 }),
                "<ROWS>",
                "Inline drawer height in rows [default: 10]",
                HelpGroup::Option,
            ),
            F_THEME,
            F_COLOR,
            F_NO_COLOR,
            F_HELP,
        ],
        args: &[ArgSpec {
            name: "[QUERY...]",
            help: "Initial query terms",
            multiple: true,
            required: false,
        }],
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
];

const THEME_PALETTE_ARG: &[ArgSpec] = &[ArgSpec {
    name: "[PALETTE]",
    help: "Optional palette name (alternative to --theme)",
    multiple: false,
    required: false,
}];

const THEME_SUBCOMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "env",
        about: "Emit shell export statements for palette bridges",
        usage: &["stride theme env [--theme <PALETTE>] [--dir <PATH>] [PALETTE]"],
        flags: &[
            F_THEME_SHORT,
            fl(
                stride_flags::DIR,
                "dir",
                None,
                &["config-dir"],
                ValueSpec::Required(ValueKind::Path),
                "<PATH>",
                "Bridge theme output directory",
                HelpGroup::Option,
            ),
            F_HELP,
        ],
        args: THEME_PALETTE_ARG,
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "apply",
        about: "Write sentinel-guarded palette bridge files atomically",
        usage: &["stride theme apply [--theme <PALETTE>] [--dir <PATH>] [--dry-run] [PALETTE]"],
        flags: &[
            F_THEME_SHORT,
            fl(
                stride_flags::DIR,
                "dir",
                None,
                &["config-dir"],
                ValueSpec::Required(ValueKind::Path),
                "<PATH>",
                "Bridge theme output directory",
                HelpGroup::Option,
            ),
            fl(
                stride_flags::DRY_RUN,
                "dry-run",
                None,
                &[],
                ValueSpec::None,
                "",
                "Preview target paths without writing files",
                HelpGroup::Option,
            ),
            F_HELP,
        ],
        args: THEME_PALETTE_ARG,
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "adopt",
        about: "Plan or write bridge theme adoption (dry-run by default; refuses symlinks)",
        usage: &["stride theme adopt [--write] [--theme <PALETTE>] [--dir <PATH>] [PALETTE]"],
        flags: &[
            fl(
                stride_flags::WRITE,
                "write",
                None,
                &[],
                ValueSpec::None,
                "",
                "Write theme slots under ~/.config/collet/theme/ (never overwrites symlinks)",
                HelpGroup::Option,
            ),
            F_THEME_SHORT,
            fl(
                stride_flags::DIR,
                "dir",
                None,
                &["config-dir"],
                ValueSpec::Required(ValueKind::Path),
                "<PATH>",
                "Bridge theme output directory",
                HelpGroup::Option,
            ),
            F_HELP,
        ],
        args: THEME_PALETTE_ARG,
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "osc",
        about: "Emit OSC 4/10/11/12 live terminal palette escape sequences",
        usage: &["stride theme osc [--theme <PALETTE>] [PALETTE]"],
        flags: &[F_THEME_SHORT, F_HELP],
        args: THEME_PALETTE_ARG,
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "check",
        about: "Audit WCAG contrast and ANSI-16 invariants for a palette",
        usage: &["stride theme check [--theme <PALETTE>] [--json] [PALETTE]"],
        flags: &[F_THEME_SHORT, F_JSON, F_HELP],
        args: THEME_PALETTE_ARG,
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "list",
        about: "List all built-in compiled palettes and aliases",
        usage: &["stride theme list [--json]"],
        flags: &[F_JSON, F_HELP],
        args: &[],
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
];

const QUERY_ARGS: &[ArgSpec] = &[ArgSpec {
    name: "[QUERY...]",
    help: "Optional fuzzy filter query terms",
    multiple: true,
    required: false,
}];

const STRIDE_SUBCOMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "prompt",
        about: "Render sub-2ms zero-fork PS1 prompt",
        usage: &["stride prompt [OPTIONS]"],
        flags: PROMPT_FLAGS,
        args: &[],
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "hook",
        about: "Record command into SQLite WAL and render PS1 in one call",
        usage: &["stride hook [OPTIONS]"],
        flags: HOOK_FLAGS,
        args: &[],
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "record",
        about: "Record a command into SQLite WAL without rendering PS1",
        usage: &["stride record [OPTIONS]"],
        flags: HOOK_FLAGS,
        args: &[],
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "history",
        about: "Query fuzzy shell history (plain, --json, --jsonl, or --inline)",
        usage: &["stride history [OPTIONS] [QUERY...]"],
        flags: HISTORY_FLAGS,
        args: QUERY_ARGS,
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "search",
        about: "Interactive Ctrl-R inline history drawer",
        usage: &["stride search [OPTIONS] [QUERY...]"],
        flags: HISTORY_FLAGS,
        args: QUERY_ARGS,
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "jump",
        about: "Frecency directory jumper (z / zi)",
        usage: &["stride jump <add|query|list|interactive> [OPTIONS]"],
        flags: &[F_HELP],
        args: &[],
        subcommands: JUMP_SUBCOMMANDS,
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "pick",
        about: "Generic stdin fuzzy choice drawer (lines, JSONL & delimited records)",
        usage: &["<cmd> | stride pick [OPTIONS] [QUERY...]"],
        flags: PICK_FLAGS,
        args: QUERY_ARGS,
        subcommands: &[],
        examples: &[ExampleSpec {
            cmd: "fd --type f | stride pick --multi",
            desc: "Fuzzy pick one or more files from stdin",
        }],
        env_vars: &[],
        exit_codes: &[
            ExitSpec {
                code: EXIT_OK,
                help: "Selection confirmed",
            },
            ExitSpec {
                code: EXIT_NEGATIVE,
                help: "Empty input or zero matches",
            },
            ExitSpec {
                code: EXIT_USAGE,
                help: "Invalid flags",
            },
            ExitSpec {
                code: EXIT_SIGINT,
                help: "Cancelled by user (Esc / Ctrl-C)",
            },
        ],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "complete",
        about: "Tier 2 native Rust shell completions (0 forks)",
        usage: &["stride complete [--line <LINE>] [--cursor <BYTE>] [--limit <N>] [--json]"],
        flags: COMPLETE_FLAGS,
        args: &[ArgSpec {
            name: "[ARGS...]",
            help: "Optional Bash complete -C arguments",
            multiple: true,
            required: false,
        }],
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "theme",
        about: "Manage Sanzo Wada & Carbon Canon theme bridges",
        usage: &["stride theme <env|apply|adopt|osc|check|list> [OPTIONS]"],
        flags: &[F_HELP],
        args: &[],
        subcommands: THEME_SUBCOMMANDS,
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "doctor",
        about: "Audit shell integration, palette bridges, and terminal capabilities (0 forks)",
        usage: &["stride doctor [--json] [--theme <PALETTE>] [--color <WHEN>] [--no-color]"],
        flags: DOCTOR_FLAGS,
        args: &[],
        subcommands: &[],
        examples: &[
            ExampleSpec {
                cmd: "stride doctor",
                desc: "Render Carbon Canon workstation conformance table",
            },
            ExampleSpec {
                cmd: "stride doctor --json",
                desc: "Emit canonical stride.doctor.v1 JSON envelope",
            },
        ],
        env_vars: &[],
        exit_codes: &[
            ExitSpec {
                code: EXIT_OK,
                help: "All applicable checks passed (fail == 0)",
            },
            ExitSpec {
                code: EXIT_NEGATIVE,
                help: "One or more applicable checks failed (fail > 0)",
            },
            ExitSpec {
                code: EXIT_USAGE,
                help: "Invalid flags",
            },
        ],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "import",
        about: "Import bash_history or Atuin SQLite history into stride",
        usage: &["stride import --bash <FILE>", "stride import --atuin <DB>"],
        flags: IMPORT_FLAGS,
        args: &[],
        subcommands: &[],
        examples: &[],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
    CommandSpec {
        name: "init",
        about: "Emit Bash Stage A + optional Stage B (libstride.so) integration script",
        usage: &["stride init bash [--with-z] [--verbs] [--cmd <NAME>]"],
        flags: INIT_FLAGS,
        args: &[ArgSpec {
            name: "<SHELL>",
            help: "Target shell (currently: bash)",
            multiple: false,
            required: true,
        }],
        subcommands: &[],
        examples: &[ExampleSpec {
            cmd: "eval \"$(stride init bash --with-z)\"",
            desc: "Enable stride prompt, Ctrl-R, Stage B builtin, and z/zi",
        }],
        env_vars: &[],
        exit_codes: &[],
        completes_git_refs: false,
    },
];

const DOCTOR_FLAGS: &[FlagSpec] = &[F_JSON, F_THEME, F_COLOR, F_NO_COLOR, F_HELP];

const THEME_EXTRA_FLAGS: &[FlagSpec] = &[
    fl(
        stride_flags::DIR,
        "dir",
        None,
        &["config-dir"],
        ValueSpec::Required(ValueKind::Path),
        "<PATH>",
        "Bridge theme output directory",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::DRY_RUN,
        "dry-run",
        None,
        &[],
        ValueSpec::None,
        "",
        "Preview target paths without writing files",
        HelpGroup::Option,
    ),
    fl(
        stride_flags::WRITE,
        "write",
        None,
        &[],
        ValueSpec::None,
        "",
        "Write theme slots under ~/.config/collet/theme/ (never overwrites symlinks)",
        HelpGroup::Option,
    ),
];

pub(crate) const STRIDE_COMPLETION_SUBS: &[crate::specs::LiteSub] = &[
    crate::specs::LiteSub {
        name: "prompt",
        about: "Render sub-2ms zero-fork PS1 prompt",
        flag_groups: &[PROMPT_FLAGS],
    },
    crate::specs::LiteSub {
        name: "hook",
        about: "Record command into SQLite WAL and render PS1 in one call",
        flag_groups: &[HOOK_FLAGS],
    },
    crate::specs::LiteSub {
        name: "record",
        about: "Record a command into SQLite WAL without rendering PS1",
        flag_groups: &[HOOK_FLAGS],
    },
    crate::specs::LiteSub {
        name: "history",
        about: "Query fuzzy shell history (plain, --json, --jsonl, or --inline)",
        flag_groups: &[HISTORY_FLAGS],
    },
    crate::specs::LiteSub {
        name: "search",
        about: "Interactive Ctrl-R inline history drawer",
        flag_groups: &[HISTORY_FLAGS],
    },
    crate::specs::LiteSub {
        name: "jump",
        about: "Frecency directory jumper (z / zi)",
        flag_groups: &[HISTORY_FLAGS],
    },
    crate::specs::LiteSub {
        name: "pick",
        about: "Generic stdin fuzzy choice drawer (lines, JSONL & delimited records)",
        flag_groups: &[PICK_FLAGS],
    },
    crate::specs::LiteSub {
        name: "complete",
        about: "Tier 2 native Rust shell completions (0 forks)",
        flag_groups: &[COMPLETE_FLAGS],
    },
    crate::specs::LiteSub {
        name: "theme",
        about: "Manage Sanzo Wada & Carbon Canon theme bridges",
        flag_groups: &[THEME_EXTRA_FLAGS],
    },
    crate::specs::LiteSub {
        name: "doctor",
        about: "Audit shell integration, palette bridges, and terminal capabilities (0 forks)",
        flag_groups: &[DOCTOR_FLAGS],
    },
    crate::specs::LiteSub {
        name: "import",
        about: "Import bash_history or Atuin SQLite history into stride",
        flag_groups: &[IMPORT_FLAGS],
    },
    crate::specs::LiteSub {
        name: "init",
        about: "Emit Bash Stage A + optional Stage B (libstride.so) integration script",
        flag_groups: &[INIT_FLAGS],
    },
];

/// Canonical declarative specification for `stride`.
pub const STRIDE_SPEC: CommandSpec = CommandSpec {
    name: "stride",
    about: "Zero-fork Bash prompt, inline fuzzy history, frecency jump & choice drawer",
    usage: &["stride <COMMAND> [OPTIONS]", "stride help [COMMAND]"],
    flags: &[F_THEME, F_COLOR, F_NO_COLOR, F_HELP, F_VERSION],
    args: &[],
    subcommands: STRIDE_SUBCOMMANDS,
    examples: &[
        ExampleSpec {
            cmd: "eval \"$(stride init bash --with-z)\"",
            desc: "Activate stride in ~/.bashrc",
        },
        ExampleSpec {
            cmd: "fd | stride pick",
            desc: "Fuzzy select from stdin without AltScreen",
        },
        ExampleSpec {
            cmd: "stride history --json",
            desc: "Export deterministic history JSON envelope",
        },
    ],
    env_vars: &[
        EnvSpec {
            name: "COLLET_THEME",
            help: "Canonical palette name (overridden by STRIDE_THEME or --theme)",
        },
        EnvSpec {
            name: "STRIDE_STYLE",
            help: "Prompt style: kiln | hairline",
        },
        EnvSpec {
            name: "STRIDE_STAMP",
            help: "Kiln hanko stamp label",
        },
        EnvSpec {
            name: "STRIDE_CLOCK",
            help: "Set to 1 to show zero-fork HH:MM clock",
        },
        EnvSpec {
            name: "STRIDE_DB",
            help: "Override SQLite WAL history database path",
        },
        EnvSpec {
            name: "NO_COLOR",
            help: "Disable ANSI color output when non-empty",
        },
    ],
    exit_codes: &[
        ExitSpec {
            code: EXIT_OK,
            help: "Success",
        },
        ExitSpec {
            code: EXIT_NEGATIVE,
            help: "No match or empty input",
        },
        ExitSpec {
            code: EXIT_USAGE,
            help: "Invalid command or flags",
        },
        ExitSpec {
            code: EXIT_FAILURE,
            help: "Runtime, database, or I/O failure",
        },
        ExitSpec {
            code: EXIT_SIGINT,
            help: "Interactive drawer cancelled (Esc / Ctrl-C)",
        },
    ],
    completes_git_refs: false,
};
