# Collet Decision Records (`docs/decisions/`)

This directory preserves **why** non-obvious architectural, algorithmic, verification, and packaging decisions in Collet were made—and which alternatives were explored and rejected—so future engineers and AI agents never have to excavate old chat transcripts or commit diffs to understand system invariants.

## Two-Tier Decision Hierarchy

Collet keeps decision documentation lean and non-duplicative:

1. **Architectural & Tool Admission RFCs (`docs/rfcs/NNNN-<slug>.md`)**
   - Used for **upfront, system-shaping designs**: the monorepo architecture ([RFC-0001](../rfcs/0001-monorepo-architecture.md)), each Tier 1 instrument admission (`0002` `gauge`, `0003` `seam`, `0004` `stride`), or adding a new workspace crate / Lean 4 proof domain.
   - Must be written and accepted *before* implementation crates land.
2. **Numbered Decision Records (`docs/decisions/NNNN-<slug>.md`)**
   - Used whenever we **refine, amend, or reverse** a choice previously recorded in an accepted RFC, or when implementation uncovers a sharp cross-cutting trade-off (e.g., kernel `/proc` edge behavior on WSL2, Bash 5.3 Readline hook quirk, SQLite WAL contention tuning) whose rationale must stay visible.
   - Keep each ADR crisp (**40–80 lines**). Never delete or rewrite old ADRs to hide history; mark superseded ADRs `Status: Superseded by ADR-NNNN` and link forward.

## When to Write an ADR

Write a new `docs/decisions/NNNN-<slug>.md` (4-digit zero-padded monotonic sequence: `0001-...`, `0002-...`) when:
- Reversing or narrowing any decision in `RFC-0001..0004` or a prior ADR;
- Changing a `tauten.v2.toml` component's allowed effects or dependency tier;
- Bumping a `collet-schema` `--json` `schema_version` or `stride` SQLite persisted schema (`tauten-persisted.lock`);
- Choosing between two viable algorithms, kernel syscalls, or ABI strategies where benchmarks or platform quirks eliminated an obvious contender.

Do **not** write an ADR for routine bug fixes, minor refactors, or formatting/lint cleanup.

## ADR Template

```markdown
# ADR-NNNN: <Short Imperative Decision Title>

- **Status:** Accepted | Superseded by ADR-MMMM
- **Date:** YYYY-MM-DD
- **Amends / Refs:** RFC-XXXX (if applicable), GitHub Issue #N

## Context
What concrete constraint, measurement, Linux/WSL2/Alder behavior, or verification finding forced a choice?

## Decision
State the exact technical call in 2–5 direct sentences.

## Explored & Rejected Alternatives
- **Alternative A:** Why it looked appealing, and the exact reason (latency, Tauten boundary, ABI, complexity, proof burden) it was rejected.
- **Alternative B:** ...

## Consequences & Verification Impact
What changes in `crates/*`, `tauten.v2.toml`, `tauten-persisted.lock`, `lean/Collet/*.lean`, or `tests/` enforce this decision mechanically?
```

## Baseline Decisions Index

Foundational decisions `D1`–`D5` are established in [RFC-0001 §6](../rfcs/0001-monorepo-architecture.md#6-architectural-decision-log--explored-alternatives). Future ADRs append below:

| ID | Decision Summary | Status | Source |
| :--- | :--- | :--- | :--- |
| **D1** | Single Cargo workspace monorepo (`collet-dev/collet`) over multi-repo per tool | Accepted | [RFC-0001 §6 D1](../rfcs/0001-monorepo-architecture.md#d1-single-monorepo-collet-devcollet-vs-multi-repo-per-tool) |
| **D2** | Separate static `musl` binaries (`gauge`, `seam`, `stride`) + `libstride.so` over BusyBox multi-call binary | Accepted | [RFC-0001 §6 D2](../rfcs/0001-monorepo-architecture.md#d2-separate-single-purpose-binaries-gauge-seam-stride-vs-busybox-multi-call-binary) |
| **D3** | Interactive Bash 5.x + schema-locked `--json` / `--jsonl` dual mode over custom Nushell-style shell | Accepted | [RFC-0001 §6 D3](../rfcs/0001-monorepo-architecture.md#d3-dual-mode-tty--schema-locked---json-in-bash-vs-custom-structured-shell-nushell-style) |
| **D4** | Permanent exclusion of POSIX coreutils, search, and `sed`/`awk` DSL fusion ("Borrowed Giants") | Accepted | [RFC-0001 §6 D4](../rfcs/0001-monorepo-architecture.md#d4-permanent-exclusion-of-coreutils--sedawk-dsl-fusion-borrowed-giants) |
| **D5** | Custom pure `collet-tui` cell grid + `rustix` `/dev/tty` (`io/collet-tty`) over `ratatui` + `crossterm` | Accepted | [RFC-0001 §6 D5](../rfcs/0001-monorepo-architecture.md#d5-custom-pure-collet-tui--rustix-devtty-collet-tty-vs-ratatui--crossterm) |
| **ADR-0001** | `v0.2.1` wide-viewport (`180c`), 32-core Broadsheet, and editorial rhythm refinements across `gauge`, `seam`, `stride` | Accepted | [ADR-0001](0001-v021-wide-viewport-refinements.md) |
| **ADR-0002** | Strike unused `stride.toml` (RFC-0004 §6.5) in favor of explicit CLI flags & `COLLET_*` / `<TOOL>_*` environment variables | Accepted | [ADR-0002](0002-strike-stride-toml.md) |
| **ADR-0003** | Relocate colliding `seam` / `gauge` single keys onto chords so list and text Vim motions stay prefix-free (`v0.6.0`) | Accepted | [ADR-0003](0003-vim-motion-key-relocations.md) |
| **ADR-0004** | Fall back to the cached `$PATH` executables for `stride` ghost text on never-run commands; admit only `.exe` and extension-less names from DrvFS | Accepted | [ADR-0004](0004-path-command-ghost-fallback.md) |
| **ADR-0005** | `gauge` view keys on tabs, `Esc` back to Procs, per-core band; next-key panel in `seam` and `gauge` | Accepted | [ADR-0005](0005-gauge-views-core-band-next-keys.md) |
| **ADR-0006** | `seam` opens interactive reviews with generated lock files folded and counted apart | Accepted | [ADR-0006](0006-fold-generated-lock-files.md) |
| **ADR-0007** | `reel` does not record its own query commands | Accepted | [ADR-0007](0007-reel-queries-are-not-recorded.md) |
| **ADR-0008** | Refresh the `stride` `$PATH` cache per directory: `stat()` native directories at a prompt, read 9p/DrvFS directories once per session while Readline is idle | Accepted | [ADR-0008](0008-path-cache-refresh-by-directory.md) |
| **ADR-0009** | `stride` `Tab` offers fuzzy completions only when nothing starts with the typed word, so a unique prefix match is inserted directly; command rows show where the command lives and whether it has been run | Accepted | [ADR-0009](0009-completion-list-prefix-first.md) |
| **ADR-0010** | `stride` `Ctrl-R` drawer shows ten results, marks failed commands with `✗ <code>` as well as colour, and replaces the repeated `selected` row with run and failure counts | Accepted | [ADR-0010](0010-history-drawer-rows-and-failure-marks.md) |
| **ADR-0011** | `libstride.so` treats Bash aliases and functions as known commands, reading the names from Bash's in-memory `aliases` / `shell_functions` tables at the prompt boundary (no fork) | Accepted | [ADR-0011](0011-aliases-and-functions-as-known-commands.md) |
| **ADR-0012** | Every loop in the set is first-party: the Bridge rung ends at loops, a Drive rung is added, `strop` joins the system, and multiplexers are neither owned nor bridged (refines D2) | Accepted | [ADR-0012](0012-loops-are-first-party.md) |
| **ADR-0013** | Where a first-party surface covers a function, the borrowed tool leaves the set: `seam` replaces `bat` for highlighted print, the agent harness is first-party only (`pi` out), and the owned benchmark runner is named `pace` | Accepted | [ADR-0013](0013-first-party-coverage-and-pace.md) |
