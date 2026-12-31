# RFC-0014: `seam` Read-Only Cursor, Vim Motion Engine & Visual/Text-Object Selection

- **Status:** Accepted (`M10` / `v0.6.0`; shipped key relocations in [ADR-0003](../decisions/0003-vim-motion-key-relocations.md), amendments in §7)
- **Date:** 2026-12-31
- **Depends on:** [RFC-0003](0003-seam-diff-pager.md) (`seam` virtualized diff & pager), [RFC-0005](0005-terminal-design-and-presentation.md) (Carbon Canon), [RFC-0006](0006-wada-look-plates-and-drawing-proofs.md) (Look-Plates & `Collet.Draw`), [RFC-0009](0009-key-canon.md) (Key Canon & `Collet.Canon`), [RFC-0010](0010-universal-lenses.md) (`Locations` & `--locate` editor handoff)
- **Amends:** [RFC-0003](0003-seam-diff-pager.md) §7.3 (`seam` keymap & navigation), [RFC-0009](0009-key-canon.md) §4.2–§4.3 (`seam` Command-posture bindings `g`/`z`/`y`/`v`)

---

## 1. Motivation

In `v0.5.1`, `seam` gained pane-aware mouse drag copy-on-release and basic line-wise visual selection (`v`/`V` + `y`). Dogfooding immediately surfaced a deeper structural asymmetry:

1. **Viewport-only vs cursor-driven modes disagree.** `Locations`, `JsonStream`, and `Hex` already move a highlighted active row (`scroll_top` as cursor), whereas `Diff` and `PlainText` (`man`, `git log`, files) only scroll the viewport top. On any file or diff that fits within the terminal height, there is no visible cursor to see which line `y`, `Y`, `e`, or `v` targets.
2. **Word-level and symbol-level copy still requires the mouse.** In a terminal workflow alongside `strop` (modal Vi/Helix-inspired editor), `stride` (modal Vi command line), and `yazi`, reaching for the mouse just to copy an identifier, quoted string, parenthesized argument, or 5 lines of a diff breaks flow.
3. **Precise editor handoff needs `(line, col)`.** `seam --locate` (`e` / `Enter`) currently emits `path:line` at hunk granularity; a real 2D cursor lets `e` jump `strop` straight to the exact `path:line:col` under the cursor.

### Non-Goals (Hard Boundary vs `strop`)

`seam` is a **strictly read-only** presenter and reviewer. It MUST NEVER become a second editor:
- **No editing or mutation:** no Insert/Replace mode (`i`/`a`/`o`/`R`), no `d`/`c`/`x`/`p`/`u`/`Ctrl-R`, no buffer writes, no undo tree, no macros or named registers (clipboard transport remains OSC 52).
- **Edit handoff stays external:** pressing `e` emits `path:line:col` to `strop` (`$EDITOR`) via `__collet_edit_loc` (RFC-0010 §6).
- **Zero I/O in domain crates:** the entire cursor, motion, count, and text-object engine lives inside pure `crates/collet-diff` (`effects = []`, `#![forbid(unsafe_code)]`).

---

## 2. Architecture: Pure 2D Read-Only Cursor Model

### 2.1 Separating Cursor from Viewport Scroll

Across all five `DocumentKind` variants (`Diff`, `PlainText`, `JsonStream`, `Hex`, `Locations`), introduce a dedicated `CursorState` (<= 6 fields, preserving `SeamState` <= 12 fields and <= 16 inherent methods):

```rust
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DiffPane {
    Left,
    #[default]
    Right,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CursorState {
    pub row: u32,           // 0-based virtual row in [0, total_rows)
    pub col: u32,           // 0-based Unicode char index in logical row text
    pub desired_col: u32,   // sticky column preserved across short lines on j/k
    pub active_pane: DiffPane, // active side in Split diff mode (default Right/new)
    pub pending_count: u32, // numeric prefix (0 = none, clamped to MAX_COUNT = 99_999)
    pub last_char_find: Option<(CharFindKind, char)>, // for `;` and `,`
}
```

- **Viewport follow invariant:** whenever `cursor.row` moves, `nav.scroll_top` adjusts minimally via `clamp_viewport_scroll` so `cursor.row` remains visible inside `[scroll_top, scroll_top + body_rows)`. Horizontal `nav.h_scroll` adjusts minimally so `cursor.col` (converted to display columns) remains visible inside `[h_scroll, h_scroll + code_width)`.
- **Split-diff pane focus:** in `ViewMode::Split`, `cursor.active_pane` defaults to `DiffPane::Right` (the new/post-change code). Users switch sides with `Ctrl-W h` / `Ctrl-W l` (or `Ctrl-W w`), or by clicking in the left/right pane. Left-pane/right-pane filler rows (`None`) fall back gracefully to the populated side for column clamping.
- **Zero-row empty documents:** when `total_rows == 0`, `cursor` stays at `(0, 0)` without panicking.

### 2.2 Visual Presentation (Carbon Canon — RFC-0005 / RFC-0006)

- **Cursorline wash:** the active row paints with `tokens.planes.cursorline` (in `PlainText`, `Diff` context rows, `JsonStream`, `Locations`, `Hex`; on diff add/del rows, preserve the semantic diff wash and draw a 1-col copper focus rail `▎` at the gutter edge so diff semantics are never obscured).
- **Character cursor:** the cell at `(cursor.row, cursor.col)` paints with high-contrast inverted / copper-accent block style (`fg = tokens.modes.on_focus`, `bg = tokens.accents.focus` in Normal mode; `bg = tokens.modes.visual` in Visual mode; `reverse` under `ColorTier::NoColor`), audited by `FrameAuditor` to WCAG AA `>= 4.5:1` across all 7 palettes.
- **Status bar readout:** shows `Ln R, Col C` (plus pending count / operator pill, e.g. `5`, `y`, `VISUAL`, `V-LINE`) on the right side of the `KeycapRail` without disturbing `INV-ACCENT` / `INV-KEYCAP`.

---

## 3. Read-Only Vim Motion Engine & Key Canon Reconciliation

### 3.1 Key Canon (`RFC-0009`) Prefix-Free Reconciliation

`Collet.Canon` Laws `C-I`..`C-V` forbid prefix collisions (`CheckKeymap`). Adopting full Vim motions introduces three explicit single-key vs chord collisions that MUST be resolved cleanly in `SEAM_KEYMAP`:

| Key | Current (`v0.5.1`) | `M10` (`v0.6.0`) Canon Resolution | Rationale |
|---|---|---|---|
| `g` | `g` → `Intent::Top` | `gg` → `Intent::Top`, `ge`/`gE` → backward end-of-word | Standard Vim/Strop; eliminates prefix collision with `ge`/`gE` |
| `z` | `z` → `CANON_FOLD` | `za` → `CANON_FOLD`, `zz`/`zt`/`zb` → center/top/bottom viewport | Standard Vim/Strop; preserves fold while adding viewport alignment |
| `y` | `y` → yank active object | `yy` → yank line, `y<motion>` / `y<textobj>` → yank range, `yh` → yank active hunk patch, `Y` → yank `path:line` ref | Unifies Vim operator-pending yank with hunk/ref yank; zero prefix collision |
| `v` / `V` | Both → line visual | `v` → char-wise visual, `V` → line-wise visual, `o` (in visual) → swap anchor & cursor | Matches Vim/Strop/tmux copy-mode-vi exactly |

> **Compatibility note:** Single-key `Home`/`End` still jump to top/bottom, `Enter` still toggles folds in JSON/diff gaps, and `Y` still yanks `path:line` in one keystroke.

### 3.2 Complete Read-Only Motion Set

All motions accept an optional numeric count `N` (`1..=99_999`, default `1`):

| Group | Bindings | Semantics |
|---|---|---|
| **Basic 2D** | `h`/`j`/`k`/`l`, arrows | Move left/down/up/right `N` cells/rows; sticky `desired_col` on `j`/`k`; auto-pans `h_scroll` |
| **Line bounds** | `0`, `^`, `$` | Column 0 (when no pending count), first non-blank char, end of line (`desired_col = u32::MAX`) |
| **Words** | `w`/`W`, `b`/`B`, `e`/`E`, `ge`/`gE` | Vim word (`[A-Za-z0-9_]` / punctuation / whitespace) and WORD (non-whitespace) classes |
| **Inline char find** | `f<c>`, `F<c>`, `t<c>`, `T<c>`, `;`, `,` | Find/till char forward/backward on current line; repeat same/reverse direction |
| **Structural** | `%`, `{`, `}` | Matching bracket `()`/`[]`/`{}` on current line (or bounded window); prev/next blank line / block boundary |
| **Screen & doc** | `H`/`M`/`L`, `gg`, `G`, `<N>G`, `<N>gg`, `zz`/`zt`/`zb`, `Ctrl-D`/`Ctrl-U`, `Ctrl-F`/`Ctrl-B`, `PgDn`/`PgUp` | Viewport top/mid/bottom; doc top/bottom/line `N`; center/top/bottom scroll around cursor |
| **Word search** | `*`, `#` | Search forward/backward for identifier under cursor (reuses existing smart-case `SearchState`!) |
| **Split pane** | `Ctrl-W h`, `Ctrl-W l`, `Ctrl-W w` | Switch active cursor pane between Left and Right halves in Split diff mode |
| **Visual modes** | `v` (char), `V` (line), `o` (swap ends), `y` / `Enter` (copy & exit), `Esc` (cancel) | Full character-wise & line-wise visual selection across scrolled viewports |
| **Operator-pending yank** | `yy`, `yh` (hunk), `y<motion>`, `y<textobj>` | Yank via OSC 52 without entering visual mode |
| **Text objects** *(visual + `y`)* | `iw`/`aw`, `iW`/`aW`, `i"`/`a"`, `i'`/`a'`, `` i` ``/`` a` ``, `i(`/`)`/`a(`, `i[`/`]`/`a[`, `i{`/`}`/`a{`, `ip`/`ap` | Inner/around word, WORD, quotes, paired brackets, and paragraph |
| **Mouse** | Click (`LeftDown`+`LeftUp` without drag) places `(row, col)` + pane; drag copies on release; scroll wheel scrolls viewport | Seamless hybrid mouse + keyboard workflow |

### 3.3 Law C-V (`Esc` Modal Unwind Order)

Each `Esc` unwinds strictly **one** layer:
1. Help overlay (`?`)
2. Pending prefix / operator / count (`g`, `z`, `y`, `f`/`t`, `Ctrl-W`, numeric count)
3. Active selection (mouse drag or `v`/`V` visual mode)
4. Active `/` or `*`/`#` search highlight
5. Marked hunks (`pick-hunk`)

---

## 4. Formal Verification & Proof Obligations

### 4.1 Lean 4 Module: `lean/Collet/Motion.lean`

Add pure decidable motion & cursor specifications with zero `sorry` and standard axioms only, wired into `collet-calc motion`, `tests/lean_differential.rs`, and `proofs/Audit.lean` (`TautenMachine.Calibrate` adversarial mutants):

- **Law M-I (Cursor Bounds Invariant):** For every non-empty document (`total_rows > 0`) and every motion `m` and count `n`, `0 <= row' < total_rows` and `0 <= col' <= lineLen(row')`.
- **Law M-II (Sticky Column Preservation):** Vertical motion `j`/`k` through a shorter intermediate line preserves `desired_col` and restores `min(desired_col, lineLen(target))` on arrival at a wider line.
- **Law M-III (Word & Char-Find Termination / Monotonicity):** Forward motions (`w`, `W`, `e`, `E`, `f`, `t`) are strictly non-decreasing in `(row, col)` and terminate in bounded steps; backward motions (`b`, `B`, `ge`, `F`, `T`) are strictly non-increasing.
- **Law M-IV (Visual Span Ordering & Extraction Soundness):** For both char-wise (`v`) and line-wise (`V`) selections, `normalize(anchor, cursor)` yields `start <= end`, swapping endpoints (`o`) preserves the extracted byte span identically, and `V` extraction matches `extract_visual_lines(min_row..=max_row)`.
- **Law M-V (Text-Object Containment):** For every inner/around text object (`iw`/`aw`, quotes, brackets, paragraph), whenever `inner` returns `Some((a, b))` and `around` returns `Some((a', b'))`, `a' <= a <= cursor <= b <= b' <= line_len`.

### 4.2 Tauten `v2.11.1` Compliance

- `crates/collet-diff` remains strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.
- All new files (`cursor.rs`, `motions.rs`, `textobj.rs`) stay well under `max_file_prod_sloc = 500`, `max_cognitive_complexity = 20`, `max_nesting_depth = 4`, `max_struct_fields = 12`, `max_inherent_methods = 16`.
- `tauten-structure-ratchet.toml` remains empty (`0` entries); `tauten-startup-ratchet.toml` adds `0` entries.

---

## 5. Milestone Sequencing (`M10` / `v0.6.0`)

1. **Issue #49:** Pure 2D `CursorState`, Lean 4 `Collet.Motion` laws (`M-I`..`M-V`) + `collet-calc motion`, and unified cursorline + character cursor painting across all 5 `DocumentKind`s.
2. **Issue #50:** Read-only Vim motion engine, numeric counts, `*`/`#` word search, `Ctrl-W` split-pane switching, and Key Canon (`RFC-0009`) prefix-free reconciliation (`gg`/`za`/`zz`/`zt`/`zb`).
3. **Issue #51:** Character-wise (`v`) vs line-wise (`V`) visual modes, `o` swap, operator-pending `y<motion>` / `yy` / `yh`, text objects (`iw`/`aw`/`i"`/`i(`/…/`ip`), click-to-place cursor, and `path:line:col` editor handoff.
4. **Issue #52:** Sanzo Wada look-plate contrast audits, real PTY torture tests, website/wiki docs refresh, and `v0.6.0` release + dotfiles adoption.
5. **Issue #53:** Cross-surface alignment for `gauge` & shared `collet-tui` list/count primitives (`gg`/`G`, numeric counts `5j`/`10G`, `H`/`M`/`L`, `zz`, `y`/`Y` OSC 52 PID/cmdline/port yank, and mouse drag copy-on-release).

---

## 6. Cross-Surface Policy: Vim Motions Across All Collet Instruments

Vim motions are adopted **proportionally to each surface's geometry** so muscle memory transfers seamlessly without fighting domain keys:

| Instrument | Surface Geometry | Vim Posture |
|---|---|---|
| **`seam`** | 2D Text / Diff / Man / JSON / Hex | Full read-only 2D Vim motions, numeric counts, `v`/`V`/`o`, `y<motion>`, text objects, click-to-place + drag copy (§2–§3) |
| **`gauge`** | 1D Row/Table (Procs, Groves, Ports) | List-level Vim motions only: `j`/`k`, `Ctrl-D`/`Ctrl-U`, `Ctrl-F`/`Ctrl-B`, `gg`/`G`, numeric counts (`5j`, `10G`), `H`/`M`/`L`, `zz`, `y`/`Y` OSC 52 yank (PID/port & full cmdline/cgroup), and mouse drag copy-on-release. **No 2D text motions** (`w`/`b`/`e`/`f`/`t`/`iw`), preserving `f` (my-grove), `F` (groves), and `t` (tree) |
| **`stride`** | Prompt (`libstride.so`) & Typing Drawers | Prompt already runs full modal Vi (`STRIDE_KEYMAP=vi`, 2D multiline); `Ctrl-R` / `pick` stay in RFC-0009 Typing posture (`Ctrl-N`/`Ctrl-P`/`Ctrl-D`/`Ctrl-U`) so letters always filter |
| **`reel`** | Zero-TUI Unix pipes | N/A |

Shared `CountPrefix` (`1..9` then `0..9`, clamped `MAX_COUNT = 99_999`) and list-motion helpers (`H`/`M`/`L`/`zz`) live in pure `crates/collet-tui` so `seam` and `gauge` never diverge.

---

## 7. Amendments Made During Implementation (`v0.6.0`)

1. **Law M-I** bounds the column by `max(lineLen, 1) - 1`: the cursor rests on a character, never past the end.
2. **Law M-V** places the cursor inside the *around* span for quotes and brackets. It can rest on a delimiter, which is outside the inner span. For words it lies inside both.
3. **Scope of the proofs.** `Collet.Motion` models counts, `H`/`M`/`L`, `zt`/`zz`/`zb`, vertical motion, `w`/`b`/`e`/`ge`, `f`/`F`/`t`/`T`, visual normalization, and word and quote objects. Bracket matching, paragraphs and bracket objects are not modelled in Lean; the randomized test in `crates/collet-diff/tests/cursor_motion.rs` covers them over every document kind.
4. **Bracket search** stops after 2 000 rows in either direction, so `%` in a huge file stays bounded.
5. **`e`** remains the editor handoff in `Locations` and in any `--locate` session; elsewhere it is word-end and `gf` hands off.
6. **`wrap`** was removed (ADR-0003).
