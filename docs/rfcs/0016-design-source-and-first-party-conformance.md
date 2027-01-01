# RFC-0016: One Design Source & First-Party Conformance

- **Status:** Accepted (not implemented)
- **Date:** 2027-01-01
- **Milestone:** `M12` (`v0.9.0`)
- **Tracking:** #67 (§11)
- **Depends on:** [RFC-0015](0015-loop-cut-ownership-charter.md) (D5 one canon, D8 `strop` is first-party, D12, D13), [RFC-0005](0005-terminal-design-and-presentation.md) (visual laws), [RFC-0009](0009-key-canon.md) (key canon), [RFC-0011](0011-cli-grammar.md) (CLI grammar)
- **Amends:** [RFC-0001](0001-monorepo-architecture.md) §2.1–§2.3 (new pure crate), [RFC-0005](0005-terminal-design-and-presentation.md) §3 (where the bridge generators live), [RFC-0009](0009-key-canon.md) §7.4 (matrix columns), [RFC-0011](0011-cli-grammar.md) §2.3 (one shared flag), [RFC-0012](0012-bridge-adoption-and-doctor.md) §2.4 (design-version check)
- **Consumer side:** `stropdev/strop`, `docs/rfcs/2027-01-01-design-source-adoption.md`
- **Crates:** new design-data crate (working name `collet-design`), carved from `collet-term`, `collet-tui` and `collet-cli`; `bins/*`; `tests/`

---

## 1. Problem

RFC-0015 makes every loop in the set first-party. That is not enough for the loops to match: first-party projects already disagree with each other.

Checked in the repositories on 2027-01-01:

| | Collet | Elsewhere |
| :--- | :--- | :--- |
| Render stack | `collet-tui` | `ratatui` 0.29 in strop and cadence; `crossterm` with `writfold-cells` in writfold |
| Command line | `collet-cli` | its own in strop; `clap` in writfold and gripsack |
| Fuzzy scorer | `collet-index::fuzzy` | `nucleo-matcher` 0.3 in strop |
| Syntax engine | `seam`'s lexer, 7 roles | tree-sitter in strop |
| Uses of a `collet-*` crate outside this repository | – | none |

- The accent `#E8985F` is written down twice, in `collet-term/src/palettes.rs` and in strop's `crates/strop-core/src/theme/copper.rs`. They agree today because someone checked (RFC-0008 §11 item 1). They had drifted from the dotfiles before that (RFC-0012 §1).
- The key canon exists as data in `collet-tui::canon`, where strop cannot use it without taking a render kit it does not want.
- Nothing can report that two first-party binaries were built from different versions of the design.

---

## 2. Three Layers

| Layer | Contents | Rule |
| :--- | :--- | :--- |
| **1. Design data** | Palettes; semantic and syntax roles; glyph set; key-intent table; CLI grammar rules and exit codes; location grammar; bridge generators | Pure data and pure functions. **No opinion about the render stack** |
| **2. Render and interaction kit** | Cell grid, widgets, canon resolver, tty driver | Belongs to Collet |
| **3. Instruments** | `gauge`, `seam`, `stride`, `reel`, and `pace` (RFC-0017) | Depend on 1 and 2 |

Layer 1 is the part that satisfies RFC-0015 D9 for a consumer with its own view layer: it says *what* a focused row's role and colour are, and never *how* to draw one.

---

## 3. Decisions

### D1. Layer 1 becomes a versioned shared dependency

1. Every first-party repository depends on it, **pinned by tag**, the way `tauten` is pinned today (`tauten = { git = "…", tag = "v2.11.1" }`).
2. It is a crate **inside the Collet monorepo**, consumed by git tag. It is carved out of `collet-term`, `collet-tui` and `collet-cli`. `collet-design` is a working name.
3. It stays `effects = []` and `#![forbid(unsafe_code)]`, like every crate under `crates/`.

**Flip condition.** It moves to its own repository only if its release cadence separates from Collet's.

Where the pieces are now:

| Piece | Today |
| :--- | :--- |
| Palettes, semantic tokens, syntax tokens, contrast audit | `collet-term::{palettes, tokens, contrast}` |
| Bridge generators | `collet-term::bridges` |
| Key-intent table | `collet-tui::canon` (the table moves; the resolver stays in layer 2) |
| CLI grammar rules | `collet-cli` (the rules move; the parser stays) |
| Exit codes | `collet-schema::envelope` |
| Location grammar, `collet.loc.v1` | `collet-schema::loc` |
| Syntax roles | `collet-diff::syntax::SyntaxRole` (the lexer stays) |
| Glyph set | not collected anywhere; spread over `collet-tui` widgets |

Exit codes, the location grammar and syntax roles live outside the three crates named above, so the carve-out touches `collet-schema` and `collet-diff` as well.

### D2. Extract when `strop` is ready, not before

strop is the first outside consumer. A shared crate with no outside user is a guess about its interface. The side-by-side check of §7 comes first and may lower the priority of the whole extraction.

### D3. Layer 2 stays with Collet

strop and writfold **conform by audit, not by moving to the Collet kit**. strop keeps `ratatui`; writfold keeps `writfold-cells`. The same holds for the command line: strop, gripsack and writfold are audited against the *rules* (exit codes, help layout, flag conventions), and none of them adopts `collet-cli`'s parser.

### D4. Every first-party binary states its design version

Each Collet binary, and strop, reports the design-source version it was built with through a **machine-readable flag**. `stride doctor` compares the versions across first-party binaries and warns when they differ.

The flag joins the shared flags of RFC-0011 §2.3. Its spelling and output shape are fixed in #71, and strop uses the same ones.

### D5. Duplicates are settled by measurement

| Duplicate | Decision |
| :--- | :--- |
| **Fuzzy scorer** | One scorer is shared by strop's pickers and `stride pick`. The default candidate is Collet's (`collet-index::fuzzy`), because it is under the proof bar. A ranking and latency comparison on strop's picker corpora settles it |
| **Syntax engine** | Two are tolerated: `seam`'s lexer and strop's tree-sitter. They share **one role-to-colour table** in layer 1 |

---

## 4. What a Consumer Gets

strop takes from layer 1: palettes and the accent, semantic and syntax roles, the glyph set, the key-intent table and the location grammar. It removes its own copy of each in the same change. A value that exists in layer 1 and is also written down in a consumer is a defect.

writfold and gripsack follow when they next touch the relevant code. No date is set here.

---

## 5. Conformance

Conformance is checked at three levels, from cheap to expensive.

1. **Versions.** `stride doctor` compares design-source versions (D4).
2. **Keys.** The matrix of RFC-0009 §7.4 is the audit sheet for loops.
   - It **gains** a `strop` column, covering strop's Command- and Query-posture surfaces: git buffers, folder buffers, pickers. Text editing keeps its own Edit-posture grammar (RFC-0015 §8).
   - It **loses** `yazi`, `lazygit` and `hx`, which left the set, and `tmux`, which is no longer bridged (RFC-0015 D7).
   - Every cell in the `strop` column is filled from a run of strop, not from its documentation.
3. **Pixels.** One shared fixture set is rendered by strop and by `seam` and audited for the same **roles**:
   - one diff hunk;
   - one file list;
   - one location.

   The audit compares roles cell by cell, not bytes. Different layouts are allowed; a removed line that is `del` in one and `warn` in the other is not.

`stride doctor`'s headline number, as restated by RFC-0015 D13, counts a loop as conformant when it is first-party and passes level 2.

`writfold`'s harness is audited at levels 2 and 3 where the fixture applies (RFC-0015 D12).

---

## 6. Versioning

#70 fixes the scheme. It must meet two requirements:

- a consumer can pin the design crate by tag, and an instrument-only release does not look like a design change to it. Today the workspace ships one version for every crate;
- a consumer can tell a breaking change from an additive one. The starting proposal is that changing a role, a key intent, an exit code or the location grammar is breaking, and that a new palette or role is additive.

---

## 7. The Cheap Check Comes First

Before any extraction, render the same diff hunk and the same file in strop and in `seam` under the same palette, side by side (#68).

**If they already look alike, the extraction drops in priority.** The result is recorded on the tracking issue either way.

---

## 8. Verification

No new Lean laws: the contents are data, and RFC-0008 §6 rule 1 says tables are tested, not proved. The contrast and canon proofs follow their code.

1. **No behaviour change on extraction.** Every existing `.plate` fixture and golden help page is byte-identical before and after the carve-out.
2. **Purity.** The new component is `effects = []` in `tauten.v2.toml`, and no crate below layer 2 depends on `collet-tui`.
3. **`libstride.so` stays at or below 512 KiB.** Bridge generators must not become reachable from it (RFC-0009 §6.4).
4. **Role audit.** The shared fixture is a test in both repositories.
5. **Scorer comparison.** Ranking agreement and latency on the same corpora, published on #75 before either scorer is removed.

---

## 9. Non-Goals

1. No shared widget library. Layer 2 is not offered to other repositories.
2. No user-defined themes or keymaps (RFC-0008 §9 item 1).
3. No merge of strop, writfold or gripsack into this repository.
4. No design data for borrowed loops. Generators for them are removed by RFC-0015.

---

## 10. Open Questions

1. **How `stride doctor` reads another binary's version.** `doctor` runs no other program (RFC-0012 §2.4, §6 item 1, §9 item 2), and that rule is not changed here. A flag can only be read by running the binary. #72 must find a way that keeps the rule, for example a marker that can be read from the file, or bring the conflict back for a decision.
2. **Which scorer wins** (D5).
3. **The crate's final name.**

---

## 11. Tracking

`M12: v0.9.0`. RFC tracking issue: #67.

| Issue | Work |
| :--- | :--- |
| #68 | Side-by-side render check, before anything else |
| #69 | Carve out the design-data crate |
| #70 | Tag and versioning scheme |
| #71 | Design-version flag on every Collet binary |
| #72 | `stride doctor` version comparison |
| #73 | Key canon matrix columns |
| #74 | Shared fixture audit |
| #75 | Fuzzy scorer comparison |
| #76 | Shared syntax role table |
| #77 | CLI grammar audit of strop, gripsack and writfold |
