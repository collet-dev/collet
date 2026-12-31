# RFC-0004: `stride` — Unified Bash Shell Companion & Loadable 2D Line-Editing Engine

- **Status:** Proposed (Wave 2 Tier 1 Tool Admission RFC)
- **Date:** 2026-12-30
- **Author:** Stride Carbon Tool Architect
- **Parent Architecture:** [RFC-0001: Collet Monorepo Architecture, Verification Harness & Dual-Home Packaging](0001-monorepo-architecture.md)
- **Admission Charter:** [Tier 1 Tool Admission Charter](../tier-1-admission.md)
- **Workspace Targets:**
  - Pure Domain Crate: `crates/collet-index` (Tier 2, `effects = []`, `#![forbid(unsafe_code)]`)
  - Static CLI & TUI Binary: `bins/stride` $\to$ `stride` (Tier 4, `x86_64-unknown-linux-musl`, `0` `"process"` forks)
  - Bash 5.x Loadable Builtin: `bins/libstride` (`stride_builtin`) $\to$ `libstride.so` (Tier 4, `x86_64-unknown-linux-gnu`, glibc `2.28` floor, `0` `"process"` forks)
  - Formal Specification & Oracle: `lean/Collet/Index.lean` + `collet-calc index`
- **Replaces:** `starship` + `atuin` + `flyline` (+ optional `zoxide` via `stride jump`)
- **Milestone:** `M3: stride (Unified Bash Shell Companion)`

---

## 0. Tier 1 Admission Evaluation

Per [docs/tier-1-admission.md](../tier-1-admission.md), `stride` satisfies **all three** Tier 1 Admission Criteria and the Dual-Home Guarantee:

| Criterion | Assessment for `stride` | Verdict |
| :--- | :--- | :---: |
| **1. Real upstream gap or bloat** | Achieving modern interactive ergonomics in Bash 5.x today requires stitching together **four independent tools** (`starship` / custom Bash scripts + `atuin` + `flyline` + `zoxide`). They collide over `PROMPT_COMMAND`, `PS0`, `DEBUG` traps (`bash-preexec`), and Readline keymaps; fork multiple subprocesses per `Enter`; amplify `stat()` latency across WSL2 `9P`/DrvFS `/mnt/c` `$PATH` mounts (`140–380 ms` stalls); and ship `tokio` + HTTP cloud-sync daemons just to search local command history. Meanwhile, stock Bash Readline freezes previous lines behind `PS2 > ` on multiline input and treats modal Vi editing as a second-class afterthought. | **Pass** |
| **2. High-leverage stack coherence** | Native zero-noise awareness of `gripsack` environments (`GRIPSACK_SHELL` / active generation), Alder Linux rootless Podman `groves` (`CONTAINER_ID` + cgroup v2), shared `collet-term` semantic palettes (`ColletDark`, `AlderDark`, `StropCopper`, `AnsiInherited`), shared `collet-tui` `SurfaceMode::InlineDrawer`, and shared `/dev/tty` `collet-tty` separation cannot be achieved cleanly across four uncoordinated upstream projects. | **Pass** |
| **3. Bounded, formally verifiable core** | `stride` explicitly refuses to invent a custom shell language or scrape `man` pages. Its pure domain core (`collet-index`, ~2,800 prod SLOC across 10 modules $\le 500$ SLOC each) reduces to six crisp mathematical objects—Readline `\x01/\x02` width-bounded prompt layout, $O(n)$ secret redaction, Q16.16 fixed-point half-life frecency, integer Smith-Waterman affine-gap fuzzy scoring, an incremental Bash completeness automaton, and a 2D grapheme-aligned Vi/Emacs line-editor reducer—all directly verifiable in Lean 4 and differentially tested against `collet-calc index`. | **Pass** |

---

## 1. Problem Statement & Explicit Non-Goals

### 1.1 Forensic Diagnosis of the Multi-Tool Bash Stack on Linux & WSL2

Interactive Bash 5.x remains the universal lingua franca of Linux engineering: every `.envrc` (`direnv` + `gripsack`), SSH host, Podman `grove` entrypoint, CI script, and coding agent speaks Bash. Yet retrofitting modern interactive ergonomics onto `/bin/bash` via disparate third-party utilities produces five structural failures observed directly in daily workstation usage (`~/.bashrc`, `~/.config/shell/interactive.bash`, `~/.config/retro-prompt/`, `~/.config/atuin/config.toml`):

1. **Hook-Chain Collisions & Per-Prompt Fork Amplification:**
   - Stacking `direnv`, `zoxide`, `atuin` (`bash-preexec`), and `starship` (or async prompt scripts) turns every `Enter` keypress into a multi-process relay across `DEBUG` traps and `PROMPT_COMMAND`.
   - `atuin`'s `bash-preexec` hook installs a Bash `DEBUG` trap that executes before *every simple command* in a pipeline or loop, plus forks `atuin history start` before execution and `atuin history end` after execution.
   - `starship` spawns `git status` / `git rev-parse` subprocesses (or forces users to maintain fragile pure-Bash prompts paired with out-of-band background shell scripts like `retro-prompt/git-marks.sh`).
   - `zoxide` appends yet another `PROMPT_COMMAND` hook spawning `zoxide add` into a separate database (`db.zo`), duplicating directory tracking that history recording already observes.
2. **Readline Keymap & Macro Friction (`flyline` $\times$ `atuin`):**
   - Because `flyline` takes over Bash line editing as a loadable builtin while `atuin` assumes ownership of Readline `bind -x` macros, the two fight over buffer injection and `Enter` submission—requiring brittle workarounds (`atuin init bash --disable-up-arrow --disable-ctrl-r`, `enter_accept = false`, and `flyline key bind Ctrl+r 'always=runBashCommand("__atuin_history ...")'`).
3. **WSL2 `9P` / DrvFS `stat()` Latency Amplification:**
   - On WSL2, `$PATH` routinely includes Windows directories under `/mnt/c/...` mounted over Plan 9 (`9P` / DrvFS), where a single cold `stat()` or `readdir()` costs `5–40 ms` ($100\times$ slower than ext4). Any line editor or prompt that probes `$PATH` or git worktrees synchronously per keystroke or without mount-aware budgets introduces perceptible typing lag (`140–380 ms` stalls).
4. **Cloud-Sync Daemon Bloat & Unredacted Credential Leakage:**
   - `atuin` links an async `tokio` runtime, HTTP client, and encrypted sync-server stack for a problem that, on a personal workstation or Alder Linux grove, is strictly local SQLite WAL persistence. Worse, standard shell history silently writes pasted `OPENAI_API_KEY=...`, `ghp_...`, `AWS_SECRET_ACCESS_KEY=...`, and `Authorization: Bearer ...` tokens straight to plaintext `~/.bash_history` or local SQLite pages.
5. **Bash `PS2 > ` Multiline Lock-In & Second-Class Vi Mode:**
   - When typing a multiline loop, pipeline, or quoted string in stock Readline, pressing `Enter` on line 1 commits line 1 permanently to Bash's parser and drops into `PS2` (`> `). Spotting a typo on line 1 from line 3 requires `Ctrl-C` and re-entry. Furthermore, Readline's `set -o vi` lacks Vim text objects (`ci"`, `di)`, `daw`), visual selection, multi-step redo, and clean cursor/prompt mode indicators.

### 1.2 Daily Workflows Served by `stride`

`stride` replaces `starship`, `atuin`, `flyline`, custom prompt helper scripts, and optionally `zoxide` with **one cohesive Tier 1 instrument** split cleanly across a static `musl` binary (`stride`) and an optional `~450 KiB` Bash 5.x loadable builtin (`libstride.so`):

1. **Zero-Fork `<2 ms` Prompt (`stride prompt` / `stride hook`):** Wada Press / Collet Machined two-line (or compact one-line) prompt reading `.git` HEAD/index directly in-process, rendering `gripsack` and Alder `grove` chips only when active, and framing all escapes in Readline `\x01...\x02` invariants.
2. **Synchronous `<1 ms` SQLite WAL History + Pre-Write Secret Redaction:** Atomic command + directory frecency persistence with linear $O(n)$ credential scrubbing before any byte hits disk, plus `--json` / `--jsonl` query envelopes.
3. **Non-Alt-Screen `Ctrl-R` Inline Fuzzy History Drawer & Optional `z`/`zi` Jump:** `SurfaceMode::InlineDrawer` rendered directly below the active prompt via `/dev/tty` (preserving terminal scrollback above), powered by integer Smith-Waterman fuzzy scoring + Q16.16 half-life frecency + CWD/grove affinity.
4. **Principled 3-Tier Completions (`<20 µs` Tier 1 $\to$ `<3 ms` Tier 2 $\to$ Lazy Tier 3 `COMPREPLY`):** Instant ghost-text and live syntax highlighting on every keystroke with zero forks and zero `stat()`, native Rust `Tab` completers with compact declarative specs, and lazy fallback to existing Bash `COMPREPLY` scripts only on explicit `Tab`.
5. **First-Class Modal Vi Editing + True 2D Multiline Buffer:** Full Vi motions/operators/text-objects/undo-redo + Emacs Insert bindings inside a contiguous 2D multiline buffer governed by a pure incremental Bash completeness lexer—eliminating `PS2 > ` lock-in permanently.

### 1.3 Explicit Non-Goals (Permanent Exclusions)

1. **NOT a custom shell or POSIX interpreter replacement.** `stride` never parses or executes shell scripts itself; `/bin/bash` remains the sole command interpreter, job controller, and script runtime.
2. **NO cloud sync daemon, account server, encryption keyserver, or network socket.** Tauten statically forbids the `"net"` effect across the entire Collet workspace. Users on Alder Linux who want shared history across rootless Podman `groves` point `STRIDE_DB="$DISTROBOX_HOST_HOME/.local/share/collet/stride-v1.sqlite"` at the shared local kernel filesystem, where SQLite WAL handles concurrent local writers natively.
3. **NO brittle `man`-page, `groff`, or `--help` heuristic scraping.** Auto-scraping localized `man` pages (Fish `make_completions.py` style) produces noisy, broken flags and unpredictable execution latency. `stride` uses only in-memory history prefixes (Tier 1), fast native filesystem/git/declarative-spec completers (Tier 2), and Bash's authoritative `COMPREPLY` programmable completions on lazy `Tab` fallback (Tier 3).
4. **NO background worker daemons, async `tokio` runtimes, or hidden threads.** Both `stride` and `libstride.so` are single-threaded synchronous state machines (`deny_join_handle_drop = true`). Slow filesystems (WSL2 DrvFS) are tamed via mount detection and explicit monotonic microsecond budgets, never detached background processes.
5. **NO arbitrary prompt shell-out widgets, Lua/Wasm plugin runtimes, or Markdown/tutorial gimmicks.** Allowing user commands to fork inside prompt segments destroys the `<2 ms` SLA; Tauten statically prohibits `"process"` effects in both `bins/stride` and `bins/libstride`.

---

## 2. Algorithmic Foundation ("Shoulders of Giants") — The Five Pillars

```mermaid
flowchart LR
    subgraph BASH["Interactive /bin/bash 5.x Process"]
        PS0["PS0 Timestamp (EPOCHREALTIME, 0 forks)"]
        LIB["libstride.so (Stage B cdylib, 0 forks)"]
        RL["Readline / yyparse Handoff"]
    end

    subgraph PURE["crates/collet-index (Tier 2 · effects = [])"]
        LEX["bash_lex: Tokenizer + Completeness PDA"]
        ED["editor: 2D Multiline Vi/Emacs Reducer"]
        RED["redact: O(n) Secret Scrubber"]
        SC["fuzzy + frecency: Integer SW-Gotoh + Q16.16 LUT"]
        PR["prompt: Priority Width Solver + PromptBuilder"]
    end

    subgraph EDGE["bins/stride (Tier 4 · static musl · 0 forks)"]
        HOOK["stride hook (Single-call Record + Prompt < 2.8 ms)"]
        GIT["Direct .git HEAD/Index/Refs Reader"]
        WAL[("stride-v1.sqlite (WAL) + stride-index.bin")]
        DRW["Ctrl-R / zi InlineDrawer (/dev/tty)"]
    end

    PS0 --> HOOK
    HOOK --> GIT
    HOOK --> RED
    RED --> WAL
    HOOK --> PR
    WAL -. "atomic mmap/read snapshot" .-> LIB
    LIB --> LEX
    LIB --> ED
    LIB --> SC
    LIB --> RL
    DRW --> SC
    DRW --> WAL
```

---

### 2.1 Pillar A — Sub-2 ms Zero-Fork Prompt (`stride prompt` & `stride hook`)

#### 2.1.1 Single-Invocation Pre-Prompt Hook (`1` Fork in Stage A / `1` Hook Binary Total)
Instead of running separate `history end`, `zoxide add`, and `starship prompt` binaries in `PROMPT_COMMAND`, `stride init bash` uses Bash 5's built-in `${EPOCHREALTIME}` parameter expansion inside `PS0` (zero forks on command start) and invokes **`stride hook` once** inside `PROMPT_COMMAND`:
- Captures `--status "$?"`, `--jobs "\j"`, `--duration-ms "$__stride_dur"`, `--cwd "$PWD"`, `--old-cwd "$OLDPWD"`, `--edit-mode "$__stride_vi_mode"`, `--cols "$COLUMNS"`, and the last executed command via Bash `history 1` / `$__stride_last_cmd`.
- Commits the redacted command + directory frecency delta to SQLite WAL (`<0.8 ms`), refreshes the compact binary index snapshot if dirty, probes `.git` + environment context (`<1.2 ms`), and writes the Readline-framed prompt directly to `stdout`.

#### 2.1.2 Direct `.git` Filesystem & Bounded Binary Index Probe (`0` `git` Subprocesses)
`bins/stride/src/git_probe.rs` inspects repository state directly via `rustix::fs` syscalls without linking C `libgit2` or spawning `git`:

1. **Upward Repo & Worktree Discovery ($O(\text{depth})$, $\le 64$ levels):**
   - Walks ancestor components of `PWD` checking `fstatat(".git")`.
   - Stops at mount-device boundaries (`st_dev` change) when crossing into network/virtual mounts unless `STRIDE_CROSS_FS=1`.
   - Handles both standard `.git/` directories and gitfiles (`gitdir: <path>` used by `git worktree` and `worktrunk`), resolving `commondir` for shared `packed-refs` and `config`.
2. **Branch, Detached OID & Operation State (`<80 µs`):**
   - Reads `<gitdir>/HEAD` (single 128-byte `read`): parses `ref: refs/heads/<branch>` or truncates detached hex OID to 7 chars (`@a1b2c3d`).
   - Checks sentinel existence (`faccessat`) for active operations: `rebase-merge` / `rebase-apply` (`|REBASE`), `MERGE_HEAD` (`|MERGE`), `CHERRY_PICK_HEAD` (`|CHERRY`), `BISECT_LOG` (`|BISECT`).
   - Resolves local OID (`refs/heads/<branch>` or binary search in `commondir/packed-refs`) and upstream tracking ref (`refs/remotes/<remote>/<merge>` from minimal line scan of `commondir/config`). When local OID $\ne$ upstream OID, performs a bounded commit-header BFS (reading loose/pack commit parents up to `MAX_AB_COMMITS = 64` or `250 µs`) to compute `⇡ahead` / `⇣behind` (emitting `⇡64+` if capped).
3. **Bounded `.git/index` (`DIRC` v2/v3/v4) Stat-Cache Dirty Probe (`<800 µs` hard ceiling):**
   - Parses the binary `.git/index` header (`DIRC`, version $\in \{2, 3, 4\}$, 32-bit `entry_count`) over a read-only slice:
     - Any entry with merge stage bits `(flags >> 12) & 0x3 != 0` immediately sets `conflicted = true` (`=`).
     - Compares cached `(mtime_sec, mtime_nsec, size, mode)` against `fstatat` on worktree tracked files to detect `modified` (`*`) and `deleted` (`-`).
     - Compares index tree extension (`TREE` cache extension in `.git/index`) against `HEAD` tree OID when valid to detect `staged` (`+`) in $O(\text{changed dirs})$ without walking every blob!
   - **WSL2 DrvFS & Mega-Repo Circuit Breaker:** Before `fstatat` scanning:
     - If the worktree resides on a `9p`/`drvfs`/`cifs`/`nfs` mount (detected via `statfs` `f_type`, e.g., `V9FS_MAGIC = 0x01021997`), **or** `entry_count > 16_384`, **or** the monotonic probe clock exceeds `800 µs`, worktree `fstatat` scanning halts gracefully—rendering accurate branch + operation + conflict/tree-cache marks while omitting expensive worktree `stat()` calls so prompt latency **never** breaches `<2.0 ms`.

#### 2.1.3 Zero-Noise Context Enrichment & Priority Width Solver (`collet-index::prompt`)
`collet-index::prompt` formats either the **Wada Press / Collet Two-Line Layout** (default, matching Tarek's `starship.toml` & `retro-prompt`) or a **Compact One-Line Layout**:

```text
 TAREK  ~/workspace/collet/crates/collet-index main*+⇡1  rust-1.98  grove:alder-dev     2.4s · 14:32
▸ 
```

- **Context Badges (Zero Chrome When Absent):**
  - **Kiln-Stamp Status Badge:** Optional user/status stamp (`[ TAREK ]` on `focus`/copper when `exit == 0`, `[ 101 ]` on `danger`/cinnabar when `exit != 0`; defaults to clean exit indicator `✗ 101` when `stamp_label` is unset).
  - **3-Tone Repo-Aware Directory:** Splits `PWD` into `(before_repo_root, repo_root_name, inside_repo_subpath)` colored with `(muted, bold ink, secondary/stone)` plus `[ro]` (`danger`) when `!writable`.
  - **Git Segment:** Branch (`warn`/ochre) + status marks (`=` in `danger`; `*+?-»⇡N⇣N` in `focus`/copper2).
  - **`gripsack` Chip:** Reads `GRIPSACK_SHELL` (fallback `GRIPSACK_ENV`); renders `[ <env> ]` (`ok`/sage on `raised` surface). Completely omitted when unset.
  - **Alder `grove` / Container / SSH Chips:** Renders `grove:<CONTAINER_ID>` (`info`/steel) when inside an Alder/Distrobox Podman grove (`CONTAINER_ID` non-empty), `ctr:<runtime>` only inside non-grove containers, `ssh:<host>` only when `SSH_CONNECTION` is set, and `⚙ <jobs>` only when `jobs > 0`.
  - **Right-Aligned Metadata:** Renders `<duration>` (when $\ge 2\,000\text{ ms}$, formatted `2.4s` or `1m12s`) and optional `HH:MM` wall clock, separated from left segments by computed horizontal padding spaces (or `RPS1` when `libstride.so` manages right-prompt redraw).
  - **Line-2 Mode Caret:** `▸ ` (`U+25B8`, bold `focus`/copper on exit 0, bold `danger`/cinnabar on exit $\ne 0$) in Emacs / Vi-Insert mode; flips immediately to `◂ ` (`U+25C2`, bold `ok`/sage) in Vi-Normal mode!
- **Deterministic Priority Shrinking & Readline `\x01...\x02` Framing:**
  - Given `budget: PromptBudgetCols` (`16..=2048`), if left + right segments + 2-column gap exceed `budget`, `fit_prompt` drops or abbreviates in strict order:
    1. Drop optional `HH:MM` wall clock;
    2. Abbreviate `before_repo_root` segments (`~/workspace/` $\to$ `~/w/`, keeping `.dot` segments at 2 graphemes `/.c/`);
    3. Abbreviate intermediate `inside_repo_subpath` segments (`/crates/collet-index` $\to$ `/c/collet-index`, preserving leaf dir);
    4. Drop `duration` and secondary chips (`ssh`, `grove`, `gripsack`);
    5. Middle-truncate branch name (`collet-tui::cut::fit_middle` $\le 16$ cols) and leaf directory (`fit_front`) so line 1 **provably never wraps** (`visible_cols <= budget`).
  - All SGR escapes are emitted exclusively via `collet-term::PromptBuilder`, wrapping every escape in `\x01...\x02` (`RL_PROMPT_START_IGNORE` / `RL_PROMPT_END_IGNORE`) so Bash Readline's cursor column calculation matches terminal reality to the exact cell.

---

### 2.2 Pillar B — Local-First SQLite WAL History, Secret Redaction, Fuzzy Drawer (`Ctrl-R`) & Frecency `z` Jump

#### 2.2.1 Synchronous SQLite WAL Store & Normalized Two-Table Schema (`<1 ms` Commit)
History and directory frecency share a single local SQLite database at `$XDG_DATA_HOME/collet/stride-v1.sqlite` (overridable via `STRIDE_DB`, created with `0600` mode and verified via `fstat` to reject symlinks/FIFOs):

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 50;
PRAGMA user_version = 1;

CREATE TABLE IF NOT EXISTS history_commands (
    cmd_id             INTEGER PRIMARY KEY,
    cmd_blake3_128     BLOB    NOT NULL UNIQUE, -- 16-byte keyed/unkeyed hash for O(1) dedup
    cmd_text           TEXT    NOT NULL,        -- Sanitized & secret-redacted UTF-8 command
    has_redaction      INTEGER NOT NULL CHECK (has_redaction IN (0, 1)),
    exec_count         INTEGER NOT NULL CHECK (exec_count >= 1),
    ok_count           INTEGER NOT NULL CHECK (ok_count >= 0),
    frecency_q16       INTEGER NOT NULL CHECK (frecency_q16 >= 0),
    first_seen_unix_ms INTEGER NOT NULL,
    last_seen_unix_ms  INTEGER NOT NULL,
    last_duration_ms   INTEGER NOT NULL,
    last_exit_code     INTEGER NOT NULL,
    last_cwd           TEXT    NOT NULL,
    last_repo_root     TEXT    NOT NULL,
    last_grove_id      TEXT    NOT NULL
) STRICT;

CREATE INDEX IF NOT EXISTS idx_commands_last_seen ON history_commands(last_seen_unix_ms DESC);
CREATE INDEX IF NOT EXISTS idx_commands_last_cwd  ON history_commands(last_cwd, frecency_q16 DESC);

CREATE TABLE IF NOT EXISTS history_events (
    event_id           INTEGER PRIMARY KEY,
    cmd_id             INTEGER NOT NULL REFERENCES history_commands(cmd_id) ON DELETE CASCADE,
    started_unix_ms    INTEGER NOT NULL,
    duration_ms        INTEGER NOT NULL,
    exit_code          INTEGER NOT NULL,
    cwd                TEXT    NOT NULL,
    session_id         INTEGER NOT NULL,
    grove_id           TEXT    NOT NULL
) STRICT;

CREATE INDEX IF NOT EXISTS idx_events_started ON history_events(started_unix_ms DESC);

CREATE TABLE IF NOT EXISTS directory_frecency (
    dir_path           TEXT    PRIMARY KEY,
    frecency_q16       INTEGER NOT NULL CHECK (frecency_q16 >= 0),
    visit_count        INTEGER NOT NULL CHECK (visit_count >= 1),
    last_seen_unix_ms  INTEGER NOT NULL
) STRICT;
```

- **Why Deduplicated `history_commands` + Append-Only `history_events`?**
  A developer with `100,000` total command executions typically has only **`8,000–15,000` unique commands**. Searching, scoring, and snapshotting `12,000` deduplicated `history_commands` rows makes `Ctrl-R` fuzzy search $8\times$ faster, prevents duplicate rows from flooding the drawer, and still retains full timestamped audit fidelity in `history_events` (bounded by configurable `max_events = 200_000` ring pruning).
- **Atomic Read-Only Binary Snapshot (`stride-index.bin`):**
  On commit, `bins/stride` writes/updates a compact flat little-endian index file (`$XDG_RUNTIME_DIR/collet/stride-index.bin`, fallback `$XDG_CACHE_HOME/collet/stride-index.bin`, atomic `write` + `rename` in same dir, `0600` perms, `~850 KiB` for `12,000` unique commands) containing a sorted prefix offset table + command metadata. `libstride.so` reads this file directly (`effects = ["fs.read", ...]`) without linking SQLite into `/bin/bash`!

#### 2.2.2 Deterministic Pre-Persistence Secret-Redaction Pipeline (`collet-index::redact`)
Every candidate command passes through `collet_index::redact::decide_persist(raw_cmd, env_skip) -> PersistDecision` **in pure memory before touching SQLite WAL or `stride-index.bin`**:

1. **Immediate Drop Rules (`PersistDecision::Drop`):**
   - Empty or whitespace-only commands.
   - Leading space or tab (`ignorespace` convention: typing `␣export TOKEN=...` guarantees zero persistence).
   - `STRIDE_HIST_SKIP=1` set in the caller environment.
2. **Linear-Time $O(n)$ Lexical Secret Scrubber (`PersistDecision::Store { cmd_text, redaction_count }`):**
   - Implemented as a deterministic single-pass token & prefix automaton (zero backtracking regex engines, worst-case $O(n)$ bytes, `<8 µs` per command):
     - **Class 1 — Known Provider Token Prefixes:** GitHub (`ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_`, `github_pat_`), AWS (`AKIA[0-9A-Z]{16}`, `ASIA[0-9A-Z]{16}`), Google/GCP (`AIza[0-9A-Za-z\-_]{35}`, `ya29.[0-9A-Za-z\-_]+`), OpenAI/Anthropic (`sk-[A-Za-z0-9\-_]{20,}`, `sk-ant-[A-Za-z0-9\-_]+`), Slack (`xox[baprs]-[A-Za-z0-9\-]+`), Stripe (`sk_live_`, `rk_live_`), npm/PyPI (`npm_[A-Za-z0-9]{36}`, `pypi-[A-Za-z0-9\-_]{32,}`), JWT 3-part tokens (`eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}`).
     - **Class 2 — Sensitive Variable Assignments:** `[export|env] <NAME>=<VALUE>` where `<NAME>` matches suffix/substring `(SECRET|TOKEN|PASSWORD|PASSWD|API_KEY|APIKEY|PRIVATE_KEY|ACCESS_KEY|AUTH_KEY|CLIENT_SECRET|CREDENTIALS)` (case-insensitive) and `<VALUE>` is neither empty, `<REDACTED>`, nor a pure parameter expansion (`$VAR` / `${VAR}`). Replaces `<VALUE>` with `<REDACTED>` while keeping `<NAME>=<REDACTED>` intact.
     - **Class 3 — Auth Headers, CLI Flags & URL Credentials:** `Authorization: (Bearer|Basic|Token) <val>`, `--(token|api-key|password|secret|passwd|bearer)[= ]<val>`, `curl -u <user>:<secret>`, URLs `scheme://<user>:<secret>@host`, and PEM blocks `-----BEGIN [A-Z ]*PRIVATE KEY-----...`.
   - **Ghost-Text Safety Invariant:** Whenever `redaction_count > 0`, `has_redaction` is stored as `1`. Commands with `has_redaction == 1` remain searchable in `Ctrl-R` (so you remember the command structure) but are **provably excluded from Tier 1 ghost-text autosuggestions** so `→` never injects literal `<REDACTED>` into an executable command line.

#### 2.2.3 Smith-Waterman / Nucleo-Style Affine-Gap Fuzzy Scoring (`collet-index::fuzzy`)
Standing on the shoulders of Helix's `nucleo` and `fzf` v2 (Smith-Waterman-Gotoh local alignment), `collet-index::fuzzy` scores query $Q$ of length $m$ against candidate $C$ of length $n$ using **100% deterministic integer arithmetic (`i32` / `u32`, zero floats)**:

1. **$O(n)$ Case-Smart Subsequence Prefilter:**
   - If $Q$ is all-lowercase ASCII, runs a tight byte scan checking whether $Q$'s bytes appear in order in ASCII-lowercased $C$. If $Q$ contains any uppercase glyph, exact case is required for uppercase query characters (**smart-case**). Rejects $>95\%$ of non-matching commands in `<40 ns` with zero heap allocation, simultaneously recording tight `[first_match..=last_match]` window bounds!
2. **Bounded Window Gotoh Affine-Gap DP ($O(m \cdot w)$ where $w = \text{last\_match} - \text{first\_match} + 1$):**
   - For short queries ($m \le 64$) and bounded candidate windows ($w \le 512$, falling back to greedy forward-backward optimal window for huge scripts), maintains two reusable stack/scratch rows `M[j]` (match ending at $j$) and `G[j]` (gap ending at $j$):
     $$M[i][j] = s(i, j) + \max\!\begin{cases} M[i-1][j-1] + B_{\text{consec}}(i, j) \\ G[i-1][j-1] \end{cases}, \qquad G[i][j] = \max\!\begin{cases} M[i][j-1] - P_{\text{open}} \\ G[i][j-1] - P_{\text{ext}} \end{cases}$$
   - **Integer Scoring Constants:**
     - Base match $S_{\text{match}} = +16$
     - Gap open penalty $P_{\text{open}} = 3$, gap extend penalty $P_{\text{ext}} = 1$
     - Word/delimiter boundary bonus: $+12$ at index $0$; $+10$ after `/` or whitespace (CLI subcommand & path boundary); $+8$ after `-`, `_`, `.`, `:`, `=` (flag & identifier boundary); $+6$ on `camelCase` (`a` $\to$ `A`) or `alpha` $\to$ `digit` transition
     - Exact-case match bonus: $+2$
     - Consecutive-match carry bonus $B_{\text{consec}}$: carries forward the start-of-run boundary bonus (minimum $+4$) so contiguous prefix runs (`cargo t` matching `cargo test`) **always strictly dominate** fragmented acronym jumps (`c...a...r...g...o... t...`).
   - **Multi-Token Query Algebra:** Whitespace-separated query atoms (`"cargo tauten !--release ^cargo"`) evaluate conjunctively (`AND`), supporting `!negated` substring exclusion, `^prefix` anchoring, and `suffix$` anchoring, returning both total `fuzzy_pts: u32` and matched byte-index bitmask/spans for highlight rendering in the drawer.

#### 2.2.4 Pure-Integer Q16.16 Half-Life Frecency & Locality Composite Ranker (`collet-index::frecency`)
Standard frecency engines (`zoxide`, `atuin`, Mozilla Places) compute $F \cdot e^{-\lambda \Delta t}$ in IEEE-754 `f64`, introducing non-deterministic rounding across platforms and violating Collet's integer-only wire & proof discipline. `collet-index::frecency` replaces `f64::exp` with **exact Q16.16 fixed-point bit-shift + 16-point dyadic LUT arithmetic** ($1.0 \equiv 65\,536$):

- Fix half-life $H = 7\text{ days} = 604\,800\,000\text{ ms}$.
- For elapsed clamp $\Delta t = \max(0, t_{\text{now}} - t_{\text{last}}) \in \mathbb{N}$:
  - Full half-lives elapsed: $q = \lfloor \Delta t / H \rfloor$, clamped to $s = \min(q, 31) \in [0, 31]$ (`DecayShiftBits`).
  - Fractional remainder slot: $k = \lfloor 16 \cdot (\Delta t \bmod H) / H \rfloor \in [0, 15]$.
  - Lookup precomputed monotone decreasing integer table $\text{LUT}_{16}[k] = \lfloor 65\,536 \cdot 2^{-k/16} + 0.5 \rfloor \in [32\,768, 65\,536]$ (`DecayLutFactorQ16`):
    `[65536, 62757, 60097, 57549, 55109, 52773, 50535, 48393, 46341, 44376, 42495, 40693, 38968, 37316, 35734, 34219]`.
  - Define integer decay factor:
    $$\text{decay\_q16}(\Delta t) = \text{LUT}_{16}[k] \gg s$$
  - **Execution Update Step:**
    $$F_{\text{decayed}} = \frac{(F_{\text{old}} : \text{u128}) \cdot (\text{decay\_q16}(\Delta t) : \text{u128})}{65\,536}, \qquad F_{\text{new}} = \min\!\big(F_{\text{decayed}} + 65\,536,\; F_{\max}\big)$$
    where $F_{\max} = 65\,536 \times 10\,000$ prevents unbounded saturation.
- **Composite Ranking Score (`rank_score: u64`):**
  $$\text{rank\_score}(c) = 64 \cdot \text{fuzzy\_pts}(Q, c) + 8 \cdot \text{ilog2\_q8}(F_{\text{decayed}}(c)) + W_{\text{loc}}(c) + W_{\text{grove}}(c) + W_{\text{ok}}(c)$$
  where:
  - $W_{\text{loc}} = +320$ if `c.last_cwd == pwd`, $+160$ if `c.last_repo_root == repo_root` (non-empty), $+80$ if `c.last_cwd` shares a parent/child prefix with `pwd`, else $0$;
  - $W_{\text{grove}} = +64$ if `c.last_grove_id == current_grove_id` (non-empty);
  - $W_{\text{ok}} = +48$ if `c.last_exit_code == 0`;
  - **Deterministic Total Tie-Breaker:** `(rank_score DESC, last_seen_unix_ms DESC, cmd_len ASC, cmd_text_bytes ASC)`.

#### 2.2.5 Non-Alt-Screen `Ctrl-R` Inline Drawer (`SurfaceMode::InlineDrawer`)
Invoking `Ctrl-R` (or `/` in Vi Normal mode) renders a 10-row `SurfaceMode::InlineDrawer` directly below the prompt on `/dev/tty`—never issuing `\x1b[?1049h` alternate-screen entry so compiler errors, git SHAs, and log lines remain readable directly above the prompt:
- **Live Scope & Status Filters:**
  - `Ctrl-S` cycles scope: `CWD + Global` (default: all entries, CWD boosted) $\to$ `CWD Only` $\to$ `Repo Only` $\to$ `Session Only`.
  - `Ctrl-O` toggles `Exit 0 Only` (hiding failed typos instantly).
- **Predictable Accept Semantics (Eliminating `atuin` $\times$ `flyline` Macro Surprise):**
  - `Tab` or `Right`: loads the selected command into the 2D line editor buffer for inspection/modification without executing.
  - `Enter`: governed by `history.enter_action = "edit" | "execute"` (default `"edit"` when multiline or redacted, configurable to `"edit"` globally matching Tarek's `atuin/config.toml` `enter_accept = false`, while `Alt-Enter` always executes immediately).
  - `Esc` / `Ctrl-G` / `Ctrl-C`: closes the drawer, clears its 10 rows cleanly via `\r\x1b[J`, and restores the user's in-progress buffer untouched.

#### 2.2.6 Optional Frecency Directory Jump (`stride jump` / `z` & `zi`, ~150 SLOC, Zero Extra Hook)
Because `stride hook` already runs on every prompt and commits a WAL transaction when `PWD != OLDPWD`, updating `directory_frecency` adds **zero process forks and `<40 µs`** inside the existing WAL commit:
- `stride init bash --with-z` (or `--cmd cd`) defines a 6-line shell function `z()` / `zi()`:
  - `z collet idx` runs `stride jump query -- collet idx`: filters `directory_frecency` by ordered case-smart path-token matching (giving $+24$ basename bonus when the final query token matches the directory's final path component!), ranks by `frecency_q16`, verifies `stat(dir_path).is_dir()` (pruning stale deleted directories lazily), and prints the winning path for `builtin cd -- "$target"`.
  - `zi [query]` opens the exact same `SurfaceMode::InlineDrawer` over `directory_frecency` on `/dev/tty`!

---

### 2.3 Pillar C — Principled 3-Tier Completions & Live Highlighting (Zero Man-Page Scraping)

`stride` enforces a strict latency & effect hierarchy across three completion tiers so regular typing **never** touches the filesystem or spawns a process:

| Tier | Trigger | Latency SLA | Forks / `stat()` | Backing Source |
| :--- | :--- | :---: | :---: | :--- |
| **Tier 1** | **Every keystroke** | **`< 20 µs`** p99 | **`0` forks · `0` `stat()`** | In-memory sorted prefix snapshot (`stride-index.bin`) + cached `$PATH` executable hash set + pure `bash_lex` syntax highlighter |
| **Tier 2** | **Explicit `Tab`** | **`< 3.0 ms`** (`25 ms` DrvFS cap) | **`0` forks** · bounded `getdents64`/`stat` | Native Rust completers: paths, `$PATH`/builtins, `$VAR`, direct `.git` refs/status, and compact declarative `.stride-spec` tables |
| **Tier 3** | **Explicit `Tab` (fallback)** | Bash script dependent | In-process `COMPREPLY` call | Existing Bash programmable completion (`complete -F` / `bash-completion`) *only* when Tier 2 has no spec for `<cmd>` |

#### 2.3.1 Tier 1 — `<20 µs` Ghost-Text & Live Syntax Highlighting (`collet-index::{prefix, bash_lex}`)
1. **Zero-Allocation Prefix Suggestion (`prefix::suggest`):**
   - When the cursor sits at the end of the buffer (`cursor == buf.len()`) and `buf` is non-empty:
   - Binary-searches the sorted prefix offset array in the loaded `stride-index.bin` slice to locate the contiguous range `[lo..hi)` of commands starting with `buf` ($O(\log N + |buf|)$).
   - Scans up to the top 32 frecency-pre-ordered entries in `[lo..hi)` (skipping any entry with `has_redaction == 1`), computing CWD/repo locality boost (`+320` exact `PWD`, `+160` same `repo_root`) and returning `&cmd_text[buf.len()..]` rendered in `faint` italic (`#5D6C78` / `#625D57`).
   - **`$PATH` fallback ([ADR-0004](../decisions/0004-path-command-ghost-fallback.md)):** when history has no match and `buf` ends in a lone plain word in command position, `prefix::suggest_command` proposes the shortest cached `$PATH` executable or Bash builtin extending it (binary search, `0` `stat()`), so a never-run command such as `gauge` is proposed from `gau`. History always outranks it, and a word that already names a command gets no tail.
   - Acceptance keys: `Right` / `End` / `Ctrl-E` accepts full ghost text; `Alt-Right` / `Alt-F` accepts the next shell word/path segment (`accept_word`).
2. **Live Semantic Token Highlighting & Mount-Safe `$PATH` Cache:**
   - `bash_lex::tokenize_for_highlight(buf, &known_commands)` classifies every byte span in a single pass (`<6 µs`):
     - Command position (first word of simple command, after `|`, `&&`, `||`, `;`, `(`, `$(`, or `sudo`/`env`/`command`/`time`/`nice` precommand modifiers): checked in $O(1)$ against `KnownCommands` (`Bash builtins` $\cup$ `active functions/aliases` $\cup$ `$PATH executables`) $\to$ `info`/steel (`recognised-command`) vs bold `danger`/cinnabar (`unrecognised-command`) vs `focus`/copper (`bash-reserved` keywords `if`, `then`, `for`, `in`, `do`, `done`, `case`, `esac`).
     - Arguments & syntax: `--flags` (`secondary`), `'single'` / `"double"` strings (`ok`/sage), `$VAR` / `${VAR}` (`warn`/ochre), `# comments` (italic `muted`), matching bracket pair under cursor (bold `focus`).
   - **WSL2 DrvFS `$PATH` Cache Guard ([ADR-0008](../decisions/0008-path-cache-refresh-by-directory.md)):** `libstride.so` keeps `KnownCommands` per `$PATH` directory and never reads a directory while typing. At a prompt boundary a native directory costs one `stat()` and is read again only when its mtime changed (or a file in it became executable). Directories on `9p`/DrvFS (`/mnt/c/...`), CIFS or NFS mounts are recognised from `/proc/self/mountinfo` without being touched and are read at most once per session, one directory at a time while Readline waits for a key (capped at `4,096` entries, admitting only `.exe` and extension-less names per [ADR-0004](../decisions/0004-path-command-ghost-fallback.md)), so Windows `$PATH` entries never stall Linux shell prompts. A changed `PATH` string (e.g., `direnv` / `gripsack` activation) re-lists the directories and reads only those not seen before.
   - **Aliases and functions ([ADR-0011](../decisions/0011-aliases-and-functions-as-known-commands.md)):** Bash resolves a command word as an alias, then a function, before it looks at builtins and `$PATH`. `libstride.so` reads both name sets from Bash's in-memory `aliases` and `shell_functions` hash tables at the prompt boundary (no fork, no I/O; names are copied only when a fingerprint of the tables changed) and merges them into `KnownCommands`, so they are coloured as known, get ghost text and appear in the `Tab` list with `alias` / `function` in the place column.

#### 2.3.2 Tier 2 — Native Rust `Tab` Completers & Compact Declarative Command Specs (`0` Subshells)
When the user presses `Tab` (note: `Tab` **never** accepts ghost-text when a completion context applies; `→` / `End` accepts ghost-text, keeping `Tab` unambiguous for completion!):
1. **Path & Tilde Completer:** Uses `rustix::fs::Dir` (`getdents64`) with case-smart prefix + Smith-Waterman fuzzy fallback, appending `/` to directories, escaping shell metacharacters cleanly (or respecting active quotes), and enforcing a **25 ms monotonic deadline** on WSL2 `/mnt/*` paths.
2. **Command & Variable Completer:** Completes position-0 executables/builtins/functions and `$VAR` / `${VAR}` parameter names in `<200 µs`.
   - **Prefix first ([ADR-0009](../decisions/0009-completion-list-prefix-first.md)):** for every completer, candidates that start with the typed word are the result when there are any; fuzzy (subsequence) matches are offered only when nothing starts with it. A single remaining candidate is inserted directly, without opening the drawer. Command candidates show the `$PATH` directory they are run from and whether history has them (`ran 3 times, 2 weeks ago` / `not run yet`), both from memory.
3. **Direct `.git` Plumbing Completer:** For `git` (`checkout`, `switch`, `merge`, `rebase`, `diff`, `add`, `restore`, `log`, `worktree`) and `seam` / `wt`, reads `.git/refs/{heads,tags,remotes}`, `packed-refs`, and `.git/index` modified/untracked files directly in Rust—completing 500 branches or modified paths in `<1.5 ms` without forking `git`!
4. **Declarative Command Specs (`.stride-spec` — Zero Man-Page Scraping):**
   - `collet-index::complete` defines a tiny, typed static schema (`CommandSpec { name, subcommands, flags, positional_kind }`, compiled into binary tables at build time + optional user TOML overrides in `$XDG_CONFIG_HOME/collet/specs/*.toml`).
   - Ships curated, hand-verified specs (~400 lines total) for Collet (`gauge`, `seam`, `stride`) and the Borrowed Giants (`cargo`, `git`, `grip`, `rg`, `fd`, `sd`, `jq`, `eza`, `bat`, `xh`, `tmux`, `wt`).
   - Renders candidates in a compact multi-column `SurfaceMode::InlineDrawer` (`height <= 6`) showing candidate + 1-line description, cycled via `Tab` / `Shift-Tab` or arrow keys.

#### 2.3.3 Tier 3 — Lazy `COMPREPLY` Programmable Completion Fallback
If and only if the user presses `Tab` on an external command (e.g., `kubectl`, `gcloud`, `systemctl`) that has no Tier 2 `.stride-spec` and no unambiguous path prefix:
- `libstride.so` delegates lazily in-process to Bash's registered `complete -F` function via Bash's `progcomp` / `rl_complete_internal` hook, captures the resulting `COMPREPLY` array, sanitizes all strings via `collet-term::sanitize`, and presents them in the exact same inline completion drawer.

---

### 2.4 Pillar D — First-Class Modal Vi Editing + True 2D Multiline Command Editing

#### 2.4.1 Contiguous 2D Multiline Buffer (Eliminating Bash `PS2 > ` Lock-In)
`collet-index::editor::LineEditor` stores an entire command—whether 1 line or 30 lines—as a single UTF-8 `String` accompanied by a derived `LineOffsets` table (start byte offset of every `\n`-delimited row) and a 2D cursor:

```rust
pub struct Cursor2D {
    pub byte_pos: usize,         // Always on a valid UTF-8 & extended-grapheme boundary
    pub row: u16,                // Derived 0-indexed line number (row < line_count)
    pub visual_col: u16,         // Current display column from start of row
    pub preferred_col: u16,      // Sticky target column preserved across vertical j/k/Up/Down moves
}
```

- **Seamless Vertical Navigation & History Handoff:**
  - Pressing `Up` (or Vi `k`) when `row > 0` moves the cursor up to `row - 1` at `min(preferred_col, row_width(row - 1))`—letting you freely edit line 1 of a `for` loop or multiline `curl` pipeline from line 5!
  - Pressing `Up` when `row == 0` (or `Down` when `row + 1 == line_count`) cycles prefix-filtered command history (and recalling a multiline history entry loads all of its lines back into the 2D buffer at once!).
- **Explicit Newline & Structural Auto-Indent:**
  - `Shift-Enter` (Kitty CSI-u `\x1b[13;2u`), `Alt-Enter` (`\x1b\r`), `Ctrl-J`, and Vi Normal `o` / `O` always insert a newline at the cursor without submitting.
  - `compute_auto_indent(prefix_up_to_newline)` preserves current leading spaces and adds `+2` spaces after open block headers (`then`, `do`, `else`, `elif`, `{`, `(`, `|`, `&&`, `||`, and `\` continuations).
  - Continuation rows render a non-copied visual gutter rail (`  ┆ ` in `faint` `#5D6C78`, matching the 2-column width of `▸ `) so multi-line blocks align vertically to the column.

#### 2.4.2 Pure Incremental Bash Completeness Automaton (`collet-index::bash_lex::check_completeness`)
To decide what plain **`Enter`** does in Insert/Emacs mode without running Bash's C `yyparse` destructively, `collet-index::bash_lex` implements a total single-pass pushdown lexer (`effects = []`, $O(n)$ time, bounded stack `NestingDepth <= 64`):

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Completeness {
    Complete,
    Incomplete(IncompleteReason),
    UnrecoverableClose, // e.g., stray top-level `fi` or `)`: submit to Bash to report syntax error
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncompleteReason {
    BackslashContinuation, // Unquoted trailing `\` before EOF
    UnclosedSingleQuote,   // `'...` (note: `\` is literal inside single quotes!)
    UnclosedDoubleQuote,   // `"...` (respecting `\"`, `\\`, `\$`, `` \` ``)
    UnclosedAnsiCQuote,    // `$'...` (respecting `\'`, `\\`)
    TrailingOperator,      // Command ends after `|`, `|&`, `&&`, `||` (ignoring trailing `# comment` & whitespace)
    UnclosedSubstitution,  // `$(...`, `$((...`, `` `... ``
    UnclosedGroup,         // `(...` subshell or `{ ...` command group
    UnclosedCompoundBlock, // `if`..`fi`, `for/while/until/select`..`done`, `case`..`esac`
    UnclosedHeredoc,       // `<<EOF` / `<<-EOF` / `<<'EOF'` awaiting delimiter line
}
```

- **Context-Sensitive Keyword Rule:** Reserved words (`if`, `fi`, `for`, `do`, `done`, `case`, `esac`, `{`, `}`) push/pop the block stack **only in command-opener position** (at start of input or immediately following `;`, `\n`, `&`, `|`, `|&`, `&&`, `||`, `(`, `$(`, `{`, `then`, `do`, `else`, `elif`, `!`), so `echo if for done` or `rg fi src/` is recognized as `Complete`!
- **`Enter` Dispatch Law:**
  - `Completeness::Incomplete(_)` $\implies$ insert `\n` + structural auto-indent into the 2D buffer (zero `PS2` lock-in!).
  - `Completeness::Complete` or `Completeness::UnrecoverableClose` $\implies$ submit the entire 2D buffer to `/bin/bash` for execution.

#### 2.4.3 Modal Vi Reducer + Emacs Insert Ergonomics (`collet-index::editor`)
`LineEditor` supports `KeymapMode::{Emacs, Vi}` (auto-detected from `set -o vi` / Readline `editing-mode`, switchable via `stride.toml`):

1. **Modal State & Visual Feedback:**
   - `ViSubmode::{Insert, Normal, OperatorPending(Op, Count), VisualChar { anchor }, VisualLine { anchor_row }, ReplaceChar}`.
   - Entering `Normal` mode (`Esc` or `Ctrl-[`) clamps the cursor onto the last grapheme of the current line (if non-empty), flips the prompt glyph `▸` $\to$ `◂` (`ok`/sage), and emits `DECSCUSR` steady block `\x1b[2 q` (when `cursor_style = "adaptive"`). Returning to `Insert` mode (`i`, `a`, `I`, `A`, `o`, `O`, `c...`, `s`, `S`, `C`) restores `▸` and steady bar `\x1b[6 q` (when `cursor_style = "terminal"`, cursor shape sequences are suppressed so Windows Terminal's native cursor governs, matching Tarek's `flyline set-cursor --backend terminal`).
2. **Complete Vi Motion, Operator & Text-Object Matrix:**
   - **Counts:** `[1-9][0-9]*` (saturating at `4096`), composing multiplicatively across `[count1]op[count2]motion`.
   - **Motions:** `h`/`l` (grapheme left/right), `j`/`k` (2D row down/up or history at boundary), `w`/`W`/`b`/`B`/`e`/`E` (Vim keyword vs whitespace WORD boundaries), `0` (row col 0), `^` (first non-whitespace), `$` (end of row), `gg` (row 0), `G` (last row), `f{c}`/`F{c}`/`t{c}`/`T{c}` + `;`/`,` intra-line char search, `%` (matching `()`, `[]`, `{}`).
   - **Operators & Single-Key Edits:** `d` (delete to register), `c` (change), `y` (yank to register + optional OSC 52 clipboard), `dd`/`cc`/`yy` (linewise on current 2D row!), `D`/`C`/`S`/`s`/`x`/`X`/`r{c}`/`~`, `p`/`P` (paste charwise or linewise), `.` (dot-repeat last mutation).
   - **Text Objects (`d`, `c`, `y`, `v`):** `iw`/`aw`, `iW`/`aW`, `i"`/`a"`, `i'`/`a'`, `` i` ``/`` a` ``, `i)`/`a)` (`ib`/`ab`), `i]`/`a]`, `i}`/`a}` (`iB`/`aB`).
   - **Bounded Undo/Redo Tree-Stack (`UndoCapacity <= 128`):** `u` pops undo snapshot (coalesced per Normal-mode operator or Insert-mode word boundary); `Ctrl-R` in Vi Normal mode steps redo forward; `/` in Vi Normal mode (and `Ctrl-R` in Vi Insert & Emacs modes) opens the Inline Fuzzy History Drawer!
3. **Emacs Chords Active in Insert Mode:**
   - `Ctrl-A` (row start), `Ctrl-E` (row end / accept ghost), `Ctrl-W` (kill prev word/path component), `Ctrl-U` (kill to row start), `Ctrl-K` (kill to row end), `Ctrl-Y` (yank), `Alt-B`/`Alt-F` (word back / word forward or accept ghost word), `Alt-.` (yank last argument of previous history commands), `Ctrl-L` (clear screen & redraw 2D prompt).

---

### 2.5 Pillar E — Clean-Room Bash 5.x Loadable Builtin (`bins/libstride` $\to$ `libstride.so`)

#### 2.5.1 Strict Two-Stage Separation (Stage A Universal Static `musl` vs Stage B `libstride.so`)

| Capability | Stage A: `bins/stride` Only (Static `musl`) | Stage B: `bins/stride` + `libstride.so` (Bash 5.1+) |
| :--- | :--- | :--- |
| **Supported Hosts** | **Every** Linux `x86_64` host (Alpine musl, Debian/Ubuntu/Fedora/Arch, SSH boxes, Bash 4.4+) | Any glibc $\ge 2.28$ Linux `x86_64` / WSL2 / Alder host & grove running Bash `5.1` / `5.2` / `5.3` |
| **`<2 ms` Zero-Fork Prompt (`stride hook`)** | Yes (`1` fast static binary call per `Enter`) | Yes |
| **SQLite WAL History + Secret Redaction + `--json`** | Yes | Yes |
| **`Ctrl-R` Inline Fuzzy History & `z`/`zi` Jump** | Yes (`bind -x` $\to$ `stride search --inline` on `/dev/tty`) | Yes (**`0` forks in-process** over `stride-index.bin`, or `/dev/tty` fallback) |
| **`<20 µs` Ghost-Text & Live Syntax Highlighting** | N/A (stock Readline) | **Yes (`0` forks, `0` `stat()` per keystroke)** |
| **True 2D Multiline Editing & Modal Vi Text Objects** | Stock Readline `set -o vi` / `PS2` | **Yes (full 2D buffer, `Completeness` Enter, Vi text objects)** |
| **Principled 3-Tier `Tab` Completions** | Tier 2 via `complete -C "stride complete"` + Tier 3 `COMPREPLY` | **Yes (inline multi-column drawer + lazy Tier 3 bridge)** |

`stride init bash` probes `enable -f "${STRIDE_LIB:-$HOME/.local/lib/bash/libstride.so}" stride 2>/dev/null` (checking `/usr/lib64/bash/libstride.so` and `/run/host/usr/lib64/bash/libstride.so` on Alder Linux). If `enable -f` returns non-zero for any reason (missing `.so`, Alpine musl container, Bash `< 5.1`), `stride init bash` **silently activates Stage A** with zero error output.

#### 2.5.2 Clean-Room MIT C-ABI Boundary & Symbol Isolation (`bins/libstride`)
`bins/libstride` (`[lib] name = "stride" crate-type = ["cdylib"]`, package `stride-builtin`) vendors **zero GPL Bash/Readline C headers**. Instead, `bins/libstride/src/ffi.rs` (~160 SLOC, the **only** `unsafe` module in the entire Collet monorepo) declares minimal clean-room ABI descriptors matching Bash 5.x's documented loadable-builtin interface:

```rust
use core::ffi::{c_char, c_int};

pub const BUILTIN_ENABLED: c_int = 0x01;
pub const EXECUTION_SUCCESS: c_int = 0;
pub const EXECUTION_FAILURE: c_int = 1;

#[repr(C)]
pub struct WordDesc {
    pub word: *mut c_char,
    pub flags: c_int,
}

#[repr(C)]
pub struct WordList {
    pub next: *mut WordList,
    pub word: *mut WordDesc,
}

pub type BuiltinFn = unsafe extern "C" fn(list: *mut WordList) -> c_int;

#[repr(C)]
pub struct BashBuiltin {
    pub name: *const c_char,
    pub function: Option<BuiltinFn>,
    pub flags: c_int,
    pub long_doc: *const *const c_char,
    pub short_doc: *const c_char,
    pub handle: *const c_char,
}

// Exported symbol #1: invoked by `stride attach|detach|status` inside Bash
#[unsafe(no_mangle)]
pub unsafe extern "C" fn stride_builtin(list: *mut WordList) -> c_int { /* no-unwind boundary */ }

// Exported symbol #2: inspected by Bash's `enable -f libstride.so stride`
#[unsafe(no_mangle)]
pub static mut stride_struct: BashBuiltin = /* ... */;
```

- **Dynamic Symbol Resolution & Version Handshake (`dlsym(RTLD_DEFAULT, ...)`):**
  On `stride attach`, `libstride.so` verifies `find_variable("BASH_VERSINFO")` major $\ge 5$ and minor $\ge 1$, then resolves a fixed 12-symbol table (`rl_line_buffer`, `rl_point`, `rl_end`, `rl_extend_line_buffer`, `rl_instream`, `rl_outstream`, `rl_getc_function`, `rl_redisplay_function`, `rl_startup_hook`, `rl_done`, `rl_complete_internal`, `find_variable`) into a validated `ResolvedBashApi` struct of `NonNull` pointers. If any symbol is null, `stride attach` logs nothing and returns `EXECUTION_FAILURE` so `stride init bash` drops cleanly to Stage A.
- **How `libstride.so` Bypasses `PS2` Without Replacing Bash Signal/Job Control:**
  - `libstride.so` installs custom `rl_getc_function` and `rl_redisplay_function` hooks while Readline runs its outer line-read loop.
  - Every keystroke read from `fileno(rl_instream)` passes through `collet_tui::KeyDecoder` (or `collet_index` key mapping) into the pure `LineEditor` reducer, updating the 2D buffer and painting `DECSET 2026`-synchronized ANSI deltas to `rl_outstream` via libc `fwrite`/`fflush` (`ffi` effect—zero Rust `fs.write` needed, preserving `tauten.v2.toml`'s exact `effects = ["fs.read", "clock", "env", "unsafe", "ffi"]` lock!).
  - When `Enter` is pressed and `bash_lex::check_completeness` returns `Incomplete(_)`, `libstride` inserts `\n` into its internal 2D buffer and redraws—never returning `\n` to Readline!
  - Only when `check_completeness` returns `Complete` (or `UnrecoverableClose`) does `libstride` copy the full multiline UTF-8 text into `rl_line_buffer` (`rl_extend_line_buffer`), set `rl_point = rl_end`, clear ghost-text/drawer lines, and return `'\r'` to Readline so Bash parses and executes the entire multiline command atomically!
- **Unwind, Panic & Linker Hardening:**
  - `tauten.v2.toml` enforces `deny_extern_c_unwind = true` and `deny_panics = true`; `[profile.release]` sets `panic = "abort"`.
  - Linked with `-Wl,--version-script=bins/libstride/libstride.map` exporting **strictly** `stride_struct` and `stride_builtin` (`local: *;`), preventing any Rust stdlib or allocator symbol from colliding with `/bin/bash` or NSS modules.

---

## 3. Latency, Memory & Packaging Budgets

All performance budgets are hard release gates measured on Linux `x86_64` and WSL2 (Ubuntu 24.04 under Windows 11 with mixed ext4 + `/mnt/c` DrvFS `$PATH` entries):

| Operation / Artifact | Hard Budget (p95 / p99) | Architectural Mechanism Enforcing Budget |
| :--- | :---: | :--- |
| **`stride prompt` cold start + `.git` probe** | **`< 2.0 ms`** p95 (`< 1.2 ms` median) | Static `musl` binary ($\le 3.2\text{ MiB}$), `0` subprocess forks, direct `.git/HEAD` + `800 µs` / DrvFS `statfs`-bounded `.git/index` probe |
| **`stride record` SQLite WAL commit + snapshot** | **`< 1.0 ms`** p95 | Synchronous `rusqlite` WAL (`synchronous = NORMAL`), single `#[tauten::must_finish] WalTx` updating command + dir frecency + `stride-index.bin` |
| **Combined `stride hook` (record + prompt)** | **`< 2.8 ms`** p95 | Single process invocation in `PROMPT_COMMAND` (`1` fork per `Enter`, vs `4–7` forks in `starship` + `atuin` + `zoxide`) |
| **Tier 1 keystroke (ghost-text + highlight + diff)** | **`< 20 µs`** p99 (`~10–14 µs` typ.) | In-process `libstride.so`: `0` forks, `0` `stat()` calls, binary search over `stride-index.bin` + $O(1)$ cached `$PATH` lookup + single-pass `bash_lex` |
| **`Ctrl-R` fuzzy query (50k events / 12k unique)** | **`< 4.0 ms`** initial / **`< 0.6 ms`** incremental | Deduplicated `history_commands` + `<40 ns` ASCII smart-case subsequence prefilter + integer Gotoh DP + Q16.16 LUT frecency |
| **Tier 2 native `Tab` completion** | **`< 3.0 ms`** ext4 / **`<= 25 ms`** DrvFS cap | `0` subshells; direct `getdents64`, `.git/refs`, and compiled `.stride-spec` tables; monotonic `poll` timeout on `9p` mounts |
| **`bins/stride` binary size & RSS** | **$\le 3.2\text{ MiB}$** stripped · **$\le 8.0\text{ MiB}$** peak RSS | Static `musl` (`+crt-static`, `lto = "thin"`, `strip = "symbols"`), bundled SQLite amalgamation, zero `tokio` / HTTP / regex crates |
| **`libstride.so` size & in-Bash RSS** | **$\le 512\text{ KiB}$** stripped · **$\le 1.5\text{ MiB}$** RSS | Zero SQLite linked into `.so`; depends only on `collet-term` + `collet-index` + `libc.so.6`/`libdl.so.2` (`GLIBC_2.28` floor) |

### Packaging & ABI Verification Matrix (`scripts/verify-packaging.sh`)

1. **`stride` Static `musl` Gate:** `! readelf -l target/x86_64-unknown-linux-musl/release/stride | grep -q INTERP` (zero dynamic interpreter).
2. **`libstride.so` Shared Library Gate:**
   - `readelf -d libstride.so | grep NEEDED` contains **only** `libc.so.6` and (on glibc $< 2.34$) `libdl.so.2` / `ld-linux-x86-64.so.2`.
   - `objdump -T libstride.so` verifies zero undefined `@GLIBC_2.29` or newer symbol versions (strict **glibc `2.28` floor**, compatible with Debian 11+, Ubuntu 20.04+, RHEL 8+, Arch, and Alder Fedora 45 host + Ubuntu/Arch `groves`).
   - `nm -D --defined-only libstride.so` outputs **strictly** `stride_builtin` and `stride_struct`.

---

## 4. Tauten 2.1 Boundaries, Crate Architecture & Schema-Locked `--json` Contracts

### 4.1 Exact Module Split & Tauten Structural Compliance (`<= 500` Prod SLOC / File)

`stride` adheres without modification to the `tauten.v2.toml` policy locked in [RFC-0001 §4.1](0001-monorepo-architecture.md#41-workspace-tautenv2toml-policy) (`max_file_prod_sloc = 500`, `max_cognitive_complexity = 20`, `max_nesting_depth = 4`, `max_struct_fields = 12`, `max_enum_variants = 16`, `deny_panics = true`, `deny_indexing = true`, `allow_expect = false`):

1. **`crates/collet-index` (Tier 2 — `effects = []`, `#![forbid(unsafe_code)]`, deps: `collet-term`, `collet-schema`, `collet-tui`):**
   - `src/lib.rs` — public exports & Sovel `#[tauten::refined]` domain types.
   - `src/schema.rs` (~220 SLOC) — `#[tauten::persisted]` SQLite WAL record types (`PersistedCommandRow`, `PersistedHistoryEvent`, `PersistedDirectoryRow`, `IndexSnapshotHeader`) and `collet-schema` `--json` / `--jsonl` payload structs (`stride.history.v1`, `stride.prompt.v1`, `stride.jump.v1`).
   - `src/prompt.rs` (~340 SLOC) — `PromptInputs`, Wada Press / Collet segment priority fitter, 3-tone repo path abbreviator, and `collet-term::PromptBuilder` `\x01...\x02` projection.
   - `src/redact.rs` (~320 SLOC) — $O(n)$ credential token/assignment/header scrubber & `PersistDecision`.
   - `src/frecency.rs` (~240 SLOC) — Q16.16 16-entry LUT half-life decay, integer `ilog2_q8`, CWD/repo/grove composite ranker, and `z` jump path scorer.
   - `src/fuzzy.rs` (~360 SLOC) — smart-case subsequence prefilter, integer Smith-Waterman-Gotoh affine-gap DP, and multi-token query evaluator.
   - `src/prefix.rs` (~210 SLOC) — zero-copy `stride-index.bin` decoder/encoder and `<5 µs` sorted prefix binary search.
   - `src/bash_lex.rs` (~440 SLOC) — single-pass Bash tokenizer, live semantic highlighter, structural auto-indent calculator, and bounded-stack `check_completeness` PDA (quotes, escapes, operators, `$(...)`, `{...}`, `if..fi`/`for..done`/`case..esac`, heredocs).
   - `src/editor.rs` (~480 SLOC) — pure 2D multiline `LineEditor` state & reducer (`Emacs` + modal `Vi` motions, operators, text objects, counts, bounded undo/redo stack).
   - `src/drawer.rs` (~310 SLOC) — pure reducer & `CellGrid` projection for `Ctrl-R` history and `zi` jump `SurfaceMode::InlineDrawer` views.
   - `src/complete.rs` (~330 SLOC) — pure Tier 2 completion ranker, shell-safe word escaper, and declarative `.stride-spec` tables.
2. **`bins/stride` (Tier 4 — `effects = ["fs.read", "fs.write", "clock", "env"]`, `#![forbid(unsafe_code)]`, `0` `"process"` forks):**
   - `src/main.rs` — `#[tauten::startup]` CLI dispatch & explicit capability minting (`TAU-S050`/`TAU-S051`).
   - `src/git_probe.rs` — upward `.git` / gitfile discovery, `HEAD`/refs/`packed-refs`, and `800 µs`-bounded `DIRC` v2–v4 stat-cache probe.
   - `src/wal.rs` — `rusqlite` (`bundled`) WAL connection (`0600` regular-file verification), `#[tauten::must_finish] struct WalTx<'a>`, atomic `stride-index.bin` publisher, and `~/.bash_history` / Atuin importer.
   - `src/cli_init.rs` — `stride init bash` generator (Stage B `enable -f` probe with automatic Stage A fallback + optional `z`/`zi` wrapper).
   - `src/tty_drawer.rs` — thin synchronous loop wiring `io/collet-tty` (`/dev/tty`) to `collet_index::drawer` for `stride search --inline` and `stride jump interactive`.
   - `src/tier2_fs.rs` — bounded `rustix::fs` directory, `$PATH`, env, and `.git` completion collectors.
3. **`bins/libstride` (`stride_builtin`, Tier 4 — `effects = ["fs.read", "clock", "env", "unsafe", "ffi"]`, `deny_extern_c_unwind = true`, `0` `"process"` forks):**
   - `src/ffi.rs` (~160 SLOC) — clean-room MIT `#[repr(C)]` `BashBuiltin`/`WordList` ABI, `stride_struct`, `stride_builtin`, and validated `dlsym(RTLD_DEFAULT, ...)` loader.
   - `src/session.rs` (~320 SLOC) — `#![forbid(unsafe_code)]` session state holding `LineEditor`, mmap/buffered `stride-index.bin` reader, DrvFS-guarded `$PATH` cache, and `DECSET 2026` + `DECSCUSR` ANSI renderer.

### 4.2 Sovel `#[tauten::refined]` Domain Types (`proofs/emit.sh` $\to$ `Refinements.lean`)

All five numeric domain boundaries in `collet-index` carry static Sovel `#[tauten::refined]` predicates audited in `proofs/Audit/Bounds.lean` (including `first_invalid_rejected` non-vacuity theorems):

```rust
#[tauten::refined(16 <= v && v <= 2048)]
pub struct PromptBudgetCols(u16);

#[tauten::refined(v <= 31)]
pub struct DecayShiftBits(u8);

#[tauten::refined(32768 <= v && v <= 65536)]
pub struct DecayLutFactorQ16(u32);

#[tauten::refined(v <= 64)]
pub struct NestingDepth(u8);

#[tauten::refined(1 <= v && v <= 128)]
pub struct UndoCapacity(u8);
```

### 4.3 Schema-Locked `--json` / `--jsonl` Wire Envelopes (`TAU-P001`)

Every `stride` subcommand emits human-first output on TTY and deterministic, **integer-only** (`0` `f32`/`f64`), `#[tauten::persisted]` JSON wrapped in `collet_schema::JsonEnvelope<T>` when `--json` or `--jsonl` is passed. Every struct below enforces $\le 10$ fields (`max_struct_fields = 12`):

#### 1. `stride.history.v1` (`stride history --json`, `stride history --jsonl`, `stride search --query "..." --json`)
```rust
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistoryQueryReport {
    pub query: String,
    pub scope: HistoryScopeWire,      // "global" | "cwd" | "repo" | "session"
    pub exit_zero_only: bool,
    pub total_matched: u32,
    pub elapsed_us: u64,
    pub items: Vec<HistoryItemWire>,  // In `--jsonl` mode, each line wraps one `HistoryItemWire`
}

#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistoryItemWire {
    pub cmd_id: u64,
    pub cmd_text: String,             // Pre-redacted; never contains raw matched secrets
    pub has_redaction: bool,
    pub rank_score: u64,
    pub frecency_q16: u64,
    pub exec_count: u32,
    pub last_exit_code: i32,
    pub last_duration_ms: u64,
    pub last_seen_unix_ms: u64,
    pub last_cwd: String,
}
```

#### 2. `stride.prompt.v1` (`stride prompt --json`)
```rust
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PromptTelemetryWire {
    pub cwd: String,
    pub cwd_writable: bool,
    pub last_exit_code: i32,
    pub last_duration_ms: u64,
    pub background_jobs: u16,
    pub visible_line1_cols: u16,
    pub probe_elapsed_us: u64,
    pub git: Option<GitPromptWire>,
    pub context: PromptContextWire,
}

#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitPromptWire {
    pub repo_root: String,
    pub head_label: String,           // Branch name or "@a1b2c3d"
    pub operation: Option<String>,    // "rebase" | "merge" | "cherry-pick" | "bisect"
    pub status_bits: u8,              // Bitmask: 1=modified, 2=staged, 4=untracked, 8=deleted, 16=conflicted
    pub ahead_count: u16,
    pub behind_count: u16,
    pub scan_capped: bool,            // True if DrvFS / 800 µs circuit breaker halted worktree fstatat
}

#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PromptContextWire {
    pub gripsack_env: Option<String>,
    pub grove_id: Option<String>,
    pub container_runtime: Option<String>,
    pub ssh_host: Option<String>,
    pub vi_normal_mode: bool,
}
```

#### 3. `stride.jump.v1` (`stride jump list --json`, `stride jump query --json -- <terms>`)
```rust
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JumpQueryReport {
    pub query_terms: Vec<String>,
    pub total_matched: u32,
    pub items: Vec<JumpItemWire>,
}

#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JumpItemWire {
    pub dir_path: String,
    pub rank_score: u64,
    pub frecency_q16: u64,
    pub visit_count: u32,
    pub last_seen_unix_ms: u64,
}
```

---

## 5. Lean 4 Proof Obligations (`lean/Collet/Index.lean`) & Differential Oracle

Per [RFC-0001 §4.3–4.4](0001-monorepo-architecture.md#44-the-anti-tautology-rule--baseline-proof-obligations), every theorem in `lean/Collet/Index.lean` must compile with **zero `sorry`**, depend strictly on `[propext, Classical.choice, Quot.sound]` (verified by `Lean.collectAxioms` in `proofs/Audit.lean` — zero `native_decide`, zero `ofReduceBool`), state a **non-tautological domain property**, and pass mutation calibration via `TautenMachine.Calibrate` (`failures = 0`).

### 5.1 Six Formal Practice & Invariant Laws in `lean/Collet/Index.lean`

#### Law I — Prompt Visible-Width Fit & Readline `\x01...\x02` Framing Soundness
1. `theorem fitPrompt_width_le_budget (budget : PromptBudgetCols) (inp : PromptInputs) :`
   `visibleWidth (stripReadlineIgnore (fitPrompt budget inp).line1) ≤ budget.val`
   *(Line 1 never exceeds the terminal column budget for any combination of deep paths, long git branch names, `gripsack`/`grove` badges, or duration strings.)*
2. `theorem fitPrompt_escapes_framed (budget : PromptBudgetCols) (inp : PromptInputs) :`
   `WellFramedReadline (fitPrompt budget inp).rendered`
   *(Every `0x1B` ESC byte occurs strictly inside a balanced, non-nested `[\x01, \x02]` span, and zero raw C0/C1/bidi-override bytes remain outside `\x01...\x02` or `\n`.)*
3. `theorem fitPrompt_preserves_vital_signal (budget : PromptBudgetCols) (inp : PromptInputs) :`
   `inp.exitCode ≠ 0 → ContainsExitSignal (fitPrompt budget inp)`
   *(Even at minimum 16-column budget, priority shrinking never silently drops a non-zero exit status indicator or the line-2 mode caret.)*

#### Law II — Secret Redaction Idempotence, Non-Leakage & Ghost-Text Exclusion
4. `theorem decidePersist_ignorespace (cmd : String) (h : StartsWithSpaceOrEmpty cmd) :`
   `decidePersist cmd false = PersistDecision.drop`
5. `theorem redact_idempotent (cmd : String) :`
   `(redact (redact cmd).sanitized).sanitized = (redact cmd).sanitized`
   *(Redacting an already-redacted command is a strict fixed point—`<REDACTED>` never triggers secondary corruption or unbounded growth.)*
6. `theorem redact_eliminates_modeled_secrets (cmd : String) :`
   `containsSecretToken (redact cmd).sanitized = false`
   *(No token matching the modeled provider-prefix, auth-header, or sensitive `KEY=VALUE` grammar survives `redact`.)*
7. `theorem prefixSuggest_sound_and_unredacted (table : List CommandEntry) (buf : String) (ctx : LocalityCtx) :`
   `∀ sug, prefixSuggest table buf ctx = some sug → buf ≠ "" ∧ sug ≠ "" ∧ ∃ e ∈ table, e.hasRedaction = false ∧ e.cmdText = buf ++ sug`
   *(Every ghost-text suffix forms a strict non-empty extension of `buf` drawn from the corpus and **never** originates from a redacted entry.)*

#### Law III — Q16.16 Integer Frecency Decay, Execution Monotonicity & Total Ranking
8. `theorem decayQ16_antitone_and_unit (dt1 dt2 : Nat) (h : dt1 ≤ dt2) :`
   `decayQ16 dt2 ≤ decayQ16 dt1 ∧ decayQ16 0 = 65536`
   *(The piecewise dyadic LUT + bit-shift integer decay is globally antitone across all half-life boundaries $q \cdot H + r$, with zero discontinuity at bucket transitions.)*
9. `theorem stepFrecency_monotone_and_bounded (fOld dt : Nat) (h : fOld ≤ FMax) :`
   `decayFrecency fOld dt ≤ stepFrecency fOld dt ∧ stepFrecency fOld dt ≤ FMax ∧ (fOld < FMax → decayFrecency fOld dt < stepFrecency fOld dt)`
   *(Re-executing a command never decreases its decayed score and strictly increases it below the saturation ceiling without overflow.)*
10. `theorem compareCandidate_strictWeakOrder :`
    `Irreflexive CandidateLt ∧ Transitive CandidateLt ∧ TotalTieBreak CandidateCmp`
    *(Composite `(rankScore, lastSeenMs, cmdLen, cmdBytes)` comparison defines a strict total order on distinct commands, making `Ctrl-R` and `z` ranking 100% independent of SQLite row scan order.)*

#### Law IV — Smith-Waterman Fuzzy Filter Equivalence & Contiguous Prefix Dominance
11. `theorem fuzzyScore_some_iff_subseq (q cand : List Char) (hq : q ≠ []) :`
    `(fuzzyScore q cand).isSome ↔ IsSmartCaseSubseq q cand`
12. `theorem fuzzyScore_prefix_dominates_gapped (q tail : List Char) (gapped : List Char) :`
    *(For any non-empty lowercase query `q`, an exact contiguous start-of-command prefix `q ++ tail` achieves maximum score $M_{\max}(q)$ and strictly outscores any alignment of `q` in `gapped` containing $\ge 1$ interior gap.)*

#### Law V — 2D Multiline Vi/Emacs Buffer Bounds, Grapheme Alignment & Undo Inverse
13. `theorem editorStep_preserves_valid2D (s : EditorState) (act : EditorAction) :`
    `ValidEditorState s → ValidEditorState (editorStep s act)`
    *(Across all motions `h/j/k/l/w/b/e/0/^/$/gg/G/f/t`, operators `d/c/y`, text objects, newline insertions, and mode transitions: `cursor.row < lineCount s.buf`, `cursor.bytePos ≤ s.buf.utf8ByteSize`, `IsGraphemeBoundary s.buf cursor.bytePos`, and in Vi `Normal` mode on a non-empty row, `cursor` never rests past the final grapheme before `\n`.)*
14. `theorem editor_undo_restores_text_and_cursor (s : EditorState) (edit : MutatingEdit) :`
    `ValidEditorState s → s.undoStack.length < UndoMax → let s' := applyEdit s edit; (editorStep s' .undo).buf = s.buf ∧ (editorStep s' .undo).cursor = s.cursor`

#### Law VI — Incremental Bash Completeness Automaton Quote & Block Soundness
15. `theorem completeness_unclosed_quote_incomplete (pre body : List Char) :`
    `checkCompleteness pre = .complete → NoSingleQuote body → checkCompleteness (pre ++ ['\''] ++ body) = .incomplete .unclosedSingleQuote`
    *(Including when `body` ends with `\`—proving single-quote literal backslash semantics are not conflated with double-quote `\"` escaping!)*
16. `theorem completeness_compound_balance (c1 c2 : List Char) :`
    `IsBalancedSimpleCmd c1 → IsBalancedSimpleCmd c2 → checkCompleteness (c1 ++ [' ', '|', ' '] ) = .incomplete .trailingOperator ∧ checkCompleteness (c1 ++ ['\n'] ++ c2) = .complete`

### 5.2 `TautenMachine.Calibrate` Mutation Targets (`proofs/Audit.lean`)

`proofs/Audit.lean` registers concrete semantic mutants against `Collet.Index` that **must** fail kernel verification (`failures = 0` in calibration report):

| Mutant ID | Injected Bug Class | Killing Theorem(s) |
| :--- | :--- | :--- |
| `M_IDX_01` | Emit raw ANSI reset `\x1b[0m` without `\x01...\x02` at end of line 1 | `fitPrompt_escapes_framed`, `fitPrompt_width_le_budget` |
| `M_IDX_02` | Omit `export ` prefix handling in `KEY=VALUE` secret scanner | `redact_eliminates_modeled_secrets` |
| `M_IDX_03` | Allow `hasRedaction = true` rows in `prefixSuggest` | `prefixSuggest_sound_and_unredacted` |
| `M_IDX_04` | Off-by-one LUT boundary (`LUT[15] >> 0 = 34219` vs `LUT[0] >> 1 = 32768` inverted) | `decayQ16_antitone_and_unit` |
| `M_IDX_05` | Vertical `j`/`k` motion indexes byte offset without clamping to target row grapheme boundary | `editorStep_preserves_valid2D` |
| `M_IDX_06` | Treat `\'` inside single quotes `'...'` as an escaped quote in `checkCompleteness` | `completeness_unclosed_quote_incomplete` |

### 5.3 `collet-calc index` Differential Oracle (`tests/lean_differential.rs`)

`lean/Main.lean` exposes six deterministic JSON-in / JSON-out subcommands invoked by `tests/lean_differential.rs` over 2,000+ `proptest` cases + adversarial UTF-8/CJK/ZWJ/credential/Bash-syntax corpora:
- `collet-calc index prompt-fit` — compares `(visible_cols, stripped_line1, framed_bytes)` against `collet_index::prompt::fit_prompt`.
- `collet-calc index redact` — compares `PersistDecision` and redacted string byte-for-byte against `collet_index::redact::decide_persist`.
- `collet-calc index frecency` — compares `decay_q16`, `step_frecency`, and sorted candidate IDs against `collet_index::frecency`.
- `collet-calc index fuzzy` — compares `(Option<u32>, match_positions)` against `collet_index::fuzzy::score`.
- `collet-calc index bash-complete` — compares `Completeness` classification on multiline scripts/quotes/heredocs against `collet_index::bash_lex::check_completeness`.
- `collet-calc index editor-trace` — replays randomized sequences of Vi/Emacs keystrokes (`i`, `Esc`, `3dw`, `ci"`, `o`, `k`, `u`, `Ctrl-R`) and asserts identical `(buf, row, visual_col, mode)` at every step.

---

## 6. Interactive Contract Mock & Keybinding Specification

Aligned visually and semantically with the interactive contract mock on `collet-dev.github.io` (`#panel-stride`) and Tarek's Wada Press / Collet Dark token palette:

### 6.1 Mode A — Prompt + `<20 µs` Ghost-Text + Live Syntax Highlighting (Insert vs Vi Normal)

```text
╭─ Vi Insert / Emacs Mode (DECSCUSR steady bar `|`, prompt < 1.4 ms, keystroke 12 µs, 0 forks) ────────╮
│  TAREK  ~/workspace/collet/crates/collet-index main*+⇡1  rust-1.98  grove:alder-dev      1.8s · 14:32 │
│ ▸ cargo t|auten check && cargo test --workspace                                                       │
│   ^^^^^ ^ ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^                                                       │
│   steel │ faint italic ghost-text (`stride-index.bin` CWD+frecency match; `→` full, `Alt-F` word)     │
│   ($PATH hit)                                                                                         │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────╯

╭─ Vi Normal Mode (`Esc` pressed -> caret flips `▸` -> `◂` in sage, DECSCUSR steady block `█`) ────────╮
│  TAREK  ~/workspace/collet/crates/collet-index main*+⇡1  rust-1.98  grove:alder-dev      1.8s · 14:32 │
│ ◂ rg "saturating_sub" crates/collet-█ndex/src/                                                        │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────╯
```

### 6.2 Mode B — True 2D Multiline Editing (Zero `PS2 > ` Lock-In!)

```text
  TAREK  ~/workspace/collet main*  rust-1.98                                                     14:35
▸ for crate in collet-term collet-tui collet-index; do
  ┆   cargo test -p "$crate" --locked || {
  ┆     echo "failed: $crate" >&2█
  ┆     break
  ┆   }
  ┆ done
```
- Pressing `k` / `Up` from row 3 moves directly up to row 2 or row 1 (`for crate in ...`) for live editing!
- Pressing `Enter` while `done` was not yet typed detected `Completeness::Incomplete(UnclosedCompoundBlock)` and inserted `\n` + `+2`-space indent automatically; pressing `Enter` once `done` closes the loop detects `Completeness::Complete` and submits all 6 lines to `/bin/bash` as one atomic unit.

### 6.3 Mode C — `Ctrl-R` Non-Alt-Screen `SurfaceMode::InlineDrawer` (Preserving Scrollback Above!)

```text
error[E0308]: mismatched types in `crates/collet-index/src/frecency.rs:84:12`   <-- prior terminal output
  --> expected `DecayLutFactorQ16`, found `u32`                                     stays visible above!

  TAREK  ~/workspace/collet main*  rust-1.98                                              4.1s · 14:36
▸ cargo test -p collet-index
▌ history  ❯  cargo tauten█                                        here first, then everywhere · 2 of 5
         cargo tauten check && cargo test --workspace                    1.8s  4 min ago
▌ ✗ 101  cargo tauten proofs --package collet-index                      3.2s  9 min ago
         cargo tauten effects --no-extract --lock                        0.9s  1 h ago
         cargo tauten check -- --locked                                  2.1s  yesterday   ~/workspace/cadence
         OPENAI_API_KEY=<REDACTED> cargo tauten check                    0.4s  2 days ago
────────────────────────────────────────────────────────────────────────────────────────────────────────
  cargo tauten proofs --package collet-index  ran 14 times · 2 failed · last exit 101
   ↵  insert   Alt+↵  run   ^S  only this folder   ^O  hide failed   Esc  close
```

The drawer shows up to ten results (`--height 14`). A failed command is marked `✗ <exit code>` as well as coloured, the folder appears only when it is not the current one, and the row under the list adds run and failure counts instead of repeating the selection (ADR-0010).

### 6.4 Keybinding Contract Summary

| Context | Key(s) | Action |
| :--- | :--- | :--- |
| **Insert / Emacs** | `→` / `End` / `Ctrl-E` (at EOL) | Accept full Tier 1 ghost-text suggestion |
| **Insert / Emacs** | `Alt-→` / `Alt-F` (at EOL) | Accept next word / path segment of ghost-text suggestion |
| **Insert / Emacs** | `Tab` / `Shift-Tab` | Open / cycle Tier 2 native completion drawer (lazy Tier 3 `COMPREPLY` fallback) |
| **Insert / Emacs** | `Enter` | Submit if `Completeness::Complete`; insert `\n` + auto-indent if `Incomplete` |
| **Insert / Emacs** | `Shift-Enter` / `Alt-Enter` / `Ctrl-J` | Force insert `\n` + auto-indent inside 2D buffer (even if syntactically complete) |
| **Insert / Emacs** | `Up` / `Down` | Move 2D cursor up/down across buffer rows; at top/bottom row, cycle prefix history |
| **Insert / Emacs** | `Ctrl-R` | Open `SurfaceMode::InlineDrawer` fuzzy history search |
| **Insert / Emacs** | `Ctrl-A` / `Ctrl-W` / `Ctrl-U` / `Ctrl-K` / `Alt-.` | Row start / kill prev word / kill to start / kill to end / yank last history arg |
| **Vi Transition** | `Esc` / `Ctrl-[` | Enter Vi `Normal` mode (`▸` $\to$ `◂`, block cursor) |
| **Vi Normal** | `i` `a` `I` `A` `o` `O` `s` `S` `C` `R` | Enter Vi `Insert` / `Replace` mode (`o`/`O` open new 2D multiline row below/above) |
| **Vi Normal** | `h` `j` `k` `l` `w` `W` `b` `B` `e` `0` `^` `$` `gg` `G` `f/F/t/T` `;` `,` `%` | 2D motions (`[count]`-prefixed; `j`/`k` traverse 2D rows, history at row boundary) |
| **Vi Normal** | `d` `c` `y` + motion or `iw/aw` `i"/a"` `i'/a'` `i)/a)` `i]/a]` `i}/a}` | Composable operators + text objects (`dd`/`cc`/`yy` act on current 2D row; `.` repeats) |
| **Vi Normal** | `u` / `Ctrl-R` | Undo / Redo across bounded 128-step edit stack |
| **Vi Normal** | `/` | Open `SurfaceMode::InlineDrawer` fuzzy history search |
| **`Ctrl-R` / `zi` Drawer** | `Up`/`Down` or `Ctrl-P`/`Ctrl-N` | Move selection in inline drawer |
| **`Ctrl-R` / `zi` Drawer** | `Ctrl-S` / `Ctrl-O` | Cycle scope (here first then everywhere $\to$ only this folder $\to$ only this repository $\to$ only this session) / hide or show failed commands |
| **`Ctrl-R` / `zi` Drawer** | `Tab` / `Enter` / `Alt-Enter` / `Esc` | Load into 2D editor (`Tab`), configured accept (`Enter`), run now (`Alt-Enter`), cancel (`Esc`) |

### 6.5 Zero-Dead-Setting Configuration (`~/.config/collet/stride.toml`)

`stride` runs with **zero config file required**. Every optional field in `stride.toml` visibly governs runtime behavior (no dead knobs):

```toml
palette = "alder-dark"              # "collet-dark" | "collet-light" | "alder-dark" | "alder-light" | "strop-copper" | "ansi-inherited"

[prompt]
layout = "two-line"                 # "two-line" | "compact"
stamp_label = "TAREK"               # Optional kiln-stamp badge; "" omits stamp on exit 0
show_clock = true                   # Right-aligned HH:MM
min_duration_ms = 2000              # Minimum command duration to display
git_stat_budget_us = 800            # Hard ceiling for .git/index fstatat probe

[editor]
keymap = "auto"                     # "auto" (follows Bash `set -o vi`) | "vi" | "emacs"
cursor_style = "terminal"           # "terminal" (respect host bar cursor) | "adaptive" (DECSCUSR bar/block)

[history]
enter_action = "edit"               # "edit" (place in 2D buffer) | "execute" (immediate submit)
max_events = 200000                 # Ring-buffer cap on `history_events`

[jump]
enabled = true                      # Enables `z` / `zi` directory frecency updates inside `stride hook`
```

---

## 7. Explored Alternatives & Rejected Ideas (Decision Log)

| # | Alternative Considered | Why Rejected |
| :- | :--- | :--- |
| **S1** | **Link `rusqlite` directly inside `libstride.so` so the Bash builtin writes SQLite WAL in-process** | Linking a ~1.5 MiB C SQLite amalgamation into `/bin/bash` bloats every shell's resident memory, risks symbol/locking interactions if another loadable builtin uses SQLite, and requires granting `"fs.write"` to `stride_builtin`. Keeping `bins/stride` as the sole WAL writer (`stride hook`) and publishing a read-only `stride-index.bin` snapshot keeps `libstride.so` $\le 512\text{ KiB}$ and strictly read-only (`effects = ["fs.read", "clock", "env", "unsafe", "ffi"]`). |
| **S2** | **Pure-Bash line editor using `bind -x` for every printable key (`ble.sh` architecture)** | Dispatching Bash shell traps on every keystroke incurs thousands of Bash AST evaluations per minute (`5–25 ms` per keypress on WSL2) and fragile `$READLINE_LINE` cursor hacks. A compiled Rust `cdylib` hooking `rl_getc_function` + `rl_redisplay_function` achieves `<20 µs` keystrokes (`1,000x` faster) with proved 2D grapheme invariants. |
| **S3** | **Full `gix-status` worktree crawl or async background git daemon (`gitstatusd`) for prompt** | Unbounded worktree crawls hang on `/mnt/c` DrvFS or monorepos, while persistent background daemons violate Collet's zero-daemon charter ([RFC-0001 §1](0001-monorepo-architecture.md#1-context--design-mandate)). Direct `.git/HEAD` + `TREE`-extension + `800 µs`-bounded `.git/index` stat-cache gives instant dirty marks on normal repos and hard-bounded `<2 ms` degradation on pathological mounts. |
| **S4** | **Auto-scraping `man` pages / `--help` output for completions (Fish `make_completions.py` style)** | Scraping `groff` formatting and ad-hoc `--help` prose is non-deterministic, breaks across locales/versions, and requires spawning target binaries (`--help` forks!). Combining Tier 1 history prefixes, Tier 2 native path/git/declarative `.stride-spec` tables, and Tier 3 lazy `COMPREPLY` delegation is faster, safer, and 100% deterministic. |
| **S5** | **IEEE-754 `f64::exp` floating-point frecency timestamps (Mozilla / `zoxide` / `atuin` formula)** | Violates `collet-schema`'s integer-only wire invariant and complicates Lean 4 monotonicity proofs with floating-point NaN/rounding axioms. Q16.16 fixed-point bit-shift + 16-entry LUT matches `2^(-dt/H)` within `<0.08%`, executes in 5 integer instructions, and is trivially provable over `Nat` in Lean 4. |

---

## 8. Milestone M3 Implementation Breakdown (`collet-dev/collet`)

Implementation of `stride` in Milestone #4 (`M3: stride (Unified Bash Shell Companion)`) proceeds in seven tightly scoped, independently verifiable issues:

1. **[#17](https://github.com/collet-dev/collet/issues/17) (`priority/first`):** `collet-index` core (Part 1) & `Collet.Index` Laws II–IV — `redact`, Q16.16 `frecency`, Smith-Waterman `fuzzy`, `prefix` snapshot format, `#[tauten::persisted]` `schema` ADTs, Sovel refinements, `TautenMachine.Calibrate` mutants, and `collet-calc index {redact,frecency,fuzzy}` differential tests.
2. **[#18](https://github.com/collet-dev/collet/issues/18) (`priority/first`):** `collet-index::prompt`, `Collet.Index` Law I & `bins/stride` `<2 ms` zero-fork prompt — priority segment fitter, Wada Press / Collet 3-tone repo path solver, Readline `\x01...\x02` framing proof, direct `.git` HEAD/refs/`800 µs`-bounded `DIRC` index probe with DrvFS circuit breaker, `gripsack`/grove/SSH probes, and `stride.prompt.v1` `--json`.
3. **[#19](https://github.com/collet-dev/collet/issues/19):** `collet-index::{bash_lex, editor}` & `Collet.Index` Laws V–VI — incremental Bash tokenizer, live syntax highlighter, pushdown `check_completeness` automaton, pure 2D multiline Vi + Emacs reducer (motions, operators, text objects, undo/redo, auto-indent), and `collet-calc index {bash-complete,editor-trace}` differential tests.
4. **[#20](https://github.com/collet-dev/collet/issues/20):** `bins/stride` synchronous SQLite WAL store, `Ctrl-R` `SurfaceMode::InlineDrawer`, `stride jump` (`z`/`zi`), and `--json`/`--jsonl` CLI — `stride-v1.sqlite` (`#[tauten::must_finish] WalTx`), atomic `stride-index.bin` writer, single-call `stride hook`, `~/.bash_history`/Atuin `stride import`, `/dev/tty` inline fuzzy drawer, and `stride.history.v1` / `stride.jump.v1`.
5. **[#21](https://github.com/collet-dev/collet/issues/21):** Principled 3-tier completion engine (`collet-index::complete` + `bins/stride/src/tier2_fs.rs`) — DrvFS-safe `$PATH` cache, native Rust `Tab` completers (paths with `25 ms` DrvFS poll ceiling, `$PATH`/builtins, `$VAR`, direct `.git` refs/status), curated declarative `.stride-spec` tables, and inline multi-column completion drawer.
6. **[#22](https://github.com/collet-dev/collet/issues/22):** `bins/libstride` (`libstride.so`) clean-room Bash 5.x loadable builtin — `#[repr(C)]` `stride_struct`/`stride_builtin`, linker version script, dynamic `dlsym` handshake (`5.1`/`5.2`/`5.3`), glibc `2.28` floor, `rl_getc_function` + `rl_redisplay_function` zero-`PS2` 2D multiline loop, `<20 µs` ghost-text, lazy Tier 3 `COMPREPLY` bridge, and `stride init bash` Stage B $\to$ Stage A fallback.
7. **[#23](https://github.com/collet-dev/collet/issues/23):** End-to-end interactive PTY conformance & WSL2/Alder matrix (`tests/pty_smoke.rs`) — real `/bin/bash` PTY tests across Stage A & Stage B, Readline `\x01/\x02` wrap torture test, 2D multiline `PS2`-bypass test, Vi modal editing & undo/redo verification, `Ctrl-R` scrollback preservation with captured `stdout`, secret non-persistence audit, and `<2 ms` / `<20 µs` benchmark gates.
