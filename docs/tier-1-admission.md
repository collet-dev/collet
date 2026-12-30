# Tier 1 Tool Admission Charter

Collet stays small on purpose. Every binary added to the monorepo carries permanent design, verification, and maintenance cost. Before any tool is admitted to Tier 1 and gets implementation crates in `collet-dev/collet`, it must pass a standalone **Admission RFC**.

## 1. Admission Criteria

A candidate tool must satisfy **at least two** of the following:

1. **Real upstream gap or bloat.** Existing Linux terminal tools are stagnant C, ship heavy non-native runtimes (TypeScript/Electron/Zig stacks), or incur unacceptable typing/startup latency on Linux & WSL2.
2. **High-leverage stack coherence.** Native integration with our workstation stack (`gripsack` environments, Alder Linux `groves`, cgroups v2, shared terminal tokens) makes a bespoke instrument meaningfully better than any generic upstream tool.
3. **Bounded, formally verifiable core.** The tool's core state machine, parser, layout math, or indexing algorithm is small enough to verify thoroughly with Tauten and Lean 4 without turning into an unbounded compatibility clone (e.g., POSIX coreutils).

## 2. Explicit Exclusions ("Borrowed Giants")

Tools that are already world-class in native code and offer no coherence advantage from rewriting are permanently excluded:

- `ripgrep`, `fd`
- `eza`, `jq`, `tmux`, `fastfetch`
- POSIX coreutils (`cp`, `mv`, `rm`, `sed`, `awk`, `tar`, `find`, ...)

## 3. Required Sections in Every Tool Admission RFC

Each Tier 1 candidate (`gauge`, `seam`, `stride`, and any future proposal) must produce an RFC in `docs/rfcs/` covering:

1. **Problem Statement & Non-Goals** — exact daily workflows served and explicit features we will *never* build (e.g. no cloud sync daemon in `stride`, no dashboard widgets in `gauge`).
2. **Algorithmic Foundation ("Shoulders of Giants")** — concrete algorithms and data structures chosen from the literature and best-in-class prior art, with complexity bounds.
3. **Latency, Memory & Packaging Budgets** — hard numerical budgets (cold start ms, per-frame/per-keystroke µs, resident memory, static `musl` / ABI constraints for Linux x86\_64 & WSL2).
4. **Tauten Architectural Boundaries** — exact split between pure `effects = []` modules (`#![forbid(unsafe_code)]`, zero panics) and thin synchronous edge I/O, plus persisted schema locks (`TAU-P001`) if durable state exists.
5. **Lean 4 Proof Obligations & Differential Oracle** — specific non-tautological theorems to prove (zero `sorry`, standard axioms only) and the differential test contract verifying Rust against Lean.
6. **Interactive Contract Mock** — visual and keybinding contract matched against `collet-dev.github.io`.
