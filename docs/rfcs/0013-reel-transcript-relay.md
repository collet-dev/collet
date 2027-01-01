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

Together with `M7`–`M8`, admitting `reel` brings the 26-task $\mathcal{B}_2$ catalogue to **26 / 26 passing** while keeping the basis strictly **multiplexer-agnostic**.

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

### 2.1 Zero-Emulation Transparent PTY Relay, Opt-In Activation & Safety Controls

- **Opt-in activation & kill switch:** `reel` never hijacks login shells silently. Interactive sessions opt in via `COLLET_REEL=1` (or explicit `reel exec [-- <shell-cmd...>]`), with a hard kill switch **`COLLET_NO_REEL=1`** that bypasses relay startup unconditionally. If PTY allocation or runtime directory initialization fails, the wrapper falls back immediately to a plain shell (`exec "$SHELL"`) so login is never broken.
- **Self-metering in `stride doctor`:** each ring tracks a monotonic `queries_served` counter read by `stride doctor` (0 forks) to verify real utility rather than running an unused relay.
- **Transparent forwarding:** When running as a relay, `reel` allocates a Linux PTY pair (`openpty` / `posix_openpt`), puts host stdin into raw mode (restoring it unconditionally via a linear `#[tauten::must_finish]` RAII guard), spawns the target shell on the slave PTY, forwards `SIGWINCH` (`TIOCSWINSZ`) and job signals cleanly, and runs a single-threaded `poll(2)` loop:
  - **Host stdin → PTY master:** forwarded byte-for-byte with zero inspection.
  - **PTY master → Host stdout:** forwarded byte-for-byte **before** feeding the pure `Osc133Segmenter` side-tap. Any terminal query (`DA1`, `OSC 11`, `CSI u`, `OSC 52`) passes transparently end-to-end.

### 2.2 `/proc/self/stat` `tty_nr` + Start-Ticks Keying & Security Boundaries

**Why NOT `fstat(/dev/tty)` (`5:0`):** On Linux, `fstat(/dev/tty).st_rdev` returns device `5:0` (the synthetic controlling-terminal alias), NOT the pane's actual slave PTY device! Keying by `fstat(/dev/tty)` would collide every pane into a single bucket.

Instead, `reel` computes the true controlling-terminal key from **`tty_nr` (field 7 of `/proc/self/stat`) paired with the relay's process `start_ticks` (field 22)** — propagated via `COLLET_REEL_KEY="<tty_nr>-<start_ticks>"` for pipelines where stdin/stdout are redirected, and verified against the caller's `/proc/self/stat` `tty_nr` when present:

```text
$XDG_RUNTIME_DIR/collet/reel/<tty_nr>-<start_ticks>/
├── index.jsonl          # append/rotate metadata ring (reel.block.v1)
├── stats.json           # lightweight telemetry (queries_served for stride doctor)
└── blocks/<seq>.raw     # raw unified PTY output bytes (<= 4 MiB each)
```

- **Mode `0700`** directory on `tmpfs` (never touching persistent disk or `$HOME`).
- **Same-UID accepted risk:** Any same-UID local process can read `$XDG_RUNTIME_DIR` (standard Linux UID trust boundary); `ignorespace` + `collet-term::redact` prevent accidental secret retention.
- **Nested shells & `ssh` nonce guard:** nested local subshells detect active `COLLET_REEL_KEY` matching their own `tty_nr` and avoid double-wrapping (`EXIT_FAILURE` on explicit nested `reel exec`). To prevent a remote `ssh` session from spoofing local `OSC 133` boundaries or injecting fake command marks into the host's ring, `reel` mints a per-session random **OSC 133 session nonce** (`COLLET_REEL_NONCE`, unexported across `ssh` by default) required on local shell marks; a remote mark without the nonce neither opens nor seals a block. This holds for whole marks from a writer that lacks the nonce: a local program of the same user can read it from the shell's `/proc/<pid>/environ`, and an unterminated `ESC ]` from any writer makes the parser miss the shell's next mark.
- **Zero IPC daemon:** query subcommands (`reel last`, `reel out`, `reel list`, `reel locs`) resolve the ring directly in `< 1 ms` with `0` forks and exit.

### 2.3 Pure `Osc133Segmenter`, Exact `cmd=...` & `AltScreen` vs `-F` Recording

`crates/collet-reel` runs a pure, single-pass streaming finite-state machine over the copied output slice:

1. **OSC 133 boundary parsing** (RFC-0009 §7.2):
   - `OSC 133;A` (prompt start) / `OSC 133;B` (prompt end);
   - **`OSC 133;C;cmd=<percent-encoded-cmd>`** (carrying the exact command string from Bash/stride rather than scraping fragile prompt echoes, gated by the local session nonce when active) → opens a new recording span;
   - `OSC 133;D;<exit>` (command done with integer exit code) → seals the current `Block`, applies secret redaction + `ignorespace` policy, commits it to the ring, and resets state.
2. **`AltScreen` pause vs `-F` short-output recording (`CSI ? 1049 h/l`, `CSI ? 1047 h/l`, `CSI ? 47 h/l`):**
   - While inside alternate screen (`strop`, `hx`, `gauge`, full-screen `seam`, `yazi`, `lazygit`), byte forwarding continues untouched, **recording pauses**, and resumes automatically on alternate-screen leave.
   - Because `seam -F` exits immediately without entering alternate screen when content fits on one screen, short paged outputs (`git diff`, `git show`, `gh`) *are* honestly captured in the transcript while full-screen interactive paging is excluded.
3. **Privacy & explicit hoisting of `collet-term::{redact, vt_line}`:**
   - Before implementing `collet-reel`, Collet explicitly hoists shared pure secret scrubbing (`collet-index::redact` → **`collet-term::redact`**) and virtual-line collapse (`VtLineSim` → **`collet-term::vt_line`**) into Tier 0 `collet-term` (`effects = []`) so `collet-reel` has zero dependency on `collet-index` or `collet-tui`.
   - Commands beginning with a leading ASCII space (`ignorespace`) are dropped immediately on seal (`0` bytes retained); retained command lines and output spans pass through `collet-term::redact` ($O(n)$ scrubbing).

### 2.4 Clean View (`collet-term::vt_line`) & Location Scanner

- **`--raw`:** streams the recorded bytes (preserving ANSI SGR for `seam` RFC-0010 §3.1).
- **`--strip` (default when piped to non-`seam` tools or requested explicitly):** replays the block through hoisted **`collet-term::vt_line`** (`\r` progress-bar overwrites, `\b` backspaces, and escape stripping) so progress spinners collapse cleanly to final lines.
- **`reel locs`:** the single audited opt-in C1 carve-out (RFC-0007 §3.4) — scans clean lines for deterministic `path:line[:col]` occurrences (supporting Rust/Cargo, Lean 4 `lake build`, `gcc`/`clang`, `rg`, and Python tracebacks) and emits schema-locked **`collet.loc.v1`** JSONL records.

---

## 3. Latency, Memory & Blast-Radius Budgets

| Resource / Metric | Hard Budget | Mechanism |
| :--- | :--- | :--- |
| Hot-path relay latency | **< 50 µs** median added per PTY chunk | `poll(2)` + zero-alloc slice write-before-tap |
| Query cold start (`reel last/list/out/locs`) | **< 2 ms** (`0` forks) | Direct `tmpfs` read by `/proc/self/stat` `tty_nr` + start-ticks |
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

Four **non-tautological** theorems (no `f = copy_of_f` mirror specs) verified with zero `sorry`, standard Lean axioms only, calibrated via `TautenMachine.Calibrate`, and differentially locked against `crates/collet-reel` via **`collet-calc reel`**:

| | Law | Formal Statement |
| :--- | :--- | :--- |
| **R-I** | **Nonce & Parser Isolation (Total Non-Blocking Step)** | Every single-byte step of the streaming OSC 133 / AltScreen finite-state machine is total, bounded-state (pending escape buffer `<= MAX_ESC_LEN`), never blocks or discards passthrough tokens, and rejects forged `OSC 133;C`/`D` transitions whose nonce fails to match the active session nonce. |
| **R-II** | **Chunk-Split Homomorphism** | For any arbitrary split of a PTY byte stream into chunks `a` and `b`, `feed (a ++ b) s = feed b (feed a s)`. PTY `read(2)` chunking boundaries never alter block segmentation, `cmd` decoding, exit codes, or AltScreen transitions. |
| **R-III** | **AltScreen Exclusion & Span Conservation** | For any well-formed non-truncated stream, the recorded payloads of all sealed blocks equal the exact subsequence of non-control payload bytes emitted between nonce-valid `133;C;cmd=...` and `133;D;<exit>` outside active `AltScreen` (`CSI ? 1049/1047/47 h/l`) spans, carrying exact `<exit>` and decoded `cmd` (with `ignorespace` blocks dropped identically to `0` retained bytes). |
| **R-IV** | **Ring Budget, FIFO Order & Flood Isolation** | After any sequence of pushes (including adversarial floods), `ringBytes r <= MAX_RING_BYTES` (`64 MiB`), `ringCount r <= MAX_BLOCKS` (`256`), every block satisfies `blockBytes b <= MAX_BLOCK_BYTES` (`4 MiB`), eviction is strictly FIFO preserving newest sequence numbers in monotonic order, and entering `RingError` (`ENOSPC`) leaves parser & forwarding state intact. |

---

## 6. CLI Contract & Flagship Unix Compositions

`reel` has **zero TUI of its own**. Its CLI specification lives in `collet-cli::specs::reel` (RFC-0011, exit codes `0 / 1 / 2 / 3 / 130`):

| Command | Behavior |
| :--- | :--- |
| `reel exec [-- <cmd...>]` | Opt-in transparent PTY relay wrapping `$SHELL` (or `<cmd...>`); bypasses cleanly when `COLLET_NO_REEL=1` or falls back to plain shell on PTY failure; keys ring by `/proc/self/stat` `tty_nr` + start-ticks. |
| `reel last [-n K] [--raw\|--strip]` | Emit the last command's output (or `K`-th previous, default `1`) to `stdout`. |
| `reel out <SEQ \| -K \| --stdin-jsonl> [--raw\|--strip]` | Emit output of block `SEQ`, relative offset `-K`, or block(s) selected by `reel.block.v1` JSONL on `stdin`. |
| `reel list [-n N] [--jsonl \| --json]` | List recorded blocks in the current PTY's ring (`reel.block.v1`). The table leads with each block's `-n` value, marks failures with `✗`, and on a terminal ends with the next commands to try. |
| `reel locs [-n K] [--jsonl]` | Extract locations from the last (or `K`-th previous) block as `collet.loc.v1` JSONL. |

`reel`'s own queries (`last`, `out`, `list`, `locs`, `status`), alone or heading a pipeline, are not recorded, so looking at the ring does not change what `-n 1` means ([ADR-0007](../decisions/0007-reel-queries-are-not-recorded.md)).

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

1. **Hoist `collet-term::{redact, vt_line}` + `crates/collet-reel` + `lean/Collet/Reel.lean` (#47):** hoist pure secret redaction and `VtLineSim` into `collet-term`, then build pure `Osc133Segmenter` (`133;C;cmd=...`, session nonce), `AltScreen` filter, dual-capped ring (`4 MiB` / `64 MiB` / `256` blocks), `ignorespace`, `Loc` scanner, `reel.block.v1` & `collet.loc.v1` schemas, non-tautological Lean Laws `R-I`–`R-IV`, `TautenMachine.Calibrate`, and `collet-calc reel` differential tests.
2. **`bins/reel` + Real-PTY Torture & Packaging (#48):** opt-in static `musl` PTY relay (`COLLET_REEL=1`/`reel exec`, `COLLET_NO_REEL=1`, plain-shell fallback), `/proc/self/stat` `tty_nr` + start-ticks keying in `$XDG_RUNTIME_DIR` (`0700` `tmpfs`), `queries_served` self-metering in `stride doctor`, `ENOSPC` blast-radius isolation, `last`/`out`/`list`/`locs` CLI via `collet-cli::specs::reel`, real PTY torture suite (`strop`, `hx`, `gauge`, `seam` vs `seam -F`, multi-PTY `herdr`-like isolation, `ssh` nonce guard, `SIGWINCH`, 20 MiB flood), and CI release packaging.
