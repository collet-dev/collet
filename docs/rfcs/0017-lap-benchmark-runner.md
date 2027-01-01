# RFC-0017: `lap` — An Owned Benchmark Runner (Admission)

- **Status:** Accepted (not implemented)
- **Date:** 2027-01-01
- **Milestone:** `M13` (`v0.10.0`). May start earlier, but ranks below [RFC-0016](0016-design-source-and-first-party-conformance.md)
- **Tracking:** #78 (§12)
- **Depends on:** [RFC-0015](0015-loop-cut-ownership-charter.md) (D3 stream-own test, D5 admission, D9 reuse), [RFC-0007](0007-basis-revision-and-tier1-audit.md) §3.3 (Lift $\Omega$), [RFC-0010](0010-universal-lenses.md) (Present), [RFC-0011](0011-cli-grammar.md) (`collet-cli`)
- **Amends:** [RFC-0001](0001-monorepo-architecture.md) §2.1–§2.3 (two workspace members), [RFC-0005](0005-terminal-design-and-presentation.md) §4 (the `hyperfine` projection), [RFC-0007](0007-basis-revision-and-tier1-audit.md) §3.3 and §6.1 (who realises the benchmark lift; `reel` as the *final* instrument), [RFC-0008](0008-unified-experience-charter.md) §4.1 (the `hyperfine` row), [docs/tier-1-admission.md](../tier-1-admission.md) §1, §3
- **Crates & Proofs (planned):** new `crates/collet-lap` (`effects = []`), new `bins/lap`, `collet-cli::specs`, `collet-diff` (bench lens), `lean/Collet/Lap.lean`, `tests/`

> **`lap` is a working name.** The owner has not confirmed it. #79 checks the name and `PATH` collisions before any crate is created. Every `lap`-derived identifier below (crate, module, schema, subcommand) changes with it.

---

## 1. Problem Statement, Basis Task & Non-Goals

### 1.1 The function is needed; the upstream binary is not

Catalogue task **T16**, "Compare two benchmarks", runs `hyperfine.export_json` then `seam.inline_bench`. On the workstation it is a shell function in the dotfiles:

```sh
bench() { hyperfine --export-json - "$@" | seam --inline; }
```

`collet-diff` special-cases the upstream schema to draw it: `is_hyperfine` in `json_doc.rs`, `json_table.rs`, `json_render.rs` and `render_inline_table.rs`.

Two things are wrong with this.

1. **The live phase is foreign.** A benchmark spends its time in a progress display that a human watches and that cannot be restyled from outside. `seam` only draws the result.
2. **The seam between the two has already broken.** Checked on 2027-01-01 with the pinned `hyperfine` 2.0.0 and `seam` 0.7.0:
   - `hyperfine` 2.0 moved each statistic from `results[i].mean` to `results[i].summary.time_wall_clock.mean` (a documented breaking change, "schema version 2"). `seam` looks for the old field, does not recognise the document, and shows a generic one-row table of metadata.
   - with `--export-json -` and a piped standard output, `hyperfine` writes its human summary to the same stream as the JSON, so `bench` shows plain text and no table at all.

   The basis gate still marks T16 as passing, because it checks declared edges and runs no tool.

### 1.2 Admission

This is the first surface admitted under the **stream-own test** (RFC-0015 D3):

| Condition | Finding |
| :--- | :--- |
| A live phase the human watches, which cannot be restyled from outside | Yes: progress and running estimate |
| A small engine with no long domain tail | Yes: spawn, time, summarise |
| Few other programs depend on its flags | Yes: on this workstation, one shell function |

Against the criteria of `docs/tier-1-admission.md` §1 it meets **2** (stack coherence), **3** (a bounded, verifiable core) and **4** (it fills the benchmark position of the Lift bridge $\Omega$, which has no owned member today).

**Position:** Below. **Bridge:** $\Omega_{\text{bench}} : (\mathcal{S} \to \tau) \to \text{Dist}$. `watchexec` keeps $\Omega_{\text{watch}}$ and stays borrowed.

**Basis task:** T16. The charter asks which tasks move from failing to passing. By the gate's own count the answer is none, since T16 is marked as passing. In use, T16 moves from broken (§1.1) to working. When `hyperfine` leaves the set, `lap` is the only tool that can satisfy it, so it also passes the irredundancy check.

**The roster.** RFC-0007 §6.1 called `reel` the "4th and final" instrument, and `tests/basis.rs` asserts `|Tier 1| == 4`. Both change when `lap` ships, not before.

### 1.3 Home

A **new binary** in the Collet monorepo plus a pure kernel crate.

- **Not a separate repository.** It would pin the render kit by tag and drift from it.
- **Not a verb in an existing binary.** `seam` and `stride` are held to zero subprocess forks: `tauten.v2.toml` records that their `"process"` effect covers only terminal ioctls. A runner exists to spawn commands. No existing binary holds the effect it needs, which is the case RFC-0015 D5 reserves for a new one.

`reel` already starts one child, the relayed shell. `lap` is the first instrument whose *purpose* is to run other commands, and the first to hold that power as a `tauten::cap::Subprocess` capability minted at startup.

### 1.4 Non-goals

1. **No parameter scans** (`--parameter-scan`, `--parameter-list`). Deferred.
2. **No flag-for-flag compatibility with `hyperfine`.** Familiar names are kept where the meaning is the same (§6).
3. **No hardware counters or memory metrics** in the first version.
4. **No benchmark history, storage or trend tracking.** One run, one result.
5. **No watch mode.** `watchexec` keeps it.
6. **No plotting or Markdown export.** `seam` and `duckdb` read the schema.

---

## 2. Algorithmic Foundation

The **method** is reused and the code is rebuilt (RFC-0015 D9, mode 2). `hyperfine` offers no library to link: version 2.0.0 on crates.io declares a binary target and no library target.

| Technique | Source | Form here |
| :--- | :--- | :--- |
| Warmup runs | `hyperfine` | Run and discarded; never in the statistics |
| Shell-startup calibration | `hyperfine` | When a command runs through a shell, the shell's own startup is measured and subtracted. See §11 |
| Outlier detection | Iglewicz & Hoaglin (1993), modified Z-score on the median absolute deviation, as `hyperfine` uses | Integer arithmetic; flags samples and never drops them silently |
| Run-count and time budget | `hyperfine` | Run until both a minimum count and a time budget are met |
| Order statistics, mean, variance | Standard | $O(n \log n)$ for the sort, $O(n)$ for the rest, in `u128` accumulators |
| Relative ratio with its uncertainty | Standard propagation of error | Fixed point |

### 2.1 Measurement

- **Wall time** comes from the monotonic clock.
- **User and system time** come from the child's resource usage.
- **Everything is integer nanoseconds or fixed point.** No `f32` or `f64` in the kernel or the schema.

### 2.2 Load-flagged samples: better than upstream

A sample taken while the machine is busy is a bad sample, and today nobody is told. `collet-proc` already parses `/proc/pressure/*`, `/proc/stat` and `/proc/loadavg`. `lap` reads them around each sample and **flags** samples taken under load. A flagged sample stays in the data, is marked in the table and in the schema, and a result with many of them carries a warning. The threshold is fixed from measurements in #83, not here.

---

## 3. Budgets

| Metric | Budget | Status |
| :--- | :--- | :--- |
| Live-phase frame | < 16 ms | Inherited, RFC-0007 C3 |
| Packaging | static `x86_64-unknown-linux-musl`, one binary, no runtime dependencies | Inherited, charter §2 |
| Repainting while a child is being timed | must not measurably disturb the sample | #82 settles how often the live phase repaints and shows that it does not |
| Cold start, and overhead added to one sample | to be measured | #81 measures both, sets the numbers and records them here |

No number is invented for the last row. The overhead matters most for commands that finish in under a millisecond, and it must be stated beside the result when it is not negligible.

---

## 4. Boundaries & Effect Profile

```toml
# planned; tauten.v2.toml is not changed by this RFC
[components.collet_lap]
match = ["collet_lap", "collet_lap::**"]
effects = []
allowed_deps = ["collet_term", "collet_schema", "collet_tui"]

[components.lap]
match = ["lap", "lap::**"]
effects = ["fs.read", "fs.write", "clock", "env", "process"]
allowed_deps = ["collet_term", "collet_schema", "collet_cli", "collet_tui", "collet_proc", "collet_lap", "collet_tty"]
```

- **`crates/collet-lap`** owns samples, statistics, the stopping rule, load classification, the live-phase reducer and the table. It is `#![forbid(unsafe_code)]`, has no panics and no indexing, and reads no clock.
- **`bins/lap`** owns spawning, waiting, clock reads, `/proc` reads and the terminal. `fs.write` is the terminal device only. `"process"` is a real subprocess effect here, and the comment in `tauten.v2.toml` must say so, since the same word covers only ioctls for `seam` and `stride`.
- The child's command line is passed as given and is never rewritten.

### 4.1 Schema

`lap.bench.v1`, `#[tauten::persisted]`, locked by `TAU-P001`. It is Collet's own, so an upstream release cannot break `seam` again. Required content:

- per command: the command line, run count, and wall, user and system time as min, max, mean, median and standard deviation;
- per sample: wall, user and system time, exit status, the load flag and the outlier flag;
- per comparison: the reference command, the ratio and its uncertainty;
- the estimator used for the standard deviation and the rounding rule, so that a reader need not guess.

Times carry the suffix `_ns`. Ratios are fixed point with the scale in the field name, as `_bps` and `_x100` already are elsewhere.

---

## 5. Lean 4 Proof Obligations & Differential Oracles

Four candidate laws in `lean/Collet/Lap.lean`. Four is also the cap for this RFC (RFC-0008 §6 rule 3). All are about the kernel's integer functions, for a non-empty sample list.

| | Law | Statement |
| :--- | :--- | :--- |
| **B-I** | Order | `min xs ≤ median xs ≤ max xs` |
| **B-II** | Mean bounds | `min xs ≤ mean xs ≤ max xs` under the kernel's rounding rule |
| **B-III** | Permutation invariance | If `xs` is a permutation of `ys`, every summary statistic of `xs` equals that of `ys` |
| **B-IV** | Ratio order | `mean a ≤ mean b` implies `ratio a r ≤ ratio b r` for a fixed reference `r` with positive mean, and `ratio r r` is exactly one |

B-II is not free: a mean rounded to an integer can leave the interval under a careless rule. B-IV says the table never ranks two commands in the opposite order to their means.

Two oracles, with different jobs:

1. **`collet-calc lap`** runs the Lean definitions against the Rust kernel in `tests/lean_differential.rs`, as for every other domain crate.
2. **`hyperfine`** is a differential oracle **during development only**. On the same recorded samples the two must agree on every shared statistic within rounding. On live runs of the same commands they must agree within the reported uncertainty. Then `hyperfine` leaves the set and the gripsack pins.

**The risk is correctness.** A benchmark tool that is subtly wrong is worse than an ugly one. `hyperfine` is not removed until the oracle comparison has been run and its results published on #85.

---

## 6. CLI & Interaction Contract

```text
lap [OPTIONS] <command>...
```

| Flag | Meaning |
| :--- | :--- |
| `--warmup <N>` | runs before measuring, discarded |
| `--runs <N>` | exactly N runs |
| `--min-runs <N>` | at least N runs |
| `--prepare <CMD>` | run before every timed run |
| `--cleanup <CMD>` | run after all runs of a command |
| `--json`, `--jsonl`, `--theme`, `--color`, `-h`, `-V` | shared flags, RFC-0011 §2.3 |

Several commands in one invocation are compared with each other.

**On a terminal.** The live phase is drawn **inline** on `/dev/tty`, in the design language, and is replaced at the end by the comparison table. It uses no alternate screen, so the result stays in the scrollback and `reel` records it. Under `NO_COLOR` and at narrow widths it loses fidelity and never changes behaviour (E7). Load and outlier flags are marked with a glyph as well as a colour.

**Piped.** Standard output is `lap.bench.v1` and nothing else. No human text is ever mixed into it, which is the failure of §1.1.

**In `seam`.** `seam` recognises `lap.bench.v1` and draws the same table. The `is_hyperfine` special case is deleted with its tests.

**It is a stream.** `lap` prints and exits. It reads no keys, except that `Ctrl-C` stops the run, kills the child, restores the terminal and exits 130.

Exit status follows RFC-0011 §2.6.

---

## 7. Verification Plan

| Check | How |
| :--- | :--- |
| Laws B-I – B-IV | `lake build`, axiom audit, `TautenMachine.Calibrate` with at least one mutation per law |
| Kernel against Lean | `tests/lean_differential.rs`, `collet-calc lap` |
| Kernel against `hyperfine` | recorded samples, then live runs (§5) |
| Timing is real | a child with a known sleep and a child with a known busy loop: wall time on both, user time on the second |
| Warmup, prepare and cleanup | a child that appends to a file: counts and order |
| Load flag | synthetic `/proc` readings through the pure classifier, never by loading the test machine |
| Terminal | PTY test: inline drawing, resize, `NO_COLOR`, `Ctrl-C` with a running child leaves no orphan and a usable terminal |
| Piped output | every byte of standard output parses as `lap.bench.v1` |
| Gate | T16's witness becomes `lap`; removing `lap` breaks T16 |

---

## 8. Shipping

1. The name is checked (#79).
2. Kernel and laws, then the binary, load flags, live phase, schema and `seam` lens.
3. The oracle comparison passes.
4. The `bench` front door ships from `stride init bash --verbs` under the collision rules of RFC-0010 §7 and replaces the dotfiles function.
5. `hyperfine` is removed from `docs/basis/tools.toml`, `docs/tier-1-admission.md` §3, the README and the gripsack pins.

`bench` stays the word a person types, whatever the binary is finally called.

---

## 9. Falsifying Check

If the kernel or the runner disagrees with `hyperfine` beyond the stated uncertainty and the cause is not found, `lap` does not ship and `hyperfine` stays.

---

## 10. Explored Alternatives

1. **Keep `hyperfine` and fix the lens (rejected).** It repairs §1.1 item 2 until the next schema change and leaves the live phase foreign.
2. **Link `hyperfine` (not possible).** It has no library target.
3. **A `bench` verb in `stride` or `seam` (rejected).** It would end the zero-fork rule of whichever binary took it (§1.3).
4. **A separate repository (rejected).** See §1.3.

---

## 11. Open Questions

1. **The name** (#79). On the reference workstation no `lap` is on `PATH`. A crate named `lap` exists on crates.io; it is an application launcher that installs a `lap` binary.
2. **Shell or direct execution by default.** `hyperfine` 2.0 changed its default to run commands without a shell. The calibration of §2 applies only when a shell is used.
3. **What happens when a benchmarked command fails**: stop, or record the exit status and go on.
4. **How the child's resource usage is read** under `#![forbid(unsafe_code)]`, and whether `tauten::cap::Subprocess` exposes it.

---

## 12. Tracking

`M13: v0.10.0`. RFC tracking issue: #78.

| Issue | Work |
| :--- | :--- |
| #79 | Name and `PATH`-collision check |
| #80 | Pure kernel crate and Lean laws B-I – B-IV |
| #81 | The binary, its subprocess capability, and measured budgets |
| #82 | Live phase on `/dev/tty` and the closing table |
| #83 | Load-flagged samples |
| #84 | `lap.bench.v1`, the `seam` lens, and removal of `is_hyperfine` |
| #85 | Differential oracle against `hyperfine` |
| #86 | Ship the `bench` front door and retire `hyperfine` |
