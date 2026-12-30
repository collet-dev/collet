# Collet

**Precision terminal instruments on one true axis.**

Collet is a tightly curated, distro-agnostic Rust monorepo of daily terminal tools for **Linux x86\_64 and WSL2**—built with pure reducers, [Tauten](https://tauten-dev.github.io/) architectural boundaries, and Lean 4 formal verification where algorithms and invariants matter.

[**Website & Interactive Tier 1 Mocks →**](https://collet-dev.github.io/) · [Tier 1 Admission Charter](docs/tier-1-admission.md) · [RFC-0001: Monorepo Architecture](docs/rfcs/0001-monorepo-architecture.md) · [Decision Records](docs/decisions/README.md)

> **Status: Design & formalization phase.** No Cargo crates or binary releases have been published yet. The monorepo workspace layout and each Tier 1 instrument go through a dedicated architectural, algorithmic, and formalization RFC before implementation begins.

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

1. **[RFC-0001: Monorepo Architecture, Verification Harness & Dual-Home Packaging](docs/rfcs/0001-monorepo-architecture.md)** *(Accepted)* — workspace topology, `tauten.v2.toml` policy, shared pure crates (`collet-term`, `collet-schema`, `collet-tui`), `/dev/tty` edge adapter (`io/collet-tty`), Lean 4 `collet-calc` differential harness, and Linux/WSL2 + Alder Linux packaging.
2. **Per-tool Admission RFCs (`RFC-0002`..`0004`)** — dedicated design & proof-obligation reviews for `gauge`, `seam`, and `stride` (see [docs/tier-1-admission.md](docs/tier-1-admission.md)).
