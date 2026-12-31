# ADR-0002: Strike Unused `stride.toml` in Favor of Explicit Flags & Environment Variables

- **Status:** Accepted
- **Date:** 2026-12-31
- **Amends / Refs:** RFC-0004 §6.5, RFC-0008 (Finding A17), RFC-0011 §2.7, GitHub Issue #40

## Context
RFC-0004 §6.5 specified an optional `~/.config/collet/stride.toml` configuration file for `stride`. During the RFC-0008 audit (Finding A17), inspection of the shipped `v0.2.0`/`v0.2.1` workspace confirmed that zero production code in `bins/` or `crates/` opens, parses, or references `stride.toml`. Meanwhile, every runtime knob in `stride` (`STRIDE_STYLE`, `STRIDE_STAMP`, `STRIDE_CLOCK`, `COLLET_THEME`, `NO_COLOR`, and explicit CLI flags) is already controlled cleanly via flags and environment variables—matching Collet's zero-dead-settings rule and `gripsack`/Alder Linux declarative environment management.

## Decision
Strike `~/.config/collet/stride.toml` from RFC-0004 §6.5 permanently. Collet tools use a clean three-level precedence chain governed by `crates/collet-cli` (RFC-0011 §2.7):

```text
CLI flag  >  <TOOL>_<KEY> env  >  COLLET_<KEY> env  >  built-in default
```

No TOML configuration file parser, config schema lock, or file-backed preference layer is added for `stride` (or for `gauge`, `seam`, `reel`) unless a future RFC demonstrates a setting that cannot be expressed cleanly via flags or environment variables.

## Explored & Rejected Alternatives
- **Implement `~/.config/collet/config.toml` across all tools:** Rejected—would introduce a TOML config parser into static binaries, require a new `#[tauten::persisted]` config schema lock and migration story, multiply the `stride doctor` precedence matrix, and duplicate environment controls already exported by `stride theme env` and `gripsack`.
- **Leave `stride.toml` documented in RFC-0004 §6.5 as unimplemented:** Rejected—documented ghost config files erode trust and cause user confusion when settings placed in `~/.config/collet/stride.toml` are silently ignored.

## Consequences & Verification Impact
- RFC-0011 §2.7 and `crates/collet-cli` omit any config-file precedence tier and lock canonical `COLLET_THEME` (with `COLLET_PALETTE` deprecated for one minor release and fixed consistently in `bins/libstride`).
- `bins/stride` and `bins/libstride` avoid linking any config-file reader, preserving `< 2 ms` prompt cold start and the `libstride.so <= 512 KiB` size budget.
- Tracked under Issue #40 (`M7: v0.3.0`).
