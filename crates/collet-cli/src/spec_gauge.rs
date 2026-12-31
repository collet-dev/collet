//! Declarative CLI specification for `gauge` (RFC-0002 §3.4, RFC-0011).

use collet_schema::{EXIT_FAILURE, EXIT_OK, EXIT_SIGINT, EXIT_USAGE};

use crate::model::{
    CommandSpec, EnvSpec, ExampleSpec, ExitSpec, FlagSpec, HelpGroup, ValueKind, ValueSpec,
};

/// Canonical flag IDs for top-level `gauge` and `gauge signal`.
pub mod gauge_flags {
    use crate::model::FlagId;

    pub const SUMMARY: FlagId = FlagId(1);
    pub const PORTS: FlagId = FlagId(2);
    pub const PROCS: FlagId = FlagId(20);
    pub const JSON: FlagId = FlagId(3);
    pub const JSONL: FlagId = FlagId(4);
    pub const SAMPLE_MS: FlagId = FlagId(5);
    pub const INTERVAL_MS: FlagId = FlagId(6);
    pub const COUNT: FlagId = FlagId(7);
    pub const FILTER: FlagId = FlagId(8);
    pub const GROVE: FlagId = FlagId(9);
    pub const TREE: FlagId = FlagId(10);
    pub const GROUP_BY_GROVE: FlagId = FlagId(11);
    pub const SORT: FlagId = FlagId(12);
    pub const THREADS: FlagId = FlagId(13);
    pub const VERBOSE: FlagId = FlagId(14);
    pub const THEME: FlagId = FlagId(15);
    pub const COLOR: FlagId = FlagId(16);
    pub const NO_COLOR: FlagId = FlagId(17);
    pub const HELP: FlagId = FlagId(18);
    pub const VERSION: FlagId = FlagId(19);

    pub const SIG_PID: FlagId = FlagId(101);
    pub const SIG_START_TICKS: FlagId = FlagId(102);
    pub const SIG_NAME: FlagId = FlagId(103);
    pub const SIG_STDIN_JSONL: FlagId = FlagId(104);
}

const COLOR_VALUES: &[&str] = &["auto", "always", "never"];
const SORT_VALUES: &[&str] = &["cpu", "mem", "io", "pid", "time", "grove"];

const GAUGE_SIGNAL_FLAGS: &[FlagSpec] = &[
    FlagSpec {
        id: gauge_flags::SIG_STDIN_JSONL,
        long: "stdin-jsonl",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Read {pid, start_ticks[, sig]} JSONL targets from stdin",
        group: HelpGroup::Mode,
    },
    FlagSpec {
        id: gauge_flags::SIG_PID,
        long: "pid",
        short: None,
        aliases: &[],
        value: ValueSpec::Required(ValueKind::UInt {
            min: 1,
            max: u32::MAX as u64,
        }),
        value_name: "<PID>",
        help: "Target Linux process ID (paired with --start-ticks)",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: gauge_flags::SIG_START_TICKS,
        long: "start-ticks",
        short: None,
        aliases: &[],
        value: ValueSpec::Required(ValueKind::UInt {
            min: 0,
            max: u64::MAX,
        }),
        value_name: "<TICKS>",
        help: "Expected /proc/<pid>/stat field 22 starttime ticks",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: gauge_flags::SIG_NAME,
        long: "sig",
        short: Some('s'),
        aliases: &[],
        value: ValueSpec::Required(ValueKind::Text),
        value_name: "<SIGNAL>",
        help: "Signal to send: TERM | KILL | INT | HUP | STOP | CONT | USR1 | USR2",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: gauge_flags::JSON,
        long: "json",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Emit deterministic gauge.signal.v1 JSON envelope",
        group: HelpGroup::Output,
    },
    FlagSpec {
        id: gauge_flags::THEME,
        long: "theme",
        short: None,
        aliases: &["palette"],
        value: ValueSpec::Required(ValueKind::Palette),
        value_name: "<PALETTE>",
        help: "Color palette (strop-copper|alder-olive|alder-dark|collet-dark|alder-light|collet-light|ansi-inherited)",
        group: HelpGroup::Global,
    },
    FlagSpec {
        id: gauge_flags::COLOR,
        long: "color",
        short: None,
        aliases: &[],
        value: ValueSpec::Required(ValueKind::Enum(COLOR_VALUES)),
        value_name: "<WHEN>",
        help: "Color output policy: auto | always | never",
        group: HelpGroup::Global,
    },
    FlagSpec {
        id: gauge_flags::NO_COLOR,
        long: "no-color",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Disable ANSI color output (alias for --color never)",
        group: HelpGroup::Global,
    },
    FlagSpec {
        id: gauge_flags::HELP,
        long: "help",
        short: Some('h'),
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Print help text and exit",
        group: HelpGroup::Global,
    },
];

const GAUGE_SUBCOMMANDS: &[CommandSpec] = &[CommandSpec {
    name: "signal",
    about: "Deliver a 3-step pidfd-verified signal to (pid, start_ticks) target(s)",
    usage: &[
        "gauge signal --pid <PID> --start-ticks <TICKS> [--sig TERM] [--json]",
        "gauge signal --stdin-jsonl [--sig TERM] [--json]",
    ],
    flags: GAUGE_SIGNAL_FLAGS,
    args: &[],
    subcommands: &[],
    examples: &[
        ExampleSpec {
            cmd: "gauge signal --pid 1234 --start-ticks 98765 --sig TERM",
            desc: "Send race-free SIGTERM verified via pidfd",
        },
        ExampleSpec {
            cmd: "gauge signal --stdin-jsonl --sig TERM --json",
            desc: "Deliver batch signals from JSONL stdin",
        },
    ],
    env_vars: &[],
    exit_codes: &[
        ExitSpec {
            code: EXIT_OK,
            help: "All requested signals delivered",
        },
        ExitSpec {
            code: EXIT_USAGE,
            help: "Invalid command-line flags or target combination",
        },
        ExitSpec {
            code: EXIT_FAILURE,
            help: "Target gone, start_ticks mismatch, EPERM, or I/O error",
        },
    ],
    completes_git_refs: false,
}];

const GAUGE_FLAGS: &[FlagSpec] = &[
    FlagSpec {
        id: gauge_flags::SUMMARY,
        long: "summary",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "One-shot 6-line terminal health summary (default --sample-ms 25)",
        group: HelpGroup::Mode,
    },
    FlagSpec {
        id: gauge_flags::PORTS,
        long: "ports",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "One-shot listening TCP / bound UDP port table with owning ProcessRef",
        group: HelpGroup::Mode,
    },
    FlagSpec {
        id: gauge_flags::PROCS,
        long: "procs",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "One-shot process list (pair with --jsonl for per-process JSONL records)",
        group: HelpGroup::Mode,
    },
    FlagSpec {
        id: gauge_flags::SAMPLE_MS,
        long: "sample-ms",
        short: None,
        aliases: &[],
        value: ValueSpec::Required(ValueKind::UInt {
            min: 0,
            max: 60_000,
        }),
        value_name: "<MS>",
        help: "CPU delta sample window in ms (0 disables wait)",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: gauge_flags::INTERVAL_MS,
        long: "interval-ms",
        short: Some('i'),
        aliases: &[],
        value: ValueSpec::Required(ValueKind::UInt {
            min: 1,
            max: 600_000,
        }),
        value_name: "<MS>",
        help: "Sampling interval in ms for --jsonl or TUI (default: 1000)",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: gauge_flags::COUNT,
        long: "count",
        short: Some('n'),
        aliases: &[],
        value: ValueSpec::Required(ValueKind::UInt {
            min: 1,
            max: u64::MAX,
        }),
        value_name: "<N>",
        help: "Maximum frames to emit in --jsonl mode",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: gauge_flags::FILTER,
        long: "filter",
        short: None,
        aliases: &[],
        value: ValueSpec::Required(ValueKind::Text),
        value_name: "<QUERY>",
        help: "Pre-fill live process filter",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: gauge_flags::GROVE,
        long: "grove",
        short: None,
        aliases: &[],
        value: ValueSpec::Required(ValueKind::Text),
        value_name: "<NAME>",
        help: "Filter processes to a specific Podman grove name",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: gauge_flags::TREE,
        long: "tree",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Start in F5 parent-child process tree view",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: gauge_flags::GROUP_BY_GROVE,
        long: "group-by-grove",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Start in G group-by-grove rollup view",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: gauge_flags::SORT,
        long: "sort",
        short: None,
        aliases: &[],
        value: ValueSpec::Required(ValueKind::Enum(SORT_VALUES)),
        value_name: "<COL>",
        help: "Sort column: cpu | mem | io | pid | time | grove",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: gauge_flags::THREADS,
        long: "threads",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Show user-space threads (TIDs)",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: gauge_flags::VERBOSE,
        long: "verbose",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Show unavailable optional telemetry notes in --summary",
        group: HelpGroup::Option,
    },
    FlagSpec {
        id: gauge_flags::JSON,
        long: "json",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Emit deterministic gauge.snapshot.v1 (or summary/ports) JSON envelope",
        group: HelpGroup::Output,
    },
    FlagSpec {
        id: gauge_flags::JSONL,
        long: "jsonl",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Stream newline-delimited gauge.snapshot.v1 JSON envelopes",
        group: HelpGroup::Output,
    },
    FlagSpec {
        id: gauge_flags::THEME,
        long: "theme",
        short: None,
        aliases: &["palette"],
        value: ValueSpec::Required(ValueKind::Palette),
        value_name: "<PALETTE>",
        help: "Color palette (strop-copper|alder-olive|alder-dark|collet-dark|alder-light|collet-light|ansi-inherited)",
        group: HelpGroup::Global,
    },
    FlagSpec {
        id: gauge_flags::COLOR,
        long: "color",
        short: None,
        aliases: &[],
        value: ValueSpec::Required(ValueKind::Enum(COLOR_VALUES)),
        value_name: "<WHEN>",
        help: "Color output policy: auto | always | never",
        group: HelpGroup::Global,
    },
    FlagSpec {
        id: gauge_flags::NO_COLOR,
        long: "no-color",
        short: None,
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Disable ANSI color output (alias for --color never)",
        group: HelpGroup::Global,
    },
    FlagSpec {
        id: gauge_flags::HELP,
        long: "help",
        short: Some('h'),
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Print help text and exit",
        group: HelpGroup::Global,
    },
    FlagSpec {
        id: gauge_flags::VERSION,
        long: "version",
        short: Some('V'),
        aliases: &[],
        value: ValueSpec::None,
        value_name: "",
        help: "Print gauge version and exit",
        group: HelpGroup::Global,
    },
];

pub(crate) const GAUGE_COMPLETION_SUBS: &[crate::specs::LiteSub] = &[crate::specs::LiteSub {
    name: "signal",
    about: "Deliver a 3-step pidfd-verified signal to (pid, start_ticks) target(s)",
    flag_groups: &[GAUGE_SIGNAL_FLAGS],
}];

/// Canonical declarative specification for `gauge`.
pub const GAUGE_SPEC: CommandSpec = CommandSpec {
    name: "gauge",
    about: "Linux & WSL2 process, cgroups v2, PSI, ports & grove observatory",
    usage: &[
        "gauge [OPTIONS]",
        "gauge --summary [--json] [--sample-ms <MS>]",
        "gauge --ports [--json | --jsonl]",
        "gauge --procs --jsonl [--sample-ms <MS>]",
        "gauge signal --pid <PID> --start-ticks <TICKS> [--sig <SIGNAL>] [--json]",
    ],
    flags: GAUGE_FLAGS,
    args: &[],
    subcommands: GAUGE_SUBCOMMANDS,
    examples: &[
        ExampleSpec {
            cmd: "gauge",
            desc: "Interactive AltScreen observatory on /dev/tty",
        },
        ExampleSpec {
            cmd: "gauge --summary",
            desc: "6-line host, CPU, memory, PSI & disk summary",
        },
        ExampleSpec {
            cmd: "gauge --ports --json",
            desc: "Emit bound TCP/UDP ports with owning ProcessRef",
        },
    ],
    env_vars: &[
        EnvSpec {
            name: "COLLET_THEME",
            help: "Canonical palette name (overridden by GAUGE_THEME or --theme)",
        },
        EnvSpec {
            name: "NO_COLOR",
            help: "Disable ANSI color output when non-empty",
        },
        EnvSpec {
            name: "CONTAINER_ID",
            help: "Active Podman grove name highlighted in the observatory",
        },
    ],
    exit_codes: &[
        ExitSpec {
            code: EXIT_OK,
            help: "Success",
        },
        ExitSpec {
            code: EXIT_USAGE,
            help: "Invalid command-line flags or arguments",
        },
        ExitSpec {
            code: EXIT_FAILURE,
            help: "Runtime, /proc, or signal delivery failure",
        },
        ExitSpec {
            code: EXIT_SIGINT,
            help: "Interrupted by user",
        },
    ],
    completes_git_refs: false,
};
