# RFC-0003: `seam` — Native Rust Git Diff Reviewer & Streaming Terminal Pager

- **Status:** Proposed (Wave 2 Tier 1 Instrument Admission)
- **Date:** 2026-12-30
- **Instrument:** `seam` (`crates/collet-diff` + `bins/seam` + `lean/Collet/Diff.lean`)
- **Replaces:** `hunk`, `tuicr`, `delta` + `less -FRX` pipelines, and legacy diff pagers
- **Upstream Baseline:** [RFC-0001: Monorepo Architecture](0001-monorepo-architecture.md) · [Tier 1 Tool Admission Charter](../tier-1-admission.md)
- **Amended by:** [RFC-0015](0015-loop-cut-ownership-charter.md) (§1.3 item 5: `seam`, not `bat`, is the one-shot printer)
- **Target Milestone:** `M2: seam (Diff Reviewer & Pager)` (Milestone #3)

---

## 1. Admission Qualification, Problem Statement & Non-Goals

### 1.1 Tier 1 Admission Charter Evaluation

Per [docs/tier-1-admission.md](../tier-1-admission.md#1-admission-criteria), a Tier 1 instrument must satisfy at least two of the three admission bars. `seam` satisfies all three:

1. **Real Upstream Gap & Runtime Bloat:**
   - **TypeScript / Zig TUI diff viewers (`hunk`):** Ship a ~60–110 MiB Bun/Node + Zig runtime bundle, pay `45–180 ms` cold-start tax on native Linux and `120–400 ms` across WSL2 filesystem boundaries, cannot compile to a single reproducible `<2.5 MiB` static `x86_64-unknown-linux-musl` binary, and provide zero schema-locked `--json` diff telemetry.
   - **Subprocess-heavy Rust TUI reviewers (`tuicr`, `gitui` diff views):** Routinely spawn external `git` subprocesses per file or status refresh (triggering WSL2 `fork`+`exec` latency spikes) or eagerly materialize formatted `Vec<Line>` buffers across whole diffs (causing $O(N)$ memory growth and frame drops on 50,000+ line diffs).
   - **One-way ANSI filter + legacy pager (`delta | less -FRX`):** Once `delta` flattens a unified diff into raw ANSI escape bytes, `less` loses all semantic structure. It cannot dynamically toggle **Split vs. Unified** layout, cannot reflow on `SIGWINCH`, cannot show a collapsible **Changed Files** sidebar with `+N −M` stats, cannot jump structurally across hunks/files without brittle regex scraping, cannot expand elided unchanged context in place, and cannot yank a clean patch hunk without capturing gutter line numbers or split-pane columns. Meanwhile `delta` links `syntect` (~8–15 MiB serialized Sublime syntax packs + regex backtracking overhead).
2. **High-Leverage Collet & Alder Stack Coherence:**
   - Reuses `collet-term` for mandatory untrusted escape and **Trojan Source bidirectional override (`U+202A..U+202E`, `U+2066..U+2069`) sanitization**—a critical security requirement when reviewing external patches and pull requests—alongside shared Collet, Alder Design Language v3, and Strop semantic tokens.
   - Reuses `collet-tui`'s index-free `CellGrid` double buffer and `DECSET 2026` synchronized frame updates for zero-tear split-pane rendering across Alacritty, Ghostty, Windows Terminal (WSL2), Alder Terminal, `tmux`, and SSH.
   - Reuses `io/collet-tty`'s explicit `/dev/tty` session handle so `git diff | seam`, `gh pr diff 42 | seam`, and `rg -n pattern | seam` read piped `stdin` non-blockingly while reading interactive keystrokes from `/dev/tty`.
   - Ships as a `<2.5 MiB` static `musl` binary that runs identically on standalone Linux/WSL2 (`gripsack.toml`) and inside rootless Podman `groves` on Alder Linux—even in minimal containers where `git`, `less`, Node, or Zig are not installed.
3. **Bounded, Formally Verifiable Core:**
   - Line-level edit scripts, hunk coalescing, bounded intraline alignment, synchronized split-row pairing, prefix-sum virtualized row indexing, and viewport cursor clamping form a compact, finite algebra verified with Tauten 2.1 (`effects = []`, `#![forbid(unsafe_code)]`, `deny_panics = true`, `deny_indexing = true`) and non-tautological Lean 4 theorems (`lean/Collet/Diff.lean` + `collet-calc diff` differential execution).

### 1.2 Daily Workflows Served

`seam` unifies four daily read-only inspection workflows in one `<10 ms` instrument:

| Workflow | Invocation Examples | Behavior |
| :--- | :--- | :--- |
| **1. Zero-Fork Git Diff Reviewer** | `seam`<br>`seam --staged`<br>`seam HEAD~1`<br>`seam main..feature`<br>`seam main...feature -- crates/` | Reads `.git` ODB, commit trees, `.git/index` stat-cache, and worktree files **in-process** via surgical read-only `gix-*` crates (**0 subprocess forks**). Opens interactive Split/Unified TUI with Changed Files sidebar. |
| **2. Streaming Patch Reviewer** | `git diff -W | seam`<br>`gh pr diff 128 | seam`<br>`curl -fsSL .../fix.patch | seam` | Detects unified diff headers on piped `stdin`, renders the first interactive frame on `/dev/tty` within `<10 ms` as the first chunk arrives, and appends streamed files/hunks without background threads. |
| **3. Virtualized Code & Stream Pager** | `seam crates/collet-diff/src/lib.rs`<br>`seam old.toml new.toml`<br>`cargo test 2>&1 | seam` | Replaces `less -FRX` for daily file inspection, 2-file `--no-index` diffing, and long command output paging with line numbers, restrained 7-role lexical highlighting, SIMD `/` search, OSC 52 yank, and optional `-F`/`--quit-if-one-screen`. |
| **4. Schema-Locked Diff Telemetry** | `seam --json`<br>`seam HEAD~1 --json=full`<br>`git diff | seam --jsonl` | Emits deterministic, integer-only (`_bps`, `_bytes`, zero floats) `collet-schema` `seam.diff.v1` envelopes locked by `#[tauten::persisted]` (`TAU-P001`) for `jq` pipelines, CI checks, and AI coding agents. |

### 1.3 Explicit Non-Goals (Permanent Scope Guardrails)

To keep `seam` razor-sharp, fast, and formally verifiable, `seam` will **never** build:

1. **Zero Git Mutations or Porcelain Operations (`lazygit` / `tig` / `git add -p`):** `seam` is **strictly read-only** over `.git` and the worktree. It never stages hunks, modifies `.git/index`, discards worktree edits, commits, switches branches, rebases, or pushes. (Interactive hunk staging and editing belong to `strop`'s `Space g g` workflow.)
2. **Zero Text Editing or 3-Way Merge Resolution:** `seam` never mutates files on disk. Worktree conflict markers (`<<<<<<<`, `|||||||`, `=======`, `>>>>>>>`) are highlighted clearly when encountered, never edited in-tool.
3. **Zero Network Calls, GitHub/GitLab API Clients, or PR Comment Databases:** `"net"` is forbidden workspace-wide by `tauten.v2.toml`. `seam` composes cleanly with external CLI pipes (`gh pr diff | seam`) rather than embedding HTTP/GraphQL clients or SQLite review-comment tables.
4. **Zero Subprocess Filter / `textconv` Execution:** `bins/seam` is statically locked without the `"process"` effect (`0 forks`). Git `.gitattributes` external `filter` or `textconv` shell drivers are never executed; `seam` diffs raw ODB/worktree bytes and displays a quiet `[attr: external filter not run]` badge when `.gitattributes` declares one.
5. **Zero Overlap with Borrowed Giants (`bat`, `ripgrep`, `jq`):** `bat` remains the one-shot syntax-printing cat replacement; `ripgrep` remains the multi-file regex search engine; `jq` remains the JSON transformation DSL.

---

## 2. Algorithmic Foundation ("Shoulders of Giants") & Rendering Theory

### 2.1 Byte-Exact Line Model, Binary Guard & Arena Line Interner (`intern.rs`)

Diff correctness begins with a lossless byte model that never conflates line content, line terminators, or display sanitization:

1. **Byte-Exact `\n` Line Segmentation & Explicit EOF-Newline Bit:**
   - Following Git and `strop` (`strop-git::DiffLine`), a line break is strictly `0x0A` (`\n`). A `\r\n` sequence keeps its trailing `\r` (`0x0D`) attached to the line slice unless `--ignore-cr` or `-w` is active, making accidental CRLF line-ending regressions visibly inspectable (`^M` in `faint` ink) rather than silently erased.
   - Missing trailing newline (`\ No newline at end of file`) is modeled as an explicit `eof_newline: bool` field on each file side—**never** synthesized as fake patch text inside `DiffLine` content.
   - Non-UTF-8 file bytes remain lossless `&[u8]` slices inside the arena; UTF-8 lossy replacement (`U+FFFD`) and `collet-term::sanitize` control/bidi stripping occur strictly at display projection and JSON string serialization boundaries.
2. **O(1) Binary Detection Guard:**
   - Before line tokenization, `is_binary_blob(bytes: &[u8]) -> bool` scans only `&bytes[..bytes.len().min(8192)]` via SIMD `memchr::memchr(0, prefix)` (matching Git's `FIRST_FEW_BYTES = 8000` `buffer_is_binary` rule) alongside `.gitattributes` `-diff`/`binary` flags and patch `GIT binary patch` / `Binary files ... differ` headers.
   - Detected binary blobs bypass line interning and diffing completely ($O(1)$ time and $O(1)$ retained memory), producing `FilePayload::Binary { old_bytes: Option<u64>, new_bytes: Option<u64> }`.
3. **Deterministic Arena Hash-Consing (`LineInterner`):**
   - Stores both `old` and `new` file bytes in flat slice references (or a single contiguous `ByteArena` for streamed patches) and maps each unique line slice `&[u8]` (normalized according to `WhitespaceMode::{Exact, IgnoreTrailing, IgnoreAll}`) to a dense sequential `LineId(u32)` via a deterministic, fixed-seed 64-bit hash table (zero ambient OS entropy, preserving `effects = []`).
   - Subsequent line comparisons become single-cycle `u32 == u32` equality tests, and per-token frequency tables become flat `Vec<u32>` arrays indexed by `LineId.0` (zero pointer chasing).
   - **Hard Safety Cap:** Files exceeding `MAX_DIFF_LINES = 500_000` lines per side or `MAX_DIFF_BYTES = 64 MiB` per blob degrade deterministically to `FilePayload::TooLarge { old_bytes, new_bytes }` in diff mode (still browseable in raw virtualized `PlainText` pager mode), preventing unbounded allocation on multi-gigabyte generated artifacts.

### 2.2 Line-Level Diffing: Iterative Histogram Diff + Bounded Myers Fallback (`histogram.rs`)

#### Why Standard Myers ($O(ND)$) Degrades on Real Source Code

Eugene Myers's 1986 greedy shortest-edit-script (SES) algorithm treats every matching token identically. In block-structured code (Rust, Lean, C, TypeScript), closing delimiters (`}`), blank lines, and common keywords (`else {`, `return Ok(());`) appear dozens of times. Myers frequently anchors an LCS match on an incidental `}` between two unrelated functions, turning a clean whole-function addition into a shifted, interleaved edit across neighboring function bodies ("brace-shift noise").

#### Histogram Diff (`jgit` / `imara-diff` Lineage)

Bram Cohen's **Patience Diff** solved brace-shift noise by anchoring strictly on lines occurring *uniquely* (`freq == 1`) in both files via Longest Increasing Subsequence (LIS), but loses structural anchors whenever boilerplate signatures repeat twice (`freq == 2`). **Histogram Diff** (Shawn Pearce in `jgit`, adopted by `git diff --histogram` and refined in Rust by Pascal Kuthe's `imara-diff`) strictly generalizes Patience Diff:

```text
Algorithm: IterativeHistogramDiff(old: &[LineId], new: &[LineId]) -> Vec<EditOp>
──────────────────────────────────────────────────────────────────────────────────
1. Initialize explicit work stack: `stack.push(SlicePair { o: 0..old.len(), n: 0..new.len(), depth: 0 })`.
2. While `let Some(sub) = stack.pop()`:
   a. Strip common prefix (`old[o.start] == new[n.start]`) -> emit `Keep`.
   b. Strip common suffix (`old[o.end - 1] == new[n.end - 1]`) -> emit `Keep` (deferred).
   c. Base cases:
      - If `o.is_empty()` -> emit `Add(n)` and continue.
      - If `n.is_empty()` -> emit `Del(o)` and continue.
   d. Build bounded occurrence histogram + chaining table over `old[o]`:
      - Count `freq[tok]` for each `tok` in `old[o]`, capping chain insertion at `MAX_CHAIN_LEN = 64`.
   e. Anchor search over `new[n]`:
      - Scan `j` across `new[n]`, skipping tokens with `freq[tok] == 0` or `freq[tok] > MAX_CHAIN_LEN`.
      - For each candidate position `i` in `old[o]`'s occurrence chain for `new[j]`:
        Extend maximal contiguous match run `(o_start..o_end, n_start..n_end)` of length `run_len`.
        Score candidate by lexicographic key `(peak_freq_in_run, Reverse(run_len))`:
          • `peak_freq == 1` matches Patience Diff's unique-anchor preference!
          • Tie-breaking by `Reverse(run_len)` picks the longest structural block anchor.
        Advance `j` past `n_end` along matched runs to avoid redundant quadratic re-scans.
   f. Dispatch:
      - If a valid anchor `(o_start..o_end, n_start..n_end)` was found and `sub.depth < MAX_HIST_DEPTH (64)`:
        Push suffix `(o_end..o.end, n_end..n.end, depth + 1)`, anchor `Keep(run_len)`,
        and prefix `(o.start..o_start, n.start..n_start, depth + 1)` onto `stack`.
      - Otherwise (all shared tokens have `freq > 64` plateau, or `depth >= 64`):
        Run `BoundedLinearMyers(old[o], new[n], D_cap = 4096)` (Hirschberg middle-snake
        in O(|o| + |n|) auxiliary space with edit-distance heuristic cutoff).
3. Run Indentation-Aware Slider Canonicalization (`slide_ambiguous_clusters`):
   - Whenever a pure insertion or pure deletion block `[start..end)` can slide up or down
     by 1 line (`line[start - 1] == line[end - 1]`), score every valid shift position using
     Git 2.11+ / `imara-diff` blank-line and indentation-drop heuristics so hunk breaks
     land cleanly between top-level items rather than mid-brace.
```

#### Complexity & Stack-Safety Guarantees

- **Zero Call-Stack Recursion:** Driving decomposition via an explicit `Vec<WorkItem>` eliminates stack-overflow hazards on pathological 100,000-line inputs under `musl`'s smaller thread stacks.
- **Time Complexity:** $O(N + M \cdot \bar{c})$ on real source code where $N = |L_{\text{old}}| + |L_{\text{new}}|$ and average chain length $\bar{c} \le 4$; worst-case plateau inputs are strictly bounded by `MAX_CHAIN_LEN = 64` and `BoundedLinearMyers`'s `D_cap` heuristic—never degrading to unbounded $O(N^2)$.
- **Space Complexity:** $O(U + |L_{\text{old}}| + |L_{\text{new}}|)$ where $U \le N$ is distinct `LineId` count (~16 bytes per line total).

### 2.3 Word / Token-Level Intraline Alignment with Quadratic Blowup Guards (`intraline.rs`)

Unbounded character-level diffing across modified regions is the single most common freeze vector in terminal diff viewers (e.g., comparing two 120 KB single-line minified JavaScript bundles or SVG paths). `collet-diff::intraline` enforces a three-stage deterministic budget:

1. **Stage 1 — Change-Region Line Pairing (`pair_modified_region`):**
   - Given a maximal contiguous non-context hunk region `Region { old, old_len: D, new, new_len: A }`:
     - If `D == 0` or `A == 0`: pure insertion or pure deletion; zero intraline work.
     - If `D == A` and `D <= MAX_1TO1_RUN (16)`: pair `(del[k], add[k])` directly for $k \in [0, D)$.
     - If `D != A` and `D * A <= MAX_ASYMMETRIC_DP_CELLS (64)` (e.g., 2 deleted lines refactored into 3 added lines): solve monotonic Needleman-Wunsch line alignment over hashed token bigrams in a flat 64-entry stack array (`[u16; 65]`), pairing lines whose similarity $\ge \tau_{\text{sim}}$ and leaving inserted/deleted extra lines unpaired.
     - If `D * A > 64` and `D != A`: skip intraline pairing and render clean line-level `diff_del_bg` / `diff_add_bg` washes.
2. **Stage 2 — Similarity Floor & Lexical Token Segmentation:**
   - Segment each candidate line into grapheme-valid lexical tokens `LexTokenKind::{Whitespace, Word, Punct}` where `Word` groups contiguous alphanumeric + `_` scalars and `Punct` isolates individual operators/delimiters. Diffing over lexical tokens instead of raw bytes ensures modified identifiers highlight as cohesive whole words (`saturating_sub`, not `saturat` + `ing_sub`).
   - **Noise-Suppression Gate (`MIN_SIMILARITY_BPS = 3000` / 30.00%):** If shared token bytes are `< 3000 bps` of `max(del_bytes, add_bytes)`, the line was rewritten wholesale; `seam` suppresses fragmented intraline highlights and paints only the calm line-level background wash.
3. **Stage 3 — Minified-Line Ceiling & Bounded Myers Token Diff:**
   - **Hard Ceiling (`MAX_INTRALINE_BYTES = 2048`, `MAX_INTRALINE_TOKENS = 256`):** If either paired line exceeds `2,048` bytes or `256` tokens, Myers is bypassed completely in favor of **$O(\min(|a|, |b|))$ Grapheme-Safe Common-Prefix / Common-Suffix Trimming** (`trim_prefix_suffix`):
     - Let $p$ be the longest common grapheme-boundary byte prefix of `del` and `add`.
     - Let $s$ be the longest common grapheme-boundary byte suffix of `del[p..]` and `add[p..]` (strictly clamped to `[p..]` so overlapping repetitions such as `"aa"` vs `"aaa"` never double-count!).
     - Emit single intraline span `del[p .. del.len() - s]` and `add[p .. add.len() - s]` in $< 5\;\mu\text{s}$ with **zero heap allocation**.
   - Otherwise (`<= 256` tokens), run bounded Myers over `[TokenId]` with diagonal search cap `MAX_WORD_EDIT_DIST = 64` (falling back to `trim_prefix_suffix` if $D > 64$), then coalesce adjacent emphasized spans separated only by $\le 2$ bytes of whitespace so highlight islands remain visually calm.

### 2.4 Virtualized Split & Unified Viewport Math (`virtual_index.rs`, `render.rs`)

To sustain `< 0.5 ms` frame times (`< 2.0 ms` hard ceiling) across **100,000+ line diffs**, `seam` never formats off-screen rows:

#### Two-Level Prefix-Sum Virtual Row Index (`VirtualDocIndex`)

Every loaded document is indexed as a compact sequence of logical `BlockSummary` records ($B \ll N$, typically 1–4 blocks per hunk):

```rust
pub struct BlockSummary {
    pub file_idx: u32,
    pub kind: BlockKind,         // FileHeader | HunkHeader(h) | HunkContextRun(..)
                                 // | HunkChangeRun { del_range, add_range }
                                 // | CollapsedGap { old_start, new_start, line_count }
    pub unified_rows: u32,       // Exact height in Unified mode (`D + A` for change run)
    pub split_rows: u32,         // Exact height in Split mode (`max(D, A)` for change run)
    pub cum_unified_top: u32,    // Exclusive prefix sum of preceding `unified_rows`
    pub cum_split_top: u32,      // Exclusive prefix sum of preceding `split_rows`
}
```

1. **$O(\log B)$ Viewport Seek:** Given `scroll_top: u32` and `mode: ViewMode`, `blocks.partition_point(|b| b.cum_top(mode) + b.rows(mode) <= scroll_top)` locates the exact starting `(block_idx, inner_row_offset)` in $< 20$ integer comparisons.
2. **$O(H_{\text{viewport}})$ Cell Projection:** `render_diff_pane` iterates forward across **at most `viewport.rows` ($\le 120$) visible rows**, running intraline alignment (memoized in a fixed 256-entry ring cache) and lexical syntax coloring strictly for on-screen lines directly into `collet-tui::CellGrid`.
3. **Synchronized Split-Pane Pairing & Center Divider Invariance:**
   - For a `HunkChangeRun` with $D$ deletions and $A$ additions, virtual inner offset $r \in [0, \max(D, A))$ projects:
     - Left half: `Some(del_line[r])` if $r < D$, else `SplitCell::EmptyFiller` (subtle dim hatched/muted plane).
     - Right half: `Some(add_line[r])` if $r < A$, else `SplitCell::EmptyFiller`.
   - Column budget for diff pane width $W_{\text{diff}}$:
     - `Split`: `[ln_w | 1 | left_code_w | 1 ('│' divider) | ln_w | 1 | right_code_w]` where `left_code_w + right_code_w + 2*ln_w + 3 == W_diff`.
     - Every cell string passes through `collet-term::sanitize` and grapheme-accurate horizontal slicing (`h_scroll` columns) via `collet-tui::cut`. If a 2-column CJK/emoji glyph straddles `left_code_w`, `CellGrid`'s wide-glyph boundary rule replaces the trailing cell with `›` (`faint` overflow marker) so the center `│` divider **never shifts by even 1 column**.
   - **Auto-Responsive Narrow Terminal Fallback:** When $W_{\text{diff}} < 80$ columns, `seam` automatically projects `Unified` layout (showing `[auto-unified <80c]` in the status bar) and restores `Split` automatically on `SIGWINCH` when $W_{\text{diff}} \ge 80$.
4. **Dynamic Context Collapse & Expansion (`z` / `+` / `-`):**
   - Unchanged gaps between hunks are represented as `BlockKind::CollapsedGap { old_start, new_start, line_count }` (`unified_rows = 1`, `split_rows = 1`, rendered as `⋯ 48 unchanged lines [z / Enter expand ±15]`).
   - Expanding a gap (when backed by in-process `gix` blobs or full-file diff buffers) splits the `CollapsedGap` entry into `HunkContextRun` + residual `CollapsedGap` and recomputes prefix sums in $O(B)$ ($< 50\;\mu\text{s}$ for $B = 5{,}000$ blocks) without re-running Histogram diff.
5. **Hunk Navigation, Sidebar, Incremental Search & Clean OSC 52 Yank:**
   - **Hunk & File Jumping:** `n` / `p` (aliased to `]c` / `[c` for Vim/`strop` muscle memory) jump across hunks globally across files; `]f` / `[f` jump across changed files.
   - **Changed Files Sidebar (`b` / `Tab`):** Collapsible left pane (`26..34` cols via `collet-tui::columns::apportion_table`, auto-hidden when total terminal width $< 100$ cols unless explicitly toggled) displaying directory prefix in `faint`, filename in `ink`, and `+adds −dels` counts in `add` teal / `del` red.
   - **Incremental Search (`/`, `?`, `N`):** SIMD `memchr::memmem` smart-case substring search over raw arena bytes, jumping directly to matching virtual rows and highlighting on-screen hit spans.
   - **Zero-Dependency Yank (`y`, `yf`, `Y`):**
     - `y` formats the focused hunk into a clean unified patch (`--- a/<path>`, `+++ b/<path>`, `@@ ... @@`, raw ` `/`+`/`-` lines—zero ANSI SGR escapes, zero gutter line numbers, zero split-pane columns) and emits an **OSC 52** clipboard sequence (`\x1b]52;c;<base64>\x07`) directly to `/dev/tty`. This works identically on local Wayland/X11 terminals, WSL2 Windows Terminal, `tmux`, SSH sessions, and rootless Alder `groves` without shelling out to `wl-copy` or `xclip` (preserving `0` `"process"` effects!).
     - `yf` yanks `<path>:<new_lineno>` via OSC 52.
     - `Y` (or `--pick-hunk`) writes the clean unified hunk to `stdout` (`fd 1`) on exit for shell composition (`seam --pick-hunk | git apply --cached`).

### 2.5 Syntax Highlighting Trade-Off Analysis & Architectural Decision (`syntax.rs`)

We evaluated the three realistic Rust syntax-highlighting architectures against Collet's hard engineering invariants (`#![forbid(unsafe_code)]` across `collet-diff` and `bins/seam`, `effects = []` in `collet-diff`, `< 10 ms` cold start, `< 2.5 MiB` static `musl` binary, and readability over diff washes):

| Evaluation Axis | 1. `tree-sitter` + Compiled C Grammars | 2. `syntect` (Sublime `.sublime-syntax` + `fancy-regex`) | 3. Table-Driven Zero-Unsafe Lexical Highlighter (`collet-diff::syntax`) |
| :--- | :--- | :--- | :--- |
| **`#![forbid(unsafe_code)]` & Tauten Effects** | **Disqualified.** `tree-sitter` core and every grammar crate link generated C parsers via `extern "C"` FFI + `unsafe`. `bins/seam` forbids `"unsafe"` and `"ffi"` in `tauten.v2.toml` (strictly reserved for `bins/libstride`). | **Clean on `unsafe`** (with `fancy-regex`), but pulls `bincode`, `flate2`, `regex-automata`, and backtracking state machines into Tier 2. | **100% Pure Safe Rust.** `#![forbid(unsafe_code)]`, `effects = []`, `deny_panics = true`, `deny_indexing = true`. |
| **Static `musl` Binary Size Delta** | **+12 MiB to +28 MiB** for 15–20 static C grammar tables (justified in full editor `strop`, disproportionate for a single-purpose pager binary). | **+5 MiB to +11 MiB** embedded syntax pack dump + regex engines. | **< 45 KiB** `.rodata` `const` `LangSpec` tables for ~25 core languages. |
| **Cold-Start Initialization Cost** | `~0.5 ms` init + `2–25 ms` full-document AST parse before first paint. | **`4–18 ms`** syntax pack deserialization / lazy regex compilation (threatens `< 10 ms` budget on cold start). | **`0.00 ms`** (`const` static tables; zero startup work) + **`< 40 µs` per viewport** ($O(\text{visible bytes})$). |
| **Unified Patch Fragment Resilience (`git diff \| seam`)** | **Poor.** Isolated 7-line unified diff hunks lack enclosing `fn`/`impl`/`{}` blocks, producing `ERROR` AST subtrees and erratic token drops. | **Fragile.** Requires top-of-file multi-line state replay or miscolors tokens inside partial hunks. | **Fragment-Native.** Line-local single-pass finite-state scanner + 64-line 2-bit multi-line state checkpoints when full buffers exist; degrades gracefully on isolated patch hunks. |
| **Visual Hierarchy Over Diff Washes** | Full 16-slot rainbow syntax themes clash against `diff_add_bg` / `diff_del_bg` and intraline `hl-add` / `hl-del` washes ("Christmas-tree collision"). | Same rainbow collision unless heavily stripped down. | **Diff-First Restrained 7-Role Palette** + `strop`-style WCAG $\ge 4.5:1$ contrast clamp over active diff washes. |

#### Architectural Decision: Option 3 — Diff-First Zero-Unsafe Table-Driven Lexical Highlighter

`crates/collet-diff/src/syntax.rs` (~450 SLOC, `#![forbid(unsafe_code)]`, `effects = []`) implements a deterministic, single-pass, byte-table-driven lexical scanner driven by `const LangSpec` descriptors (~25 built-in languages resolved by extension/shebang/filename: Rust, Lean 4, C/C++, Zig, Go, Python, TypeScript/JavaScript, Bash/POSIX sh, TOML, JSON/JSONL, YAML, Markdown, Dockerfile/Containerfile, SQL, Nix, Makefile, HTML/CSS, Diff/Patch):

1. **Compact 2-Bit Multi-Line Checkpoint Array:** For full-file diffs and `seam <file>` paging, a lightweight scan records a 1-byte `LineLexState` (`Normal`, `BlockComment { depth: u8 }`, `RawString { hashes: u8 }`, `TripleQuote`) every `64` lines (`1 KiB` per `65,536` lines!). Highlighting any visible viewport replays at most `63` lines from the nearest checkpoint in `< 25 µs`. For streamed hunk-only patches (`git diff | seam`), each hunk starts cleanly in `Normal` (with heuristic `/*` continuation detection).
2. **Restrained 7-Role Semantic Hierarchy:** Tokens map strictly to 7 language-independent `collet-term` roles (`Plain`, `Comment` italic muted, `String`, `Keyword`, `Type`, `FunctionOrMacro`, `ConstantOrNumber`).
3. **Mandatory Contrast Clamping Over Diff Planes:** Borrowing `strop-core::theme::Theme::readable`, whenever a cell sits on `diff_add_bg`, `diff_del_bg`, `diff_add_word_bg`, or `diff_del_word_bg`, any syntax foreground ink failing $\ge 4.5:1$ WCAG contrast against that background plane clamps automatically to primary `ink`—guaranteeing that **what changed** always outranks decorative syntax tinting.

### 2.6 Zero-Fork Git Plumbing (`gix-*`) & Single-Loop Streaming `stdin` Pager (`bins/seam`)

```mermaid
flowchart LR
    subgraph Edge["bins/seam (Tier 4 · 0 'process' effects)"]
        START["#[tauten::startup]<br/>Caps + Mode Dispatch"]
        GIX["git_loader.rs<br/>Read-only gix-discover/ref/odb/index"]
        POLL["loop_tty.rs<br/>Single-thread rustix::event::poll<br/>[fd_tty, fd_sigwinch, fd_stdin]"]
    end

    subgraph Adapter["io/collet-tty (Tier 3)"]
        TTY["/dev/tty O_RDWR<br/>#[tauten::must_finish] TtyGuard<br/>DECSET 2026 + OSC 52"]
    end

    subgraph Pure["crates/collet-diff (Tier 2 · effects = [])"]
        PATCH["patch.rs<br/>Incremental Patch Parser"]
        HIST["intern.rs + histogram.rs<br/>+ intraline.rs"]
        VIDX["virtual_index.rs + reducer.rs<br/>+ render.rs + syntax.rs"]
        SCHEMA["schema.rs<br/>#[tauten::persisted] seam.diff.v1"]
    end

    START --> GIX
    START --> POLL
    GIX --> HIST
    POLL --> PATCH
    PATCH --> VIDX
    HIST --> VIDX
    VIDX --> SCHEMA
    POLL <--> TTY
```

#### Surgical Read-Only `gix-*` Integration (Preserving `0` `"process"` Forks)

In `tauten.v2.toml` ([RFC-0001 §4.1](0001-monorepo-architecture.md#41-workspace-tautenv2toml-policy)), `bins/seam` is restricted to `effects = ["fs.read", "fs.write", "clock", "env"]`—**`"process"` is statically forbidden**.

- **Why not top-level `gix` with default features?** The umbrella `gix` crate with default features pulls transport, credential-helper, hook, and external diff-driver code paths that reference `std::process::Command`, which Tauten's MIR fixed-point effect analyzer (`TAU-E001`) rejects at compile time.
- **Surgical Plumbing Selection:** `bins/seam` links only narrow, `default-features = false` read-only `gitoxide` plumbing crates with pure-Rust `zlib-rs`/`miniz_oxide` decompression (zero C `libz`, zero OpenSSL, zero `std::process`):
  1. `gix-discover` + `gix-ref`: Discovers `.git` directories and linked worktree `.git` gitdir files (first-class compatibility with `worktrunk` and Alder shared `~/Projects` mounts) and resolves symbolic refs, tags, and revspecs (`HEAD`, `HEAD~N`, `A..B`, `A...B` merge-base via `gix-revwalk` / `gix-traverse`).
  2. `gix-odb` + `gix-pack` + `gix-object`: Zero-copy memory-mapped packfile lookup + tree-to-tree traversal (`gix-diff`) with **subtree OID short-circuiting** (identical directory tree hashes skip entire subtrees in $O(1)$).
  3. `gix-index` Stat-Cache Fast Path: For unstaged worktree diffs (`seam`), compares `.git/index` stat entries (`mtime`, `ctime`, `size`, `ino`, `mode`) directly against `rustix::fs::statat`. Clean files cost **one `fstatat` syscall and zero file reads/hashes**; only stat-dirty or index-differing blobs are loaded into `collet-diff`.
  4. Bounded Rename Detection: Exact blob-OID pairing runs in $O(F)$ over deleted/added paths; content-similarity rename matching ($\ge 5000\text{ bps}$) is capped at `MAX_RENAME_MATRIX = 256 × 256` pairs so massive branch merges never stall cold start.

#### Zero-Thread Multiplexed Streaming `stdin` Pager

Because `tauten.v2.toml` enforces `deny_join_handle_drop = true` and Collet eschews background worker threads:
- When `stdin` (`fd 0`) is a pipe (`git log -p | seam` or `cargo build 2>&1 | seam`), `bins/seam` sets `fd 0` to `O_NONBLOCK`, opens `/dev/tty` via `io/collet-tty`, and multiplexes **`[fd_tty, fd_sigwinch, fd_stdin]` in a single synchronous `rustix::event::poll` loop**.
- On the first `64 KiB` read (or `8 ms` startup deadline, whichever comes first), `seam` auto-detects unified diff vs. plain text (`PatchSniffer`), builds the initial `VirtualDocIndex`, and flushes the **first interactive `AltScreen` frame in `< 10 ms`**.
- As `fd_stdin` becomes readable on subsequent poll turns, `seam` drains bounded chunks (`256 KiB`/turn so keystrokes on `fd_tty` stay `< 1 ms` responsive!), incrementally appends parsed `FileDiff` / `Hunk` or `PagerLine` offsets to `VirtualDocIndex`, updates the status bar (`[streaming… 14 files · +812 −204]`), and marks the frame dirty only when new rows intersect the visible viewport or status bar. On `EOF`, `fd_stdin` is removed from the `poll` set cleanly.

### 2.7 Clean Future Extension Seam: Structured JSON / JSONL Log Viewer Mode

A planned post-M2 ergonomics win is piping structured streams (`gauge --jsonl | seam`, `stride history --jsonl | seam`, or agent `.jsonl` transcripts) directly into `seam` for collapsible record inspection. To keep **M2 scope 100% focused on diff reviewing and code/text paging** while guaranteeing zero rewrite later, `collet-diff` separates *virtualized block layout & navigation* from *payload storage* via a closed sum type:

```rust
pub enum DocumentKind {
    /// M2: Multi-file git or patch diff (Split & Unified views + Changed Files sidebar).
    Diff(DiffDocument),
    /// M2: Flat byte-arena code & streaming stdin pager (line-offset index + syntax).
    PlainText(PlainDocument),
    // Post-M2 slot (zero M2 implementation complexity):
    // JsonStream(JsonlDocument) — tape-indexed JSON/JSONL records projecting
    // expandable key/value tree nodes into the exact same `VirtualDocIndex`
    // (`BlockSummary` prefix sums), sidebar record list, SIMD `/` search,
    // `z` fold/expand toggle, and `y` OSC 52 record yank!
}
```

Because `VirtualDocIndex` (`BlockSummary` prefix sums), `SeamReducer` (scroll, `b` sidebar, `z` fold/unfold, `/` search, `y` logical-unit yank), and `bins/seam`'s non-blocking `poll` streamer operate uniformly over `DocumentKind`, adding `JsonStream` in a future RFC requires **only** a pure tape parser and row projector inside `collet-diff`—zero changes to `collet-tui`, `io/collet-tty`, or `bins/seam`'s event loop.

---

## 3. Schema-Locked `--json` / `--jsonl` Machine Contract (`seam.diff.v1`)

All machine payloads in `crates/collet-diff/src/schema.rs` wrap inside `collet-schema::JsonEnvelope<T>`, carry `#[tauten::persisted]` (`TAU-P001` locked in `tauten-persisted.lock`), sort files deterministically in canonical lexicographic byte order, and contain **zero `f32`/`f64` floats**:

```rust
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiffReportV1 {
    pub source: DiffSourceV1,
    pub algorithm: DiffAlgorithmV1,          // "histogram" | "myers_fallback"
    pub totals: DiffTotalsV1,
    pub files: Vec<FileDiffV1>,              // Canonically ordered by effective path
}

#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DiffSourceV1 {
    GitWorktree { head_oid: Option<String> },
    GitStaged { head_oid: Option<String> },
    GitRange { base_oid: String, head_oid: String, spec: String },
    FilePair { old_path: String, new_path: String },
    StdinPatch,
}

#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiffTotalsV1 {
    pub files_changed: u32,
    pub files_added: u32,
    pub files_deleted: u32,
    pub files_renamed: u32,
    pub files_binary: u32,
    pub hunks: u32,
    pub lines_added: u64,
    pub lines_deleted: u64,
}

#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileDiffV1 {
    pub status: FileStatusV1,                // added | modified | deleted | renamed | copied | type_changed
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub old_mode_octal: Option<u32>,         // e.g. 100644 (decimal integer encoding git mode bits: 0o100644 = 33188)
    pub new_mode_octal: Option<u32>,
    pub similarity_bps: Option<u16>,         // 0..=10_000 (10_000 == 100.00%; zero floats)
    pub is_binary: bool,
    pub old_size_bytes: Option<u64>,
    pub new_size_bytes: Option<u64>,
    pub old_eof_newline: bool,
    pub new_eof_newline: bool,
    pub lines_added: u32,
    pub lines_deleted: u32,
    pub hunks: Vec<HunkV1>,
}

#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HunkV1 {
    pub old_start: u32,                      // 1-based (0 when old_count == 0)
    pub old_count: u32,
    pub new_start: u32,                      // 1-based (0 when new_count == 0)
    pub new_count: u32,
    pub header_context: Option<String>,      // Function/section context after second `@@`
    pub lines_added: u32,
    pub lines_deleted: u32,
    /// Populated only when `--json=full` is requested; omitted (`None`) in default compact `--json`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<DiffLineV1>>,
}

#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiffLineV1 {
    pub origin: LineOriginV1,                // "context" | "addition" | "deletion"
    pub old_lineno: Option<u32>,
    pub new_lineno: Option<u32>,
    pub text: String,                        // Sanitized UTF-8 without trailing '\n'
    pub emphasis_byte_spans: Vec<ByteSpanV1>,
}

#[tauten::persisted]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ByteSpanV1 {
    pub start_byte: u32,
    pub end_byte: u32,
}
```

- **Envelope Identifiers:**
  - `seam --json` / `seam --json=full`: Single `JsonEnvelope<DiffReportV1>` with `schema_version: 1`, `tool: ToolName::Seam`, `kind: "seam.diff.v1"`.
  - `seam --jsonl`: Emits one `JsonEnvelope<FileDiffV1>` (`kind: "seam.file_diff.v1"`) per file as soon as each file finishes diffing/parsing, terminated by one `JsonEnvelope<DiffTotalsV1>` (`kind: "seam.totals.v1"`), enabling bounded-memory streaming into `jq` over huge repository diffs.

---

## 4. Latency, Memory & Packaging Budgets

All budgets apply to release builds (`lto = "fat"`, `codegen-units = 1`, `overflow-checks = true`) on `x86_64-unknown-linux-musl` across native Linux and WSL2:

| Metric | Target | Hard Ceiling | Enforcement Mechanism |
| :--- | :---: | :---: | :--- |
| **Cold start to first frame (`seam <file>`, `git diff \| seam` first 64 KiB)** | `3.5 ms` | **`< 10.0 ms`** | `0.0 ms` `const` syntax tables, zero subprocess forks, non-blocking first-chunk `poll` paint. |
| **Cold start in-process Git worktree diff (`seam` on 1k-file repo, 5 dirty files)** | `5.5 ms` | **`< 10.0 ms`** | `.git/index` `fstatat` cache skip + subtree OID short-circuiting. |
| **Interactive frame render + `DECSET 2026` flush (`200×60` TrueColor, 100k-line diff)** | `0.4 ms` | **`< 2.0 ms`** | $O(\log B + H_{\text{viewport}})$ `VirtualDocIndex` + `collet-tui` row-damage diffing + single `write_all`. |
| **Histogram + intraline diff compute (`1,000`-line file / `50,000`-line file)** | `0.3 ms` / `12 ms` | **`< 1.0 ms` / `< 30 ms`** | `u32` `LineId` arena interning + `MAX_CHAIN_LEN = 64` + bounded Myers fallback. |
| **Pathological `100 KiB` single-line minified JS intraline diff** | `0.08 ms` | **`< 0.5 ms`** | `MAX_INTRALINE_BYTES = 2048` deterministic $O(N)$ prefix/suffix fallback. |
| **Resident Memory (RSS) — typical 5-file diff / 100k-line diff** | `6 MiB` / `24 MiB` | **`< 12 MiB` / `< 40 MiB`** | Contiguous byte slices + 16-byte `BlockSummary` index; binary blobs bypass buffering ($O(1)$). |
| **Streaming `stdin` memory ceiling** | Configurable | **`256 MiB` cap** | Non-OOM truncation banner (`[stream cap 256 MiB reached]`) rather than allocator abort. |
| **Stripped static `x86_64-unknown-linux-musl` binary size** | `~1.8 MiB` | **`< 2.5 MiB`** | Surgical `gix-*` (`default-features = false`), pure-Rust zlib, `<45 KiB` `const` syntax tables, zero C `libgit2`/`tree-sitter`. Verified in CI (`! readelf -l seam \| grep -q INTERP`). |

---

## 5. Crate & Tauten 2.1 (`v2.1.0`) Architectural Boundaries

### 5.1 Module Partition & Structural Budget Compliance ($\le 500$ Prod SLOC / File)

Every file in `crates/collet-diff` and `bins/seam` obeys `#![forbid(unsafe_code)]`, `deny_panics = true`, `deny_indexing = true`, `allow_expect = false`, and `max_file_prod_sloc = 500` (`tauten-structure-ratchet.toml` remains completely empty):

| Crate & Module | Tauten `effects` | Responsibility | Est. Prod SLOC |
| :--- | :---: | :--- | :---: |
| `crates/collet-diff/src/model.rs` | `[]` | Typed `LineOrigin`, `DiffLine`, `Region`, `Hunk`, `FileDiff`, `FilePayload`, `DocumentKind`, Sovel `#[tauten::refined]` wrappers (`SimilarityBps`, `PaneCols`, `ContextRadius`). | ~240 |
| `crates/collet-diff/src/intern.rs` | `[]` | `\n` byte line slicer, `eof_newline` tracker, 8 KiB NUL binary detector, deterministic fixed-seed `LineInterner` (`&[u8] -> LineId(u32)`). | ~260 |
| `crates/collet-diff/src/histogram.rs` | `[]` | Iterative Histogram anchor solver, bounded linear-space Myers middle-snake fallback, indentation-aware hunk slider, hunk coalescer. | ~440 |
| `crates/collet-diff/src/intraline.rs` | `[]` | Region line pairing (1-to-1 + bounded $D \times A \le 64$ bigram DP), lexical word/punct tokenizer, `3000 bps` similarity gate, bounded Myers token diff, `2048`-byte $O(N)$ prefix/suffix fallback. | ~360 |
| `crates/collet-diff/src/patch.rs` | `[]` | Incremental streaming unified diff / `git diff` parser (extended headers, mode changes, rename/copy similarity, binary markers, `@@ -a,b +c,d @@`, `\ No newline` markers). | ~390 |
| `crates/collet-diff/src/syntax.rs` | `[]` | Table-driven 7-role lexical scanner (`~25` `const LangSpec` tables), 64-line 2-bit multi-line state checkpoints, WCAG $\ge 4.5:1$ diff-plane contrast clamp. | ~450 |
| `crates/collet-diff/src/virtual_index.rs` | `[]` | `BlockSummary` prefix-sum virtualizer (`cum_unified_top`, `cum_split_top`), $O(\log B)$ row lookup, dynamic context fold/expand splice. | ~310 |
| `crates/collet-diff/src/reducer.rs` | `[]` | Pure `(SeamState, SeamEvent) -> (SeamState, SeamAction)` state machine (`n`/`p`, `]f`/`[f`, `s`, `b`, `w`, `z`, SIMD `/` search, clean unified patch + OSC 52 payload builder). | ~380 |
| `crates/collet-diff/src/render.rs` | `[]` | Read-only $O(H_{\text{viewport}})$ `CellGrid` projection: Changed Files sidebar, Split & Unified panes, narrow `<80c` fallback, status bar. | ~430 |
| `crates/collet-diff/src/schema.rs` | `[]` | `#[tauten::persisted]` `seam.diff.v1` / `seam.file_diff.v1` wire envelopes (`TAU-P001`). | ~210 |
| `bins/seam/src/main.rs` | `["fs.read", "fs.write", "clock", "env"]` | `#[tauten::startup]` CLI parser, `TermEnv` capture, `WallClock` / `ReadDir` capability minting (`TAU-S050`/`TAU-S051`), mode dispatch, exit codes. | ~240 |
| `bins/seam/src/git_loader.rs` | `["fs.read", "env"]` | Read-only `gix-discover`/`gix-ref`/`gix-odb`/`gix-index` stat-cache worktree, staged, and commit-range loader (**0 `"process"` effects**). | ~410 |
| `bins/seam/src/loop_tty.rs` | `["fs.read", "fs.write"]` | Synchronous single-thread `rustix::event::poll` multiplexing `io/collet-tty` (`#[tauten::must_finish] TtyGuard`), `SIGWINCH`, and `O_NONBLOCK` piped `stdin`; OSC 52 `/dev/tty` write & `--json` stdout writer. | ~320 |

### 5.2 Sovel `#[tauten::refined]` Types Bridged to Lean 4

`bash proofs/emit.sh` extracts the following refinement predicates from `crates/collet-diff` into `proofs/Audit/Refinements.lean` (verified sound + non-vacuous via `first_invalid_rejected` in `proofs/Audit/Bounds.lean`):

1. `#[tauten::refined(x <= 10_000)] pub struct SimilarityBps(u16);` — rename and intraline similarity ratio in basis points ($10{,}000 = 100.00\%$).
2. `#[tauten::refined(x >= 4 && x <= 4096)] pub struct PaneCols(u16);` — guaranteed non-degenerate pane width preventing gutter/divider underflow.
3. `#[tauten::refined(x <= 10_000)] pub struct ContextRadius(u16);` — hunk coalescing context line radius (`-U`).

---

## 6. Lean 4 Proof Obligations (`lean/Collet/Diff.lean`) & `collet-calc diff` Differential Oracle

Every theorem in `lean/Collet/Diff.lean` obeys [RFC-0001 §4.4's Anti-Tautology Charter](0001-monorepo-architecture.md#44-the-anti-tautology-rule--baseline-proof-obligations): zero mirror specs, zero `sorry`, zero `native_decide`, zero `ofReduceBool`, audited via `Lean.collectAxioms` (`[propext, Classical.choice, Quot.sound]` only) and mutation-tested via `TautenMachine.Calibrate` (`failures = 0`).

### 6.1 Non-Tautological Theorems in `lean/Collet/Diff.lean`

| Law | Audited Theorem Names | Mathematical Statement & Bug Class Eliminated |
| :--- | :--- | :--- |
| **Law I: Edit-Script Patch Round-Trip & Inverse Soundness** | `Collet.Diff.apply_diff_sound`<br>`Collet.Diff.apply_invert_diff_sound` | For all `old new : FileBuf` (including empty buffers `[]`, single-line buffers, and differing `eofNewline` bits):<br>1. `applyScript (diff old new) old = some new`<br>2. `applyScript (invertScript (diff old new)) new = some old`<br>*Eliminates:* Off-by-one prefix/suffix trimming, misordered iterative subproblem stack pushes, anchor offset bugs, and lost trailing-newline state. |
| **Law II: Identity, Line-Count Conservation & Hunk Coherence** | `Collet.Diff.diff_self_no_changes`<br>`Collet.Diff.script_length_conservation`<br>`Collet.Diff.coalesceHunks_coherent` | 1. `countAdds (diff xs xs) = 0 ∧ countDels (diff xs xs) = 0`.<br>2. Whenever `applyScript es old = some new`, `countKeeps es + countDels es = old.lines.length ∧ countKeeps es + countAdds es = new.lines.length`.<br>3. `coalesceHunks ctx es` emits strictly increasing, non-overlapping 1-based hunk coordinates `(oldStart, oldCount, newStart, newCount)` (with `0,0` convention on empty sides) separated by `> 2 * ctx` unchanged lines, and `coherent (hunkRegions hunks) = true`. |
| **Law III: Split-View Pairing Conservation & Divider Geometry** | `Collet.Diff.splitPair_preserves_old`<br>`Collet.Diff.splitPair_preserves_new`<br>`Collet.Diff.splitLayout_divider_exact` | Projecting any `hunk : List DiffLine` via `splitPair`:<br>1. `(splitPair hunk).filterMap SplitRow.leftLine = hunk.filterMap DiffLine.asOld` (exact ordered old line numbers & payloads preserved; zero dropped or duplicated lines).<br>2. `(splitPair hunk).filterMap SplitRow.rightLine = hunk.filterMap DiffLine.asNew`.<br>3. For all `cols ≥ minSplitCols (80)`, `splitGeom cols` satisfies `g.leftGutter + 1 + g.leftCode + 1 + g.rightGutter + 1 + g.rightCode = cols` with `g.leftCode ≥ 1 ∧ g.rightCode ≥ 1`. |
| **Law IV: Minified Prefix/Suffix Fallback Non-Overlap & Reconstruction** | `Collet.Diff.trimPrefixSuffix_in_bounds`<br>`Collet.Diff.trimPrefixSuffix_reconstructs` | For all token/byte lists `a b : List α` (specifically testing self-overlapping inputs like `a = [x, x]`, `b = [x, x, x]`):<br>Let `(delSpan, addSpan) := trimPrefixSuffix a b`.<br>1. `delSpan.lo ≤ delSpan.hi ∧ delSpan.hi ≤ a.length ∧ addSpan.lo ≤ addSpan.hi ∧ addSpan.hi ≤ b.length` and `delSpan.lo = addSpan.lo`.<br>2. `a.take delSpan.lo ++ b.slice addSpan.lo addSpan.hi ++ a.drop delSpan.hi = b`.<br>*Eliminates:* Classic suffix-overruns-prefix double-counting panic/corruption on repeated tokens. |
| **Law V: Prefix-Sum Virtual Index Bijection & Fold Invariance** | `Collet.Diff.lookupVirtualRow_sound`<br>`Collet.Diff.toggleFold_preserves_totals` | 1. For any `blocks : List BlockSummary` with `T = totalVirtualRows mode blocks` and `vRow < T`, `lookupVirtualRow mode blocks vRow = some (idx, inner)` satisfies `idx < blocks.length`, `inner < blockRows mode blocks[idx]`, and `prefixRows mode (blocks.take idx) + inner = vRow`.<br>2. Expanding or collapsing any `CollapsedGap` leaves file/document `+adds`, `−dels`, and hunk indices strictly invariant. |
| **Law VI: Hunk Cursor Cycle & Viewport Clamping Bounds** | `Collet.Diff.nextHunk_prevHunk_inverse`<br>`Collet.Diff.hunkNav_empty_safe`<br>`Collet.Diff.clampScroll_bounds` | 1. Across any document with total hunks `H > 0`, `nextHunk` and `prevHunk` always produce valid `(fileIdx, hunkIdx)` coordinates and satisfy `prevHunk doc (nextHunk doc pos) = pos`. When `H = 0` (binary-only, mode-only, or plain-text file), both return `none` safely.<br>2. `clampScroll total height focus scroll` satisfies `scroll' + min height total ≤ total` and (for `height ≥ 1 ∧ focus < total`) `scroll' ≤ focus ∧ focus < scroll' + height`. |

### 6.2 Mutation Calibration Targets (`TautenMachine.Calibrate` in `proofs/Audit.lean`)

`proofs/Audit.lean` registers `ClaimSpec` calibration perturbations for `Collet.Diff` ensuring `runCalibration` catches realistic semantic bugs (`failures = 0`):

1. `diff-anchor-offset`: Perturbing Histogram anchor recursion boundary (`o_end` -> `o_end - 1` or swapping prefix/suffix stack push order) — killed by `apply_diff_sound`.
2. `diff-prefix-suffix-overlap`: Removing the `p` lower-bound stop from suffix trimming in `trimPrefixSuffix` — killed by `trimPrefixSuffix_reconstructs` on `[x, x]` vs `[x, x, x]`.
3. `diff-split-flush`: Omitting final change-run flush or dropping asymmetric tail elements when `dels.length ≠ adds.length` in `splitPair` — killed by `splitPair_preserves_old` / `splitPair_preserves_new`.
4. `diff-virtual-offbyone`: Perturbing `<` to `≤` in `lookupVirtualRow` binary search — killed by `lookupVirtualRow_sound`.
5. `diff-hunk-wrap`: Off-by-one wrap-around on first hunk in `prevHunk` — killed by `nextHunk_prevHunk_inverse`.
6. `diff-refinement-bounds`: Concrete out-of-range values (`SimilarityBps(10_001)`, `PaneCols(3)`, `ContextRadius(10_001)`) — rejected by `Collet.Diff.first_invalid_rejected` in `proofs/Audit/Bounds.lean`.

### 6.3 `collet-calc diff` Differential Execution Contract (`tests/lean_differential.rs`)

`lean/Main.lean` exposes four deterministic subcommands exercised against `crates/collet-diff` by `tests/lean_differential.rs` over both curated edge-case fixtures (empty files, missing final `\n`, binary placeholders, `"aa"`/`"aaa"` repetitions, pure renames, 1-line viewports, `<80`-col narrow split fallback) and `1,000+` `proptest` inputs:

- `collet-calc diff script` — compares canonical edit scripts, coalesced 1-based hunk headers, and `+`/`-` counts.
- `collet-calc diff split` — compares paired `SplitRow` coordinates and `splitGeom` column allocations.
- `collet-calc diff intraline` — compares `trim_prefix_suffix` and token edit spans.
- `collet-calc diff virtual-nav` — compares `VirtualDocIndex` row resolution, `next_hunk`/`prev_hunk` transitions, and `clamp_scroll` offsets.

---

## 7. Interactive Contract Mock & Keybinding Specification

The visual layout, semantic token hierarchy, and keybindings match the interactive contract study on `collet-dev.github.io` (`#panel-seam`).

### 7.1 Split View + Changed Files Sidebar (Default on Terminals $\ge 100$ Columns)

```text
 seam — git diff HEAD~1                                           [Split] [Files] [Histogram]
─────────────────────────────┬────────────────────────────────────────────────────────────────
 CHANGED FILES (3)           │ crates/collet-proc/src/stat.rs                         +18  −6
                             │▌@@ -42,7 +42,10 @@ pub fn cpu_delta_bps(prev: CpuSample, curr…
 ▸ crates/collet-proc/src/   │  42 pub fn cpu_delta_bps(… │  42 pub fn cpu_delta_bps(…
   stat.rs           +18  −6 │  43 -   let total = curr.› │  43 +   let total = curr.[saturat›
                             │  44 -   let active = curr› │  44 +   let active = curr.[satura›
   crates/collet-diff/src/   │     ░░░░░░░░░░░░░░░░░░░░░░ │  45 +   if total == 0 { return Cp›
   histogram.rs      +16  −7 │  45     CpuBps::from_ratio │  46     CpuBps::from_ratio
                             │  46 }                      │  47 }
   lean/Collet/              │ ⋯ 42 unchanged lines (z / Enter expand ±15) ⋯⋯⋯⋯⋯⋯⋯⋯⋯⋯⋯⋯⋯⋯⋯⋯⋯⋯
   BoundedDelta.lean +12  −5 │ @@ -89,5 +92,7 @@ pub fn parse_proc_stat(line: &str) -> Option…
                             │  89     let close = line.r │  92     let close = line.rfind(')'
                             │  90 -   let comm = &line[› │  93 +   // Handles process names c
                             │     ░░░░░░░░░░░░░░░░░░░░░░ │  94 +   let comm = line.[get(open›
                             │  91     let rest = line.g› │  95     let rest = line.get(close
─────────────────────────────┴────────────────────────────────────────────────────────────────
 n/p hunk  s split/unified  b files  j/k scroll  / search  y yank  q quit   3 files · +46 −18
```

- **Visual Hierarchy Rules (matching `collet-term` & `strop-core::theme`):**
  - **All decoration derives from typed `DiffLine` / `Hunk` data**—never from string-sniffing leading `+` or `-` in source text.
  - **Collet Brass / Alder Copper (`focus`, `#E3A54B` / `#EDA06E`)** is reserved strictly for active focus landmarks: the active hunk's left `▌` bar & header text, the active file marker `▸` in the sidebar, and the active search cursor.
  - **Changed Cells:** Deletion lines carry `diff_del_bg` (`rgba(223,107,98,0.13)`) with intraline tokens highlighted on `diff_del_word_bg`; addition lines carry `diff_add_bg` (`rgba(87,184,159,0.13)`) with intraline tokens `[...]` highlighted on `diff_add_word_bg`. Unpaired split rows render `EmptyFiller` (`░` / muted surface wash) without fake line numbers.
  - **`NO_COLOR` / `TERM=dumb` Structural Fallback:** Suppresses all RGB washes and relies on explicit gutter sigils (`-`, `+`, ` `), `▌` active-hunk indicator, and reverse-video/bold SGR attributes (when ANSI-capable without color) or pure ASCII markers.

### 7.2 Unified View (`s` Toggled, `--unified`, or Auto-Responsive $< 80$ Columns)

```text
 seam — git diff HEAD~1                                                    [Unified] [Histogram]
────────────────────────────────────────────────────────────────────────────────────────────────
 crates/collet-proc/src/stat.rs                                                         +18  −6
▌@@ -42,7 +42,10 @@ pub fn cpu_delta_bps(prev: CpuSample, curr: CpuSample) -> CpuBps
   42   42   pub fn cpu_delta_bps(prev: CpuSample, curr: CpuSample) -> CpuBps {
   43      −     let total = curr.total - prev.total;
   44      −     let active = curr.active - prev.active;
        43 +     let total = curr.total.[saturating_sub](prev.total);
        44 +     let active = curr.active.[saturating_sub](prev.active).min(total);
        45 +     if total == 0 { return CpuBps::ZERO; }
   45   46       CpuBps::from_ratio(active, total)
────────────────────────────────────────────────────────────────────────────────────────────────
 n/p hunk  s split  b files  w wrap  / search  y yank  q quit          hunk 1/4 · 3 files +46 −18
```

### 7.3 Keybinding & CLI Contract

| Key(s) | Action |
| :--- | :--- |
| `j` / `k`, `↓` / `↑`, Mouse Wheel | Scroll viewport by 1 virtual row (3 rows on SGR 1006 wheel). |
| `Ctrl-d` / `Ctrl-u`, `Space` / `PgUp`/`PgDn` | Scroll half-page / full-page while keeping hunk cursor synchronized. |
| `g` / `G` (`Home` / `End`) | Jump to top of first file / bottom of last file. |
| `n` / `p` (also `]c` / `[c`) | Jump to next / previous hunk across all changed files. |
| `]f` / `[f` (also `J` / `K`) | Jump to next / previous changed file. |
| `s` | Toggle **Split** $\leftrightarrow$ **Unified** diff projection in $O(1)$ (`VirtualDocIndex` prefix sums precomputed for both). |
| `b` / `Tab` | Toggle Changed Files sidebar (`b`) / move keyboard focus between sidebar and diff pane (`Tab`, `Enter` selects file and returns focus). |
| `h` / `l`, `←` / `→`, `0` | Pan horizontally by 8 grapheme columns (`0` resets horizontal scroll to column 0). |
| `w` | Toggle grapheme-safe horizontal clipping $\leftrightarrow$ continuation soft-wrap (`↪`). |
| `z` / `Enter` (on gap), `+` / `-` | Expand collapsed context gap around cursor (`z`), or grow/shrink context radius (`+` / `-`). |
| `za` / `Enter` (on a generated file) | Open or close a folded lock file. Interactive reviews start with them folded unless every file is one; `--pick-hunk`, `--locate` and non-interactive output are unchanged ([ADR-0006](../decisions/0006-fold-generated-lock-files.md)). |
| `/` / `?`, `N` | Incremental forward/backward smart-case search (`Enter` confirms, `Esc` cancels, `n`/`N` steps hits while search highlight is active; `Esc` clears search so `n`/`p` return to hunk navigation). |
| `y` / `yf` / `Y` | `y`: Yank active hunk as clean unified patch via OSC 52; `yf`: yank `path:line` via OSC 52; `Y`: emit clean active hunk to `stdout` and exit (`0`). |
| `?` (Shift-`/`) / `F1` | Toggle concise 1-card keybinding reference overlay. |
| `q` / `Ctrl-c` | Restore `termios` + exit `AltScreen` cleanly via `#[tauten::must_finish] TtyGuard`. |

**CLI Invocation Surface:**

```text
seam [OPTIONS] [TARGET...]

Modes:
  seam [REVSPEC] [-- PATH...]      In-process git diff (default: unstaged worktree vs index)
  seam --staged [-- PATH...]       In-process staged diff (.git/index vs HEAD; alias --cached)
  seam <FILE_A> <FILE_B>           Direct 2-file Histogram diff (--no-index implied outside git)
  seam <FILE>                      Virtualized syntax-highlighted file pager
  <cmd> | seam                     Streaming unified patch reviewer or stdin text pager

Options:
  -s, --split / -u, --unified      Initial diff layout (default: split when width >= 80)
  -U, --unified-context <LINES>    Context lines around hunks [default: 3]
  -w, --ignore-all-space           Ignore whitespace differences during line interning
      --ignore-cr                  Normalize CRLF/LF differences
  -F, --quit-if-one-screen         Print directly without AltScreen if output fits in 1 screen
      --no-sidebar                 Start with Changed Files sidebar hidden
      --theme <PALETTE>            collet-dark | collet-light | alder-dark | alder-light | strop-copper | ansi
      --json[=compact|full]        Emit deterministic collet-schema `seam.diff.v1` JSON and exit
      --jsonl                      Stream deterministic per-file `seam.file_diff.v1` JSONL and exit
      --exit-code                  Exit 1 when differences exist, 0 when clean (git diff parity)
      --pick-hunk                  Write selected hunk (`Y`) as clean unified patch to stdout
```

---

## 8. Explored Alternatives & Rejected Ideas (Decision Log)

Refining or reversing any of `D-SEAM-1`..`D-SEAM-5` during implementation requires a numbered ADR in `docs/decisions/` per [docs/decisions/README.md](../decisions/README.md).

### D-SEAM-1: Zero-Unsafe Table-Driven 7-Role Lexical Highlighter vs `tree-sitter` vs `syntect`
- **Decision:** Implement a ~450-SLOC `#![forbid(unsafe_code)]`, `const`-table-driven 7-role lexical scanner in `crates/collet-diff/src/syntax.rs` with 64-line 2-bit multi-line state checkpoints and diff-plane contrast clamping.
- **Rejected Alternatives:**
  - *`tree-sitter` C grammars:* Requires `unsafe` C FFI (violating `#![forbid(unsafe_code)]` and `bins/seam`'s Tauten effect cap), adds 12–28 MiB of static C parse tables to the `musl` binary, and fails to parse isolated 7-line unified diff patch fragments streamed on `stdin`.
  - *`syntect`:* Adds 5–11 MiB of serialized syntax packs, incurs `4–18 ms` cold-start deserialization/regex overhead, and exposes regex backtracking stalls on long lines.

### D-SEAM-2: Surgical Read-Only `gix-*` Plumbing (`0` `"process"` Forks) vs `git` Subprocess vs C `libgit2`
- **Decision:** Read `.git` refs, packfiles, trees, and `.git/index` stat-caches directly in `bins/seam` using narrow `default-features = false` pure-Rust `gix-*` plumbing crates, keeping `"process"` excluded from `bins/seam` in `tauten.v2.toml`.
- **Rejected Alternatives:**
  - *Spawning `git diff` subprocesses:* Requires granting `"process"` effect to `bins/seam`, incurs WSL2 `fork`+`exec` startup penalties, fails inside minimal rootless containers lacking `/usr/bin/git`, and prevents interactive context expansion without re-spawning `git`. (Users who specifically want git's external drivers can always pipe `git diff | seam`!)
  - *C `libgit2` (`git2` crate):* Violates Collet's workspace charter against C `libgit2` / OpenSSL FFI (`AGENTS.md` Principle 1 & 2, `#![forbid(unsafe_code)]` in `bins/seam`).

### D-SEAM-3: Native Iterative Histogram Diff + Bounded Myers in `collet-diff` vs External Diff Crates
- **Decision:** Own the ~440-SLOC iterative Histogram + bounded Myers + slider implementation directly inside `crates/collet-diff/src/histogram.rs` (inspired by `imara-diff` and `jgit`).
- **Rejected Alternatives:**
  - *`similar` crate:* Defaults to Myers/Patience without `imara-diff`'s frequency-chain Histogram + indentation slider combination and uses unchecked indexing internally.
  - *Delegating directly to `imara-diff` without owning the core:* Owning the compact, index-free (`deny_indexing = true`, `deny_panics = true`) iterative solver inside `collet-diff` guarantees full compliance with Tauten's zero-panic/zero-indexing MIR gates and exact structural isomorphism with `lean/Collet/Diff.lean` and `collet-calc diff` differential tests.

### D-SEAM-4: Prefix-Sum `VirtualDocIndex` ($O(\log B + H_{\text{viewport}})$) vs Pre-Rendered Row Buffer
- **Decision:** Index documents into compact 16-byte `BlockSummary` prefix sums (`cum_unified_top`, `cum_split_top`) and project cells strictly for the $\le 120$ visible viewport rows per frame.
- **Rejected Alternative:** Pre-rendering all diff lines into a `Vec<StyledRow>` on load. On a 100,000-line diff, pre-rendering allocates hundreds of megabytes of `Span` vectors, blows past the `<10 ms` cold-start budget, and stalls `s` (Split $\leftrightarrow$ Unified) toggles and `SIGWINCH` resizes.

### D-SEAM-5: Single-Threaded Non-Blocking `poll` Streamer vs Background Reader Thread
- **Decision:** Multiplex `[/dev/tty, sigwinch_pipe, O_NONBLOCK stdin]` in one synchronous `rustix::event::poll` loop inside `bins/seam/src/loop_tty.rs`.
- **Rejected Alternative:** Spawning a `std::thread::spawn` reader sending parsed hunks over `mpsc::channel`. Background threads complicate shutdown under `deny_join_handle_drop = true`, introduce non-deterministic frame batching, and add unnecessary synchronization for I/O that `poll(2)` multiplexes natively in 50 lines of safe `rustix` code.

---

## 9. Milestone `M2: seam (Diff Reviewer & Pager)` Implementation Breakdown

Implementation proceeds across five tightly scoped issues in **Milestone #3 (`M2: seam (Diff Reviewer & Pager)`)** once `M0` (`collet-term`, `collet-schema`, `collet-tui`, `io/collet-tty`, and `proofs/gate.sh`) is in place:

| Issue | Labels | Scope Summary |
| :--- | :--- | :--- |
| **[#7](https://github.com/collet-dev/collet/issues/7)** | `tool/seam`, `priority/first`, `architecture`, `proof`, `tauten` | **`collet-diff` Core & `Collet.Diff` Laws I–II:** Arena `LineInterner`, 8 KiB binary guard, iterative Histogram + bounded Myers line diff, indentation slider, hunk coalescing, Lean 4 patch round-trip & conservation proofs, `TautenMachine.Calibrate` mutants, and `collet-calc diff script` differential suite. |
| **[#8](https://github.com/collet-dev/collet/issues/8)** | `tool/seam`, `proof`, `tauten` | **`collet-diff` Intraline Alignment & Streaming Unified Patch Parser (`Collet.Diff` Law IV):** Region line pairing, lexical word/punct tokenizer, `SimilarityBps` Sovel refinement, bounded Myers word diff + `2048`-byte $O(N)$ prefix/suffix fallback (`Collet.Diff` Law IV + `collet-calc diff intraline`), and incremental `patch.rs` unified git diff parser. |
| **[#9](https://github.com/collet-dev/collet/issues/9)** | `tool/seam`, `architecture`, `tauten` | **`collet-diff::syntax` Zero-Unsafe Table-Driven 7-Role Lexical Highlighter:** `const LangSpec` tables (~25 languages, `0.0 ms` cold start, `<45 KiB`), 64-line 2-bit multi-line state checkpoints, patch-fragment resilience, and WCAG $\ge 4.5:1$ diff-plane contrast clamping. |
| **[#10](https://github.com/collet-dev/collet/issues/10)** | `tool/seam`, `architecture`, `proof`, `tauten` | **`collet-diff` Virtualized Split/Unified Layout, Pager Reducer & `seam.diff.v1` Schema (`Collet.Diff` Laws III, V, VI):** `VirtualDocIndex` prefix sums (`DocumentKind::{Diff, PlainText}` extension seam), Split/Unified `CellGrid` projector, Changed Files sidebar, hunk/file navigation, SIMD `/` search, OSC 52 yank builder, `#[tauten::persisted]` `seam.diff.v1` `--json`/`--jsonl` envelopes (`TAU-P001`), and `Collet.Diff` Laws III, V, VI + `collet-calc diff split` & `virtual-nav`. |
| **[#11](https://github.com/collet-dev/collet/issues/11)** | `tool/seam`, `architecture`, `tauten`, `packaging` | **`bins/seam` Zero-Fork Read-Only `gix-*` Git Loader, Single-Loop Streaming `stdin` Pager & Real PTY Conformance:** `#[tauten::startup]` capabilities (`TAU-S050`/`TAU-S051`), surgical `gix-*` ODB/tree/index stat-cache loader (`0` `"process"` forks verified by `cargo-tauten effects`), multiplexed `poll([/dev/tty, sigwinch, stdin])` loop (`<10 ms` cold start, `<2 ms` frame), `<2.5 MiB` static `x86_64-unknown-linux-musl` binary verification, and `tests/pty_smoke.rs` end-to-end tests. |
