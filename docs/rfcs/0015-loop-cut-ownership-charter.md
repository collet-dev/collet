# RFC-0015: The Loop Cut — Ownership by Surface, the Drive Rung & a First-Party `strop`

- **Status:** Accepted (not implemented)
- **Date:** 2027-01-01
- **Milestone:** `M11` (`v0.8.0`)
- **Tracking:** #55 (§12)
- **Depends on:** [RFC-0007](0007-basis-revision-and-tier1-audit.md) (basis, closure C4), [RFC-0008](0008-unified-experience-charter.md) (surfaces, invariants E1–E8), [RFC-0009](0009-key-canon.md) (key canon), [RFC-0010](0010-universal-lenses.md) (Present, location handoff)
- **Governs:** [RFC-0016](0016-design-source-and-first-party-conformance.md), [RFC-0017](0017-pace-benchmark-runner.md)
- **Refined by:** [ADR-0013](../decisions/0013-first-party-coverage-and-pace.md) (D2 coverage rule, D6, D12, §10: `bat` and `pi` leave the set)
- **Amends:** [RFC-0001](0001-monorepo-architecture.md), [RFC-0003](0003-seam-diff-pager.md), [RFC-0005](0005-terminal-design-and-presentation.md), [RFC-0007](0007-basis-revision-and-tier1-audit.md), [RFC-0008](0008-unified-experience-charter.md), [RFC-0009](0009-key-canon.md), [RFC-0010](0010-universal-lenses.md), [RFC-0012](0012-bridge-adoption-and-doctor.md), [docs/tier-1-admission.md](../tier-1-admission.md); section by section in §8. Recorded in [ADR-0012](../decisions/0012-loops-are-first-party.md)

---

## 1. Problem

The functional set is accepted: one tool to search, one to manage git, one to read, and so on. It is being formalised separately (`docs/basis/`, `models/relational/`, the draft world charter in [#54](https://github.com/collet-dev/collet/pull/54)). This RFC answers a different question: **where must first-party code end, and where may upstream begin, for the result to be cohesive?**

The current answer does not reach RFC-0008's own goal, "one terminal that looks, feels and behaves the same wherever a human reads or acts in it" (RFC-0008 §1).

1. **The ladder cannot deliver the goal.** A bridge reaches colour and some keys. It cannot reach layout, interaction grammar or on-screen hints. §2 goes through the carriers one by one.
2. **Cohesion can never trigger ownership.** RFC-0008 §4 step 4 allows Own only through RFC-0007 §6, which asks whether a candidate addresses root causes R1 to R4. Those are capabilities. A tool that works and feels foreign always loses the argument.
3. **The ladder was about to delete owned surfaces.** The accepted, not-started strop RFC `docs/rfcs/2026-12-31-collet-bridges-security-decommissioning-and-ratchet.md` (`stropdev/strop`) cites the ladder to cut strop's editable folder buffers in favour of `yazi --chooser-file` ([stropdev/strop#1225](https://github.com/stropdev/strop/issues/1225)) and its commit graph and branch manager in favour of `seam` and `lazygit` ([stropdev/strop#1226](https://github.com/stropdev/strop/issues/1226)).
4. **The gate does not see it.** In `docs/basis/tools.toml` one operator carries `violates_c4 = true` (`bat.man_pager_incoherent`). `lazygit.interactive`, `yazi.interactive`, `dust.interactive` and `tmux.attach` all carry `false`, and tasks T18, T19 and T26 reach their goals through the last three.
5. **The first-party projects have drifted too.** No sibling repository depends on a `collet-*` crate. They run four terminal stacks: `collet-tui` here, `ratatui` in strop and cadence, `crossterm` with `writfold-cells` in writfold. The accent `#E8985F` is a separate constant in strop (`crates/strop-core/src/theme/copper.rs:28`) and in `collet-term` (`palettes.rs:43`). RFC-0016 deals with this item.

---

## 2. What Carries the Fragmentation

| Carrier | Fixable from outside the tool? | Mechanism | What remains |
| :--- | :--- | :--- | :--- |
| Colour (hue) | Yes | Terminal ANSI-16 slots; environment variables or theme files for truecolour tools | Role meaning: a tool's "cyan" means what that tool chose |
| Glyphs (borders, icons, bars, spinners) | Rarely | A few config switches | Most of it |
| Layout, density, chrome | **No** | None | All of it |
| Key bindings | Partly | Keymap config where offered | Mode structure, prefixes, collisions |
| Interaction grammar (focus, marking, cancel ladder, search or filter, what `Enter` does) | **No** | None | All of it |
| On-screen hints and help being true (E8) | **No** | None | All of it |
| Degradation and terminal hygiene (`NO_COLOR`, narrow width, resize, alt-screen restore) | **No** | Only by choosing tools | All of it |
| Output of one-shot commands | Yes, when the result is navigated | Machine output into an owned viewer under an owned verb | The raw command keeps its upstream look |
| Paging, picking, editor handoff | Yes | `PAGER` / `MANPAGER` / `EDITOR`, verbs, one location grammar | Programs that call `less` by name |
| CLI flags, help and error text | No, and it should not be | None | Intentional: shared with scripts, agents and documentation |
| Config and state location | Yes | Generated config plus `stride doctor` | Upstream config-schema churn |

Every "No" row except CLI flags belongs to a program that holds the input loop. **That is the cut.**

---

## 3. Decisions

Cite these as "RFC-0015 D4". RFC-0001 §6 and the draft world charter also number their decisions from D1.

### D1. Classify surfaces, not tools

A *surface* is any place a human reads or acts (RFC-0008 §3). One tool can expose several: `duckdb` is plumbing through `-json` and a loop through its REPL.

| Class | Definition |
| :--- | :--- |
| **Loop** | Holds the terminal and interprets keys |
| **Stream** | Prints and exits |
| **Plumbing** | Its output goes to another program |
| **Host** | Contains other surfaces: terminal emulator, shell, multiplexer |

These four classes decide ownership. The eight classes of RFC-0008 §3 (Line, Picker, Document, …) still describe what a surface is for, and each of its postures still applies.

### D2. One rule per class

| Class | Rule |
| :--- | :--- |
| **Loop** | First-party, or not in the set. There is no Bridge rung for loops; theme and keymap generators for borrowed loops are not built |
| **Stream** | Keep the upstream engine. Colour it through the palette. When the result is navigated, present it through an owned viewer under an owned verb |
| **Plumbing** | Borrow untouched |
| **Host** | D7 |

**Use what we built.** In every class, where a first-party surface covers a function, the borrowed tool for that function leaves the set. "Covers" means the same job in the same place: `seam` prints a highlighted file at the prompt, so `bat` goes; a folder buffer inside strop does not print a listing at the prompt, so `eza` stays. Where the first-party surface is behind the tool it replaces, the difference is that surface's backlog. It is not a reason to keep two.

### D3. The stream-own test

A stream is owned only when **all three** hold:

1. it has a live phase the human watches that cannot be restyled from outside;
2. its engine is small, with no long domain tail;
3. few other programs depend on its flags.

`hyperfine` passes ([RFC-0017](0017-pace-benchmark-runner.md)). `rg`, `fd`, `eza`, `dust`, `jq`, `sd`, `xh`, `duckdb` and `watchexec` do not, and stay exactly as they are.

### D4. A new rung: Drive

The ladder becomes **Borrow, Bridge, Present, Drive, Own**.

| Rung | Meaning | Applies to | Example |
| :--- | :--- | :--- | :--- |
| **5. Own** | First-party surface and engine | Any class | `gauge`, `seam` on a diff |
| **4. Drive** | An owned interactive surface that drives a borrowed engine in both directions. The engine is an upstream binary or a presentation-free library | Loop | strop's git buffers over libgit2 and the `git` binary (§5) |
| **3. Present** | A read-only, after-the-fact view of one stream | Stream | `rg --json \| seam` |
| **2. Bridge** | Collet generates the tool's own configuration | Stream, Host; never Loop | `LS_COLORS`, `gitconfig-colors` |
| **1. Borrow** | Used as shipped | Stream, Plumbing, Host | `jq` |

The engine of a Drive surface is one of two things:

- the **upstream binary**, through its documented machine interface; or
- a **linked library** with no opinion about anything the human sees or presses (D9).

One surface may use both. Whichever it uses, it must satisfy three constraints:

1. the engine is invoked through reified effects (closure C5);
2. only documented, stable interfaces are used. For the `git` binary: porcelain v2, `-z` and `--format`. For a library: its public API;
3. the surface can show the command it ran where a command ran, and names the operation otherwise.

**Drive is never hosted in `seam`.** RFC-0010 §2 item 6 and §10 items 1 and 5 stand: no re-execution, no mutation, and no subprocess in a pager that reads untrusted bytes.

### D5. Admission is per surface

1. The unit of admission is a **surface** (a lens, a tab, a verb, a buffer), not a tool. It is hosted in the binary whose effect profile fits. A new binary is justified only when no existing binary holds the effects the surface needs. This is the working part of RFC-0001 §6 D2's reasoning (least-privilege effect isolation).
2. The Own test gains an **experience clause**: a loop in the set must be first-party, independently of the capability test R1 to R4 (RFC-0007 §4, §6).
3. RFC-0007 §3.2 and its audit B6 minimise the number of *binaries* for a given capability. The quantity to minimise is the number of **interaction grammars a human meets**. The target is one canon across every first-party loop.

### D6. Removed from the set

| Out | Why | Function now carried by |
| :--- | :--- | :--- |
| `lazygit`, `gitui`, `tuicr`, `gh-dash` | Borrowed git loops | strop's git buffers (§5); `seam` for read-only review |
| `hx`, `nvim` | Editors that are not the editor | `strop` |
| `yazi` | Borrowed file-manager loop | strop's folder buffers (§5) |
| `hexyl` | Covered by a first-party surface (D2) | `seam --hex` (task T23) |
| `bat` | Covered by a first-party surface (D2): `seam` is the one front door for highlighted print | `seam --inline`; its gaps are listed in §10 (#64) |
| `pi` | Borrowed agent-harness loop | the first-party harness (D12) |
| `fastfetch` | Cosmetic; no catalogue task | nothing |

The editor handoff $\mu$ stays **editor-agnostic**: `path:line:col` through `$EDITOR`, as in RFC-0010 §6.3. A person who sets `EDITOR=hx` still lands on the right line. What stops is generating themes or key bridges for other editors.

### D7. The frame is unowned and unbridged

1. No multiplexer (`herdr`, `tuios`, `tmux`) is bridged. Out of scope: generated multiplexer themes, the `tmux` key bridge (RFC-0009 §7.1), multiplexer scoring and the `herdr` check in `stride doctor` (RFC-0012 §2.4).
2. The instruments stay **multiplexer-neutral**: they must work inside any frame or none. `reel` already does, because its ring is keyed on `tty_nr` (RFC-0013 §2.2). The neutrality bullet of `docs/tier-1-admission.md` §2 is unchanged.
3. The frame is recorded as a **known coherence gap**, not as conformance. If a first-party frame tool is ever built, it will be outside Collet.
4. The reason for not owning the frame is that it has the least interaction and the highest blast radius of any loop. The reason given in RFC-0007 §6, "requires a full VT state machine", is not the reason.
5. The terminal emulator and bash remain hosts, reached through standards: the palette and OSC 133. Their generated colour schemes stay.

### D8. `strop` is first-party

strop is a member of the same system, not an external editor on the same row as `nvim`. It owns the loops for **editing, git management and file navigation**. It stays in its own repository with its own view layer. §5 states the contract.

### D9. Reuse

A linked dependency is acceptable only if it has **no opinion about anything the human sees or presses**. Three modes, most stable first:

1. **Upstream binary over its machine format**, for anything with a long domain tail.
2. **Algorithm reuse, code rebuilt** under this repository's bar, for small kernels where proofs mean something.
3. **Crate reuse**, only for I/O plumbing with no presentation. A library engine under D4 is this mode.

Configuration schemas, which Bridge depends on, are the least stable boundary of all.

### D10. The gate tells the truth

1. Every operator in `docs/basis/tools.toml` records its surface class.
2. A borrowed loop cannot satisfy a task. Such operators are flagged as violating coherence or removed, and the tasks they carried are re-routed through first-party surfaces (§6).
3. `dust` prints and exits. It is a stream; the operator name `dust.interactive` is wrong.
4. `duckdb`'s REPL is recorded as a borrowed loop beside the plumbing operator `duckdb.query_json`.
5. The relational model must be able to express rung and surface class. On `main` it has `ownerTool: lone Tier1Tool`, which is binary.

### D11. Tasks the catalogue must gain

The 26 tasks include no rebase, stash, conflict or push task, and no bulk file task. "Complete" for git and for file navigation is defined by tasks (§5), so these must be added. Adding them, and choosing their carriers, belongs to the basis and Alloy work. This RFC states the requirement only.

### D12. The agent harness is a surface

The agent harness joins the surface inventory. It is a loop, so by D2 it is first-party only.

- `writfold` exists today. It is first-party on its own render stack and conforms by audit (RFC-0016 §5).
- `tally` is the owner's model-free, Git-native ledger of agents' judgments and receipts, with a gate at commit and merge. Its repository holds the specification and models; no code yet.
- `heft` is named by the owner as planned. No repository exists yet.

Which of them carries which part of the harness is not decided here.

### D13. The conformance metric counts experience

`stride doctor`'s `conformance_pct` is `ok` checks over applicable checks. It measures what is *configured* and can approach 100% while the felt problem remains. It is restated to count **loops in the set that are first-party and pass the canon**. Configuration checks remain as checks; they stop being the headline number.

---

## 4. Surface Inventory and Targets

This replaces the inventory of RFC-0008 §4.1.

| Surface | Class | Rung | Note |
| :--- | :--- | :--- | :--- |
| `stride` line editor, prompt, `pick`, `Ctrl-R`, `zi` | Loop | Own | |
| `seam` | Loop; Stream under `--inline` and `-F` | Own; Present for other tools' output | |
| `gauge` | Loop; Stream under `--summary` | Own | |
| `reel` queries (`last`, `out`, `list`, `locs`) | Stream, Plumbing | Own | No loop of its own (RFC-0013 §1.3) |
| strop: editing, folder buffers | Loop | Own | First-party, own repository (D8) |
| strop: git buffers | Loop | **Drive** over git, by library and by binary | §5 |
| Agent harness: `writfold` today; `tally` and `heft` named | Loop | Own | First-party only. Conforms by audit (D12) |
| `rg`, `cargo` / `rustc`, `lake build` results | Stream, Plumbing | Present (`Locations`) | RFC-0010 §3.2, §3.3 |
| `git log`, `git show`, `git diff`, `man`, `--help` | Stream | Present | RFC-0010 §3.1, §8 |
| `duckdb -json`, `xh`, `jq` output | Plumbing | Present (`JsonStream`) | |
| `duckdb` REPL | Loop | Borrow, recorded gap | Cannot satisfy a task (D10) |
| Highlighted file print: `seam --inline` | Stream | Own | The one front door (D2, D6, §10) |
| `eza`, `fd`, `dust` | Stream | Bridge (colour) | |
| `sd`, `watchexec`, `gh`, `strace`, `gcloud` | Stream, Plumbing | Borrow | |
| Benchmark runner | Stream | Borrow (`hyperfine`), then Own | [RFC-0017](0017-pace-benchmark-runner.md) |
| `herdr`, `tuios`, `tmux` | Host | Borrow, recorded gap | D7 |
| Terminal emulator, bash | Host | Bridge through standards | Palette, OSC 133 |

---

## 5. Contract with `strop`

strop's side is specified in `stropdev/strop`, `docs/rfcs/`:

- `2027-01-01-first-party-loops-and-collet-contract.md`: the reversal of stropdev/strop#1225 and #1226, strop's own admission rule, the shell doors, and this contract;
- `2027-01-01-git-management-complete.md`: the git task list;
- `2027-01-01-folder-navigation-complete.md`: the folder task list;
- `2027-01-01-design-source-adoption.md`: adoption of RFC-0016.

What Collet relies on and what it promises:

1. **Split by mutation.** strop owns anything that changes the repository or the tree, and anything that takes several steps. `seam` and `stride pick` stay for read-only, pipeable use from the shell. `seam --pick-hunk | git apply --cached` still fits: `seam` emits a patch and `git` applies it.
2. **One location grammar, both ways.** `path:line:col`, 1-based, with `collet.loc.v1` for lists. A location list can be opened in strop, and strop can export a location. [stropdev/strop#1215](https://github.com/stropdev/strop/issues/1215) covers strop's cold-start parse and the export. Until it lands, `__collet_edit_loc` passes strop only the line (`bins/stride/src/cli_init.rs:273`).
3. **The same thing looks the same.** A diff hunk, a file list and a location render with the same roles in strop and in `seam` (RFC-0016 §5).
4. **Doors from the shell.** `strop <dir>` opens the folder view today. A direct door to git status is required; strop chooses its spelling. Both must exit back to the shell, and both need a measured cold-start budget. If a door feels like opening an editor, people will reach for the removed tool again.
5. **Completeness is a task list, not parity.** strop's git and folder subsystems are complete when they cover the lists in its RFCs. Anything outside the git list stays plain `git` in the shell.
6. **strop's growth is bounded by strop's rule.** A surface goes into strop only if its objects are text or locations and its verbs are the editor's verbs. Git and files pass. A process monitor, a prompt, a benchmark runner and a multiplexer do not; those stay here or outside.
7. **Which git engine runs.** strop uses libgit2 on its hot paths, as its own rules require: status, the gutter and index staging. The `git` binary is mandatory for any operation whose result depends on hooks, signing, credential helpers or the user's git configuration, so that the operation behaves exactly as the same command typed in the shell. Other reads may use either engine; strop decides. This is strop's rule for strop. Collet's own crates still may not link C `libgit2` (RFC-0001 §1, non-goal 2).
8. **Where the code lives is strop's business.** The git and folder surfaces stay in strop the product and leave the `Editor` type, by whatever boundary strop's own architecture rules allow. Collet states no requirement about strop's crates.

Collet builds no `LendTty`-style delegation to `yazi` or `lazygit`, and asks for none.

---

## 6. Gate Changes Required

| Operator or task | Today | Required |
| :--- | :--- | :--- |
| every `[[operator]]` | no surface class | `surface_class` recorded as `loop`, `stream`, `plumbing` or `host` |
| strop's tools and operators | `tier = "borrowed"` | recorded as first-party |
| `dust.interactive` (T18) | named and treated as interactive | a stream. T18 still passes |
| `yazi.interactive` (T19) | `violates_c4 = false` | flagged or removed. T19 re-routes through strop's folder buffers |
| `lazygit.interactive`, `hx.open_loc` | `violates_c4 = false` | flagged or removed. No task's witness uses them |
| `bat.highlight` | a borrowed stream operator | removed with the tool. No task's witness uses it. `seam`'s plain-file print has no operator today, so one is added |
| `bat.man_pager_incoherent` | the one operator with `violates_c4 = true`; `tests/basis.rs` uses it to show that the search rejects an incoherent pager | `bat` leaves the set, but the gate keeps a counterexample: this one, marked as not in the set, or another |
| `duckdb.query_json` (T24) | only operator for `duckdb` | kept as plumbing; the REPL is added as a borrowed loop |
| `tmux.attach` (T26) | `violates_c4 = false`, expected to pass | no longer satisfies the task. T26 has no first-party route, so it becomes a recorded gap (D7) |
| `tests/basis.rs` | asserts 26 of 26 and a fixed list of 17 borrowed tools | rejects any witness that passes through a borrowed loop; its expected counts are corrected to match |

The published claim "complete across all 26 catalogue tasks" therefore stops being true of T26 when the gate changes. That is the intended effect. The count is corrected in the same change, and the prose follows (§8).

---

## 7. The Trial

For two weeks `lazygit`, `gitui`, `tuicr`, `gh-dash`, `hx`, `nvim`, `hexyl` and `yazi` are off `PATH`. Gripsack generations make this reversible. Every reach for one is logged, with whether an owned path within three steps existed.

The purpose is **not** to decide whether to drop them; D6 has decided. The log is the completion backlog for strop's git and folder subsystems. A reach with no owned path becomes an issue in the repository that should have had one. #63 holds the protocol.

---

## 8. What This Amends

| Document | Section | Change |
| :--- | :--- | :--- |
| RFC-0001 | §1, non-goal 1; §6 D4 | `yazi`, `bat` and `fastfetch` leave the lists of external tools in the set |
| | §6 D2 | Refined: the test for a new binary is its effect profile (D5) |
| | §6 D1, D4 | **Upheld.** One monorepo; no rewrite of search, listing, JSON or stream tools |
| RFC-0003 | §1.3 item 5 | `bat` is no longer the one-shot printer; `seam` is |
| RFC-0005 | §3 | `yazi-theme.toml`, `tmux-theme.conf`, `fastfetch.jsonc` and `BAT_THEME` are no longer generated |
| RFC-0007 | §3.2, and audit B6 | Minimality is counted in interaction grammars (D5) |
| | §6, rows *Git console* and *File navigator* | Reversed in part. Collet still builds neither as a binary; both are first-party surfaces in strop, and `lazygit` and `yazi` leave the set |
| | §6, row *Multiplexer* | Same verdict, different reason (D7) |
| RFC-0008 | §3 | "Editors cleanly outside Tier 1" no longer means outside the system: strop is first-party. Agent harness added |
| | §4 | The ladder gains Drive. The decision procedure is replaced by D2 and D3. Both prohibitions stand |
| | §4.1 | Replaced by §4 of this RFC, including the `hx` / `strop` / `nvim`, `lazygit` / `gitui`, `yazi` and multiplexer rows |
| | §5, last paragraph | Conformance restated (D13) |
| | §9 item 4 | Narrowed: strop's text editing keeps its own Edit-posture grammar, but strop as a whole is no longer exempt. Its other surfaces are audited against the canon (RFC-0016 §5) |
| | §10 item 1 | "Own more surfaces beyond `reel` (rejected)" is superseded for loops |
| | §11 items 2 and 3 | Multiplexers leave the score; the `strop` relationship is D8 |
| RFC-0009 | §2, §6.4, §7.1, §7.3, §11 step 5 | The `tmux` and `yazi` key bridges, and `stride keys apply`, which exists only to write them, are not built |
| | §7.4 | The matrix loses the columns of removed loops and of `tmux` (RFC-0016 §5) |
| RFC-0010 | §8 | The `BAT_PAGER` row is struck |
| | §13 item 2 | Reversed: `seam` is the one-shot printer as well as the pager |
| RFC-0012 | §2.2 | `BAT_THEME` leaves the `Env` row. Rows `tmux`, `helix`, `yazi`, `lazygit`, `gitui`, `fastfetch` and `gh-dash` are struck, with the paragraph "New generators needed" |
| | §2.4 | The `tmux` / `yazi` key check, the `herdr` check, `BAT_PAGER` in the pager check and multiplexer scoring are struck; the summary line is D13 |
| | §3 | A bridge target must be a stream or a host reached through a standard, never a loop |
| | §8 steps 4 and 6 | Struck for the removed targets |
| `docs/tier-1-admission.md` | §1 | Gains the experience clause (D5) and the stream-own test (D3) |
| | §3 | The exclusion list loses the tools of D6, and strop |
| | §6 | Same restriction as RFC-0012 §3 |

RFC-0007's rejection of a git console cited strop's ownership of mutation. That part was right, and D8 keeps it.

`docs/terminal-basis.md` §2, the README and `AGENTS.md` restate these sections and are corrected with them (#56, #57). `stride keys` and the `helix`, `lazygit` and `gitui` generators were never shipped, so most of the change strikes obligations. Shipped code to remove: the `tmux`, `yazi` and `fastfetch` generators in `collet-term::bridges`, the `tmux` and `yazi` rows of `stride theme adopt`, `BAT_THEME`, `BAT_PAGER` and the `bat` row of `stride theme adopt`, and the `yazi_theme`, `tmux_conf` and `herdr_cursor` checks in `stride doctor`.

---

## 9. Order of Work and Organisation

The Collet instruments and the render kit stay in **one monorepo**. RFC-0001 §6 D1 is right that per-tool repositories recreate skew exactly where the look must change atomically.

1. Charter restatement, removals, gate honesty and the trial (this RFC, `M11`).
2. strop: reverse stropdev/strop#1225 and #1226, inventory git and folder coverage, shell doors (strop's repository).
3. Design source extraction and strop's adoption (RFC-0016, `M12`).
4. The benchmark runner (RFC-0017, `M13`). It is small and independent, so it may start earlier, but it ranks below the design source.

Nothing new beyond these is built until the trial shows a specific gap.

---

## 10. Non-Goals, Open Questions & Flip Conditions

### Non-goals

1. No rewrite of `rg`, `fd`, `eza`, `dust`, `jq`, `sd`, `xh`, `duckdb` or `watchexec`.
2. No multiplexer, and no bridge to one.
3. No wrapper under an upstream tool's name. RFC-0008 §4's prohibitions on shadowing and on parsing prose stand.
4. No move of strop or writfold onto the Collet render kit (RFC-0016 §3).
5. No decision here about strop's internal structure. Its own model decides that.

### Decided: one front door for a highlighted file

`bat` and `seam` both printed highlighted files, which gave two looks for one file. The owner decided on 2027-01-01: **`seam` is the front door and `bat` leaves the set** (D2, D6, [ADR-0013](../decisions/0013-first-party-coverage-and-pace.md)).

What `seam` has: `--inline` or `--paging=never` prints any document to standard output without opening `/dev/tty` (RFC-0005 §4). `PAGER="seam -F"` and `MANPAGER="seam --man"` are routed (RFC-0010 §8). Binary files print as hex, and control bytes in a file never reach the terminal.

Where `seam` 0.7.0 is behind `bat` 0.27.0, checked by running both on 2027-01-01:

| Gap | `seam` today | `bat` |
| :--- | :--- | :--- |
| **Tab indentation** | tab characters are dropped, in `--inline`, in the pager and in diffs, so Go and Makefile sources lose their indentation | kept |
| **Plain print** | `--inline` always draws line numbers and a divider; `--lens=plain` does not remove them | `--style=plain` |
| **Output to a pipe** | `seam FILE \| cmd` opens the pager on `/dev/tty`; `seam --inline FILE \| cmd` sends the gutter down the pipe | the file's text, unchanged |
| **Several files** | two files are a diff, and there is no concatenation | prints them in order |
| **Languages** | 24, by 7-role lexer. No INI, Perl, PowerShell, git configuration, systemd unit, C#, Kotlin, Swift or Protocol Buffers | 188 entries in `--list-languages` |
| **Naming the language** | only by file name or shebang, so piped source is uncoloured | `-l` |
| **Streaming** | `--inline` reads all of standard input before it prints | prints as input arrives |
| **JSON file** | prints as a table or tree; the source needs `--lens=plain` | prints the source |

`bat`'s line ranges, line highlighting and git change marks have no use in the owner's shell configuration, so they are not on the list.

These are `seam`'s backlog. #64 holds them as a checklist and says when the `bat` pin and the `cat` alias can go.

### Flip conditions

| If this is observed | Then reconsider |
| :--- | :--- |
| Spawn latency is felt in a live-query surface | Linking the `grep-*` and `ignore` crates instead of running `rg` |
| `gauge` or the pickers go unused in the trial, or the owner often works on machines without Collet | Less ownership |
| A persistent cluster of reaches in the trial for something no owned path covers | That cluster names the next surface to admit |

---

## 11. Explored Alternatives

1. **Keep the ladder and improve the bridges (rejected).** Every carrier that matters in §2 is out of a bridge's reach, and Bridge depends on the least stable boundary (D9).
2. **Own every tool (rejected).** Streams and plumbing carry no interaction grammar. Rewriting them buys nothing a human sees, and it breaks flags that scripts and agents share.
3. **Put the git and file loops in Collet (rejected).** Their objects are text and locations, and their verbs are the editor's. strop already has both subsystems; a second copy would add an interaction grammar.
4. **Host git mutation in `seam` (rejected).** See D4.
5. **Let borrowed loops stay, with the gap recorded (rejected).** That is RFC-0008 §4 step 5 today. The gap it records is the whole of the felt problem.

---

## 12. Tracking

`M11: v0.8.0`. RFC tracking issue: #55.

| Issue | Work |
| :--- | :--- |
| #56 | Restate `docs/tier-1-admission.md`, the README framing and exclusion list, and `docs/terminal-basis.md` §2 |
| #57 | Refresh `AGENTS.md` |
| #58 | Gate honesty in `docs/basis/tools.toml` and `tests/basis.rs` (§6) |
| #59 | Requirement on the basis and Alloy work: git write tasks, file tasks, rung and surface class (D10, D11) |
| #60 | Remove generators, key-bridge obligations and doctor checks for removed loops and multiplexers |
| #61 | Restate the `stride doctor` conformance metric (D13) |
| #62 | Surface inventory: first-party agent harness (D12) |
| #63 | The two-week trial (§7) |
| #64 | Retire `bat`: close `seam`'s print gaps (§10) |
| #65 | What Collet needs from strop (§5) |
| #66 | Wiki sync |
