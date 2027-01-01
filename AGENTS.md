# Working rules for Collet

Collet (`collet-dev/collet`) is a tightly curated, MIT-licensed Rust monorepo of daily terminal instruments (`gauge`, `seam`, `stride` + `libstride.so`) for **Linux `x86_64` and WSL2**, built for both standalone Linux workstations and **Alder Linux**, and verified with **Tauten 2.2 (`v2.2.0`)** and **Lean 4**.

Read [docs/rfcs/0001-monorepo-architecture.md](docs/rfcs/0001-monorepo-architecture.md) and [docs/tier-1-admission.md](docs/tier-1-admission.md) before designing or modifying crates.

## Core principles

1. **Scope & Dual-Home discipline.** Every binary must run cleanly as a standalone Linux `x86_64` executable (static `musl` for `gauge`, `seam`, `stride`; glibc-2.28-baseline `cdylib` for `libstride.so` with graceful fallback when absent) on vanilla Ubuntu/Fedora/Arch/WSL2 **and** Alder Linux (`bootc` host + Podman `groves`). Zero GTK, KWin, Wayland, X11, D-Bus, OpenSSL, or C `libgit2` dependencies. "Borrowed Giants" (`ripgrep`, `fd`, `sd`, `jq`, `xh`, `eza`, `bat`, `tmux`, POSIX coreutils) stay out permanently.
2. **Pure reducers, synchronous edge I/O.**
   - Every crate under `crates/` (`collet-term`, `collet-schema`, `collet-tui`, `collet-proc`, `collet-diff`, `collet-index`) stays locked at `effects = []` and `#![forbid(unsafe_code)]` with zero cross-tool coupling.
   - `io/collet-tty` opens `/dev/tty` explicitly so piped `stdin` (`git diff | seam`) and captured `stdout` (`stride` `Ctrl-R`) never collide with interactive TUI rendering or key reading.
   - `bins/{gauge,seam,stride}` own `#[tauten::startup]` capability minting (`TAU-S050`/`TAU-S051`) and synchronous edge loops. `stride` and `libstride` are statically forbidden from the `"process"` effect (`0 forks`).
   - `bins/libstride` (`libstride.so`) is the **only** crate permitted `unsafe`/`ffi` effects (`deny_extern_c_unwind = true`), strictly confined to its thin Bash 5.x C builtin shim.
3. **Human-first on TTY, schema-locked `--json` when piped.** Every instrument pairs its interactive TTY view with deterministic, integer-unit (`_bps`, `_us`, `_ms`, `_bytes` — zero `f32`/`f64`) `--json` / `--jsonl` envelopes governed by `collet-schema` and locked via `#[tauten::persisted]` (`TAU-P001` in `tauten-persisted.lock`).
4. **Pragmatic Lean 4 laws + Tauten 2.2 (`v2.2.0`) + zero drift.**
   - Mathematical laws live in `lean/Collet/*.lean`, compiled with `lake build`, axiom-audited (`propext`, `Classical.choice`, `Quot.sound` only — zero `sorry`, zero `native_decide`, zero `ofReduceBool`), and mutation-calibrated via `TautenMachine.Calibrate` in `proofs/Audit.lean` (`failures = 0`).
   - Never write tautological mirror specs (`f = copy_of_f`); prove real algebraic, conservation, monotonicity, round-trip, redaction, and display-width invariants.
   - `lean/Main.lean` builds the native oracle `collet-calc`, and `tests/lean_differential.rs` runs Rust pure crates directly against `collet-calc`.
   - Keep `#[tauten::startup]`, `#[tauten::persisted]`, `#[tauten::must_finish]`, and `#[tauten::refined]` markers in Rust source, not duplicated in `tauten.v2.toml`. `tauten-structure-ratchet.toml` starts empty and may only shrink; never baseline a panic or unchecked slice index.

## Code quality & verification

- `#![forbid(unsafe_code)]` across `crates/*`, `io/*`, `bins/{gauge,seam,stride}`, and `tests/`. Zero `unwrap`, `expect`, `panic!`, `todo!`, `unimplemented!`, or panicking `slice[i]` in production code (`deny_panics = true`, `deny_indexing = true`, `allow_expect = false`). Tests (`#[cfg(test)]` and `tests/`) may assert by panicking.
- Sanitize untrusted external text (`/proc` argv, git commit text, filenames, history strings) through `collet-term::sanitize` before measuring cell widths or painting cells.
- Use checked or saturating arithmetic at boundaries (`overflow-checks = true` in release). Keep files focused ($\le 500$ prod SLOC).
- Tests always use `tempfile` temporary directories and synthetic `/proc` / git / SQLite fixtures—never read or mutate real `$HOME`.
- Once the M0 workspace harness lands, run and pass all five gates before finishing any code change:
  1. **Tauten compiler & refinement snapshot gate** (in `ghcr.io/tauten-dev/tauten-cli:v2.2.0`):
     `cargo-tauten check -- --locked && cargo-tauten effects --no-extract --lock && cargo-tauten persisted --lock && bash proofs/emit.sh` (never hand-edit `proofs/Audit/Refinements.lean`)
  2. **Lean 4 proof, axiom audit & calibration gate** (`./scripts/verify-lean.sh` / `bash proofs/gate.sh` via `ghcr.io/tauten-dev/tauten-lean:v2.2.0`)
  3. `cargo fmt --all --check`
  4. `cargo clippy --workspace --all-targets -- -D warnings`
  5. `cargo test --workspace` (unit tests, `proptest` suites, `tests/lean_differential.rs`, and `tests/pty_smoke.rs`)

After editing `models/relational/`, run `python3 models/relational/calibrate.py` (needs Alloy 6.2 and a tauten checkout; the first run takes hours, `--skip-referee` takes minutes). It is not one of the five gates and CI does not run it. Keep `docs/terminal-basis.md` in step with what the models check.

## Project flow

Collet follows the flow of the tauten repository, from "why build it" to proved code and back. The method and its skills live there, under `skills/`: `project-flow`, `world-charter`, `objective-check`, `rust-architecture`, and `second-opinion` (on `main`; not in a release yet). `skills/project-flow` says which step a piece of work is at: read it before new work.

- **Brief:** none written. The nearest are [docs/tier-1-admission.md](docs/tier-1-admission.md) and [docs/terminal-basis.md](docs/terminal-basis.md).
- **Inventory:** none kept. The charter cites the code at the commit it names.
- **Charter:** [docs/world-charter.md](docs/world-charter.md), accepted by the owner on 2027-01-01. It is older than the flow's template and is re-cut to it at its first amendment, not before.
- **Never:** an agent does not record a proposal as the owner's answer.
- **Never:** an agent does not accept an RFC.
- **Never:** an agent does not remove a feature on its own.

## Decision history, RFCs, and GitHub workflow

- **RFC-first for major boundaries & tools:** New Tier 1 candidates, new workspace crates, or new/modified Lean 4 domain laws require an RFC in `docs/rfcs/NNNN-<slug>.md` (following [docs/tier-1-admission.md](docs/tier-1-admission.md)) before implementation crates or code land.
- **ADRs for refinements & reversals:** Whenever a decision in an accepted RFC is refined, amended, or superseded—or a non-obvious implementation trade-off is settled—record a concise numbered ADR in `docs/decisions/NNNN-<slug>.md` per [docs/decisions/README.md](docs/decisions/README.md) so future agents never have to reconstruct rationale from chat history.
- **Issues & milestones:** Track all work in GitHub issues on `collet-dev/collet` assigned to a milestone (`M0`–`M4`) with appropriate labels; cite `Refs #N` or `Closes #N` in every commit message.

## Tauten 2.2 Agent Trigger Table

When writing or refactoring Rust in this repository, reach for the matching `tauten` primitive instead of plain stdlib patterns:

| When you are writing... | Reach for (`tauten` / `tauten-macros`) | Enforced by |
|---|---|---|
| Filesystem, HTTP, clock, or subprocess I/O | `tauten::cap::{ReadDir, WriteDir, HttpEndpoint, WallClock, MonotonicClock, Subprocess}` minted once in `#[tauten::startup]` | `TAU-E001`, `TAU-S050`, `TAU-S051` |
| Atomic crash-safe file writes | `tauten::durable::publish_atomic` (with `FakeFs` + `SharedManualClock` in tests) | `TAU-S050`, `TAU-S051` |
| Persisted / serialized config, ledger, or wire root | `#[tauten::persisted]` + `cargo tauten persisted --record` | `TAU-P001`, `TAU-P002` |
| Bounded numeric/string domain invariant at a boundary | `#[tauten::refined(expr, serde)]` (`const fn lit::<V>()`, validating Serde, `PREDICATE_LEAN`) | compile-time + `emit-lean` |
| Transaction, guard, or handle that must be explicitly closed | `#[tauten::must_finish]` (consuming finisher calling `core::mem::forget(self)`) | `TAU-R006` |
| Guard/handle that must not cross `.await` (or cross-`.await` workflow state) | `#[tauten::non_suspendable]`; for cross-`.await` state use `#[derive(tauten::Marked)]` + `tauten::stamped::{StateCell, Stamped}` | `TAU-A008` |
| Pure value-oriented domain math / pre- & postconditions | `#[tauten::pure]`, `#[tauten::requires(...)]`, `#[tauten::ensures(...)]` + `cargo tauten emit-lean` | `TAU-E001`, Lean 4 |
| Generational arena / slot table or stateful protocol loop | Lean-proved `tauten::pool::Pool<T>` (`edit_pair`), `Brand<'id>`, or `Machine` + `WorldDriver` + `#[derive(tauten::Conform)]` | Lean 4 / conformance |

### Quick Workflow
- Check everything: `cargo tauten check`
- Inspect non-blocking improvement opportunities: `cargo tauten advise --markdown`
- Tighten shrink-only ratchets after cleanup: `cargo tauten {modules,structure,startup,persisted} --write-ratchet`
