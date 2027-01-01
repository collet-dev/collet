# Collet

**Precision terminal instruments on one true axis.**

Collet is a tightly curated, distro-agnostic, multiplexer-free Rust monorepo of daily terminal instruments for **Linux x86\_64 and WSL2**—built with pure reducers, [Tauten](https://tauten-dev.github.io/) architectural boundaries, and Lean 4 formal verification where algorithms and invariants matter.

[**Website & Interactive Tier 1 Mocks →**](https://collet-dev.github.io/) · [**Engineering Wiki (𝓑₂ & Proofs) →**](https://github.com/collet-dev/collet/wiki) · [Terminal Basis (𝓑₂)](docs/terminal-basis.md) · [World Charter](docs/world-charter.md) · [Tier 1 Admission Charter](docs/tier-1-admission.md) · [Decision Records](docs/decisions/README.md)

> **Status: `v0.7.0` shipped (`M0`–`M10`, `RFC-0001`–`0014`, `ADR-0001`–`0011`).** All 15 workspace crates pass **Tauten v2.11.1** (`0` errors, `0` warnings, empty `tauten-structure-ratchet.toml`, `TAU-P002` `0` uncovered serde boundaries) and **Lean 4** (**132 domain + 19 refinement theorems**, zero `sorry`, standard axioms only, `66` calibration claims / `130` perturbations / `failures=0`), plus **Sanzo Wada golden `.plate` fixtures** audited across all 7 palettes + `NoColor` × 8 widths (`48..180c`).

## Tier 1 Instruments (`|Tier 1| = 4`, Three Structural Positions)

| Instrument | Position | Replaces / Closes | Scope |
| :--- | :--- | :--- | :--- |
| **`gauge`** | Below | `htop`, brittle `ss`/`kill` pipelines | Dense Linux process, cgroups v2, PSI, Podman grove & `F6` ports observatory with identity-verified `pidfd` signaling, 32-core Broadsheet, and `--summary`/`--jsonl` machine modes. |
| **`seam`** | Below | `hunk`, `less`, fragmented pagers | Native Rust git diff reviewer & universal code/data/location pager (`Diff`, `PlainText` + safe SGR, `Hex`, `JsonStream`, unified `Locations` in `M8`) with `<10 ms` cold start and `0` forks. |
| **`stride`** | Inside + Below | `starship` + `atuin` + `flyline` + `fzf` | Sub-2 ms Bash prompt (`libstride.so` builtin + `OSC 133`), crash-safe SQLite WAL `Ctrl-R` history, record-preserving `stride pick`, `stride theme adopt`, and `stride doctor`. |
| **`reel`** | **Above** | Multiplexer-bound scrollback recall ($\rho$) | Multiplexer-agnostic, zero-emulation, zero-TUI PTY transcript relay (`tty_nr`-keyed `tmpfs` ring, `AltScreen` pause, `<50 µs` hot path) exposing `last`, `out`, `list`, and `locs` pipes ([RFC-0013](docs/rfcs/0013-reel-transcript-relay.md)). |

## What Collet Will Not Rewrite

Collet is **not** a POSIX coreutils replacement, a terminal multiplexer, or a text editor. World-class upstream tools stay pinned in `gripsack.toml` and Alder Linux images:

- `ripgrep`, `fd`, `sd`, `eza`, `bat`, `dust`, `yazi`, `hexyl`
- `jq`, `duckdb`, `xh`, `watchexec`, `hyperfine`, `fastfetch`
- `herdr`, `tuios`, `tmux`, `strop`, `hx`, and standard POSIX / GNU coreutils

## Engineering Bar

1. **Linux x86\_64 & WSL2 first.** Static `musl` binaries where possible (and ABI-pinned `libstride.so <= 512 KiB` for bash 5.x). Distro-agnostic—zero GTK, KWin, desktop, or multiplexer dependencies so the same binaries run on Ubuntu, Fedora, Arch, WSL2, and Alder Linux.
2. **Pure reducers, synchronous edge I/O.** `#![forbid(unsafe_code)]` across all pure crates (`effects = []` in Tauten), zero `unwrap`/`expect`/`panic!` in production code, synchronous SQLite WAL / `tmpfs` commits with persisted schema locks (`TAU-P001`).
3. **Shoulders of giants + Lean 4 proofs.** Proven algorithms (Histogram/Patience diff, Nucleo/Smith-Waterman fuzzy scoring, monotonic kernel tick accounting, chunk-invariant OSC 133 segmentation) paired with non-tautological Lean 4 laws, `TautenMachine.Calibrate` mutation calibration, and Rust-vs-Lean differential tests (`collet-calc`).

## Roadmap & Accepted RFCs

### Shipped (`M0`–`M6`, `v0.1.0`–`v0.2.1`)

1. **[RFC-0001: Monorepo Architecture, Verification Harness & Dual-Home Packaging](docs/rfcs/0001-monorepo-architecture.md)** *(Accepted — M0)* — workspace topology, `tauten.v2.toml` policy, shared pure crates (`collet-term`, `collet-schema`, `collet-tui`), `/dev/tty` edge adapter (`io/collet-tty`), Lean 4 `collet-calc` differential harness, and Linux/WSL2 + Alder Linux packaging.
2. **[RFC-0002: `gauge` — Linux/WSL2 Process & System Observatory](docs/rfcs/0002-gauge-process-observatory.md)** *(Accepted — M1)* — `(pid, start_ticks)` lifetime identity, 3-step verified `pidfd` + guarded `cgroup.kill`, cgroups v2/Podman grove rollup, PSI, `--summary`, `gauge.snapshot.v1`/`gauge.summary.v1`, and 14 Lean 4 theorems.
3. **[RFC-0003: `seam` — Native Rust Diff Reviewer & Terminal Pager](docs/rfcs/0003-seam-diff-pager.md)** *(Accepted — M2)* — iterative Histogram/Myers diff, bounded intraline alignment, zero-unsafe `0 ms` 7-role lexical highlighter, virtualized split/unified engine, zero-fork `gix-*`, streaming `stdin` pager, `seam.diff.v1`, and 6 Lean 4 proof laws.
4. **[RFC-0004: `stride` — Unified Bash Shell Companion](docs/rfcs/0004-stride-shell-companion.md)** *(Accepted — M3)* — `<2 ms` zero-fork prompt, sync SQLite WAL history + $O(n)$ secret redaction + Q16.16 frecency/Smith-Waterman `Ctrl-R` inline drawer + `z` jump, 3-tier zero-man-scraping completions, modal Vi + 2D multiline editing, `libstride.so` Bash 5.x builtin, and 16 Lean 4 theorems.
5. **[RFC-0005: Unified Terminal Design Language & Presentation Bridges ("The Carbon Canon")](docs/rfcs/0005-terminal-design-and-presentation.md)** *(Accepted — M3/M4)* — 6 visual laws across `alder`/`strop`/`writfold`/`collet`, `SyntaxTokens` (`type_name != focus`), Lean-proved ANSI-16 integer WCAG contrast, `collet-term::bridges` + `stride theme <env|apply|osc|check|list>`, and `seam` Universal Presenter (`Hex`, `JsonStream`, `--paging=never`/`--inline`).
6. **[RFC-0006: Sanzo Wada Terminal Look-Plates, Proved Drawing Primitives & Parity Harness](docs/rfcs/0006-wada-look-plates-and-drawing-proofs.md)** *(Accepted — M5 / `v0.2.0`; refined by [ADR-0001](docs/decisions/0001-v021-wide-viewport-refinements.md) in M6 / `v0.2.1`)* — Sanzo Wada Plates 263/268/343 ([approved look-plates](docs/design/wada-look-plates.md)), pure `collet-tui` drawing widgets, `Collet.Draw` Lean 4 geometry/color/overlay laws, and semantic `.plate` + multi-palette/width `FrameAuditor` verification.

### Next Milestones (`M7`–`M9`, `v0.3.0`–`v0.5.0`)

7. **[RFC-0007: Terminal Basis Revision (𝓑₂) & Tier 1 Audit](docs/rfcs/0007-basis-revision-and-tier1-audit.md)** *(Accepted — M7–M9)* — multiplexer-free $\mathcal{B}_2$ basis (`|Tier 1| = 4`), three positions (*Inside / Below / Above*), five bridges ($\eta, \sigma, \mu, \rho, \Omega$), checkable 26-task reachability gate (`docs/basis/`, `tests/basis.rs`), and Bash 4.4+ zero-fork prompt hook.
8. **[RFC-0008: Unified Experience Charter](docs/rfcs/0008-unified-experience-charter.md)** *(Accepted — M7–M9)* — surface inventory (`herdr`/`tuios`/`tmux` + `reel`), *Own / Present / Bridge / Borrow* ladder, experience invariants E1–E8 (locking E4 *One picker: `stride pick`* without `seam log` and canonical Strop Copper `#E8985F`), and `M7`–`M9` sequencing.
9. **[RFC-0009: The Key Canon](docs/rfcs/0009-key-canon.md)** *(Accepted — M7 / `v0.3.0`)* — unified `collet-tui::{canon,field}` intent table, `Collet.Canon` Lean laws (`C-I`–`C-V`), derived `KeycapRail`/`?` help, `gauge` (`x`/`F9`/`f`/`F`/`Space`/`Z`) & `seam` (`Y`/`Enter`) canon adoption, Readline-framed `OSC 133;A/B` + raw `133;C/D`, and `tmux`/`yazi` key bridges.
10. **[RFC-0010: Universal Lenses (Unix-Philosophy Edition)](docs/rfcs/0010-universal-lenses.md)** *(Accepted — M8 / `v0.4.0`)* — record-preserving `stride pick` (`--jsonl --show`, `--delimiter/--show/--emit`, `--read0/--print0`), `gauge --ports/--procs --jsonl`, safe SGR & `man` overstrike (`collet-term::sgr`), consolidated 5-variant `DocumentKind` with unified `Locations` (`collet.loc.v1`, `rg --json`, `cargo --message-format=json`, `--lens=loc`), `seam --locate=nul`, `Collet.Lens` (`L-I`–`L-IV`), `PAGER`/`MANPAGER` routing, and non-colliding opt-in verbs (`rgs`/`cks`/`gls` + `seame`).
11. **[RFC-0011: Collet CLI Grammar](docs/rfcs/0011-cli-grammar.md)** *(Accepted — M7 / `v0.3.0`; paired with [ADR-0002](docs/decisions/0002-strike-stride-toml.md))* — pure `crates/collet-cli` declarative specifications driving parser, styled 80-col help, errors, and generated `complete_specs.rs`; exit codes `0/1/2/3/130`; `COLLET_THEME` canon; dead `stride.toml` struck.
12. **[RFC-0012: Bridge Adoption & `stride doctor`](docs/rfcs/0012-bridge-adoption-and-doctor.md)** *(Accepted — M7 / `v0.3.0`)* — symlink-safe `stride theme adopt`, zero-fork `stride doctor [--json]` (`stride.doctor.v1`, `COLLET_STRIDE_INIT`, multiplexer-neutral `skip` scoring, optional WSL2 `herdr` check), and `#E8985F` dotfiles canon migration.
13. **[RFC-0013: `reel` — Above-Shell Zero-Emulation PTY Transcript Relay](docs/rfcs/0013-reel-transcript-relay.md)** *(Accepted — M9 / `v0.5.0`)* — 4th Tier 1 instrument (`Above` plane), `tty_nr`-keyed `tmpfs` ring (`4 MiB`/block, `64 MiB`/256 blocks), `AltScreen` pause, `<50 µs` hot path, `ENOSPC` blast-radius isolation, zero-TUI Unix pipes (`last`/`out`/`list`/`locs`), `crates/collet-reel`, and Lean 4 `Collet.Reel` (`R-I`–`R-IV`).
14. **[RFC-0014: `seam` Read-Only Cursor, Vim Motion Engine & Visual/Text-Object Selection](docs/rfcs/0014-seam-cursor-and-vim-motions.md)** *(Accepted — M10 / `v0.6.0`; paired with [ADR-0003](docs/decisions/0003-vim-motion-key-relocations.md))* — unified 2D `(row, col)` read-only cursor across all 5 `DocumentKind`s, full read-only Vim motions (`w`/`W`/`b`/`B`/`e`/`E`/`f`/`t`/`%`/`{`/`}`/`gg`/`G`/`H`/`M`/`L`/`zz`/`zt`/`zb`/`*`/`#` + numeric counts), char-wise `v` vs line-wise `V`, operator-pending `y<motion>` & text objects (`iw`/`i"`/`i(`/…/`ip`), click-to-place cursor, `path:line:col` handoff to `strop`, and Lean 4 `Collet.Motion` (`M-I`–`M-V`).

### Accepted, Not Yet Shipped (`M11`–`M13`, `v0.8.0`–`v0.10.0`)

15. **[RFC-0015: The Loop Cut — Ownership by Surface, the Drive Rung & a First-Party `strop`](docs/rfcs/0015-loop-cut-ownership-charter.md)** *(Accepted — M11 / `v0.8.0`; paired with [ADR-0012](docs/decisions/0012-loops-are-first-party.md), refined by [ADR-0013](docs/decisions/0013-first-party-coverage-and-pace.md))* — classifies surfaces as loop, stream, plumbing or host; loops are first-party or not in the set; *Borrow / Bridge / Present / Drive / Own* ladder; `strop` owns editing, git and file navigation; `lazygit`/`gitui`/`tuicr`/`gh-dash`/`hx`/`nvim`/`yazi`/`hexyl`/`bat`/`pi`/`fastfetch` leave the set; `seam` is the one front door for highlighted print; the agent harness is first-party; multiplexers stay unbridged; basis gate and `stride doctor` metric count experience.
16. **[RFC-0016: One Design Source & First-Party Conformance](docs/rfcs/0016-design-source-and-first-party-conformance.md)** *(Accepted — M12 / `v0.9.0`)* — palettes, roles, glyphs, key intents, CLI rules and location grammar as one tag-pinned pure crate; `strop` as first outside consumer; design-version flag checked by `stride doctor`; key canon matrix with a `strop` column; shared fixture audit; one fuzzy scorer and one syntax role table.
17. **[RFC-0017: `pace` — An Owned Benchmark Runner](docs/rfcs/0017-pace-benchmark-runner.md)** *(Accepted — M13 / `v0.10.0`)* — first surface admitted under the stream-own test; pure integer-nanosecond kernel with four candidate Lean laws, minted subprocess capability, load-flagged samples, `pace.bench.v1`, and `hyperfine` as a development-only differential oracle.
