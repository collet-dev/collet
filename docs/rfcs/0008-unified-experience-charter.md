# RFC-0008: Unified Experience Charter — Surfaces, Ownership Ladder & Experience Invariants

- **Status:** Accepted
- **Date:** 2026-12-31
- **Milestone:** `M7` (`v0.3.0`), `M8` (`v0.4.0`), `M9` (`v0.5.0`) — §7 *(note: `M6: v0.2.1` is already shipped and closed)*
- **Tracking:** Milestones `M7`–`M9` (#39–#48)
- **Depends on:** [RFC-0007](0007-basis-revision-and-tier1-audit.md) (model)
- **Governs:** [RFC-0009](0009-key-canon.md), [RFC-0010](0010-universal-lenses.md), [RFC-0011](0011-cli-grammar.md), [RFC-0012](0012-bridge-adoption-and-doctor.md), [RFC-0013](0013-reel-transcript-relay.md), [ADR-0002](../decisions/0002-strike-stride-toml.md)
- **Amends:** [docs/tier-1-admission.md](../tier-1-admission.md)
- **Amended by:** [RFC-0015](0015-loop-cut-ownership-charter.md) (§3, §4, §4.1, §5 conformance, §9 item 4, §10 item 1, §11 items 2–3), [RFC-0017](0017-pace-benchmark-runner.md) (§4.1 `hyperfine` row)

---

## 1. Goal

One terminal that looks, feels and behaves the same wherever a human reads or acts in it.

RFC-0005 and RFC-0006 unified **look** inside the three Collet tools and began to export it. This charter covers the other two words, **feel** (keys, motion, focus) and **behaviour** (flags, help, errors, exit codes, paging, handoff), and extends all three across tools Collet does not own.

It sets policy. It adds no code. The four companion RFCs carry the designs.

---

## 2. Where the Experience Breaks Today

All items were verified on 2026-12-31 against `collet v0.2.0` source, the installed binaries, and the workstation's deployed dotfiles. Companion RFCs refer to these by number.

### Inside the three Collet tools

| # | Finding | Evidence |
| :--- | :--- | :--- |
| **A1** | `j`/`k` scroll in `seam`. In `gauge` they do not move; `k` opens the signal bar. | `collet-diff/src/reducer_keys.rs`, `collet-proc/src/state_keys.rs` |
| **A2** | `g`/`G` are top/bottom in `seam`, grove filter / group rollup in `gauge`. | same |
| **A3** | `Space` freezes `gauge`, pages or marks in `seam`, and marks in `stride pick` only while the query is empty. | same, `collet-index/src/drawer.rs` |
| **A4** | `/` filters in `gauge` and searches in `seam`. Text entry is implemented three times: two accept only append and backspace; the third adds `Ctrl-U` and `Ctrl-W`. | same |
| **A5** | RFC-0003 §7.3 assigns `?` to both backward search and help. The code implements help only. | `reducer_keys.rs` |
| **A6** | RFC-0002 §3.4 assigns `I` to both IO sort and Irix toggle. The code sorts on `I`/`i` and toggles on `S`. | `state_keys.rs` |
| **A7** | Footer key hints are constant tables declared apart from the handlers that implement them. Nothing ties a hint to its behaviour. | `collet-diff/src/render_footer.rs`, `collet-index/src/drawer_render.rs` |
| **A8** | Three help layouts. `gauge` has `USAGE / MODES / OPTIONS`, `seam` has `USAGE / OPTIONS`, `stride --help` is one line, and `stride pick --help` is an error (`unknown pick option: --help`, exit 2). | binaries |
| **A9** | Palette naming differs: `--theme` in `gauge` and `seam`, `--palette` in `stride hook`; help lists `strop` in one and `strop-copper` in the other; both `COLLET_THEME` and `COLLET_PALETTE` are read. | `bins/*/src/cli*.rs`, `bins/libstride/src/bash_abi.rs` |
| **A10** | In `seam`, exit code 1 means both "differences exist" (`--exit-code`) and "could not resolve revision". | `bins/seam/src/main.rs` |
| **A11** | `seam` discards colour in its input, so `git log` through `core.pager = seam -F` is monochrome. | measured |
| **A18** | `seam` advertises `yf` (yank `path:line`) in RFC-0003 §7.3 and in its help overlay. It is unreachable: `y` acts immediately and the `y` prefix is never armed, so the `('y','f')` arm of the prefix handler is dead code. | `reducer_keys.rs`, `render_footer.rs` |
| **A17** | RFC-0004 §6.5 specifies `~/.config/collet/stride.toml`. No code in `bins/` or `crates/` refers to that file. | `grep` |

### Across the workstation

| # | Finding | Evidence |
| :--- | :--- | :--- |
| **A12** | `stride theme apply` writes `tmux-theme.conf` and `yazi-theme.toml`; neither tool's config loads them (`env.sh` and `gitconfig-colors` are loaded). The dotfiles hand-code the palette instead, and it has drifted: 142 uses of `#e08a52` there against `accents.focus = #E8985F` in `collet-term`. | `~/.config`, `dotfiles/home` |
| **A13** | `tmux` copy-mode uses emacs keys: `mode-keys` is unset and `$EDITOR` is `hx`, which does not contain `vi`. | `tmux.conf`, `tmux(1)` |
| **A14** | `man` pages go through `col \| bat`, a second pager with different keys. | `interactive.bash` |
| **A15** | `stride` emits no OSC 133 marks, so prompt navigation in `tmux` and Windows Terminal does nothing. | `grep` |
| **A16** | The compositions that make the tools useful together (`seame`, `bench`, `sql`, `pick`, `z`, `zi`) are hand-written in the dotfiles, not shipped by Collet. | `interactive.bash` |

---

## 3. Surfaces

A **surface** is any place a human reads or acts through the terminal. Every surface has a class and a position (RFC-0007 §3.2).

| Class | What it is | Position | Posture (RFC-0009) | Instances on this workstation |
| :--- | :--- | :--- | :--- | :--- |
| **Line** | The command line and prompt | Inside | Edit | `stride` + `libstride.so` |
| **Picker** | Transient choice over a stream | Below | Query | `stride pick`, `Ctrl-R`, `zi` |
| **Document** | Scrollable, searchable view | Below | Command | `seam`; `less`; `bat`; `man` |
| **Instrument** | Live full-screen view with actions | Below | Command | `gauge`; `yazi`; `lazygit`, `gitui`, `tuicr`, `gh-dash` |
| **Editor** | Mutates text | Below | Edit | `hx`, `strop`, `nvim` |
| **One-shot output** | Text a command prints and leaves | Below | none | `rg`, `eza`, `git`, `cargo`, … |
| **Scrollback / Transcript** | Everything already printed | Above | none / Command | **`reel`** (`M9`, [RFC-0013](0013-reel-transcript-relay.md), zero-TUI pipe relay); Windows Terminal, `herdr`, `tuios`, `tmux` |
| **Frame** | Status line, panes, tabs | Above | Command | `herdr`, `tuios`, `tmux`, the terminal emulator |

Collet owns the first two classes fully, two instances in the next two, and the **Transcript** (`Above` plane) via **`reel`** in `M9`, leaving Frame/multiplexing and Editors cleanly outside Tier 1.

---

## 4. The Ownership Ladder

For each surface there are four possible relationships. Higher rungs give more control and cost more to maintain.

| Rung | Meaning | Collet controls | Cost | Example |
| :--- | :--- | :--- | :--- | :--- |
| **4. Own** | A Tier 1 tool | Look, feel, behaviour | Design, proofs, maintenance forever | `seam` |
| **3. Present** | A Tier 1 surface renders the tool's *machine* output | Look and feel of the result; the tool keeps its behaviour | One pure parser per format, pinned to the tool's version | `rg --json \| seam` |
| **2. Bridge** | Collet generates the tool's own configuration | Colour, some keys, pager, editor | One generator per tool, plus adoption (RFC-0012) | `LS_COLORS`, `tmux` copy-mode keys |
| **1. Borrow** | Used as shipped | Only what the terminal's ANSI-16 palette gives | None | `strace` |

**Decision procedure.** For a surface that breaks an invariant in §5:

1. If it has no interactive loop (one-shot output), the ceiling is **Present**. Owning it buys nothing.
2. If the tool emits a documented machine format for what it shows, **Present** it.
3. Else if the tool is configurable for the property in question, **Bridge** it.
4. **Own** only if RFC-0007 §6 admits it: it occupies a position or closes a bridge nothing else can, and its core is bounded.
5. Otherwise **Borrow**, and record the gap in the conformance matrix. A recorded gap is an acceptable outcome.

**Two prohibitions.**

- *No shadowing.* Collet never installs a function, alias or binary under the name of a Borrowed Giant. `rg` always means ripgrep. A wrapper breaks `isatty`, flags, completions, scripts and agents.
- *No prose parsing.* Present consumes only formats the upstream documents as machine output. This is C1 applied to Collet itself.

### 4.1 Inventory and targets

Tools are those pinned in the workstation's `gripsack.toml`.

| Surface | Now | Target | Via |
| :--- | :---: | :---: | :--- |
| `stride`, `seam`, `gauge` | Own | Own, conformant | RFC-0009, 0011 |
| `reel` (Transcript / Recall) | Borrow | **Own (`Above` plane, `M9`)** | [RFC-0013](0013-reel-transcript-relay.md) |
| `rg` results | Borrow | Present (`Locations`) | RFC-0010 §3.2 |
| `cargo` / `rustc` / Lean `lake build` diagnostics | Borrow | Present (`Locations`) | RFC-0010 §3.3 |
| `git log`, `git show` | Bridge (colours) | Present (styled input + `stride pick` composition; no `seam log`) | RFC-0010 §3.1, §5 |
| `man`, `--help` | Borrow | Present | RFC-0010 styled input, pager routing |
| `duckdb`, `xh`, `hyperfine`, `jq` output | Present | Present | already `JsonStream` |
| `eza`, `fd`, `dust`, `bat` | Bridge (colours) | Bridge | RFC-0012 adoption |
| `herdr`, `tuios`, `tmux` | Bridge (optional) | Bridge (mux-neutral; optional `herdr` cursor check, `tmux` colours/keys) | RFC-0009 §7, RFC-0012 |
| `yazi` | Bridge (generated, not adopted) | Bridge (flavor, one key) | RFC-0009 §7, RFC-0012 |
| `lazygit`, `gitui` | Bridge (hand-written) | Bridge (generated) | RFC-0012 |
| `hx`, `strop`, `nvim` | Borrow / own project | Bridge (theme, location handoff) | RFC-0010 §6, RFC-0012 |
| Windows Terminal, Ghostty, Alacritty | Bridge (generated) | Bridge (adopted) | RFC-0012 |
| `gh-dash`, `tuicr`, `strace`, `gcloud`, … | Borrow | Borrow | – |

---

## 5. Experience Invariants

These are the properties a surface must have to count as conformant. Each is checkable; RFC-0012's `stride doctor` reports them.

| | Invariant | Statement | Owner RFC |
| :--- | :--- | :--- | :--- |
| **E1** | One palette | Every colour on screen derives from one `SemanticTokens` value. No hand-written hex outside `collet-term`. | 0005, 0012 |
| **E2** | One key canon | The same intent has the same key on every surface in the same posture. | 0009 |
| **E3** | One pager | Anything paged is paged by `seam`. | 0010 |
| **E4** | One picker | Anything chosen from a list (including commits, ports, files, transcript blocks) is chosen in `stride pick`. Explicitly rules out embedding secondary pickers or `seam log` inside `seam`. | 0010 |
| **E5** | One location grammar | Every surface that shows a place can hand `path:line:col` to `$EDITOR` without retyping. | 0010 |
| **E6** | One command-line grammar | Flags, help, errors and exit codes follow one specification. | 0011 |
| **E7** | Honest degradation | Capability loss (`NO_COLOR`, narrow width, no truecolor, missing optional tool) reduces fidelity and never changes behaviour. | 0005, 0006 |
| **E8** | Hints are true | Every key shown on screen does what the label says, by construction. | 0009 |

**Conformance** of the workstation is the fraction of (surface, applicable invariant) pairs that hold. It is a tracked number, like the task count in RFC-0007 §4. It will not reach 100%: a surface on the Borrow rung fails E2 by definition.

---

## 6. Verification Budget

Collet's proofs make change expensive, and this work touches tables that will change as taste settles. The rule for all four companion RFCs:

1. **Prove checkers, test tables.** A Lean law states that a *checker* is sound ("if `check_keymap` accepts, resolution is deterministic"). The concrete keymap, lens table or flag list is validated by running the checker in a unit test. Changing a key then costs one line and no proof.
2. **Lean only where a law is algebraic.** Parsing totality, non-injection, conservation, idempotence. Not layout taste, not help text.
3. **A cap per RFC.** RFC-0009: five laws (`Collet.Canon`). RFC-0010: four (`Collet.Lens`). RFC-0013: four (`Collet.Reel`). RFC-0011 and RFC-0012: none (property tests only).
4. **Plates follow, never lead.** New `.plate` fixtures are added after a surface has been used, not as part of its first implementation.

---

## 7. Sequencing

Ordered so that each milestone is useful alone and later ones depend only on earlier ones. (`M6: v0.2.1` wide-viewport visual refinements is already shipped and closed.)

| Milestone | Content | Why here |
| :--- | :--- | :--- |
| **`M7: v0.3.0` — Coherence, Key Canon, CLI Grammar & Doctor** | RFC-0007 (`docs/basis/` gate), RFC-0011 (`collet-cli` + `ADR-0002`), RFC-0009 (Key Canon + `Collet.Canon` + OSC 133), RFC-0012 (`stride theme adopt` + `stride doctor` + `#E8985F` dotfiles canon) | Fixes A1 – A10, A12 – A15, A17, A18 with no new binary. Establishes shared CLI grammar, keymap canon, OSC 133 marks, and measurable conformance before lenses or `reel`. |
| **`M8: v0.4.0` — Record-Preserving Choice & Universal Lenses** | RFC-0010 (record-preserving `stride pick`, `gauge --ports/--procs --jsonl`, safe SGR & `man` overstrike, unified `DocumentKind::Locations` lens, `seam --locate=nul`, `__collet_edit_loc`, opt-in verbs, pager routing) | Moves RFC-0007 tasks 2, 5, 6, 9, 10, 14, 25 to passing at $k \le 3$. Fixes A11, A14, A16 without adding `seam log`. |
| **`M9: v0.5.0` — Above-Shell Transcript Relay (`reel`)** | [RFC-0013](0013-reel-transcript-relay.md) (`crates/collet-reel` + `Collet.Reel` `R-I`..`R-IV`, `bins/reel` static `musl` PTY relay, `st_rdev` keying, `last`/`out`/`list`/`locs`) | Closes RFC-0007 tasks 11 & 12 without requiring `tmux` (26/26 tasks passing). Completes Tier 1 at `\|Tier 1\| = 4`. |

---

## 8. Amendments to the Admission Charter

Proposed text for `docs/tier-1-admission.md`:

1. **§1, new criterion 4.** *"Position or bridge. The tool occupies a position (Inside, Below, Above) or closes a bridge ($\eta$, $\sigma$, $\mu$, $\rho$, $\Omega$) that no Tier 1 tool can."* A candidate must still meet two of the four.
2. **§1, new requirement.** *"The Admission RFC names the catalogue tasks (`docs/basis/tasks.toml`) it moves from failing to passing."*
3. **New §5, Lens admission.** A lens is admitted by a short RFC or an ADR, not a Tier 1 Admission RFC, if it meets RFC-0010 §2.
4. **New §6, Bridge admission.** A bridge target is admitted by an ADR if it meets RFC-0012 §3.
5. **§3.** `yazi`, `bat`, `dust`, `sd`, `xh`, `watchexec`, `hyperfine`, `duckdb` are named as Borrowed Giants in RFC-0001 and `AGENTS.md` but not in the charter list. Align the three lists.

---

## 9. Non-Goals

1. No user-defined keymaps or themes in this round. The canon is the product; configurability multiplies the conformance matrix. Revisit after M7.
2. No plugin or scripting runtime.
3. No attempt to bridge tools that cannot be configured for a property. They stay on Borrow with the gap recorded.
4. No unification of the Edit posture. Editors and the command line keep their own modal grammars (RFC-0004 for `stride`).

---

## 10. Explored Alternatives

1. **Own more surfaces beyond `reel` (rejected).** RFC-0007 §6 examined every candidate. Only above-shell recall (`reel`, [RFC-0013](0013-reel-transcript-relay.md)) occupies an empty structural position.
2. **Shim every Borrowed Giant behind a Collet wrapper (rejected).** It violates both prohibitions in §4, and the wrapper inherits every upstream flag change.
3. **Unify through the terminal emulator (rejected).** It would give a consistent scrollback and frame on one emulator and nothing on the other home.
4. **Leave coherence to the dotfiles (rejected).** That is the current state. It produced A12: two palettes, and generated artifacts nobody loads.

---

## 11. Resolved Decisions & Open Questions

1. **Canonical Strop Copper accent (Resolved):** **`#E8985F`** (Sanzo Wada Plate 263 Burnt Sienna) is the canonical accent—matching both `strop/crates/strop-core/src/theme/copper.rs:28` and `collet-term/src/palettes.rs:42`. The `#e08a52` occurrences in dotfiles are pre-`#1035` drift and migrate to `#E8985F` in `M7` (RFC-0012, #43).
2. **Conformance reporting:** `stride doctor` evaluates the active home's installed tools, excluding absent optional tools (`skip`) from the denominator so WSL2 (`herdr`/`tuios`/Windows Terminal) and Alder Linux both score fairly without requiring `tmux`.
3. **`strop` relationship:** `strop` shares the Sanzo Wada / Carbon Canon palette (`#E8985F`) and receives locations via $\mu$ (`__collet_edit_loc`), while keeping its own Edit-posture modal grammar (§9 item 4).
