# RFC-0010: Universal Lenses (Unix-Philosophy Edition) — Presenting Machine Output, Typed Selection, Location Handoff & Pager Routing

- **Status:** Accepted *(Unix-Philosophy Edition — `seam log` cut in favor of `stride pick` composition)*
- **Date:** 2026-12-31
- **Milestone:** `M8` (`v0.4.0`)
- **Tracking:** #44, #45, #46
- **Depends on:** [RFC-0007](0007-basis-revision-and-tier1-audit.md) (bridges $\sigma$, $\mu$; closure C2; root causes R1, R2), [RFC-0008](0008-unified-experience-charter.md) (rung *Present*; invariants E3, E4, E5; findings A11, A14, A16), [RFC-0009](0009-key-canon.md) (intents)
- **Amends:** RFC-0003 §2.7, §7.3; RFC-0004 (`stride pick`, `stride init bash`); RFC-0005 §3 (`bridges::env_vars`)
- **Amended by:** [RFC-0015](0015-loop-cut-ownership-charter.md) (§8 `BAT_PAGER` row; §13 item 2: `seam`, not `bat`, is the one-shot printer)
- **Crates & Proofs:** `collet-diff` (consolidated 5-variant `DocumentKind` + `Locations` decoders), `collet-index` (`drawer`), `collet-term` (`sgr`), `bins/gauge`, `bins/seam`, `bins/stride`, `lean/Collet/Lens.lean`, `tests/`

---

## 1. Problem

Most of what a terminal shows is the one-shot output of a tool Collet does not own: search hits, compiler errors, commit history, manual pages. Each looks different, none can be navigated, and the exact datum the user wants next (a `path:line`, a commit id) has to be read off the screen and typed again. Six of the eight failing tasks in RFC-0007 §4 trace to this (tasks 2, 5, 9, 10, 14, 25).

Wrapping those tools is ruled out (RFC-0008 §4). But every one of them already emits a documented machine format, and `seam` is already a virtualised viewer with four document kinds. A **lens** is a pure parser from one such format into a `seam` document that knows its landmarks and its references.

`seam` then presents; the upstream tool keeps doing the work.

---

## 2. What a Lens Is

A lens is admitted (RFC-0008 §8, by short RFC or ADR) when all of these hold:

1. **Documented input.** The upstream documents the format as machine output and versions it or keeps it stable (`--json`, porcelain, a file format). Output meant for a terminal does not qualify, with one exception in §3.1.
2. **Pure and total.** The parser lives in `collet-diff`, `effects = []`, no panics. Malformed input degrades to plain text with a banner; it never fails.
3. **Streaming and bounded.** First paint does not wait for end of input. Retained items are capped and the cap is announced when hit.
4. **Declares landmarks and references.** What `n` / `N`, `]]` / `[[`, `y`, `Y`, `e` and `Enter` mean (RFC-0009 §4.2).
5. **Pinned fixtures.** A corpus captured from the real tool at the version in the workstation lock, stored under `tests/fixtures/lens/<name>/<tool-version>/`. When the pin moves, the fixtures are recaptured and a diff in parse results is a visible event.
6. **No process.** `seam` stays without the `"process"` effect. A lens reads standard input or a file.

### 2.1 Consolidating `DocumentKind` & Selecting a Lens

`v0.2.1` (Issue `#38`) already shipped pure ANSI SGR stripping for diff sniffing (`crates/collet-diff/src/patch_ansi.rs`), `git show` commit-header preservation, and `poll(2)` `-F` one-screen auto-exit; `sniff_stream_kind` already returns `Unknown` **only** for empty input and `PlainText` for unclassified text.

To keep `seam` small and strictly within `tauten.v2.toml` budgets, this RFC consolidates `DocumentKind` to **5 variants**:

1. **`Diff`** — unified/split git diffs & patches (unchanged, reconciled with `#38` ANSI diff sniffing);
2. **`PlainText`** — upgraded with optional `StyleRuns` parsed by `collet-term::sgr` (SGR + `man` overstrike, §3.1);
3. **`Hex`** — binary inspector (unchanged);
4. **`JsonStream`** — virtualized JSON/JSONL tree & `--inline` tables (unchanged);
5. **`Locations(LocationDoc)`** — one unified navigable location list fed by `collet.loc.v1`, `rg --json`, `cargo --message-format=json`, and explicit `--lens=loc` (§3.2–§3.3).

Explicit `--lens=<name>` (`diff`, `plain`, `styled`, `man`, `hex`, `json`, `rg-json`, `cargo-json`, `loc`) wins. Otherwise the first chunk is sniffed in this fixed order:

`binary` → `collet-loc` → `rg-json` → `cargo-json` → `json` → `patch` → `plain` (with optional `StyleRuns` when safe SGR or overstrike is present)

The order matters because the sets overlap: every `collet.loc.v1`, `rg --json`, and `cargo --message-format=json` stream is also valid JSONL. Empty input remains `Unknown` (clean empty state).

---

## 3. Lens Catalogue

### 3.1 `PlainText` with `StyleRuns`: text with attributes (fixes A11, A14)

**Input.** A byte stream containing SGR sequences or overstrike. This upgrades the existing `DocumentKind::PlainText` (`PlainDocument`) with optional `StyleRuns` rather than adding a separate document variant, unifying directly with `v0.2.1` Issue `#38` (`patch_ansi.rs`). Both encodings that `man-db` 2.13.1 produces were captured on this workstation: overstrike (`N\bN` for bold, `_\bN` for underline) with `MANROFFOPT=-c`, and SGR (`ESC[1m…ESC[0m`) without.

**Parsing.** A new pure module `collet-term::sgr` accepts exactly: attributes `0 1 2 3 4 7 22 23 24 27`, colours `30–37 39 40–47 49 90–97 100–107`, `38;5;n`, `48;5;n`, `38;2;r;g;b`, `48;2;r;g;b`. Every other escape sequence is removed, as `sanitize` does today. Overstrike pairs become bold or underline runs.

**Rendering.** The document stores text plus style runs. `seam` re-emits styles from the parsed runs and never forwards input bytes, so RFC-0005 Law 6 (non-injection) is preserved. ANSI-16 colours are emitted as indexed colours, so the terminal palette, which `collet-term` already calibrates, decides how they look. 256-colour and truecolour values pass through and degrade by Law 4. Under `NO_COLOR` colours are dropped and attributes kept.

**Man profile** (`seam --man`, or sniffed from overstrike): bold → `inks.ink` bold, underline → `accents.info`. Landmarks are section headings (a bold line starting in column 0).

**Effect.** `git log`, `git show --stat`, `man`, and `cmd --help | seam` display as their authors intended, inside the one pager.

### 3.2 Unified `DocumentKind::Locations`: `collet.loc.v1` & `rg-json` (RFC-0007 task 5)

Rather than multiplying per-tool document engines, search hits, compiler diagnostics, and external location streams all parse into one **`DocumentKind::Locations(LocationDoc)`** model: `(group_path, line, col, severity, code, text, submatch_spans, rendered_detail)`.

**Inputs:**
- **`collet.loc.v1` (JSONL):** canonical Collet location record `{schema, path, line, col, severity?, code?, text, detail?}` emitted natively by `reel locs --jsonl` (`M9`, [RFC-0013](0013-reel-transcript-relay.md)) or user scripts.
- **`rg --json`:** messages `begin`, `match`, `context`, `end` are documented by the `grep-printer` crate; `rg` 16.0.0 also emits a final `summary` (observed). Text fields are `{"text": …}` for valid UTF-8 and `{"bytes": <base64>}` otherwise, so the decoder includes a small pure base64 decoder.
- **Explicit `--lens=loc` (never auto-sniffed on arbitrary text, preserving C1):** extracts `path:line[:col]: message` records when explicitly requested by the user—covering Lean 4 `lake build` output, `gcc`/`clang`, Python tracebacks, and `reel last | seam --lens=loc` without introducing heuristic prose scraping on ordinary pipes.

**View.** Hits grouped under their file, line numbers in the gutter, submatches highlighted with `planes.flash`, context lines in `inks.muted`. The file rail from the diff view is reused.

| Key | Meaning |
| :--- | :--- |
| `n` / `N`, `]]` / `[[` | next / previous hit |
| `]f` / `[f` | next / previous file |
| `y` | yank the matched line |
| `Y` | yank `path:line` |
| `e`, `Enter` | hand `path:line:col` of the first submatch to `$EDITOR` |
| `z` | fold a file's hits (or toggle rendered detail) |

Cap: 200 000 hits.

### 3.3 `cargo-json` decoder into `Locations` (RFC-0007 task 9)

**Input.** `cargo <cmd> --message-format=json`. Verified with a sample crate: one JSON object per line with `reason`; diagnostics have `reason = "compiler-message"` and a `message` carrying `level`, `code.code`, `message`, `rendered`, and `spans[]` with `file_name`, `line_start`, `column_start`, `line_end`, `column_end`, `is_primary`. The stream ends with `reason = "build-finished"`.

**View.** Parses into the same `LocationDoc`: one row per diagnostic (level badge, code, message, primary `path:line`). `Fold` (`z`) expands the compiler's own `rendered` text through `collet-term::sgr`. Errors sort before warnings; within a level, order of arrival.

| Key | Meaning |
| :--- | :--- |
| `n` / `N` | next / previous diagnostic |
| `]]` / `[[` | next / previous *error* |
| `e`, `Enter` | hand the primary span to `$EDITOR` |
| `y` / `Y` | yank rendered text / `path:line` |

For Lean 4 (`lake build`) and other compilers without JSON diagnostics, users explicitly invoke `--lens=loc` (`lake build 2>&1 | seam --lens=loc --locate=nul`). SARIF 2.1 remains a future candidate if a daily producer adopts it.

### 3.4 Explicitly Cut: `seam log` (Unix-Philosophy Replacement for Task 14 & 25)

An earlier draft proposed `seam log` backed by `gix-revwalk`/`gix-traverse` and an 8-deep `DocumentStack`. **That design is explicitly cut** for violating Invariant E4 (*One picker: `stride pick`*) and duplicating git's own commit walker inside `seam`:

- **Pick a commit and view its diff (Task 14, $k = 3$; direct known commit/range is already `git show HEAD~1 | seam` or `seam HEAD~2..HEAD~1`):**
  ```sh
  git log --format=$'%h\t%cr\t%an\t%s' \
    | stride pick --delimiter=$'\t' --show 1,2,3,4 --emit 1 \
    | xargs -r seam
  ```
  (or via the opt-in `gls` verb in §7, which loops cleanly after exiting `seam` while preserving the picker's cursor and query until the user cancels with `Esc`/`Ctrl-C`).
- **Stream commit patches directly:** `git log -p | seam` (already supported with full ANSI styling via §3.1 and `v0.2.1` Issue `#38`).
- **Yank a commit id (Task 25):** `stride pick` or `seam` `Y` on `git show` headers.

`seam` adds zero new `gix-*` crates, zero `DocumentStack`, and remains strictly a single-document read-only viewer. `gix-blame` remains out of scope.

### 3.5 Candidates, not specified here

| Lens | Input | Blocker or reason to wait |
| :--- | :--- | :--- |
| Follow mode | any growing stream | needs a policy for stream restarts under `watchexec` |
| `tsv` / `csv` | delimited text | `duckdb -json` already reaches the table view |
| `sarif` | SARIF 2.1 | no producer in daily use |
| Directory | a path | overlaps `yazi`; only the read-only tree is in scope |

---

## 4. Budgets

| Metric | Budget |
| :--- | :--- |
| First paint after the first complete record | < 16 ms |
| `styled` parse throughput | ≥ 200 MiB/s |
| Retained items | 200 000 hits / 50 000 diagnostics; banner on truncation |
| Style table | ≤ 256 distinct styles per document; beyond that, nearest existing style |
| Production SLOC | ≤ 500 per file, as everywhere |

---

## 5. Typed Selection in `stride pick` (root cause R1)

`pick` today treats every input as an opaque line, so over JSON the human chooses among raw strings and chains need `jq` on both sides.

**JSONL Record mode.**

```sh
stride pick --jsonl --show command,local_port,user [--multi]
```

- Input is one JSON object per line.
- `--show` lists top-level field names. The drawer renders those fields in aligned columns and matches the query against them.
- Output is the **original input line, byte for byte**, for each selected record. This is the membership law of RFC-0007 §3.3, and it is what lets the next stage consume the selection without reshaping.

**Delimited Record mode.**

```sh
stride pick --delimiter=$'\t' --show 1,2,3,4 --emit 1 [--multi]
```

- Splits each input line by `--delimiter` (1-based column indices).
- Renders and fuzzy-matches the columns listed in `--show`; emits either the full original line (`--emit all`, default) or the selected column(s) (`--emit 1` or `--emit 1,3`).
- Enables commit picking (`git log --format=$'%h\t%cr\t%an\t%s' | stride pick --delimiter=$'\t' --show 1,2,3,4 --emit 1`) and arbitrary tabular Unix streams without `cut`/`awk` or `seam log`.

**NUL mode.** `--read0` and `--print0`, so paths containing newlines survive (`fd -0 | stride pick --read0 --print0`).

**Record-per-line producers.** `gauge --ports --jsonl` and `gauge --procs --jsonl` emit one JSONL record per line with top-level `pid` and `start_ticks` fields, so RFC-0007 task 2 becomes:

```sh
gauge --ports --jsonl | stride pick --jsonl --show command,local_port | gauge signal --stdin-jsonl   # k = 3
```

`--show` takes top-level field names (or 1-based column numbers in `--delimiter` mode) only. Path expressions would be a query language, and `jq` exists.

---

## 6. Location Handoff ($\mu$, invariant E5)

### 6.1 The type

`Loc = (path, line, col)`. `line` and `col` are 1-based; `col` counts Unicode scalar values. Two encodings:

- **Text:** `path:line:col`, for display and for `Yank(Reference)`.
- **NUL:** `path NUL line NUL col NUL`, for programs. `seam --locate=nul`. This is the only form a script should read, because a path may contain `:`.

### 6.2 `Edit` in `seam`

`seam` has no `"process"` effect and keeps none. On `Edit`:

- launched with `--locate[=nul]`: restore the terminal, write the `Loc` to standard output, exit 0;
- otherwise: yank the text form through OSC 52 and say so in a toast.

Every verb in §7 passes `--locate=nul`, so in normal use `e` opens the editor.

### 6.3 The editor adapter

`stride init bash` defines one function that turns a `Loc` into the right arguments:

| `$EDITOR` basename | Invocation |
| :--- | :--- |
| `hx` | `hx path:line:col` |
| `strop` | `strop +line path` (per `strop/docs/cli.md`) |
| `nvim`, `vim`, `vi` | `$EDITOR +line path` |
| `code` | `code -g path:line:col` |
| `emacs`, `emacsclient` | `$EDITOR +line:col path` |
| `nano` | `nano +line,col path` |
| anything else | `$EDITOR +line path` |

Column is passed only where the editor's own column convention is known to match.

---

## 7. Verbs and Widgets (fixes A16)

The compositions that make the tools one system currently live in the user's dotfiles. `stride init bash` ships the core `__collet_edit_loc` adapter, upgraded `seame`, and `Ctrl-T` / `Alt-C` widgets; optional ergonomic shell verbs are opt-in behind **`stride init bash --verbs`**.

**Collision-free naming rule.** Earlier two-letter names (`sg`, `sl`, `sc`) collide with real binaries (`sg` collides with `ast-grep` and `/usr/bin/sg`; `sl` with the classic steam-locomotive binary). Every opt-in verb uses a non-colliding 3-letter mnemonic and is emitted **only** if `type -t <name>` is empty at init time. Collet never shadows a command (RFC-0008 §4). `stride doctor` lists any verb that was skipped.

| Verb / Widget | Expansion | Closes |
| :--- | :--- | :--- |
| `seame [args…]` | `seam --locate=nul "$@"` → `__collet_edit_loc` (treats exit `130` as clean cancel) | interactive edit handoff |
| `rgs PATTERN [rg args…]` *(opt-in `--verbs`)* | `rg --json … \| seam --locate=nul` → `__collet_edit_loc` | task 5 |
| `cks [cargo args…]` *(opt-in `--verbs`)* | `cargo check --message-format=json … \| seam --locate=nul` → `__collet_edit_loc` | task 9 |
| `gls [REVSPEC]` *(opt-in `--verbs`)* | looping `git log --format=$'%h\t%cr\t%an\t%s' … \| stride pick --delimiter=$'\t' --show 1,2,3,4 --emit 1` → `seam "$oid"`, preserving cursor & query across picks until `Esc`/`Ctrl-C` (`130`) | task 14 |
| `Ctrl-T` widget | `fd -0 \| stride pick --read0 --print0 --multi` → insert quoted paths at Readline cursor | task 6 |
| `Alt-C` widget | `fd -t d -0 \| stride pick --read0 --print0` → `cd` | directory choice |
| `z`, `zi`, `pick` | as today (treating exit `130` as clean cancel) | task 7 |

Under Stage A, `Ctrl-T` and `Alt-C` are `bind -x` functions; under Stage B `libstride.so` dispatches them cleanly without breaking the `<= 512 KiB` binary budget.

---

## 8. Pager Routing (invariant E3, fixes A14)

`bridges::env_vars` gains:

| Variable | Value | Note |
| :--- | :--- | :--- |
| `PAGER` | `seam -F` | |
| `MANPAGER` | `seam --man` | replaces `sh -c 'col -bx \| bat -l man -p'`; works with either `man` encoding, so `MANROFFOPT` is no longer needed |
| `BAT_PAGER` | `seam -F` | |
| `SYSTEMD_PAGER` | `seam -F` | systemd may refuse a non-`less` pager in secure mode; then it prints unpaged |
| `GH_PAGER` | `seam -F` | already set |

`less` remains installed as the fallback for programs that call it by name.

---

## 9. Proof Obligations (`lean/Collet/Lens.lean`)

| | Law | Statement |
| :--- | :--- | :--- |
| **L-I** | Non-injection | For all input, the bytes `seam` emits for a `styled` document contain `ESC` only inside sequences of the accepted SGR grammar. |
| **L-II** | Overstrike preserves text | Decoding overstrike yields exactly the visible characters of the input, with the same total display width. |
| **L-III** | Sniffing is total and ordered | `sniff` returns exactly one lens for every input, and returns `rg-json` or `cargo-json` whenever their predicates hold, regardless of whether `json` also holds. |
| **L-IVa** | Whole-record membership | In whole-record mode (`--jsonl` or `--emit all`), every line `pick` emits is byte-equal to an input line, and emitted lines preserve input order. |
| **L-IVb** | Field projection soundness | In delimited field-emission mode (`--delimiter D --emit cols`), every emitted record equals the exact join (by `D`) of the valid 1-based projected columns from its corresponding original input record, in input order, with no out-of-bounds panic or cross-record bleed. |

Grouping correctness for `rg-json` and `cargo-json` (hits per file equal `match` events per file; diagnostics equal `compiler-message` events) is covered by fixture and property tests, not Lean.

---

## 10. Non-Goals

1. **No re-execution.** `seam` does not re-run the search when the query changes. Live grep needs a subprocess.
2. **No previews in `pick`.** A preview pane is a second document surface inside the picker.
3. **No parsing of `--help` or `man` structure.** `styled` displays them. RFC-0004 §1.3 item 3 stands.
4. **No listing lens for `eza` or `ls`.** `eza` has no machine output.
5. **No mutation.** Unchanged from RFC-0003.

---

## 11. Explored Alternatives

1. **Give `seam` the `"process"` effect so `seam --rg PATTERN` works (rejected).** It removes a static guarantee to save typing that a verb saves equally well.
2. **`exec` the editor from `seam` (rejected).** No fork is involved, but it still needs the `"process"` effect, and it makes `seam`'s behaviour depend on `$EDITOR`.
3. **Map incoming colours onto semantic tokens (rejected).** There is no sound mapping from "red" to a role. Passing ANSI-16 through the calibrated terminal palette gives a coherent look without guessing.
4. **A separate `lens` binary (rejected).** It would duplicate `seam`'s viewport, which is the argument RFC-0007 finding B6 accepts for tools in the same position.
5. **Use `bat` for `man` and keep two pagers (rejected).** It is the current state and the cause of A14.

---

## 12. Implementation Breakdown

1. `stride pick` record (`--jsonl --show`, `--delimiter/--show/--emit`) & NUL (`--read0/--print0`) modes; `Lens.lean` L-IVa / L-IVb; `gauge --ports/--procs --jsonl` (#44).
2. `collet-term::sgr` and `PlainDocument` `StyleRuns` upgrade; `Lens.lean` L-I, L-II; pager routing in `bridges::env_vars` (#45).
3. Unified `DocumentKind::Locations(LocationDoc)` (`collet.loc.v1`, `rg-json`, `cargo-json`, explicit `--lens=loc`), sniff order (`Lens.lean` L-III), `seam --locate=nul`, `__collet_edit_loc`, `seame`, `Ctrl-T`/`Alt-C`, and opt-in `stride init bash --verbs` (`rgs`, `cks`, `gls`) (#46).

## 13. Resolved Decisions

1. **Verb names:** Colliding two-letter names (`sg`, `sl`, `sc`) are rejected; non-colliding opt-in `rgs`/`cks`/`gls` (behind `--verbs` and `type -t` guards) ship alongside upgraded `seame` and `Ctrl-T`/`Alt-C`.
2. **`cat` vs `bat`:** RFC-0003 §1.3 item 5 keeps `bat` as the one-shot syntax printer; E3 governs paging only.
3. **OSC 8 hyperlinks:** Dropped in `collet-term::sgr` to preserve the strict SGR-only non-injection law (L-I).
