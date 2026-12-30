# Collet

**Precision terminal instruments on one true axis.**

Collet is a tightly curated, distro-agnostic Rust monorepo of daily terminal tools for **Linux x86\_64 and WSL2**—built with pure reducers, [Tauten](https://tauten-dev.github.io/) architectural boundaries, and Lean 4 formal verification where algorithms and invariants matter.

[**Website & Interactive Tier 1 Mocks →**](https://collet-dev.github.io/) · [Tier 1 Admission Charter](docs/tier-1-admission.md) · [RFC-0001: Monorepo Architecture](docs/rfcs/0001-monorepo-architecture.md) · [Decision Records](docs/decisions/README.md)

> **Status: `v0.2.0` shipped (`M0`–`M5`, `RFC-0001`–`0006`).** All 12 workspace crates pass **Tauten v2.2.0** (`0` errors, `0` warnings, empty `tauten-structure-ratchet.toml`, `TAU-P002` `0` uncovered serde boundaries) and **Lean 4** (**100 domain + 18 refinement theorems**, zero `sorry`, standard axioms only, `41` calibration claims / `76` perturbations / `failures=0`), plus **23 Sanzo Wada golden `.plate` fixtures** audited across all 7 palettes + `NoColor` × 7 widths (`48..140c`).

## Tier 1 Candidates

| Instrument | Replaces | Scope |
| :--- | :--- | :--- |
| **`gauge`** | `htop` | Dense Linux process & system monitor with `/proc`, cgroups v2, PSI, Podman grove awareness, and `--summary` one-shot mode. |
| **`seam`** | `hunk` (and diff pagers) | Native Rust git diff reviewer & code pager with Histogram/Myers diffing, split & unified views, file tree, and `<10 ms` cold start. |
| **`stride`** | `starship` + `atuin` + `flyline` | Sub-2 ms bash prompt (`gripsack` & grove aware), crash-safe local SQLite WAL `Ctrl-R` fuzzy history, and zero-fork bash loadable builtin (`.so`) for fish-like ghost-text autosuggestions. |

## What Collet Will Not Rewrite

Collet is **not** a POSIX coreutils replacement. World-class upstream tools stay pinned in `gripsack.toml` and Alder Linux images:

- `ripgrep`, `fd` (SIMD literal search, finite-automata regex, gitignore walking)
- `eza`, `jq`, `tmux`, `fastfetch`
- Standard POSIX / GNU coreutils

## Engineering Bar

1. **Linux x86\_64 & WSL2 first.** Static `musl` binaries where possible (and ABI-pinned `libstride.so` for bash 5.x). Distro-agnostic—zero GTK, KWin, or desktop dependencies so the same binaries run on Ubuntu, Fedora, Arch, WSL2, and Alder Linux.
2. **Pure reducers, synchronous edge I/O.** `#![forbid(unsafe_code)]` across all pure crates (`effects = []` in Tauten), zero `unwrap`/`expect`/`panic!` in production code, synchronous SQLite WAL commits with persisted schema locks.
3. **Shoulders of giants + Lean 4 proofs.** Proven algorithms (Histogram/Patience diff, Nucleo/Smith-Waterman fuzzy scoring, monotonic kernel tick accounting) paired with non-tautological Lean 4 laws and Rust-vs-Lean differential tests.

## Roadmap & RFCs

1. **[RFC-0001: Monorepo Architecture, Verification Harness & Dual-Home Packaging](docs/rfcs/0001-monorepo-architecture.md)** *(Accepted — M0)* — workspace topology, `tauten.v2.toml` policy, shared pure crates (`collet-term`, `collet-schema`, `collet-tui`), `/dev/tty` edge adapter (`io/collet-tty`), Lean 4 `collet-calc` differential harness, and Linux/WSL2 + Alder Linux packaging.
2. **[RFC-0002: `gauge` — Linux/WSL2 Process & System Observatory](docs/rfcs/0002-gauge-process-observatory.md)** *(Accepted — M1)* — `(pid, start_ticks)` lifetime identity, 3-step race-free `pidfd` + guarded `cgroup.kill`, cgroups v2/Podman grove rollup, PSI, `--summary`, `gauge.snapshot.v1`/`gauge.summary.v1`, and 14 Lean 4 theorems.
3. **[RFC-0003: `seam` — Native Rust Diff Reviewer & Terminal Pager](docs/rfcs/0003-seam-diff-pager.md)** *(Accepted — M2)* — iterative Histogram/Myers diff, bounded intraline alignment, zero-unsafe `0 ms` 7-role lexical highlighter, virtualized split/unified engine, zero-fork `gix-*`, streaming `stdin` pager, `seam.diff.v1`, and 6 Lean 4 proof laws.
4. **[RFC-0004: `stride` — Unified Bash Shell Companion](docs/rfcs/0004-stride-shell-companion.md)** *(Accepted — M3)* — `<2 ms` zero-fork prompt, sync SQLite WAL history + $O(n)$ secret redaction + Q16.16 frecency/Smith-Waterman `Ctrl-R` inline drawer + `z` jump, 3-tier zero-man-scraping completions, modal Vi + 2D multiline editing, `libstride.so` Bash 5.x builtin, and 16 Lean 4 theorems.
5. **[RFC-0005: Unified Terminal Design Language & Presentation Bridges ("The Carbon Canon")](docs/rfcs/0005-terminal-design-and-presentation.md)** *(Accepted — M3/M4)* — 6 visual laws across `alder`/`strop`/`writfold`/`collet`, `SyntaxTokens` (`type_name != focus`), Lean-proved ANSI-16 integer WCAG contrast, `collet-term::bridges` + `stride theme <env|apply|osc|check|list>`, and `seam` Universal Presenter (`Hex`, `JsonStream`, `--paging=never`/`--inline`).
6. **[RFC-0006: Sanzo Wada Terminal Look-Plates, Proved Drawing Primitives & Parity Harness](docs/rfcs/0006-wada-look-plates-and-drawing-proofs.md)** *(Accepted — M5 / `v0.2.0`)* — Sanzo Wada Plates 263/268/343 ([approved look-plates](docs/design/wada-look-plates.md)), pure `collet-tui` drawing widgets (`FractionalBar`, `StackedBar`, `Sparkline`, `KeycapRail`, `SplitDock`, `AlignedColumns`, `InlineOverlay`), `Collet.Draw` Lean 4 geometry/color/overlay laws, and semantic `.plate` + multi-palette/width `FrameAuditor` verification.
