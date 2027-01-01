# RFC-0001: Collet Monorepo Architecture, Verification Harness & Dual-Home Packaging

- **Status:** Accepted (Wave 1 Foundation Baseline)
- **Date:** 2026-12-30
- **Amended by:** [RFC-0015](0015-loop-cut-ownership-charter.md) (§1 non-goal 1; the tool list in §6 D4; §6 D2, with [ADR-0012](../decisions/0012-loops-are-first-party.md)), [RFC-0016](0016-design-source-and-first-party-conformance.md) (§2.1–§2.3), [RFC-0017](0017-pace-benchmark-runner.md) (§2.1–§2.3)
- **Scope:** Cargo workspace topology, shared pure crates, Tauten 2.1 (`v2.1.0`) boundaries, Lean 4 proof & differential execution harness, and Linux/WSL2 + Alder Linux packaging
- **Downstream Admission RFCs:**
  - `docs/rfcs/0002-gauge-process-observatory.md` (`gauge`)
  - `docs/rfcs/0003-seam-diff-pager.md` (`seam`)
  - `docs/rfcs/0004-stride-shell-companion.md` (`stride`)

---

## 1. Context & Design Mandate

**Collet** (`collet-dev/collet`) is a tightly bounded, MIT-licensed Rust monorepo of daily terminal instruments for **Linux `x86_64` and WSL2**, serving both standalone workstations (Ubuntu, Fedora, Arch, Debian, SSH hosts, `gripsack.toml`) and **Alder Linux** (an immutable Fedora `bootc` desktop where development happens inside rootless Podman `groves`).

Only three Tier 1 instruments are admitted for design:

| Instrument | Replaces | Core Mission |
| :--- | :--- | :--- |
| **`gauge`** | `htop` | Dense `/proc` + cgroups v2 + PSI process & system observatory with Podman grove attribution, safe `pidfd` signaling, `--summary`, and `--json`. |
| **`seam`** | `hunk` & heavy diff pagers | `<10 ms` cold-start git diff reviewer and streaming `stdin` code pager with Histogram/Patience line diffing, Myers intraline alignment, split/unified views, and `--json`. |
| **`stride`** | `starship` + `atuin` + `flyline` | `<2 ms` zero-fork Bash prompt (`gripsack` & grove aware), synchronous local SQLite WAL `Ctrl-R` fuzzy history, `--json` query output, and zero-fork Bash 5.x loadable builtin (`libstride.so`) for `<20 µs` inline ghost-text suggestions. |

This RFC locks the shared workspace architecture, crate dependency DAG, Tauten 2.1 (`v2.1.0`) and Lean 4 formal verification harness, and Dual-Home packaging strategy **before** any production Rust crate lands.

### Explicit Non-Goals

1. **Zero POSIX coreutils or search/HTTP rewrites.** `ripgrep`, `fd`, `sd`, `jq`, `xh`, `eza`, `bat`, `dust`, `yazi`, `tmux`, `worktrunk`, `fastfetch`, and GNU/POSIX coreutils remain external "Borrowed Giants" (see [docs/tier-1-admission.md](../tier-1-admission.md)).
2. **Zero desktop, GUI, or D-Bus coupling.** No crate in Collet may link GTK, KWin, Wayland, X11, libdbus, OpenSSL, or C `libgit2`.
3. **Zero background daemons, cloud sync, or network telemetry.** Every Collet crate is statically locked network-free (`"net"` effect forbidden across the entire workspace).
4. **Zero custom shell language.** Collet supercharges interactive **Bash 5.x** on TTY and emits schema-locked `--json` / `--jsonl` on pipes rather than inventing a non-POSIX shell.

---

## 2. Workspace Topology & Dependency DAG

### 2.1 Repository Directory Layout

```text
collet/
├── Cargo.toml                      # Virtual workspace (edition = "2024", rust-version = "1.98")
├── Cargo.lock                      # Pinned workspace lockfile
├── rust-toolchain.toml             # Pinned Rust 1.98.0 (+ x86_64-unknown-linux-musl target)
├── tauten.v2.toml                  # Tauten v2.1.0 component effects, allowed_deps & structure policy
├── tauten-effects.lock             # Compiler-inferred MIR effect lockfile
├── tauten-persisted.lock           # Transitive persisted & wire ADT schema lock (TAU-P001)
├── tauten-structure-ratchet.toml   # Shrink-only structural ratchet (starts empty; zero panics)
├── crates/                         # STRICTLY PURE CRATES (effects = [], #![forbid(unsafe_code)])
│   ├── collet-term/                # Tier 0: Grapheme width, ANSI SGR, capabilities, semantic tokens
│   ├── collet-schema/              # Tier 0: Versioned --json/--jsonl envelopes & canonical writers
│   ├── collet-tui/                 # Tier 1: Pure reducer, CellGrid diffing, KeyDecoder, layout math
│   ├── collet-proc/                # Tier 2: Pure gauge domain (parsers, rates, tree, grove attribution)
│   ├── collet-diff/                # Tier 2: Pure seam domain (Histogram/Myers diff, hunk/pager model)
│   └── collet-index/               # Tier 2: Pure stride domain (prompt fit, redaction, fuzzy/frecency)
├── io/                             # SHARED SYNCHRONOUS EDGE ADAPTER (#![forbid(unsafe_code)])
│   └── collet-tty/                 # Tier 3: /dev/tty raw-mode RAII, TIOCGWINSZ, SIGWINCH, atomic flush
├── bins/                           # THIN DEPLOYABLE BINARIES & BASH BUILTIN (Tier 4)
│   ├── gauge/                      # Static musl binary `gauge` (/proc, cgroupfs, pidfd signals)
│   ├── seam/                       # Static musl binary `seam` (gix-* ODB/index + piped stdin)
│   ├── stride/                     # Static musl binary `stride` (.git HEAD probe, SQLite WAL, Ctrl-R)
│   └── libstride/                  # Bash 5.x cdylib `libstride.so` (zero-fork Readline ghost-text)
├── tests/                          # WORKSPACE CONFORMANCE & DIFFERENTIAL HARNESS (publish = false)
│   ├── Cargo.toml                  # Dev-only crate `collet-tests` (empty prod lib.rs)
│   ├── lean_differential.rs        # Rust pure crates vs native `collet-calc` Lean 4 executable
│   └── pty_smoke.rs                # Real PTY end-to-end tests for gauge, seam, and stride
├── lean/                           # LEAN 4 FORMAL LAWS & EXECUTABLE ORACLE (`collet-calc`)
│   ├── lakefile.toml
│   ├── lean-toolchain
│   ├── Collet.lean
│   ├── Main.lean                   # Native `collet-calc` CLI oracle
│   └── Collet/
│       ├── Term.lean               # Display width, control sanitization & Readline framing laws
│       ├── Tui.lean                # Cut/ellipsis, table column shrinking & viewport bounds laws
│       ├── Proc.lean               # Monotonic tick deltas, PID identity & acyclic tree laws
│       ├── Diff.lean               # Edit-script patch round-trip & hunk cursor bounds laws
│       └── Index.lean              # Secret redaction, frecency monotonicity & ranking laws
├── proofs/                         # AXIOM AUDIT, SOVEL BRIDGE & MUTATION CALIBRATION
│   ├── lakefile.toml
│   ├── lean-toolchain
│   ├── Audit.lean                  # Lean.collectAxioms + TautenMachine.Calibrate single-session gate
│   ├── emit.sh                     # Extracts #[tauten::refined] checks -> proofs/Audit/Refinements.lean
│   ├── gate.sh                     # Container-transparent verification runner
│   └── Audit/
│       ├── Bounds.lean             # Soundness + `first_invalid_rejected` non-vacuity theorems
│       └── Refinements.lean        # Generated snapshot (never hand-edited)
├── scripts/
│   └── verify-lean.sh              # Thin wrapper invoking proofs/gate.sh
└── docs/
    ├── tier-1-admission.md
    ├── rfcs/
    │   └── 0001-monorepo-architecture.md
    └── decisions/
        └── README.md
```

### 2.2 Strict Tiered Dependency DAG

Every workspace crate belongs to an explicit architectural tier (`0` through `4`). A crate at Tier $k$ may depend **only** on workspace crates at Tier $< k$. Cross-dependencies within the same tier are forbidden.

```mermaid
flowchart TD
    subgraph T4["Tier 4 · Deployable Edge Targets (bins/*)"]
        BG["bins/gauge (bin: gauge)"]
        BS["bins/seam (bin: seam)"]
        BST["bins/stride (bin: stride)"]
        BLS["bins/libstride (cdylib: libstride.so)"]
    end

    subgraph T3["Tier 3 · Shared Synchronous Edge Adapter (io/*)"]
        IO_TTY["io/collet-tty (/dev/tty termios + poll)"]
    end

    subgraph T2["Tier 2 · Pure Instrument Domains (crates/*, effects = [])"]
        CP["crates/collet-proc"]
        CD["crates/collet-diff"]
        CI["crates/collet-index"]
    end

    subgraph T1["Tier 1 · Pure TUI & Layout Kernel (crates/*, effects = [])"]
        CTUI["crates/collet-tui"]
    end

    subgraph T0["Tier 0 · Pure Foundation (crates/*, effects = [])"]
        CTERM["crates/collet-term"]
        CSCHEMA["crates/collet-schema"]
    end

    BG --> IO_TTY
    BG --> CP
    BS --> IO_TTY
    BS --> CD
    BST --> IO_TTY
    BST --> CI
    BLS --> CI
    BLS --> CTERM

    IO_TTY --> CTUI
    IO_TTY --> CTERM

    CP --> CTUI
    CP --> CSCHEMA
    CP --> CTERM

    CD --> CTUI
    CD --> CSCHEMA
    CD --> CTERM

    CI --> CTUI
    CI --> CSCHEMA
    CI --> CTERM

    CTUI --> CTERM
```

### 2.3 Crate Responsibility & Effect Matrix

| Crate | Path | Tier | Tauten `effects` | `unsafe_code` | Allowed Workspace Deps | Primary Responsibility |
| :--- | :--- | :---: | :--- | :---: | :--- | :--- |
| `collet-term` | `crates/collet-term` | 0 | `[]` | `forbid` | `[]` | Unicode grapheme/cell width math, control sanitization, capability model, semantic palettes (Collet/Alder/Strop), ANSI SGR & Readline `\x01/\x02` framing |
| `collet-schema` | `crates/collet-schema` | 0 | `[]` | `forbid` | `[]` | Schema-locked `--json` / `--jsonl` envelopes, integer-unit wire types, canonical deterministic serialization, structured error payloads |
| `collet-tui` | `crates/collet-tui` | 1 | `[]` | `forbid` | `collet-term` | Pure `Reducer` contract, index-free `CellGrid` double buffer, row-damage diffing, `DECSET 2026` framing, inline-drawer & alt-screen modes, pure `KeyDecoder`, layout/viewport math |
| `collet-proc` | `crates/collet-proc` | 2 | `[]` | `forbid` | `collet-term`, `collet-schema`, `collet-tui` | Total `/proc`, cgroups v2 & PSI text parsers, `(Pid, StartTicks)` identity, monotonic rate calculus, cycle-safe process tree, Podman grove attribution, `gauge` reducer & views |
| `collet-diff` | `crates/collet-diff` | 2 | `[]` | `forbid` | `collet-term`, `collet-schema`, `collet-tui` | Line interner, Histogram/Patience line diff, bounded Myers word alignment, unified patch parser, virtualized split/unified layout, `seam` reducer & `--json` stats |
| `collet-index` | `crates/collet-index` | 2 | `[]` | `forbid` | `collet-term`, `collet-schema`, `collet-tui` | Prompt width fitter, secret redactor, Smith-Waterman/Nucleo fuzzy scorer, frecency + CWD ranker, `#[tauten::persisted]` history ADTs, prefix table, `stride` `Ctrl-R` reducer |
| `collet-tty` | `io/collet-tty` | 3 | `["fs.read", "fs.write", "env"]` | `forbid` | `collet-term`, `collet-tui` | Explicit `/dev/tty` opener (decoupled from piped `stdin`/captured `stdout`), RAII `rustix::termios` raw-mode guard, `TIOCGWINSZ` & `SIGWINCH` polling, single-syscall frame flush |
| `gauge` | `bins/gauge` | 4 | `["fs.read", "fs.write", "clock", "env", "process"]` | `forbid` | `collet-term`, `collet-schema`, `collet-tui`, `collet-proc`, `collet-tty` | `#[tauten::startup]`, `/proc` & `/sys/fs/cgroup` snapshotter, `pidfd_open` + `pidfd_send_signal` delivery, synchronous event loop |
| `seam` | `bins/seam` | 4 | `["fs.read", "fs.write", "clock", "env"]` | `forbid` | `collet-term`, `collet-schema`, `collet-tui`, `collet-diff`, `collet-tty` | `#[tauten::startup]`, in-process read-only `gix-*` ODB/index/worktree loader, streaming piped `stdin` pager, synchronous event loop |
| `stride` | `bins/stride` | 4 | `["fs.read", "fs.write", "clock", "env"]` | `forbid` | `collet-term`, `collet-schema`, `collet-tui`, `collet-index`, `collet-tty` | `#[tauten::startup]`, `<2 ms` direct `.git` + `gripsack`/grove env probe, synchronous `rusqlite` (`bundled`) WAL store, `Ctrl-R` inline drawer (**0 `"process"` forks**) |
| `stride-builtin` | `bins/libstride` | 4 | `["fs.read", "clock", "env", "unsafe", "ffi"]` | `deny` (FFI shim only) | `collet-term`, `collet-index` | `[lib] name = "stride" crate-type = ["cdylib"]` (`libstride.so`): ~150-SLOC Bash 5.x C builtin shim + in-memory prefix cache for `<20 µs` Readline ghost-text (**0 `"process"` forks**) |
| `collet-tests` | `tests` | Dev | `[]` | `forbid` | All pure crates | Workspace differential suite (`tests/lean_differential.rs`) & real PTY conformance tests (`tests/pty_smoke.rs`) |

> **Compile-time Zero-Fork Guarantee:** Notice that `"process"` is absent from `stride`, `stride-builtin`, and `seam` in `tauten.v2.toml`. Tauten's compiler-backed MIR fixed-point effect analyzer (`TAU-E001`) statically fails the build if any function or transitive dependency in `stride` or `libstride.so` ever spawns a subprocess.

---

## 3. Shared Pure Crate Specifications (`crates/*`)

Every crate under `crates/` obeys four non-negotiable invariants:
1. `effects = []` in `tauten.v2.toml` (zero filesystem, clock, env, process, network, or FFI effects).
2. `#![forbid(unsafe_code)]`.
3. `deny_panics = true`, `deny_indexing = true`, `allow_expect = false` (no `unwrap`, `expect`, `panic!`, `todo!`, `unimplemented!`, or unchecked `slice[i]`).
4. Arithmetic at parser, layout, and rate boundaries uses checked or saturating operations (`checked_add`, `saturating_sub`, `saturating_mul`), backed by `overflow-checks = true` in `[profile.release]`.

### 3.1 `collet-term` (Tier 0 — Display Width, Capabilities & Semantic Tokens)

`collet-term` is the representation-free terminal foundation shared by every TUI, one-shot summary, and Bash prompt in Collet:

1. **Grapheme Width & Untrusted Text Sanitization (`width`, `sanitize`):**
   - Computes terminal column widths over extended grapheme clusters (`unicode-segmentation` + `unicode-width`), handling East Asian fullwidth glyphs (2 cells), combining marks (0 cells), ZWJ emoji sequences, and deterministic tab stops.
   - **Mandatory Escape Sanitization:** Process command lines (`/proc/<pid>/cmdline`), git commit messages, file names, and shell history entries are untrusted byte streams. `collet-term::sanitize` strips or visibly renders C0/C1 control characters, CSI/OSC/DCS sequences, and bidirectional override codepoints (`U+202A..U+202E`, `U+2066..U+2069`) before width measurement or cell placement—making terminal escape injection structurally impossible.
2. **Pure Capability & Color-Tier Resolution (`caps`):**
   - Edge binaries capture relevant environment facts into a plain value `TermEnv { no_color: bool, term: Option<&str>, colorterm: Option<&str>, is_tty: bool, alder_theme: Option<&str> }` at `#[tauten::startup]` and pass it into `TermCaps::detect(&TermEnv)`.
   - Resolves `ColorTier::{NoColor, Ansi16, Ansi256, TrueColor}`:
     - `NO_COLOR` non-empty (per `no-color.org`) or `TERM == "dumb"` forces `ColorTier::NoColor` (semantic distinctions fall back to bold/dim/reverse or ASCII markers `+`/`-`/`>`/`*`, never raw hex escapes).
     - `COLORTERM` in `{"truecolor", "24bit"}` selects `TrueColor`; `256color` `TERM` selects `Ansi256`; standard TTYs select `Ansi16`.
3. **Coherent Semantic Design Tokens (`tokens`):**
   - Aligns Collet's machined aesthetic (`collet-dev.github.io/assets/tokens.css`) with **Alder Design Language v3** (`alder-tokens` `color.terminal`), **Strop** (`strop-core::theme`), and **Writfold** (`writfold-harness-view`):
     - **Planes:** `ground` (`#11181F` Collet Dark / `#181715` Alder Dark / `#FDFBF6` Light), `surface` (`#162029`), `raised` (`#1C2833`), `selection`, `diff_add_bg`, `diff_del_bg`, `diff_add_word_bg`, `diff_del_word_bg`, `hunk_bg`.
     - **Inks:** `ink` (`#EAE5DB` / `#EFEBE3`), `secondary`, `muted` (`#8493A0`), `faint` (`#5D6C78`), `border` (`#283745`).
     - **Accents & Roles:** `focus` (Collet Brass `#E3A54B` / Alder Copper `#EDA06E` — reserved strictly for active focus, current cursor, active hunk bar, and selected chip), `ok` / `add` (Teal `#57B89F` / Alder Moss `#8CCBA6`), `info` / `path` / `grove` (Steel `#6AA9D4` / Alder Fen `#74A9CC`), `warn` (`#E0B04E`), `danger` / `del` (`#DF6B62` / `#E0736A`).
   - Built-in compiled palettes: `PaletteId::{ColletDark, ColletLight, AlderDark, AlderLight, StropCopper, AnsiInherited}`. `AnsiInherited` uses terminal default foreground/background with ANSI-16 slots so users with custom Alacritty/Ghostty/Windows Terminal themes get native transparency and contrast out of the box.
   - Tested WCAG contrast invariant: primary text roles keep $\ge 4.5:1$ contrast against `ground` and `surface`; muted/guide roles keep $\ge 3.0:1$.
4. **Readline Non-Printing Framing (`prompt`):**
   - Emits Bash prompt strings via a typed `PromptBuilder` that wraps every SGR escape sequence in `\x01...\x02` (`RL_PROMPT_START_IGNORE` / `RL_PROMPT_END_IGNORE`) while accumulating exact printable column width—guaranteeing Readline line-wrap math never corrupts cursor positions on long commands.

### 3.2 `collet-schema` (Tier 0 — Schema-Locked `--json` / `--jsonl` Contract)

Every Tier 1 instrument is **human-first on TTY and schema-locked `--json` (or `--jsonl`) when requested** (or when `stdout` is non-TTY in summary/query subcommands):

1. **Canonical Wire Envelope:**
   ```rust
   #[tauten::persisted]
   #[derive(Debug, Clone, PartialEq, Eq, Serialize)]
   pub struct JsonEnvelope<T> {
       pub schema_version: u32,        // Monotonic integer per tool schema (starts at 1)
       pub tool: ToolName,             // "gauge" | "seam" | "stride"
       pub kind: &'static str,         // e.g. "proc_snapshot", "diff_report", "history_results"
       pub generated_at_unix_ms: u64,  // Explicit integer epoch ms injected from edge WallClock
       pub data: T,
   }
   ```
2. **Integer-Only Wire Quantities:**
   - Wire payloads **never emit IEEE-754 floating-point numbers** (`f32`/`f64`), avoiding `NaN`/`Infinity` serialization failures and platform rounding drift. Ratios use basis points (`_bps`, $10\,000 = 100.00\%$), durations use `_us` or `_ms`, and sizes use `_bytes`.
3. **Deterministic Field & Collection Order:**
   - Map-valued fields use `BTreeMap` (never `HashMap`) so identical domain states serialize byte-for-byte identically across runs.
4. **Persisted Wire Lock (`TAU-P001`):**
   - All public `--json` / `--jsonl` payload structs carry `#[tauten::persisted]`. Any accidental field rename, type change, or enum variant deletion fails `cargo-tauten check` against `tauten-persisted.lock` unless accompanied by an explicit `schema_version` bump and lock update.

### 3.3 `collet-tui` (Tier 1 — Pure Reducer, `CellGrid` Diffing & Proved Layout Math)

`collet-tui` provides a ~1,200-SLOC purpose-built terminal presentation kernel shared across `gauge`, `seam`, and `stride`:

1. **Pure Reducer Contract:**
   - Interactive instruments implement a pure state transition function `(State, InputEvent) -> (State, ActionBatch)`. Rendering is a read-only projection `(&State, ViewportGeom, &SemanticTokens, &mut CellGrid) -> CursorPlacement` (never mutating domain state during paint).
2. **Index-Free `Cell` & `CellGrid` Double Buffer:**
   - Each `Cell` stores an inline UTF-8 grapheme (`InlineGrapheme`, up to 12 bytes inline with arena spill index for longer ZWJ sequences), packed `Style` (`Color`, modifiers), and `CellWidth::{Narrow, WideLead, WideContinuation}`.
   - Writing a narrow glyph over either half of a 2-column glyph automatically clears both cells to spaces first, preventing CJK/emoji ghost artifacts on split-pane dividers.
   - All coordinates go through total `.get(col, row)` / `.set(col, row, cell)` methods; out-of-bounds writes are total no-ops (zero panicking slice indexing).
3. **Row-Damage Diffing & `DECSET 2026` Synchronized Output:**
   - `diff_frames(prev: &CellGrid, next: &CellGrid, tier: ColorTier, out: &mut Vec<u8>)` emits minimal cursor jumps and SGR deltas only for dirty spans, bracketed in `\x1b[?2026h` (begin synchronized update) and `\x1b[?2026l` (end synchronized update). Every frame flushes in a single edge `write_all` syscall—zero flicker over WSL2, SSH, or `tmux`.
4. **Dual Surface Modes (`AltScreen` vs `InlineDrawer`):**
   - `SurfaceMode::AltScreen`: Full-terminal `\x1b[?1049h` canvas used by `gauge` and `seam`.
   - `SurfaceMode::InlineDrawer { height: u16 }`: Reserves `height` rows directly beneath the active shell prompt using relative cursor movements (`\r`, `\x1b[K`, `\x1b[<N>A`) without entering alternate screen—powering `stride`'s `Ctrl-R` inline fuzzy history while keeping recent terminal output visible above the prompt.
5. **Pure `KeyDecoder` State Machine:**
   - Total byte-stream parser handling UTF-8 scalars, C0 control keys (`Ctrl-R`, `Ctrl-C`, `Ctrl-W`, `Ctrl-U`), xterm CSI sequences, SS3 function keys (`F1`–`F12`), mouse wheel scroll (`SGR 1006`), bracketed paste (`200~`/`201~`), and Kitty CSI-u disambiguated modifiers.
6. **Proved Layout Kernel (`cut`, `columns`, `viewport`):**
   - `cut::fit_front`, `cut::fit_middle`, `cut::fit_back`: Truncates text to `max_cols` with `…` (`1` cell) while preserving grapheme boundaries and proved `rendered_width <= max_cols`.
   - `columns::apportion_table`: Deterministic column solver (fixed + minimum + flex weights with victim shrinking, modeled on `writfold-cells::row`) ensuring column widths + separators never exceed `viewport.cols`.
   - `viewport::clamp_scroll`: Total scroll-offset and cursor clamping under dynamic row count and `SIGWINCH` resizes.

### 3.4 Pure Instrument Domain Crates (Tier 2)

Wave 2 Admission RFCs (`0002`, `0003`, `0004`) will specify internal module APIs in detail within these locked crate boundaries:

- **`crates/collet-proc` (`gauge` domain):**
  - Identity: `ProcessRef { pid: NonZeroU32, start_ticks: u64 }` so recycled PIDs are never conflated across samples or targeted by stale signal actions (matching `alder-proc`'s PS2 identity discipline).
  - Total parsers for `/proc/<pid>/{stat,status,cmdline,io,cgroup}`, `/proc/{stat,meminfo,loadavg,uptime}`, `/proc/pressure/{cpu,memory,io}`, and `/sys/fs/cgroup/**/{cpu.stat,memory.current,memory.max,io.stat,pids.current}`. Missing files or mid-scan vanishing PIDs map to typed `Absent`/`Gone` states, never errors that drop a frame.
  - Monotonic clamped rate engine (`rates_between(prev, curr, dt_us)`), cycle-breaking parent-child tree builder, lightweight grove/container cgroup classifier (recognizing Alder `groves`, rootless Podman `libpod-*`, Docker, and systemd user scopes without D-Bus or Podman socket calls), and `gauge`'s TUI/`--summary`/`--json` views.
- **`crates/collet-diff` (`seam` domain):**
  - Arena line interner + Histogram diff (with Patience/Myers fallback on high-frequency token plateaus) + bounded-budget Myers word/grapheme intraline diff.
  - Unified git diff / patch stream parser (supporting renames, binary headers, mode changes, and streaming `git diff | seam` input).
  - Virtualized split & unified row projection (computing cell rows only for the visible `Viewport`, keeping per-frame render time $<0.5\text{ ms}$ even on 50,000-line diffs), file-tree & hunk navigation reducer, and `--json` diff summary/hunk output.
- **`crates/collet-index` (`stride` domain):**
  - Priority-ordered prompt segment layout (`cwd`, `git`, `gripsack`, `grove`, `cmd_duration`, `exit_status`) proved never to exceed terminal column budget.
  - Pre-persistence secret redaction & exclusion engine (`ignorespace`, `AWS_SECRET_ACCESS_KEY`, GitHub `ghp_*`/`github_pat_*`, `Bearer `, inline `TOKEN=`/`PASSWORD=`/`SECRET=` assignments) so sensitive credentials never touch SQLite WAL pages.
  - Smith-Waterman / Nucleo-style affine-gap fuzzy matcher (ASCII byte fast-path + Unicode char fallback) combined with recency-decayed frequency, CWD prefix affinity, grove/session affinity, and exit-0 boost.
  - `#[tauten::persisted]` SQLite history ADTs (`HistoryEntry`, `DirectoryStat`, `PrefixSuggestionSnapshot`) and `<20 µs` zero-allocation prefix lookup over an in-memory sorted prefix table shared with `libstride.so`.

### 3.5 `io/collet-tty` (Tier 3 — Shared `/dev/tty` Synchronous Edge Adapter)

Interactive terminal tools routinely break when `stdin` or `stdout` is redirected:
- `git diff | seam` redirects `stdin` (`fd 0`) to a pipe while user navigation keys arrive on `/dev/tty`.
- `selected="$(stride search --inline)"` redirects `stdout` (`fd 1`) to Bash command substitution while the inline fuzzy drawer must paint to and read keys from `/dev/tty`.

`io/collet-tty` (~200 SLOC, `#![forbid(unsafe_code)]`, built on `rustix` `termios` + `fs` + `event::poll`) solves this once for all three binaries:
1. Opens `/dev/tty` explicitly (`O_RDWR | O_CLOEXEC`) for interactive sessions, leaving `stdin` free for piped data and `stdout` free for captured machine/selection output.
2. Enforces an RAII `#[tauten::must_finish]` `TtyGuard` that restores original `termios`, cursor visibility, bracketed paste, mouse reporting, and `AltScreen` / `InlineDrawer` region on clean exit.
3. Polls `/dev/tty` alongside a `SIGWINCH` self-pipe (`signal-hook` / `rustix::pipe`) with zero background threads (`deny_join_handle_drop = true`).

---

## 4. Tauten 2.1 (`v2.1.0`) & Lean 4 Verification Architecture

Collet adopts the exact **Tauten 2.1 (`v2.1.0`) + Lean 4 + `TautenMachine.Calibrate` + native differential execution** pipeline established in `cadence` and `writfold`.

### 4.1 Workspace `tauten.v2.toml` Policy

```toml
# Tauten v2.1.0 architectural boundary & structural budget policy for Collet.
# Source attributes (#[tauten::startup], #[tauten::persisted], #[tauten::must_finish],
# #[tauten::refined]) own entrypoints, persisted roots, linear protocols, and Sovel refinements.

# --- Tier 0 & Tier 1: Shared Pure Crates (effects = []) ---

[components.collet_term]
match = ["collet_term"]
effects = []
allowed_deps = []

[components.collet_schema]
match = ["collet_schema"]
effects = []
allowed_deps = []

[components.collet_tui]
match = ["collet_tui"]
effects = []
allowed_deps = ["collet_term"]

# --- Tier 2: Pure Instrument Domain Crates (effects = []) ---

[components.collet_proc]
match = ["collet_proc"]
effects = []
allowed_deps = ["collet_term", "collet_schema", "collet_tui"]

[components.collet_diff]
match = ["collet_diff"]
effects = []
allowed_deps = ["collet_term", "collet_schema", "collet_tui"]

[components.collet_index]
match = ["collet_index"]
effects = []
allowed_deps = ["collet_term", "collet_schema", "collet_tui"]

# --- Tier 3: Shared Synchronous TTY Edge Adapter ---

[components.collet_tty]
match = ["collet_tty"]
effects = ["fs.read", "fs.write", "env"]
allowed_deps = ["collet_term", "collet_tui"]

# --- Tier 4: Deployable Edge Binaries & Bash Loadable Builtin ---

[components.gauge]
match = ["gauge"]
effects = ["fs.read", "fs.write", "clock", "env", "process"]
allowed_deps = ["collet_term", "collet_schema", "collet_tui", "collet_proc", "collet_tty"]

[components.seam]
match = ["seam"]
effects = ["fs.read", "fs.write", "clock", "env"]
allowed_deps = ["collet_term", "collet_schema", "collet_tui", "collet_diff", "collet_tty"]

[components.stride]
match = ["stride"]
effects = ["fs.read", "fs.write", "clock", "env"]
allowed_deps = ["collet_term", "collet_schema", "collet_tui", "collet_index", "collet_tty"]

[components.stride_builtin]
match = ["stride_builtin"]
effects = ["fs.read", "clock", "env", "unsafe", "ffi"]
allowed_deps = ["collet_term", "collet_index"]

# --- Dev Conformance Package ---

[components.collet_tests]
match = ["collet_tests"]
effects = []
allowed_deps = [
    "collet_term",
    "collet_schema",
    "collet_tui",
    "collet_proc",
    "collet_diff",
    "collet_index",
]

[protocol]
deny_join_handle_drop = true
deny_extern_c_unwind = true

[startup]
enabled = true
strict_ambient = true
deny_test_mocks_in_prod = true

[persisted]
lock_file = "tauten-persisted.lock"

[modules]
cycle_warn_lines = 10000
cycle_warn_share = 0.50
require_component_coverage = true

[structure]
# Greenfield budgets: tauten-structure-ratchet.toml starts empty and may only shrink.
max_cognitive_complexity = 20
max_nesting_depth = 4
max_file_prod_sloc = 500
max_struct_fields = 12
max_enum_variants = 16
max_inherent_methods = 16
deny_panics = true
deny_indexing = true
allow_expect = false
ratchet_file = "tauten-structure-ratchet.toml"
```

### 4.2 Startup Capabilities, Linear Completion & Persisted Schema Locks

1. **Strict Startup Capabilities (`TAU-S050` / `TAU-S051`):**
   - Only `#[tauten::startup]` functions in `bins/{gauge,seam,stride}/src/main.rs` read `std::env` and mint `tauten::cap::{WallClock, MonotonicClock, ReadDir, WriteDir}` capabilities. Downstream edge helpers receive narrow capabilities explicitly rather than reaching into ambient authority.
2. **Linear Must-Finish Guards (`#[tauten::must_finish]`):**
   - Applied to `TtyGuard` (terminal mode restoration) and `stride`'s SQLite WAL write transaction wrapper (`WalTx`), guaranteeing at compile time that no control-flow path drops an uncommitted transaction or leaves raw mode active.
3. **Persisted & Wire Schema Locking (`TAU-P001`):**
   - `#[tauten::persisted]` decorates `stride`'s SQLite WAL records in `collet-index` (`~/.local/share/collet/stride-v1.sqlite`, regular file check, `PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;`) and all public `--json` envelopes in `collet-schema` / Tier 2 crates. Startup and persisted markers live exclusively in Rust source attributes, never duplicated in `tauten.v2.toml`.

### 4.3 Lean 4 Proofs, Axiom Audit, Sovel Bridge & Differential Execution

Collet's formalization splits cleanly into two Lake packages verified inside `ghcr.io/tauten-dev/tauten-lean:v2.1.0`:

1. **`lean/` (`collet-calculus`):**
   - Pure Lean 4 formalizations in `lean/Collet/{Term,Tui,Proc,Diff,Index}.lean`.
   - Builds the native zero-dependency executable **`collet-calc`** (`lean/.lake/build/bin/collet-calc`) with deterministic subcommands:
     - `collet-calc term ...` (sanitization, display width, Readline `\x01/\x02` visible column count)
     - `collet-calc tui ...` (`cut` front/middle/back, table column apportionment, viewport scroll clamping)
     - `collet-calc proc ...` (monotonic tick/byte rate deltas, cgroup attribution partition, cycle-free tree order)
     - `collet-calc diff ...` (edit script application, patch round-trip, hunk cursor & split-row bounds)
     - `collet-calc index ...` (secret redaction, fuzzy score bounds, decayed frecency ranking)
2. **`proofs/` (`collet-proofs`):**
   - `bash proofs/emit.sh` runs `cargo-tauten emit-lean` inside `ghcr.io/tauten-dev/tauten-cli:v2.1.0` across all pure crates (`collet-term`, `collet-tui`, `collet-proc`, `collet-diff`, `collet-index`) and snapshots their Sovel `#[tauten::refined]` predicates into `proofs/Audit/Refinements.lean`.
   - `proofs/Audit/Bounds.lean` proves that the Lean domain laws satisfy every emitted Rust refinement predicate **and** proves `first_invalid_rejected` (concrete out-of-range values evaluate to `false`, ruling out trivially permissive `true` predicates).
   - `proofs/Audit.lean` performs two compile-time kernel checks in a single session:
     1. **Axiom Audit (`Lean.collectAxioms`):** Every registered theorem must depend **only** on `[propext, Classical.choice, Quot.sound]` — **zero `sorry`**, **zero `native_decide`**, **zero `ofReduceBool`**.
     2. **Mutation Calibration (`TautenMachine.Calibrate`):** `runCalibration` injects well-typed semantic perturbations into the proved Lean functions to verify that the theorem suite is non-vacuous and catches real bugs (`failures = 0`).
3. **`tests/lean_differential.rs`:**
   - Executes deterministic edge-case corpora and `proptest` property generators simultaneously through Rust's pure crates and `lean/.lake/build/bin/collet-calc`, failing `cargo test` on any single-bit divergence.

### 4.4 The Anti-Tautology Rule & Baseline Proof Obligations

> **Anti-Tautology Charter:** Never prove a mirror spec (`theorem foo_spec : foo x = copy_of_foo x`). Every Lean 4 theorem in Collet must state an **algebraic law, conservation property, monotonicity relation, round-trip inverse, security non-leakage property, or geometric bound** that is strictly simpler to read than the implementation and would fail under realistic off-by-one, overflow, or state-corruption bugs.

| Module | Required Non-Tautological Proof Obligations |
| :--- | :--- |
| **`Collet.Term`** | 1. **Escape Non-Injection:** `sanitize s` contains zero C0/C1/ESC/bidi-override codepoints.<br>2. **Prompt Visible-Width Invariance:** Stripping `\x01...\x02` blocks from `PromptBuilder` output yields exact accumulated display width `w`, and every ESC byte lies strictly inside a balanced, non-nested `[\x01, \x02]` span. |
| **`Collet.Tui`** | 1. **Cut Width Soundness & Prefix/Suffix Fidelity:** `width (cut mode maxCols s) ≤ maxCols`, and when `width s ≤ maxCols`, `cut mode maxCols s = s`.<br>2. **Column Apportionment Conservation:** Sum of allocated table columns + gutters $\le \text{viewportCols}$, and every visible column keeps its declared minimum width whenever $\sum \text{mins} \le \text{viewportCols}$.<br>3. **Viewport Scroll Bounds:** `clampScroll` keeps `cursor ∈ [offset, offset + height)` for all non-empty lists and `height ≥ 1`. |
| **`Collet.Proc`** *(Wave 2 RFC-0002)* | 1. **Monotonic Clamped Rate Calculus:** Decreasing or wrapped kernel counters yield `0` (never negative or $> 100\% \times N_{\text{cores}}$ overflow); rate is monotone in $\Delta \text{ticks}$ and antitone in $\Delta t$.<br>2. **Exact Attribution Partition:** Every `ProcessRef` in a snapshot maps to **exactly one** `GroupKey` (`Grove`, `Scope`, or `Host`), and summed group usage equals total snapshot usage.<br>3. **Acyclic Tree Projection:** Parent map with self-loops or recycled-PID cycles projects to a finite forest containing every live process exactly once. |
| **`Collet.Diff`** *(Wave 2 RFC-0003)* | 1. **Edit-Script Round-Trip Soundness:** Applying `diff old new` to `old` produces `new` (`apply (diff old new) old = some new`), and `apply (invert (diff old new)) new = some old`.<br>2. **Identity & Minimal Empty Diff:** `diff xs xs` emits zero `+`/`-` edits.<br>3. **Hunk Navigation & Split Alignment Bounds:** `nextHunk`/`prevHunk` preserve valid hunk indices; every split row pairs left/right cells whose widths sum exactly to `paneCols`. |
| **`Collet.Index`** *(Wave 2 RFC-0004)* | 1. **Secret Redaction Idempotence & Non-Leakage:** Matched credential spans are replaced prior to storage (`redact (redact cmd) = redact cmd`, and `containsSecretPattern (redact cmd) = false`), while `ignorespace` commands return `PersistDecision.drop`.<br>2. **Frecency Decay & Monotonicity:** Score increases monotonically on new execution, decays antitonicity with age, and preserves deterministic total tie-breaking.<br>3. **Prefix Suggestion Soundness:** Every ghost-text suffix `sug` returned for buffer `buf` satisfies `isPrefixOf buf (buf ++ sug)` and never returns a redacted/dropped entry. |

---

## 5. Packaging, Dual-Home & Alder Linux Integration Model

Collet's **Dual-Home Guarantee** requires first-class ergonomics on both standalone Linux/WSL2 machines and Alder Linux's immutable `bootc` desktop.

### 5.1 Binary Artifacts & `libstride.so` C ABI Strategy

Each Collet release produces two Linux `x86_64` tarballs:

1. **`collet-vX.Y.Z-x86_64-unknown-linux-musl.tar.gz`** containing **`gauge`**, **`seam`**, and **`stride`**:
   - Compiled with `--target x86_64-unknown-linux-musl` and `RUSTFLAGS="-C target-feature=+crt-static"`.
   - Verified in CI with `! readelf -l "$bin" | grep -q INTERP` (zero dynamic interpreter, zero host glibc or system shared-library dependencies; SQLite is statically compiled into `stride` via `rusqlite`'s `bundled` amalgamation).
   - Runs identically on Ubuntu, Debian, Fedora, Arch, Alpine, SSH servers, WSL2, and Alder Linux.
2. **`libstride-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz`** containing **`libstride.so`**:
   - Bash's `enable -f /path/to/libstride.so stride` loads plugins via `dlopen()` into the running `/bin/bash` process and resolves Bash/Readline globals (`rl_line_buffer`, `rl_point`, `rl_end`, `find_variable`, `bind_keyseq`) from the host `bash` symbol table. A `dlopen`-loaded plugin for a glibc-linked `bash` **must** be an `x86_64-unknown-linux-gnu` `cdylib`, not static musl.
   - **ABI Portability Rules:**
     1. Compiled against a **glibc `2.28` sysroot floor** (matching `dotfiles/gripsack.toml`'s `[tools.cli-conda]` baseline—compatible with Ubuntu 20.04+, Debian 11+, RHEL 8+, Fedora 40+, Arch, and Alder Fedora 45).
     2. **Zero external `.so` dependencies** beyond `libc.so.6` / `libdl.so.2`: all Rust crates (`collet-term`, `collet-index`) link statically into `libstride.so`. Verified in CI via `readelf -d libstride.so | grep NEEDED`.
     3. **Clean-Room MIT FFI Boundary:** `bins/libstride` defines only the minimal `#[repr(C)]` Bash 5.x (`5.1` / `5.2` / `5.3`) loadable-builtin descriptors (`struct builtin`, `WORD_LIST`, `EXECUTION_FAILURE`/`EXECUTION_SUCCESS`) and dynamic `dlsym(RTLD_DEFAULT, ...)` symbol lookups—vendoring zero GPL Bash C headers into the MIT repo while remaining 100% license-compatible when loaded into GPLv3 Bash at runtime.
     4. **Symbol Isolation & No-Unwind Safety:** Linked with a version script exporting **only** `stride_struct` and `stride_builtin` (`local: *;`), `[profile.release] panic = "abort"`, and Tauten `deny_extern_c_unwind = true`.
   - **Graceful Degradation Guarantee:** If `enable -f .../libstride.so stride` fails (e.g., inside an Alpine musl container, on Bash `< 5.1`, or when `libstride.so` is not installed), `stride init bash` silently falls back to pure `stride` static-musl mode: the `<2 ms` prompt and `Ctrl-R` inline fuzzy history continue working at 100% functionality; only live per-keystroke ghost-text is omitted.

### 5.2 Honest Analysis: Alder Linux Read-Only Host + Podman `groves`

In Alder Linux (`alderlinux/alder`):
- The host OS is an immutable Fedora `bootc` image (`image/Containerfile`) with read-only `/usr` and **no package manager** (`dnf` and `rpm-ostree` are removed in the `release` stage).
- Interactive development takes place inside **groves** (`crates/groves-core/src/spec.rs`): rootless Podman containers (Ubuntu, Fedora, Arch, Debian, etc.) created with:
  - `--pid host`, `--network host`, `--ipc host`, `--userns keep-id:size=65536`;
  - The container's **own** root filesystem (`/usr/bin` inside a grove is Ubuntu's or Arch's `/usr/bin`, not Alder's);
  - The host root bind-mounted at **`/run/host`**;
  - By default (`own_home = true`), an **isolated per-grove `$HOME`** at `~/Groves/<name>` (with `~/Projects` shared into `~/Groves/<name>/Projects`), plus `CONTAINER_ID=<name>` and `DISTROBOX_HOST_HOME=<host-home>`.

We evaluated three packaging models against this exact container topology:

| Candidate Model | Failure Mode / Trade-Off | Verdict |
| :--- | :--- | :---: |
| **1. `gripsack`-only inside groves** | Tools are missing on the Alder host terminal (`alder-terminal` outside a grove), and because each grove defaults to `own_home = true` (`~/Groves/<name>`), a user's host `~/.local/share/gripsack` is not visible inside groves—requiring redundant per-grove installation and leaving fresh groves bare on first boot. | **Rejected** |
| **2. Host `/usr/bin` only + adding `/run/host/usr/bin` to grove `PATH`** | Appending `/run/host/usr/bin` wholesale to a grove's `PATH` exposes thousands of dynamically linked Fedora 45 host binaries that crash against Ubuntu/Arch `/lib64` or shadow container tooling. | **Rejected** |
| **3. Hybrid Base-Image Static Binaries + Narrow `groves-init` Projection + `gripsack` Override** | Alder's `Containerfile` ships static musl `gauge`, `seam`, `stride` in `/usr/bin` (and `/usr/lib64/bash/libstride.so`). Inside groves, `groves-init` links **only** curated static-musl host instruments into `/usr/local/bin/{gauge,seam,stride} -> /run/host/usr/bin/{gauge,seam,stride}` (if absent). Any `gripsack` prefix inside a grove prepends `~/.local/share/gripsack/current/bin` ahead of `/usr/local/bin`, overriding cleanly. | **Adopted** |

#### How Each Instrument Behaves Across Host & Groves Under Model 3

1. **`gauge`:** Because Alder groves run with `--pid host` (`groves-core::spec::CONTRACT`), `gauge` works both from the Alder host terminal and from inside any grove. When `CONTAINER_ID` is set (inside a grove), `gauge` highlights that grove's badge and supports a single-key `g` toggle between *"All Machine Processes (grouped by grove)"* and *"Current Grove Only"*. On standalone Linux/WSL2 without groves, the column shows concise systemd unit / cgroup slices (`user.slice`, `docker`, `podman`) with zero empty Alder chrome.
2. **`seam`:** Static musl binary works identically on the Alder host, inside `~/Groves/<name>/Projects/...` in any distro's grove, and on WSL2—opening diffs in `<10 ms` without needing `git` or Node/Zig runtimes installed in the container.
3. **`stride` + `libstride.so`:**
   - Prompt automatically renders `grove:<CONTAINER_ID>` (when `CONTAINER_ID` + `container=podman` or grove cgroup is present) alongside `gripsack:<env>` (when `GRIPSACK_ENV` / active prefix is detected), staying completely invisible when absent.
   - History database defaults to `$XDG_DATA_HOME/collet/stride-v1.sqlite` (per-grove isolation when `own_home = true`, or opt-in shared history via `STRIDE_DB="$DISTROBOX_HOST_HOME/.local/share/collet/stride-v1.sqlite"` since SQLite WAL safely coordinates concurrent local writers on the same kernel filesystem!).
   - `libstride.so` built against the glibc `2.28` baseline loads cleanly via `/run/host/usr/lib64/bash/libstride.so` in Ubuntu, Debian, Fedora, and Arch groves alike, and falls back gracefully on Alpine musl.
4. **Standalone Workstation (`dotfiles/gripsack.toml`):**
   - `collet` replaces `htop`/`bottom`/`procs`, `hunk`, `starship`, `atuin`, and `flyline` in `gripsack.toml`:
     ```toml
     collet = { github = "collet-dev/collet", version = "v0.1.0", asset = "collet-*-x86_64-unknown-linux-musl.tar.gz", bin = ["gauge", "seam", "stride"] }
     libstride = { github = "collet-dev/collet", version = "v0.1.0", asset = "libstride-*-x86_64-unknown-linux-gnu.tar.gz", bin = [] }
     # [files]
     "~/.local/lib/bash/libstride.so" = { tool = "libstride", path = "libstride.so" }
     ```

---

## 6. Architectural Decision Log & Explored Alternatives

These five foundational decisions are normative. Refining or reversing any of them requires a numbered ADR in `docs/decisions/` (see [docs/decisions/README.md](../decisions/README.md)).

### D1: Single Monorepo (`collet-dev/collet`) vs Multi-Repo per Tool
- **Decision:** Keep `gauge`, `seam`, `stride`, all shared pure crates, `tauten.v2.toml`, and the Lean 4 proof harness in one Cargo workspace (`collet-dev/collet`).
- **Rejected Alternative:** Separate repositories (`gauge-rs`, `seam-rs`, `stride-rs`) sharing published crates or git submodules.
- **Why:** Grapheme width sanitization (`collet-term`), damage-diffed `DECSET 2026` terminal frames (`collet-tui`), `/dev/tty` raw-mode lifecycle (`collet-tty`), schema-locked `--json` envelopes (`collet-schema`), and the `TautenMachine.Calibrate` + `collet-calc` differential harness would either be duplicated 3 times or suffer cross-repo version skew. One monorepo proves shared invariants once and ships one atomic release tag.

### D2: Separate Single-Purpose Binaries (`gauge`, `seam`, `stride`) vs BusyBox Multi-Call Binary
- **Decision:** Compile three separate static `musl` executables (`gauge`, `seam`, `stride`) plus `libstride.so`.
- **Rejected Alternative:** A single `collet` multi-call binary invoked via `argv[0]` symlinks (`gauge -> collet`).
- **Why:**
  1. **Startup Latency & Page Fault Footprint:** `stride prompt` runs on **every single `Enter` keypress in Bash** (`<2 ms` hard budget). Linking `gix-*` pack/ODB decompression (`seam`) and `/proc`+cgroup machinery (`gauge`) into `stride`'s binary bloats executable pages and icache footprint on WSL2.
  2. **Least-Privilege Effect Isolation:** Under `tauten.v2.toml`, `stride` is statically proved free of `"process"` effects (`0 forks`), whereas `gauge` requires `"process"` for `pidfd` signaling. Separate binaries preserve tight per-binary MIR effect caps.
  3. **Independent Packaging:** Users on an SSH box can copy a single 1.5 MB static `seam` or `gauge` binary without installing shell history SQLite machinery.

### D3: Dual-Mode TTY + Schema-Locked `--json` in Bash vs Custom Structured Shell (Nushell-Style)
- **Decision:** Stay 100% native to **Bash 5.x** interactively while equipping every Collet binary with deterministic, `#[tauten::persisted]`-locked `--json` / `--jsonl` output.
- **Rejected Alternative:** Building or adopting a custom non-POSIX structured-pipeline shell to replace Bash.
- **Why:** Every agent harness, `.envrc` (`direnv` + `gripsack`), container entrypoint, SSH session, and POSIX script speaks Bash. Replacing Bash breaks universal muscle memory and ecosystem compatibility; pairing fast interactive Bash (`stride`) with schema-locked `--json` output composed via `jq`, Python/Polars, or `nu -c` delivers structured data pipelines with zero shell friction.

### D4: Permanent Exclusion of Coreutils & `sed`/`awk` DSL Fusion ("Borrowed Giants")
- **Decision:** Permanently exclude file search, regex replacement, directory listing, JSON querying, and `sed`/`awk` replacement DSLs from Collet.
- **Rejected Alternative:** Adding a unified Rust `sed`+`awk` stream-transformation tool or rewriting `ls`/`cat`/`find`/`grep`.
- **Why:** `ripgrep`, `fd`, `sd`, `jq`, `eza`, and `bat` are already mature, SIMD-optimized native tools with zero architectural gap. Inventing a bespoke `sed`/`awk` DSL creates an unbounded language surface nobody's muscle memory or LLM agents know, violating Tier 1 Admission Criterion 3 (bounded, formally verifiable core).

### D5: Custom Pure `collet-tui` + `rustix` `/dev/tty` (`collet-tty`) vs `ratatui` + `crossterm`
- **Decision:** Build a compact, zero-panic pure `CellGrid` & layout kernel (`collet-tui`, ~1,200 SLOC) paired with a ~200-SLOC `rustix` `/dev/tty` synchronous driver (`io/collet-tty`), rather than pulling `ratatui` + `crossterm`.
- **Rejected Alternative:** `ratatui` (`0.29`) + `crossterm` (`0.28`/`0.29`).
- **Why:**
  1. **`/dev/tty` Decoupling for Piped `stdin` & Captured `stdout`:** `seam` reads piped diffs on `stdin` while reading keys from `/dev/tty`; `stride` (`Ctrl-R`) writes its selected command to captured `stdout` while rendering an **inline non-alt-screen drawer** to `/dev/tty`. `collet-tty` + `collet-tui`'s native `SurfaceMode::{AltScreen, InlineDrawer}` models both cleanly without fighting full-screen `Terminal<CrosstermBackend<Stdout>>` assumptions or background event-reader threads (`TAU-A020`).
  2. **Tauten Structural & Verification Purity:** `collet-tui` is 100% index-free (`deny_indexing = true`, `deny_panics = true`), unifies styles directly over `collet-term::SemanticTokens`, and keeps layout functions (`cut`, `apportion_table`, `clamp_scroll`) small enough for direct Lean 4 formalization and `collet-calc` differential testing (following `writfold-cells`).

---

## 7. Wave 2 Handoff Contract for Parallel Tool Admission Architects

The three Wave 2 tool-specific Admission RFCs may proceed immediately in parallel against the interfaces locked in this document:

| RFC Path | Tool | Pure Domain Crate | Edge Target(s) | Lean Module & `collet-calc` Subcommand |
| :--- | :--- | :--- | :--- | :--- |
| `docs/rfcs/0002-gauge-process-observatory.md` | **`gauge`** | `crates/collet-proc` | `bins/gauge` | `lean/Collet/Proc.lean` · `collet-calc proc ...` |
| `docs/rfcs/0003-seam-diff-pager.md` | **`seam`** | `crates/collet-diff` | `bins/seam` | `lean/Collet/Diff.lean` · `collet-calc diff ...` |
| `docs/rfcs/0004-stride-shell-companion.md` | **`stride`** | `crates/collet-index` | `bins/stride`, `bins/libstride` | `lean/Collet/Index.lean` · `collet-calc index ...` |

Each Wave 2 RFC must satisfy all 6 sections mandated by [docs/tier-1-admission.md](../tier-1-admission.md#4-required-sections-in-every-tool-admission-rfc), declare its `#[tauten::persisted]` `--json` schema types (and SQLite WAL schema for `stride`), list its exact Sovel `#[tauten::refined]` types and non-tautological Lean 4 theorems, and derive a crisp milestone implementation issue breakdown (`M1` for `gauge`, `M2` for `seam`, `M3` for `stride`).
