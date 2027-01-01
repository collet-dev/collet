# Tier 1 Tool Admission Charter

> **Amended by** [RFC-0015](rfcs/0015-loop-cut-ownership-charter.md) (§1, §3, §6) and [RFC-0017](rfcs/0017-pace-benchmark-runner.md) (§1, §3). The text below is restated by the issues those RFCs track.

Collet stays small on purpose. Every binary added to the monorepo carries permanent design, verification, and maintenance cost. Before any tool is admitted to Tier 1 and gets implementation crates in `collet-dev/collet`, it must pass a standalone **Admission RFC**.

## 1. Admission Criteria

A candidate tool must satisfy **at least two** of the following:

1. **Real upstream gap or bloat.** Existing Linux terminal tools are stagnant C, ship heavy non-native runtimes (TypeScript/Electron/Zig stacks), or incur unacceptable typing/startup latency on Linux & WSL2.
2. **High-leverage stack coherence.** Native integration with our workstation stack (`gripsack` environments, Alder Linux `groves`, cgroups v2, shared terminal tokens, `OSC 133`) makes a bespoke instrument meaningfully better than any generic upstream tool.
3. **Bounded, formally verifiable core.** The tool's core state machine, parser, layout math, or indexing algorithm is small enough to verify thoroughly with Tauten and Lean 4 without turning into an unbounded compatibility clone (e.g., POSIX coreutils or a VT terminal multiplexer).
4. **Structural position or bridge closure** *(added by [RFC-0007](rfcs/0007-basis-revision-and-tier1-audit.md) & [RFC-0008](rfcs/0008-unified-experience-charter.md)).* The tool occupies a position relative to `/bin/bash` (**Inside**, **Below**, **Above**) or closes a basis bridge ($\eta$, $\sigma$, $\mu$, $\rho$, $\Omega$) that no existing Tier 1 tool can.

Every Admission RFC must explicitly name the catalogue tasks in `docs/basis/tasks.toml` that it moves from failing to passing at bound $k \le 3$.

### Admitted Tier 1 Roster (`|Tier 1| = 4`)

| Instrument | Position | Bridge(s) / Role | Admission RFC | Status |
| :--- | :--- | :--- | :--- | :--- |
| **`gauge`** | Below | $\eta$ — Live `/proc`, cgroups v2, PSI, grove & port observatory + identity-verified `pidfd` signaling | [RFC-0002](rfcs/0002-gauge-process-observatory.md) | Shipped (`v0.2.1`) |
| **`seam`** | Below | $\sigma, \mu$ — Read-only diff reviewer, universal pager, safe SGR & unified `Locations` viewer | [RFC-0003](rfcs/0003-seam-diff-pager.md), [RFC-0010](rfcs/0010-universal-lenses.md) | Shipped (`v0.2.1`); Lenses `M8` |
| **`stride`** | Inside + Below | $\sigma, \eta$ — Sub-2 ms Bash prompt (`libstride.so`), SQLite WAL history, record-preserving `pick`, `theme`, `doctor` | [RFC-0004](rfcs/0004-stride-shell-companion.md), [RFC-0012](rfcs/0012-bridge-adoption-and-doctor.md) | Shipped (`v0.2.1`); Canon/Doctor `M7` |
| **`reel`** | **Above** | $\rho$ — Multiplexer-free, zero-emulation, zero-TUI PTY transcript relay (`last`, `out`, `list`, `locs`) | [RFC-0013](rfcs/0013-reel-transcript-relay.md) | **Admitted (`M9: v0.5.0`)** |

## 2. Dual-Home Guarantee (Standalone Linux/WSL2 + Alder Linux)

Collet tools ship by default in Alder Linux **and** serve as standalone daily drivers on plain Linux distributions (Ubuntu, Fedora, Arch, SSH hosts) and WSL2. Both worlds are first-class:

- **Zero Alder runtime or build coupling.** No GTK, KWin, D-Bus, or Alder-specific filesystem assumptions. Every binary must build cleanly as a standalone Linux x86\_64 executable (static `musl` for CLI/TUI binaries; ABI-pinned `.so` for the bash builtin) and feel complete on a vanilla Linux or WSL2 machine.
- **Graceful, zero-noise enrichment.** Ecosystem-aware features (Alder `groves`, `gripsack` environments, Alder semantic palette overrides) activate strictly via lightweight standard probes (cgroup v2 paths, env vars) and stay invisible—with zero latency cost or empty chrome—when absent.
- **Terminal & multiplexer neutrality.** Every tool works cleanly across standard terminals and optional frame managers (Windows Terminal/WSL2, Ghostty, Alacritty, Alder Terminal, `herdr`, `tuios`, `tmux`, SSH), respecting `NO_COLOR`, terminal width changes, and 256-color/truecolor capability detection—never requiring `tmux`.
- **Human-first on TTY, schema-locked `--json`/`--jsonl` when piped.** Every Tier 1 instrument provides deterministic, Tauten-locked machine output alongside its interactive/human mode, enabling Bash composability (`jq`, `duckdb`, `stride pick`) and zero-scraping agent automation without abandoning POSIX shells.

## 3. Explicit Exclusions ("Borrowed Giants")

Tools that are already world-class in native code and offer no coherence advantage from rewriting are permanently excluded:

- Search, files & text: `ripgrep`, `fd`, `sd`, `eza`, `bat`, `dust`, `yazi`, `hexyl`
- Data, HTTP & temporal lifts: `jq`, `duckdb`, `xh`, `watchexec`, `hyperfine`
- Multiplexers, editors & system info: `tmux`, `herdr`, `tuios`, `strop`, `hx`, `fastfetch`
- POSIX / GNU coreutils (`cp`, `mv`, `rm`, `sed`, `awk`, `tar`, `find`, ...)

## 4. Required Sections in Every Tool Admission RFC

Each Tier 1 instrument (`gauge`, `seam`, `stride`, `reel`, and any future proposal) must produce an RFC in `docs/rfcs/` covering:

1. **Problem Statement, Basis Tasks Closed & Non-Goals** — exact daily workflows served, `docs/basis/tasks.toml` tasks moved to passing, and explicit features we will *never* build.
2. **Algorithmic Foundation ("Shoulders of Giants")** — concrete algorithms and data structures chosen from the literature and best-in-class prior art, with complexity bounds.
3. **Latency, Memory & Packaging Budgets** — hard numerical budgets (cold start ms, per-frame/per-keystroke/per-chunk µs, resident memory, static `musl` / ABI constraints for Linux x86\_64 & WSL2).
4. **Tauten Architectural Boundaries** — exact split between pure `effects = []` modules (`#![forbid(unsafe_code)]`, zero panics) and thin synchronous edge I/O, plus persisted schema locks (`TAU-P001`) if durable state exists.
5. **Lean 4 Proof Obligations & Differential Oracle** — specific non-tautological theorems to prove (zero `sorry`, standard axioms only) and the differential test contract verifying Rust against Lean.
6. **Interactive or CLI Contract** — visual/keybinding contract (for TUI surfaces) or pure Unix pipe/CLI contract (for zero-TUI tools like `reel`).

## 5. Lens Admission (Rung 3: Present)

A new `seam` lens is admitted by a short RFC or ADR—not a Tier 1 Admission RFC—when it satisfies [RFC-0010 §2](rfcs/0010-universal-lenses.md#2-what-a-lens-is): documented upstream machine format, pure total parser in `collet-diff` (`effects = []`), streaming with explicit item caps, declared canon landmarks/references, version-pinned fixtures, and zero `"process"` effect.

## 6. Bridge Admission (Rung 2: Bridge)

A new `stride theme` / `stride keys` bridge target is admitted by an ADR when it satisfies [RFC-0012 §3](rfcs/0012-bridge-adoption-and-doctor.md#3-admitting-a-bridge-target): pinned in at least one home's tool list, supports `Env`, `Slot`, or `Include` adoption (never symlink-mutating `Block`), pure generator with snapshot tests, and manifest keys declared so `stride doctor` can detect competing sources.
