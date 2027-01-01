# RFC-0011: Collet CLI Grammar — One Specification for Flags, Help, Errors, Exit Codes & Environment

- **Status:** Accepted
- **Date:** 2026-12-31
- **Milestone:** `M7` (`v0.3.0`)
- **Tracking:** #40
- **Depends on:** [RFC-0008](0008-unified-experience-charter.md) (invariant E6; findings A8, A9, A10, A17), [ADR-0002](../decisions/0002-strike-stride-toml.md)
- **Amends:** RFC-0001 §2 (new crate, DAG), §3.2 (exit codes); RFC-0002 §3.4, RFC-0003 §7.3, RFC-0004 §6.5 (CLI surfaces)
- **Amended by:** [RFC-0016](0016-design-source-and-first-party-conformance.md) (§2.3, design-version flag)
- **Crates:** new `crates/collet-cli`; `collet-schema` (`envelope`); `collet-index` (`complete_specs`); `bins/{gauge,seam,stride,libstride}`

---

## 1. Problem

The command line is the first surface of every tool, and the three disagree on it. Each binary has its own hand-written argument loop (`bins/gauge/src/cli.rs`, `bins/seam/src/cli.rs`, `bins/stride/src/cli_args.rs` plus `cmd_theme.rs`, roughly 1 050 lines of argument handling in the first three files), its own help text, and its own wording for errors.

Observed on `v0.2.0`:

| | `gauge` | `seam` | `stride` |
| :--- | :--- | :--- | :--- |
| Help sections | `USAGE` `MODES` `OPTIONS` | `USAGE` `OPTIONS` | one line, no options listed |
| Help on a subcommand | n/a | n/a | `stride pick --help` → `unknown pick option: --help`, exit 2 |
| Unknown flag | `unknown argument '--bogus' (try --help)` | `unrecognized option '--bogus' (try --help)` | `unknown subcommand 'bogus'` (no hint) |
| Palette flag | `--theme` | `--theme` | `--palette` in `hook`; `--theme` \| `--palette` \| `-t` in `theme` |
| Palette names in help | `… strop \| ansi` | `… strop-copper \| ansi` | not listed |
| Palette environment | `COLLET_THEME` | `COLLET_THEME` | `COLLET_THEME` and `COLLET_PALETTE` |
| Runtime failure exit | – | 1 (same as "differences exist") | – |

Completion is a fourth copy—and has already drifted live in `v0.2.1`: `crates/collet-index/src/complete_specs.rs` advertises nonexistent subcommands (`gauge ps`, `gauge kill`, `gauge cgroup`, `seam diff`, `seam status`, `seam log`) that none of the deployed binaries accept. Generating Collet completions directly from `collet-cli::specs` eliminates this drift permanently.

---

## 2. Design

One declarative specification per tool. The parser, the help page, the error messages and the completion data are all produced from it.

### 2.1 `collet-cli` (pure, `effects = []`)

```rust
pub struct CommandSpec {
    pub name: &'static str,
    pub about: &'static str,
    pub usage: &'static [&'static str],
    pub flags: &'static [FlagSpec],
    pub positionals: &'static [PositionalSpec],
    pub subcommands: &'static [CommandSpec],
    pub examples: &'static [Example],
}

pub struct FlagSpec {
    pub id: FlagId,                    // u16 newtype, unique within a command
    pub long: &'static str,
    pub short: Option<char>,
    pub aliases: &'static [&'static str],   // accepted, never shown
    pub value: ValueSpec,              // None | Required(kind) | Optional(kind)
    pub help: &'static str,
    pub group: FlagGroup,              // Mode | Option | Output | Global
}

pub fn parse(spec: &CommandSpec, argv: &[String]) -> Result<Parsed, UsageError>;
pub fn render_help(spec: &CommandSpec, path: &[&str], caps: &TermCaps) -> String;
pub fn check_spec(spec: &CommandSpec) -> Result<(), SpecDefect>;
```

`ValueSpec` kinds are closed: `Int{min,max}`, `Enum(&[&str])`, `Path`, `Text`, `Palette`. `Parsed` gives typed access by `FlagId`; each binary still builds its own configuration struct from it, so domain validation stays where it is.

**Placement.** Tier 1, beside `collet-tui`: `allowed_deps = ["collet_term", "collet_schema"]`. The three tools' specifications live in `collet-cli::specs::{gauge,seam,stride}` as data-only modules, so that `collet-index` can read them for completion without depending on a binary. This is the one place a shared crate names the tools; it holds constants, not logic.

`check_spec` rejects duplicate long or short names, a `FlagId` used twice, an alias that equals another flag's name, and a flag with no help text. Each binary runs it in a unit test.

### 2.2 Grammar

1. Long flags are `--kebab-case`. A value may be attached with `=` or follow as the next argument. Optional values take `=` only.
2. Short flags are single letters and may be bundled when none takes a value.
3. `--` ends flag parsing.
4. `-h` and `--help` work at every level and exit 0. `-V` and `--version` print `<tool> <semver>`.
5. A subcommand is a bare word. `stride help <sub>` equals `stride <sub> --help`.
6. Unknown input is a usage error. Nothing is guessed, except that the hint may name the nearest flag within edit distance 2.

### 2.3 Flags every tool shares

| Flag | Meaning |
| :--- | :--- |
| `--json[=compact\|full]`, `--jsonl` | machine output, as today |
| `--theme <PALETTE>` | palette for this invocation. `--palette` is kept as a hidden alias |
| `--color <auto\|always\|never>` | `--no-color` is an alias for `--color never` |
| `-h`, `--help`, `-V`, `--version` | |

`<PALETTE>` values come from one constant derived from `PaletteId::from_name`, so help can never list a name the parser rejects.

### 2.4 Help layout

One layout, in this order, omitting empty sections:

```text
<tool> <version> — <about>

USAGE
  <usage lines>

COMMANDS | MODES
OPTIONS
OUTPUT
ENVIRONMENT
EXIT STATUS
EXAMPLES
```

On a terminal the page is styled from `SemanticTokens` (headings in `inks.ink` bold, flags in `accents.info`) and columns are aligned with the existing `AlignedColumns`. When standard output is not a terminal it is plain text with the same line breaks. Help fits 80 columns.

### 2.5 Errors

```text
seam: unknown option '--bogus'
hint: did you mean '--hex'? See 'seam --help'.
```

- Line 1 is `<tool>: <message>`, lower case, no trailing period, on standard error.
- Line 2 is optional and starts with `hint:`.
- When `--json` or `--jsonl` was requested, standard output also carries the existing `ErrorEnvelope` from `collet-schema`, so a pipeline receives a parseable failure.

Message wording is fixed for the common cases: `unknown option`, `unknown command`, `missing value for`, `invalid value '…' for '…' (expected …)`, `unexpected argument`.

### 2.6 Exit status

`collet-schema::envelope` already defines `EXIT_OK = 0`, `EXIT_ERROR = 1`, `EXIT_USAGE = 2`, `EXIT_SIGINT = 130`. Code 1 currently carries two meanings (A10). Proposed table:

| Code | Name | Meaning |
| :---: | :--- | :--- |
| 0 | `EXIT_OK` | success |
| 1 | `EXIT_NEGATIVE` | the tool ran and the answer is "no": differences exist (`--exit-code`), nothing matched, nothing selected |
| 2 | `EXIT_USAGE` | bad command line |
| 3 | `EXIT_FAILURE` | the tool could not do its job: unreadable file, not a repository, revision not found |
| 130 | `EXIT_SIGINT` | interrupted or cancelled by the user |

`EXIT_ERROR` is renamed and split. The visible change is that `seam`'s runtime failures move from 1 to 3, which makes `seam --exit-code` safe to test in scripts. `git diff` uses 1 for differences and values above 1 for errors, so this stays compatible in spirit.

**Shell wrapper contract for `130` (`EXIT_SIGINT`):** User cancel (`Esc`/`Ctrl-C` in a picker or `--locate` session) exits `130`. Every Collet shell wrapper (`zi`, `seame`, `__stride_ctrl_r`, and opt-in verbs) **must** treat exit `130` as a clean user cancel (`return 0`) so cancelling a picker never leaves a red non-zero prompt status badge.

### 2.7 Environment and configuration

**Environment.** `COLLET_<KEY>` applies to every tool; `<TOOL>_<KEY>` applies to one and wins. `COLLET_THEME` is canonical (including in `bins/libstride`, fixing its inconsistent `COLLET_PALETTE`-only check while keeping `collet-cli` help rendering out of `libstride.so` to preserve the `<= 512 KiB` size guard). `COLLET_PALETTE` is read for one more minor release with a note on standard error, then removed. `NO_COLOR` is honoured as today.

**Precedence.** flag > tool environment > `COLLET_` environment > built-in default.

**Configuration file (A17 — Resolved via [ADR-0002](../decisions/0002-strike-stride-toml.md)).** RFC-0004 §6.5's unused `stride.toml` is struck outright. Every setting is reachable through explicit CLI flags or environment variables, avoiding a dead parser, schema lock, and precedence layer.

### 2.8 Completion

`collet-index::complete_specs` reads `collet-cli::specs` (`gauge`, `seam`, `stride`, and `reel` in `M9`) directly instead of hand-listing flags and subcommands—permanently eliminating the live drift (`gauge ps`, `seam diff`, `seam log`). The hand-written entries for Borrowed Giants (`bat`, `rg`, …) are unaffected.

---

## 3. Verification

No Lean laws (RFC-0008 §6: nothing here is algebraic). Property and unit tests:

1. **Totality.** `parse` returns `Ok` or `UsageError` for arbitrary `argv`; it never panics.
2. **Coverage.** Every flag in a specification appears in its help page and in its completion list, and every flag the parser accepts is in the specification. These hold by construction; the test guards the construction.
3. **Round trip.** Rendering a `Parsed` back to canonical `argv` and parsing again yields the same `Parsed`.
4. **Golden help.** One plain-text snapshot per command at 80 columns. These are ordinary snapshots, not `.plate` fixtures.
5. **Exit status.** A PTY-free test per binary for each row of §2.6.

---

## 4. Migration

All changes are to days-old interfaces with one user, so there is no deprecation period except where noted.

| Change | Visible effect |
| :--- | :--- |
| `stride --help` and every `stride <sub> --help` print a full page | fixes A8 |
| `stride hook --palette` → `--theme` (alias kept) | `stride init bash` output changes |
| Help lists palettes from one constant | fixes A9 |
| `seam` runtime failures exit 3 | fixes A10 |
| Error wording unified | scripts matching on message text would break; none are known |
| `COLLET_PALETTE` deprecated | one release of overlap |

---

## 5. Explored Alternatives

1. **Adopt `clap` (rejected).** It solves parsing and help but brings a dependency tree and a derive layer into binaries that are currently static, small and audited by Tauten; and it would not produce the completion data `stride` needs in-process. The grammar here is small enough to own.
2. **Leave three parsers and add a conformance test (rejected).** A test can check exit codes and flag names. It cannot make three help renderers agree, and the completion copy would remain.
3. **One multi-call binary (rejected).** RFC-0001 D2 stands; a shared specification gives the consistency without the packaging change.
4. **Keep specifications inside each binary (rejected).** Then `collet-index` cannot see them, and completion stays hand-written.

---

## 6. Implementation Breakdown

1. `collet-cli`: types, `parse`, `check_spec`, `render_help`; `tauten.v2.toml` component; property tests.
2. `collet-schema`: exit table and rename.
3. `seam` onto `collet-cli`; exit 3 for failures.
4. `gauge` onto `collet-cli`.
5. `stride` onto `collet-cli`, including per-subcommand help.
6. `collet-index::complete_specs` reads `collet-cli::specs`.

Steps 3 – 5 are independent after 1 – 2.

---

## 7. Resolved Decisions

1. **Configuration file:** Option (a) locked — dead `stride.toml` is struck formally by [ADR-0002](../decisions/0002-strike-stride-toml.md).
2. **`--help` auto-paging:** Never auto-spawn `seam` from `--help`. Preserves the `0`-fork Tauten effect lock on `seam` and `stride` (`"process"` remains absent); users who want paged help compose `tool --help | seam`.
3. **Picker cancel exit status:** Locked to `130` (`EXIT_SIGINT`), matching `fzf`; Collet shell wrappers (`zi`, `seame`, `__stride_ctrl_r`) treat `130` as clean user cancel (`return 0`).
