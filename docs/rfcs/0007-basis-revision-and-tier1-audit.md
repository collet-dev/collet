# RFC-0007: Terminal Basis Revision (𝓑₂) & Tier 1 Audit

- **Status:** Accepted *(Supersedes original $\mathcal{B}_1$ framing in [docs/terminal-basis.md](../terminal-basis.md))*
- **Date:** 2026-12-31
- **Milestone:** `M7` (`v0.3.0` basis gate & prompt init), `M8` (`v0.4.0` lenses & record-preserving pick), `M9` (`v0.5.0` `reel`)
- **Tracking:** #39, #42, #47, #48
- **Amends:** [docs/terminal-basis.md](../terminal-basis.md), [docs/tier-1-admission.md](../tier-1-admission.md), wiki page *Terminal Completeness Basis*
- **Amended by:** [RFC-0015](0015-loop-cut-ownership-charter.md) (§3.2 and B6 minimality; §6 git console, file navigator and multiplexer rows), [RFC-0017](0017-pace-benchmark-runner.md) (§3.3 benchmark lift; §6.1 `reel` as the final instrument)
- **Companion RFCs:** [0008](0008-unified-experience-charter.md) (policy), [0009](0009-key-canon.md), [0010](0010-universal-lenses.md), [0011](0011-cli-grammar.md), [0012](0012-bridge-adoption-and-doctor.md), [0013](0013-reel-transcript-relay.md) (`reel` Tier 1 Admission)

---

## 1. Summary

The current basis (𝓑₁) states that Tier 1 (`gauge`, `seam`, `stride`) plus the Borrowed Giants is an *operationally complete, structurally minimal* basis over eight workstation domains. This RFC checks that claim.

Result:

1. **The completeness claim is a definition with no instances.** "Every daily engineering task factors into a chain of length $k \le 3$" quantifies over a task set that is never written down. What the 8-domain matrix actually shows is *coverage* (no empty cell), which is weaker and does not imply factorisation.
2. **Against an explicit catalogue of 26 tasks, 18 factor cleanly and 8 do not** (§4). The 8 failures have four root causes, none of which the current model can express.
3. **The minimality argument does not hold.** "Every plausible fourth binary duplicates ~90% of one of the three" is false for any tool that sits *above* the shell: none of the three can observe another command's output, so such a tool duplicates nothing.
4. **Tier 1 is uncovered in one of three structural positions.** Collet owns the position *inside* the shell (`libstride.so`) and *below* it (`stride`, `seam`, `gauge`). It owns nothing *above* it, which is where scrollback, copy, search and session state live.

The RFC establishes the revised, **multiplexer-agnostic** model (𝓑₂) in which completeness is a checkable statement, and gives a verdict on every candidate change to Tier 1 (§6). Short form: no rewrite of a Borrowed Giant is justified; **one new Tier 1 instrument is admitted**—an above-shell, zero-emulation, zero-TUI PTY transcript relay named **`reel`** ([RFC-0013](0013-reel-transcript-relay.md), `M9: v0.5.0`)—making `|Tier 1| = 4` (`gauge`, `seam`, `stride`, **`reel`**) both operationally complete and structurally minimal whether or not a terminal multiplexer is present.

---

## 2. Audit of 𝓑₁

Each finding cites the text it concerns. Measurements were taken on 2026-12-31 on the WSL2 workstation (`collet v0.2.0`, bash 5.3.9, tmux 3.8a, ripgrep 16.0.0).

### B1. Completeness is asserted, not shown

> "A CLI basis 𝓑 is operationally complete over $\mathcal{S} = \prod_{d=1}^{8} S_d$ iff every daily engineering task factors into a short chain ($k \le 3$)…"

No task set $T$ is defined in `docs/terminal-basis.md` or the wiki page. The "iff" therefore defines a property but nothing demonstrates that 𝓑₁ has it. The 8-domain matrix (wiki §4) shows each (domain, plane) cell is non-empty. Non-empty cells do not compose: `yazi`, `lazygit`, `dust`'s TUI and `tmux` copy-mode occupy $\mathcal{H}$ cells but have no reification $\eta$, so the claim "four bridge morphisms connect $\mathcal{H}$ and $\mathcal{M}$" holds only in the cells Collet owns.

Also: `docs/terminal-basis.md` links its "live web edition" to `https://collet-dev.github.io/basis.html`, which returns HTTP 404. The eight domains are listed only on the wiki, not in the repository.

### B2. The type set is not closed under the realisations it cites

> "$\tau \in \{\text{Bytes}, \text{Lines}, \text{SchemaJSON}, \text{UnifiedPatch}\}$"

The listed closures already use types outside this set:

- `seam --locate` emits `path:line:col`. That is a **location**, a distinct type whose only consumer is an editor.
- `gauge signal --pid P --start-ticks T` consumes a **typed reference** (`ProcessRef`), not a JSON document.
- Tools writing to a TTY emit **styled text** (SGR). While `v0.2.1` (Issue `#38`) fixed the 8 ms stdin poll race and added pure ANSI SGR stripping for diff sniffing (`patch_ansi.rs`, where `sniff_stream_kind` returns `Unknown` only on empty input), `seam` still strips colour runs in `PlainText` so `git -c color.ui=always log | seam --inline` renders monochrome until RFC-0010 §3.1 lands.

### B3. $\chi$ is not type-preserving

> "$\chi : \text{Stream}\langle\tau\rangle \to \text{Option}\langle\tau\rangle$"

`stride pick --multi` returns a list, not an option. `stride pick --json` returns a `stride.pick.v1` envelope of `{index, line, score}`, not a $\tau$. More importantly `pick` treats every input as an opaque line: it cannot show one field of a record while emitting the whole record. So over `SchemaJSON` the human is choosing among raw JSON strings. This breaks the flagship closure:

```sh
gauge --ports --json | jq -c '.data.ports[]' | stride pick | gauge signal --stdin-jsonl   # k = 4
```

`gauge --ports --json` is one envelope with a `data.ports` array (verified), so `jq` is needed to explode it, which makes the chain four stages against a stated bound of three.

### B4. $\epsilon_{\text{view}}$ and $\chi$ are not orthogonal

> "four orthogonal bridge morphisms"

`seam --pick-hunk`, `seam --locate` and `Y` make `seam` a choice morphism: the human views a document and returns a sub-object of it (a hunk, a location). `stride pick` is a view with a selection. Both are instances of one bridge, *view-then-select*, at two sizes (alternate screen and inline drawer). The code reflects this: list movement, marking and incremental text entry are implemented three times with different keys (RFC-0008 findings A3, A4).

### B5. $\mathcal{H}$ maps are reducers, not lenses

> "pure state-reducer lenses $V : S_d \times \text{Event}_{\text{TTY}} \to S_d' \times \text{Effect}$"

A lens is a get/put pair satisfying the lens laws. $V$ is a Mealy machine. No lens law is claimed or proved anywhere, so the word should go. This matters beyond terminology: calling `seam` a lens hides that it is read-only ($S_d' = S_d$ up to view state) while `gauge` reifies an effect (`SendSignal`). The useful invariant is the one the code already follows and the model never states: **an $\mathcal{H}$ surface never mutates workstation state directly; it emits a typed effect value that an $\mathcal{M}$ morphism applies** (`seam --pick-hunk | git apply --cached`, `gauge signal`).

### B6. Minimality is argued by non-duplication, in one direction only

> "Every plausible fourth binary duplicates ~90% of one of these three attachment points."

The three examples given (a picker, a JSON pager, a socket inspector) are all tools in the same position as the existing three. The argument says nothing about a tool in a different position (§3.2), and gives no lower bound either: by B4 the picker and the pager share a bridge, so "three" counts packaging decisions, not primitives.

### B7. The model has no notion of the past

$\Omega$ lifts a command into the future (watch) or into a distribution (bench). `stride` records *commands*. Nothing records *output*. Any task of the form "act on what the last command printed" has no chain in 𝓑₁ except re-running the command (wrong when it is slow or not idempotent) or selecting text with the mouse in the terminal emulator (outside 𝓑, and a human scrape).

### B8. Zero-Scraping covers machines only

Zero-Scraping Closure forbids a *pipeline* from parsing prose. It says nothing about a *human* re-reading a path, hash or PID off the screen and typing it again, although the tool that printed it had it in structured form. `cargo check --message-format=json`, `rg --json` and `git log --format=…` all carry exact locations or ids that no $\mathcal{H}$ surface in 𝓑₁ can hand to the next tool.

### B9. Latency Closure: measured

| Probe | Budget | Median | p95 | Note |
| :--- | :--- | ---: | ---: | :--- |
| `stride hook` (process, empty history DB) | < 2 ms | 1.94 ms | 2.31 ms | fork+exec floor on this machine is 0.56 ms |
| `seam --inline Cargo.toml` | < 10 ms cold | 0.77 ms | 0.89 ms | |
| `gauge --summary --sample-ms 0` | none stated | 7.54 ms | 8.09 ms | |

The prompt budget holds at the median and fails at p95, before counting the two command substitutions that `stride init bash` (`bins/stride/src/cli_init.rs`) runs on every prompt (`$(builtin jobs -p)` and `$(HISTTIMEFORMAT='' builtin history 1)`), each of which forks a subshell. The fix must preserve Bash 5.1/5.2 portability rather than assuming Bash 5.3 unconditionally: replace `$(builtin jobs -p)` with the zero-fork Bash 4.4+ parameter transformation `local _j='\j'; local job_count="${_j@P}"`, and gate `${ HISTTIMEFORMAT='' builtin history 1; }` on `BASH_VERSINFO` ≥ 5.3 (falling back cleanly on Bash 5.1/5.2 or Stage B `libstride.so`). This is a small defect, recorded here because the closure is stated as an invariant.

### B10. The domain list omits the dominant loop

The eight domains have no row for **build, test and diagnostics**, which is the loop a Rust workstation spends most of its time in, and none for **documentation and help** (`man`, `--help`). D7 merges three unrelated things (session, environment, clipboard).

---

## 3. The Revised Model (𝓑₂)

### 3.1 Objects

$$\tau ::= \text{Bytes} \mid \text{Lines} \mid \text{Rec}\langle s \rangle \mid \text{Patch} \mid \text{Loc} \mid \text{Ref}\langle d \rangle \mid \text{Styled} \mid \text{Block}$$

- $\text{Rec}\langle s\rangle$: one record of schema $s$ per line (JSONL). A JSON envelope holding an array is *not* a stream of records.
- $\text{Loc}$: `(path, line, col)`.
- $\text{Ref}\langle d\rangle$: a typed handle into domain $d$ (`ProcessRef`, commit id, path).
- $\text{Styled}$: text with a safe subset of SGR attributes.
- $\text{Block}$: one command's recorded transcript `(command, output, exit, t₀, t₁)`.

Each type has a sub-object relation $\text{Sub}(\tau)$: a line of `Lines`, a hunk of a `Patch`, a node of a `Rec`, a `Loc` or `Ref` occurring in any of them.

### 3.2 Positions

A tool's capabilities are fixed by where it runs relative to the shell process. There are exactly three places:

| Position | Relationship to `bash` | Can do | Cannot do | Owned today |
| :--- | :--- | :--- | :--- | :--- |
| **Inside** | Loaded into the shell's address space | Line editing, prompt, completion, read shell variables, change cwd | See child output | `libstride.so` |
| **Below** | Foreground child on the TTY | Full-screen or inline surface over data handed to it | See anything it was not handed | `stride` (CLI), `seam`, `gauge` |
| **Above** | Between the terminal and the shell (owns the PTY master) | See every byte in both directions: transcript, scrollback, layout, session persistence | Know shell state unless told (OSC 133 marks) | **`reel`** (`M9`, [RFC-0013](0013-reel-transcript-relay.md)); external: `herdr`, `tuios`, `tmux`, terminal emulator |

This replaces "three `/dev/tty` attachment points". Linux file-descriptor physics fixes exactly three positions relative to `/bin/bash`. Because a tool *inside* or *below* the shell cannot observe a sibling child's output stream, owning all three positions without assuming a terminal multiplexer yields `|Tier 1| = 4` (`stride` Inside+Below, `seam` & `gauge` Below, `reel` Above).

### 3.3 Bridges

| Bridge | Signature | Replaces | Realised by |
| :--- | :--- | :--- | :--- |
| **Reify** $\eta$ | $\mathcal{H} \to \text{Rec}\langle s\rangle$ | $\eta$ | `--json` / `--jsonl` |
| **View-select** $\sigma$ | $\text{Stream}\langle\tau\rangle \to \text{List}\langle\text{Sub}(\tau)\rangle$ | $\epsilon_{\text{view}}$ and $\chi$ | `seam`, `stride pick` |
| **Handoff** $\mu$ | $\text{Loc} \to \mathcal{H}_{\text{editor}}$ | (implicit) | `$EDITOR` adapter (RFC-0010 §6) |
| **Recall** $\rho$ | $\text{Session} \to \text{Stream}\langle\text{Block}\rangle$ | (missing) | **`reel`** (`M9`, [RFC-0013](0013-reel-transcript-relay.md)) |
| **Lift** $\Omega$ | $(\mathcal{S} \to \tau) \to \text{Stream}_t \mid \text{Dist}$ | $\Omega$ | `watchexec`, `hyperfine` |

Two laws on $\sigma$ are worth stating because they are cheap to prove and make chains shorter:

- **Membership.** $\sigma(xs) \subseteq \text{Sub}(xs)$, order preserved. The surface may display a projection, but what it emits is the original sub-object, byte for byte.
- **Empty selection is a pager.** $\sigma$ with nothing selected has no output and no effect. A pager is the degenerate case, so one keymap and one widget set serve both.

### 3.4 Closures

| | Closure | Statement |
| :--- | :--- | :--- |
| **C1** | Zero-Scraping | No pipeline parses output formatted for a human — with one explicit, audited opt-in carve-out: the single shared `Loc` extractor (`reel locs` and explicit `seam --lens=loc`), which is never auto-sniffed on arbitrary pipes and emits schema-locked `collet.loc.v1` records for compilers lacking JSON output (e.g., Lean 4 `lake build`). |
| **C2** | Zero-Retyping | A human never re-types or re-locates a datum that a tool in the chain already held in structured form. |
| **C3** | Latency | < 2 ms median per keystroke and per prompt process, < 16 ms per frame. Measured in CI, not asserted. |
| **C4** | Coherence | Every $\mathcal{H}$ surface in the chain conforms to the experience invariants of RFC-0008. |
| **C5** | Reified effects | An $\mathcal{H}$ surface changes workstation state only by emitting a typed effect that an $\mathcal{M}$ morphism applies. |

C2 is the human-plane dual of C1. C4 makes "looks, feels, behaves the same" a property of the basis instead of a separate concern.

### 3.5 Completeness as a checkable statement

**Definition.** Fix a task catalogue $T$. Each task is a triple *(given, wanted, constraints)* over the objects of §3.1. 𝓑 is **complete for $T$ at bound $k$** iff every task has a witness chain of at most $k$ tool invocations whose adjacent types match and which satisfies C1 – C5.

**Explicit stage-counting rule ($k$):** Every distinct external command invocation in a task's witness chain (source, filter/picker, sink, or editor handoff) counts as `1` stage; shell redirection/pipe syntax and `0`-fork shell adapter functions (`__collet_edit_loc`, `xargs -r` argument passing) do not add a separate domain tool, whereas any intermediate data-reshaping process (`jq`, `cut`, `awk`) *does* count as a full stage.

This is a finite reachability and irredundancy check over a typed graph, so it belongs in an executable test, not in Lean:

- `docs/basis/tools.toml`: one entry per tool mode giving input type, output type, position, plane and effect class.
- `docs/basis/tasks.toml`: the catalogue, each task with its witness chain.
- `tests/basis.rs`: embeds `docs/basis/{tools,tasks}.toml` at compile time via `include_str!` (preserving `[components.collet_tests] effects = []` in `tauten.v2.toml`), verifies every witness type-checks against `tools.toml` and respects $k$, runs a real **typed-morphism BFS** over `tools.toml` to verify reachability independently of hand-written witnesses, and runs an **irredundancy check** confirming that removing any Tier 1 instrument drops reachable catalogue tasks. A task with no witness yet (e.g. `M8`/`M9` targets before landing) is listed with its milestone target and counted.

Completeness is then a number that moves, relative to a catalogue that grows from real friction. It cannot be more than that: no finite argument covers "every daily task".

---

## 4. Worked Catalogue

$k$ counts tool invocations including the final surface. "Fails" names the closure violated. Chains were checked against installed versions; chains marked † were derived from `--help` and source, not executed, because they deliver signals or modify the index.

| # | Task | Best chain in 𝓑₁ | $k$ | Result |
| :--- | :--- | :--- | :---: | :--- |
| 1 | Signal the process holding a port (interactive) | `gauge` `F6` → signal bar | 1 | ok |
| 2 | Same, with the choice inside a pipeline | `gauge --ports --json \| jq -c '.data.ports[]' \| stride pick \| gauge signal --stdin-jsonl` † | 4 | **fails bound** (B3) |
| 3 | Review unstaged changes | `seam` | 1 | ok |
| 4 | Stage chosen hunks | `seam --pick-hunk \| git apply --cached` † | 2 | ok |
| 5 | Search the project and open a hit | `rg --json P \| seam --locate` yields `stdin (json):N`, not the hit | – | **fails C2** |
| 6 | Open a file by fuzzy name | `fd \| stride pick` → `$EDITOR` | 3 | ok (newline in a path breaks it: no NUL mode) |
| 7 | Jump to a directory | `z` | 1 | ok |
| 8 | Recall a command | `Ctrl-R` | 1 | ok |
| 9 | Go to the first compiler error | `cargo check --message-format=json \| seam` shows a JSON tree, no location | – | **fails C2** |
| 10 | Read a manual page | `man` → `col \| bat` → `less` | 1 | **fails C4** (second pager, other keys) |
| 11 | Open a path printed by the previous command | none without re-running | – | **no chain** (B7) |
| 12 | Copy text from scrollback by keyboard | emulator or `tmux` copy-mode | 1 | **fails C4**; outside 𝓑 when not in `tmux` |
| 13 | Commit | `git commit` → `$EDITOR` | 2 | ok |
| 14 | Pick a commit from history and view its diff *(note: inspecting a known commit/range directly is already `git show HEAD~1 \| seam` or `seam HEAD~2..HEAD~1`, $k \le 2$; Task 14 is interactive selection from history)* | `git log --format=… \| stride pick \| cut … \| seam` | 4 | **fails bound and C1** (B3) |
| 15 | Inspect an HTTP JSON response | `xh … \| seam` | 2 | ok |
| 16 | Compare two benchmarks | `hyperfine --export-json - … \| seam --inline` | 2 | ok |
| 17 | Re-run tests on change | `watchexec -- cargo test` | 1 | ok (output then hits task 9) |
| 18 | Find what fills the disk | `dust` | 1 | ok (borrowed surface) |
| 19 | Rename or move files interactively | `yazi` | 1 | ok (borrowed surface) |
| 20 | Switch branch by choice | `git for-each-ref --format=… \| stride pick` → `git switch` | 3 | ok |
| 21 | Find the heaviest process in a grove | `gauge` | 1 | ok |
| 22 | Diff two command outputs | `seam <(a) <(b)` | 1 | ok |
| 23 | Inspect a binary file | `seam --hex` | 1 | ok |
| 24 | Query SQLite or Parquet and view | `duckdb -json … \| seam` | 2 | ok |
| 25 | Yank a commit id or path to the clipboard | `seam` `y` / `yf` for diffs only | 1 | **partial**: nothing for logs or search hits |
| 26 | Resume a session after disconnect | `tmux` | 1 | ok (borrowed surface) |

**18 of 26 pass. 8 fail or are partial.** Root causes:

| Root cause | Tasks | Fix | Where |
| :--- | :--- | :--- | :--- |
| **R1.** $\sigma$ cannot show a projection and emit the record | 2, 14 | Record mode for `stride pick`; record-per-line outputs | RFC-0010 §5 |
| **R2.** No surface understands machine formats that carry locations or ids | 5, 9, 25 | Unified `Locations` lens (`rg-json`, `cargo-json`, `collet.loc.v1`, `--lens=loc`) | RFC-0010 §3 |
| **R3.** No recall of output | 11, 12 | Multiplexer-agnostic above-shell PTY relay **`reel`** ($\rho$) | §6.1, [RFC-0013](0013-reel-transcript-relay.md) |
| **R4.** Coherence is not modelled | 10, 12 | Canon, pager routing, bridge adoption | RFC-0008, 0009, 0012 |

---

## 5. What the Audit Does Not Overturn

- **D3 (Bash stays).** No task failure traces to the shell language.
- **D4 (Borrowed Giants stay).** No failure traces to an $\mathcal{M}$-plane tool being inadequate. The failures are all at $\mathcal{H}$ surfaces or at bridges. Rewriting `rg`, `fd`, `jq` or `eza` would fix none of the eight.
- **The three existing tools.** Each still earns its place. `gauge` and `stride` have no overlap with anything proposed here. `seam` grows (RFC-0010) but stays one read-only surface.

---

## 6. Tier 1 Verdicts

Every candidate was considered without regard to the current charter's exclusions. Columns: which root cause it addresses, whether its core is bounded, and overlap with existing Tier 1.

| Candidate | Addresses | Bounded core | Overlap | Verdict |
| :--- | :--- | :--- | :--- | :--- |
| **Transcript relay** (**`reel`**, position Above) | R3 | Yes: zero-emulation PTY relay + OSC 133 segmenter, zero TUI, pure Unix pipes | None | **Admitted to Tier 1 (`M9: v0.5.0`).** Standalone Admission [RFC-0013](0013-reel-transcript-relay.md). |
| **Diagnostics / run console** | R2 (task 9, 17) | Yes | High with `seam` | **Not a binary.** Unified `Locations` lens plus opt-in verb (RFC-0010 §3.3). |
| **Git console** (staging, commit, rebase) | none of R1 – R4 | No: git porcelain is an open-ended compatibility surface, and it mutates | Medium | **Do not build.** `strop` already owns mutation in D4; commit history composes natively via `git log \| stride pick \| seam` (RFC-0010 §5). Four git TUIs are installed (`lazygit`, `gitui`, `tuicr`, `gh-dash`), which signals an unsettled preference, not a gap a fifth would close. |
| **File navigator** | R4 only | Medium | Medium (`seam` already has a file rail) | **Do not build.** `yazi` is native, maintained, and its defaults already match the canon except one key (RFC-0009 §7). |
| **Multiplexer** | R3, R4 | No: requires a full VT state machine | None | **Do not build.** Modern workstations run `herdr`, `tuios`, native terminal tabs, or `tmux` optionally; `reel` closes R3 cleanly without assuming or reimplementing a multiplexer. |
| **Terminal emulator** | R3, R4 | No | None | **Out of scope** for Dual-Home. Alder Terminal can implement OSC 133 natively; that changes nothing for WSL2. |
| **Custom shell** | none | No | Total with `stride` | **Do not build** (D3 stands). |
| **Disk instrument** | none | Yes | Low | **Not now.** `dust` passes task 18. Recorded because disk exhaustion has been a real incident on this workstation; a `gauge` storage tab is the cheap form if it recurs. |
| **Merge `seam` and `stride pick`** | B4 | – | – | **Do not merge binaries; merge the widgets.** One list, one document, one text field in `collet-tui` (RFC-0009). |
| **Rewrite a Borrowed Giant** | none | – | – | **Do not.** |

### 6.1 The one admitted 4th Tier 1 instrument: `reel` ($\rho$, `M9: v0.5.0`)

𝓑₂ is explicitly **multiplexer-agnostic**. Relying on `tmux` copy-mode for recall fails immediately on plain Windows Terminal / Ghostty / Alacritty / `herdr` / `tuios` sessions where `tmux` is not running, captures only the rendered screen grid (losing wrapped lines and raw bytes), and discards exit codes.

Instead, Collet admits **`reel`** as the 4th and final Tier 1 instrument (**Position: Above**), specified completely in standalone Admission **[RFC-0013](0013-reel-transcript-relay.md)**:

- **Naming:** renamed from the early draft working name `spool` to **`reel`** — zero `s<Tab>` collision with `seam`/`stride`/`sd`/`strop`, zero `$PATH` collision, crisp physical metaphor (an unedited tape reel of terminal output).
- **Zero-emulation, zero-TUI Unix design:** opt-in PTY relay (`COLLET_REEL=1` / `reel exec`, kill switch `COLLET_NO_REEL=1`, plain-shell fallback) that relays bytes transparently (`< 50 µs` hot path, passing `DA1`/`OSC 11`/`CSI u`/`OSC 52` untouched), keys per-pane rings by `tty_nr` from `/proc/self/stat` + relay start-ticks (never `fstat(/dev/tty)` `5:0`) in `$XDG_RUNTIME_DIR` (`0700` `tmpfs`, seamless isolation across `herdr`, `tuios`, `tmux`, and nested subshells), segments on `OSC 133` marks (`133;C;cmd=...` / `133;D;<exit>`) while pausing during `AltScreen` (`CSI ? 1049/1047/47 h/l`), and exposes pure pipe subcommands (`reel last`, `reel out`, `reel list`, `reel locs`) whose surfaces are `seam` and `stride pick`.
- **Dual budgets & blast-radius isolation:** `4 MiB`/block + `64 MiB` total / `256` blocks ring, `ignorespace` drop + hoisted `collet-term::{redact, vt_line}`, `queries_served` self-metering in `stride doctor`, and `ENOSPC` / ring-write errors disable recording silently without ever dropping PTY forwarding.
- **Formal proofs:** `crates/collet-reel` (`effects = []`) + `lean/Collet/Reel.lean` non-tautological Laws `R-I`–`R-IV` + `collet-calc reel`.

---

## 7. Amendments Adopted

1. **`docs/terminal-basis.md` and the wiki page:** replace §1 – §3 with §3 of this RFC (`|Tier 1| = 4`, multiplexer-agnostic 3 planes); fix the dead `basis.html` link to point to the wiki.
2. **`docs/tier-1-admission.md` §1:** add criterion 4 (*"Occupies a position or closes a bridge that no Tier 1 tool can"*), require Admission RFCs to name the catalogue tasks moved from failing to passing, and record **`reel`** ([RFC-0013](0013-reel-transcript-relay.md)) as the 4th admitted Tier 1 instrument.
3. **New (`M7`, #39):** `docs/basis/{tools,tasks}.toml` and `tests/basis.rs` (embedding TOML via `include_str!` to keep `collet_tests` at `effects = []`).
4. **`stride init bash` (`M7`, #42):** emit Readline-framed `OSC 133;A/B` and raw `133;C/D`; replace `$(builtin jobs -p)` with zero-fork Bash 4.4+ `local _j='\j'; local job_count="${_j@P}"`, and gate `${ HISTTIMEFORMAT='' builtin history 1; }` on `BASH_VERSINFO` ≥ 5.3 (or Stage B builtin).

---

## 8. Explored Alternatives

1. **Keep 𝓑₁ and add a task list as an appendix (rejected).** The model would still be unable to express six of the eight failures: it has no `Loc`, no notion of position, and no closure over the human plane.
2. **Prove completeness in Lean (rejected).** The statement is a reachability check over a hand-maintained table. A proof would restate the table. A test that fails when a tool mode disappears is the stronger guarantee.
3. **Count `jq` as free in $k$ (rejected).** It would make task 2 pass by definition. Needing `jq` between two Collet tools is a defect in the output shape of the first.
4. **Delegate recall ($\rho$) to `tmux` copy-mode (rejected).** Forces a terminal multiplexer dependency onto a workstation that runs plain terminal tabs, `herdr`, or `tuios`, captures rendered grids instead of true byte streams, and loses exit status. Replaced cleanly by multiplexer-agnostic `reel` ([RFC-0013](0013-reel-transcript-relay.md)).

---

## 9. Resolved Decisions & Ongoing Questions

1. **$k \le 3$ bound:** Kept uniformly across all chains (including chains with human choice $\sigma$); record-preserving `stride pick` and `--jsonl` outputs bring tasks 2 and 14 cleanly within $k \le 3$.
2. **`$EDITOR` target of $\mu$:** `stride init bash`'s `__collet_edit_loc` adapter supports both `strop` and `hx` (plus `nvim`/`vim`/`code`/`emacs`/`nano`), so $\mu$ stays editor-agnostic.
3. **Catalogue curation:** New tasks enter `docs/basis/tasks.toml` whenever a recurring daily workflow fails C1–C5 or exceeds $k \le 3$.
