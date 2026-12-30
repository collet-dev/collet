# Tier 1 Tool Admission Charter

Collet stays small on purpose. Every binary added to the monorepo carries permanent design, verification, and maintenance cost. Before any tool is admitted to Tier 1 and gets implementation crates in `collet-dev/collet`, it must pass a standalone **Admission RFC**.

## 1. Admission Criteria

A candidate tool must satisfy **at least two** of the following:

1. **Real upstream gap or bloat.** Existing Linux terminal tools are stagnant C, ship heavy non-native runtimes (TypeScript/Electron/Zig stacks), or incur unacceptable typing/startup latency on Linux & WSL2.
2. **High-leverage stack coherence.** Native integration with our workstation stack (`gripsack` environments, Alder Linux `groves`, cgroups v2, shared terminal tokens) makes a bespoke instrument meaningfully better than any generic upstream tool.
3. **Bounded, formally verifiable core.** The tool's core state machine, parser, layout math, or indexing algorithm is small enough to verify thoroughly with Tauten and Lean 4 without turning into an unbounded compatibility clone (e.g., POSIX coreutils).

## 2. Dual-Home Guarantee (Standalone Linux/WSL2 + Alder Linux)

Collet tools ship by default in Alder Linux **and** serve as standalone daily drivers on plain Linux distributions (Ubuntu, Fedora, Arch, SSH hosts) and WSL2. Both worlds are first-class:

- **Zero Alder runtime or build coupling.** No GTK, KWin, D-Bus, or Alder-specific filesystem assumptions. Every binary must build cleanly as a standalone Linux x86\_64 executable (static `musl` for CLI/TUI binaries; ABI-pinned `.so` for the bash builtin) and feel complete on a vanilla Linux or WSL2 machine.
- **Graceful, zero-noise enrichment.** Ecosystem-aware features (Alder `groves`, `gripsack` environments, Alder semantic palette overrides) activate strictly via lightweight standard probes (cgroup v2 paths, env vars, optional config) and stay invisible—with zero latency cost or empty chrome—when absent.
- **Terminal universality.** Every TUI must render crisply across standard terminals (Alacritty, Ghostty, Windows Terminal/WSL2, Alder Terminal, tmux, SSH), respecting `NO_COLOR`, terminal width changes, and 256-color/truecolor capability detection.
- **Human-first on TTY, schema-locked `--json` when piped.** Every Tier 1 instrument provides a deterministic, Tauten-locked `--json` (or `--jsonl`) output mode alongside its interactive TUI/human output, enabling Bash composability (`jq`, `nu -c`, Python/Polars) and zero-scraping agent automation without abandoning POSIX shells.

## 3. Explicit Exclusions ("Borrowed Giants")

Tools that are already world-class in native code and offer no coherence advantage from rewriting are permanently excluded:

- `ripgrep`, `fd`
- `eza`, `jq`, `tmux`, `fastfetch`
- POSIX coreutils (`cp`, `mv`, `rm`, `sed`, `awk`, `tar`, `find`, ...)

## 4. Required Sections in Every Tool Admission RFC

Each Tier 1 candidate (`gauge`, `seam`, `stride`, and any future proposal) must produce an RFC in `docs/rfcs/` covering:

1. **Problem Statement & Non-Goals** — exact daily workflows served and explicit features we will *never* build (e.g. no cloud sync daemon in `stride`, no dashboard widgets in `gauge`).
2. **Algorithmic Foundation ("Shoulders of Giants")** — concrete algorithms and data structures chosen from the literature and best-in-class prior art, with complexity bounds.
3. **Latency, Memory & Packaging Budgets** — hard numerical budgets (cold start ms, per-frame/per-keystroke µs, resident memory, static `musl` / ABI constraints for Linux x86\_64 & WSL2).
4. **Tauten Architectural Boundaries** — exact split between pure `effects = []` modules (`#![forbid(unsafe_code)]`, zero panics) and thin synchronous edge I/O, plus persisted schema locks (`TAU-P001`) if durable state exists.
5. **Lean 4 Proof Obligations & Differential Oracle** — specific non-tautological theorems to prove (zero `sorry`, standard axioms only) and the differential test contract verifying Rust against Lean.
6. **Interactive Contract Mock** — visual and keybinding contract matched against `collet-dev.github.io`.
