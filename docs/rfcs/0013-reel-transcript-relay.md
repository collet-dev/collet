# RFC-0013: `reel` — Above-Shell Zero-Emulation PTY Transcript Relay (Tier 1 Admission)

- **Status:** Accepted
- **Date:** 2026-12-31
- **Milestone:** `M9` (`v0.5.0`)
- **Tracking:** #47, #48
- **Depends on:** [RFC-0007](0007-basis-revision-and-tier1-audit.md) ($\mathcal{B}_2$ 3-plane model, recall bridge $\rho$), [RFC-0008](0008-unified-experience-charter.md) (charter), [RFC-0009](0009-key-canon.md) §7.2 (OSC 133 marks), [RFC-0010](0010-universal-lenses.md) (`collet.loc.v1`, `Locations` lens, record-preserving `stride pick`), [RFC-0011](0011-cli-grammar.md) (`collet-cli`)
- **Amends:** [docs/terminal-basis.md](../terminal-basis.md), [docs/tier-1-admission.md](../tier-1-admission.md), [RFC-0001](0001-monorepo-architecture.md) §2 (workspace crates & Tauten DAG)
- **Crates & Proofs:** new `crates/collet-reel` (`effects = []`), new `bins/reel`, `collet-schema`, `collet-cli::specs::reel`, `lean/Collet/Reel.lean`, `tests/`

---

## 1. Problem Statement, Linux FD Physics & Non-Goals

### 1.1 Why `|Tier 1| = 4` (The Three-Plane FD Proof)

Under Linux process and file-descriptor isolation, every tool relative to an interactive `/bin/bash` session sits in exactly one of three structural positions (RFC-0007 §3.2):

1. **Inside** (`libstride.so`): shares Bash's address space, sees Readline buffers and shell variables, **cannot** read bytes written directly by a foreground child process to `/dev/pts/N`.
2. **Below** (`stride` CLI, `seam`, `gauge`): spawned by Bash as a child; reads only the descriptors handed to it, **cannot** inspect bytes previously written by an earlier sibling command (`cargo test`, `lake build`, `xh`, `git`).
3. **Above** (PTY master owner between the terminal emulator and Bash): receives every byte written in both directions across the slave PTY.

Because `stride`, `seam`, and `gauge` occupy only **Inside** and **Below**, no extension to those three binaries can realise the **Recall bridge ($\rho : \text{Session} \to \text{Stream}\langle\text{Block}\rangle$)** without either re-running slow/non-idempotent commands or assuming a terminal multiplexer (`tmux` copy-mode).

Modern Linux & WSL2 workstations routinely run without `tmux`—directly inside Windows Terminal, Ghostty, Alacritty, `herdr`, or `tuios`. Even when `tmux` is present, copy-mode scrapes the rendered terminal grid (destroying wrapped lines and raw bytes) and drops exit codes.

**Catalogue tasks closed (RFC-0007 §4):**
- **Task 11** (*Open a path printed by the previous command without re-running*): moves from **no chain** → **passing ($k \le 3$)**.
- **Task 12** (*Recall/copy prior command output by keyboard, multiplexer-free*): moves from **fails C4 / outside $\mathcal{B}$** → **passing ($k \le 3$)**.

Together with `M7`–`M8`, admitting `reel` brings the 26-task $\mathcal{B}_2$ catalogue to **26 / 26 passing** while keeping the basis strictly **multiplexer-free**.

### 1.2 Naming (`reel`)

Renamed from the exploratory working name `spool` to **`reel`**:
- **Zero `s<Tab>` collision** with `seam`, `stride`, `sd`, `strop`, `ss`, or `strace`.
- **Zero `$PATH` collision** on Linux/WSL2 distributions.
- **Honest metaphor:** an unedited magnetic tape reel recording command output spans behind the shell—never a screen emulator, never a multiplexer.

### 1.3 Explicit Non-Goals

`reel` will **never**:
1. **Emulate a VT terminal.** No screen cell grid in the hot path, no cursor state tracking for passthrough, no `TERM` rewriting, no intercepting or answering `DA1`, `OSC 11`, `CSI u`, or `OSC 52`.
2. **Multiplex panes, windows, or sessions.** No detach/reattach daemon, no status bar, no key prefix. (`herdr`, `tuios`, `tmux`, and native terminal tabs own framing.)
3. **Render a TUI.** `reel` is a pure zero-TUI Unix CLI. Its interactive surfaces are **`seam`** and **`stride pick`**.
4. **Fake a stdout/stderr split.** A PTY merges stdout and stderr onto one slave descriptor by kernel design. `reel` records the honest **unified PTY output span** the user saw, rather than breaking `isatty(1)` / `isatty(2)` with wrapper pipes.
5. **Persist transcripts across reboot or disk.** Rings live exclusively in volatile session-scoped `$XDG_RUNTIME_DIR` (`tmpfs`, mode `0700`) and are unlinked on exit.

---

## 2. Algorithmic Foundation ("Shoulders of Giants")

### 2.1 Zero-Emulation Transparent PTY Relay

When invoked without a query subcommand (`reel [-- <shell-cmd...>]`), `reel` allocates a Linux PTY pair (`openpty` / `posix_openpt`), puts host stdin into raw mode (restoring it unconditionally via a linear RAII guard), spawns the target shell (default `$SHELL`) on the slave PTY, forwards `SIGWINCH` (`TIOCSWINSZ`) and job signals cleanly, and runs a single-threaded `poll(2)` loop:

- **Host stdin → PTY master:** forwarded byte-for-byte with zero inspection.
- **PTY master → Host stdout:** forwarded byte-for-byte **before** feeding the pure `Osc133Segmenter` side-tap. Any terminal query (`DA1`, `OSC 11` background query, Kitty keyboard `CSI u`, `OSC 52` clipboard) passes transparently end-to-end.

### 2.2 `fstat(0).st_rdev` PTY Keying (Zero-IPC Multi-Pane Isolation)

Every shell pane—whether a native Windows Terminal tab, an Alder Terminal window, a `herdr` tile, a `tuios` pane, or a nested subshell—has a distinct controlling slave PTY device number `st_rdev` on `fd 0` (or `/dev/tty`).

`reel` keys its ring directory directly by the slave PTY's device number:

```text
$XDG_RUNTIME_DIR/collet/reel/<st_rdev>/
├── index.jsonl          # append/rotate metadata ring (reel.block.v1)
└── blocks/<seq>.raw     # raw unified PTY output bytes (<= 4 MiB each)
```

- **Mode `0700`** directory on `tmpfs` (never touching persistent disk or `$HOME`).
- **Zero IPC daemon and zero custom socket protocol:** query subcommands (`reel last`, `reel out`, `reel list`, `reel locs`) compute `fstat(/dev/tty).st_rdev` (or inherited `COLLET_REEL_RDEV` when stdin/stdout are both redirected in a pipeline), read the ring files directly in `< 1 ms` with `0` forks, and exit.
- **Seamless `herdr` / `tuios` / subshell isolation:** sibling panes never mix transcripts; nested `reel` detects an existing relay on the same session and refuses recursion cleanly (`EXIT_FAILURE`).

### 2.3 Pure `Osc133Segmenter` & `AltScreen` Pause

`crates/collet-reel` runs a pure, single-pass streaming finite-state machine over the copied output slice:

1. **OSC 133 boundary parsing** (RFC-0009 §7.2):
   - `OSC 133;A` (prompt start) / `OSC 133;B` (prompt end, capturing the command echo span between `B` and `C` when not supplied via OSC metadata);
   - `OSC 133;C` (command output start) → opens a new recording span;
   - `OSC 133;D;<exit>` (command done with integer exit code) → seals the current `Block`, applies secret redaction + `ignorespace` policy, commits it to the ring, and resets state.
2. **`AltScreen` pause (`CSI ? 1049 h/l`, `CSI ? 1047 h/l`, `CSI ? 47 h/l`):**
   - While inside alternate screen (`strop`, `hx`, `gauge`, `seam`, `yazi`, `lazygit`), byte forwarding continues untouched, **recording pauses**, and resumes automatically on alternate-screen leave. Interactive TUIs never bloat or corrupt block transcripts.
3. **Privacy (`ignorespace` + `collet-term::redact`):**
   - Commands beginning with a leading ASCII space (`ignorespace`, matching `stride` history law) are dropped immediately on seal (`0` bytes retained).
   - Retained command lines and output spans pass through `collet-term::redact` ($O(n)$ secret scrubbing) before hitting the ring, so API keys/tokens printed accidentally do not linger in `tmpfs`.

### 2.4 Clean View (`VtLineSim`) & Location Scanner

- **`--raw`:** streams the recorded bytes (preserving ANSI SGR for `seam` RFC-0010 §3.1).
- **`--strip` (default when piped to non-`seam` tools or requested explicitly):** replays the block through Collet's existing pure `VtLineSim` (`\r` progress-bar overwrites, `\b` backspaces, and escape stripping) so progress spinners collapse cleanly to final lines.
- **`reel locs`:** scans clean lines for deterministic `path:line[:col]` occurrences (supporting Rust/Cargo, Lean 4 `lake build`, `gcc`/`clang`, `rg`, and Python tracebacks) and emits schema-locked **`collet.loc.v1`** JSONL records.

---

## 3. Latency, Memory & Blast-Radius Budgets

| Resource / Metric | Hard Budget | Mechanism |
| :--- | :--- | :--- |
| Hot-path relay latency | **< 50 µs** median added per PTY chunk | `poll(2)` + zero-alloc slice write-before-tap |
| Query cold start (`reel last/list/out/locs`) | **< 2 ms** (`0` forks) | Direct `tmpfs` read by `st_rdev` |
| Per-block output cap | **4 MiB** | Bounded tail/head truncation with `truncated: true` flag in `reel.block.v1` |
| Total ring memory cap per PTY | **64 MiB** and **256 blocks** | Strict FIFO eviction of oldest blocks |
| Storage failure blast radius | **Zero terminal breakage** | On `ENOSPC`, `EACCES`, or any ring write error, `reel` disables recording, sets a silent degraded flag, and continues forwarding PTY bytes indefinitely |
| Packaging | Static `x86_64-unknown-linux-musl` binary | Single binary (`bins/reel`), zero runtime dependencies, zero TUI crate linkage |

---

## 4. Tauten Architectural Boundaries & Persisted Schemas

`tauten.v2.toml` gains two components:

```toml
[components.collet_reel]
match = ["collet_reel", "collet_reel::**"]
effects = []
allowed_deps = ["collet_term", "collet_schema"]

[components.reel]
match = ["reel", "reel::**"]
effects = ["fs.read", "fs.write", "clock", "env", "process"]
allowed_deps = ["collet_term", "collet_schema", "collet_cli", "collet_reel"]
```

- `crates/collet-reel` is strictly `#![forbid(unsafe_code)]`, `effects = []`, zero panics, zero indexing, zero `collet-tui` dependency.
- `bins/reel` isolates all PTY syscalls (`rustix::pty` / `termios` / `poll`) and `$XDG_RUNTIME_DIR` I/O at the thin synchronous edge, with `#[tauten::startup]` env snapshot and `#[tauten::must_finish]` terminal raw-mode restoration guard.

### Persisted Schemas (`#[tauten::persisted]`, `TAU-P001`)

1. **`reel.block.v1`** (one JSONL line per sealed block in `index.jsonl` and `reel list --jsonl`):
   ```json
   {"schema":"reel.block.v1","seq":42,"rdev":34819,"cmd":"cargo test","cwd":"/home/tarek/workspace/collet","exit":101,"t0_ms":1798699520000,"t1_ms":1798699523410,"bytes":18420,"truncated":false,"alt_screen_skipped":false}
   ```
2. **`collet.loc.v1`** (shared across `reel locs --jsonl` and `seam`'s unified `Locations` lens in RFC-0010 §3.2):
   ```json
   {"schema":"collet.loc.v1","path":"crates/collet-diff/src/lib.rs","line":142,"col":17,"severity":"error","code":"E0308","text":"mismatched types"}
   ```

---

## 5. Lean 4 Proof Obligations (`lean/Collet/Reel.lean`) & Differential Oracle

Four non-tautological theorems verified with zero `sorry`, standard Lean axioms only, calibrated via `TautenMachine.Calibrate`, and differentially locked against `crates/collet-reel` via **`collet-calc reel`**:

| | Law | Formal Statement |
| :--- | :--- | :--- |
| **R-I** | **Byte Transparency** | For every input byte stream `xs`, the sequence of bytes emitted by the relay forwarding path equals `xs` identically (`relayEmit xs = xs`), regardless of OSC 133, AltScreen, truncation, or ring-error states. |
| **R-II** | **Chunk-Split Homomorphism** | For any arbitrary split of a PTY stream into chunks `a` and `b`, `feed (a ++ b) s = feed b (feed a s)`. PTY `read(2)` chunking boundaries never alter block segmentation, exit codes, or AltScreen transitions. |
| **R-III** | **AltScreen Exclusion & Span Conservation** | Concatenating the recorded payloads of all un-truncated sealed blocks equals the exact subsequence of bytes emitted between `133;C` and `133;D;<exit>` outside active `AltScreen` (`CSI ? 1049/1047/47 h/l`) spans, with each block carrying its exact `<exit>` code. |
| **R-IV** | **Ring Budget & Flood Isolation** | After any sequence of pushes (including adversarial floods), `ringBytes r <= MAX_RING_BYTES` (`64 MiB`), `ringCount r <= MAX_BLOCKS` (`256`), every block satisfies `blockBytes b <= MAX_BLOCK_BYTES` (`4 MiB`), eviction is strictly FIFO preserving newest blocks, and entering `RingError` (`ENOSPC`) leaves `R-I` (byte transparency) invariant. |

---

## 6. CLI Contract & Flagship Unix Compositions

`reel` has **zero TUI of its own**. Its CLI specification lives in `collet-cli::specs::reel` (RFC-0011, exit codes `0 / 1 / 2 / 3 / 130`):

| Command | Behavior |
| :--- | :--- |
| `reel [-- <cmd...>]` | Start transparent PTY relay wrapping `$SHELL` (or `<cmd...>`); key ring by `st_rdev`. |
| `reel last [-n K] [--raw\|--strip]` | Emit the last command's output (or `K`-th previous, default `1`) to `stdout`. |
| `reel out <SEQ \| -K \| --stdin-jsonl> [--raw\|--strip]` | Emit output of block `SEQ`, relative offset `-K`, or block(s) selected by `reel.block.v1` JSONL on `stdin`. |
| `reel list [--jsonl \| --json]` | List recorded blocks in the current PTY's ring (`reel.block.v1`). |
| `reel locs [-n K] [--jsonl]` | Extract locations from the last (or `K`-th previous) block as `collet.loc.v1` JSONL. |

### Flagship $k \le 3$ Compositions

```sh
# 1. Diff the outputs of the last two commands (k = 3, zero re-runs)
seam <(reel out -2) <(reel out -1)

# 2. Pick a file:line from the last failed build/test output and jump into $EDITOR (Task 11, k = 3)
reel locs --jsonl | stride pick --jsonl --show path,line,text | __collet_edit_loc

# 3. Inspect last command output with explicit Locations lens (e.g. Lean `lake build`, k = 2)
reel last | seam --lens=loc --locate=nul

# 4. Browse session transcript history, pick a block, and inspect it in seam (Task 12, k = 3)
reel list --jsonl | stride pick --jsonl --show seq,exit,cmd | reel out --stdin-jsonl --raw | seam
```

---

## 7. Implementation Breakdown

1. **`crates/collet-reel` + `lean/Collet/Reel.lean` (#47):** pure `Osc133Segmenter`, `AltScreen` filter, `VtLineSim` clean view, dual-capped ring (`4 MiB` / `64 MiB` / `256` blocks), `ignorespace` + `collet-term::redact`, `Loc` scanner, `reel.block.v1` & `collet.loc.v1` schemas, Lean Laws `R-I`–`R-IV`, `TautenMachine.Calibrate`, and `collet-calc reel` differential tests.
2. **`bins/reel` + Real-PTY Torture & Packaging (#48):** static `musl` PTY relay, `st_rdev` keying in `$XDG_RUNTIME_DIR` (`0700` `tmpfs`), `ENOSPC` blast-radius isolation, `last`/`out`/`list`/`locs` CLI via `collet-cli::specs::reel`, real PTY torture suite (`strop`, `hx`, `gauge`, `seam`, multi-PTY `herdr`-like isolation, `SIGWINCH`, 20 MiB flood), and CI release packaging.
