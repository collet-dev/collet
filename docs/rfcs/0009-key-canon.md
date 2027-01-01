# RFC-0009: The Key Canon — One Interaction Grammar, Derived Chrome & Key Bridges

- **Status:** Accepted
- **Date:** 2026-12-31
- **Milestone:** `M7` (`v0.3.0`)
- **Tracking:** #41, #42
- **Depends on:** [RFC-0008](0008-unified-experience-charter.md) (invariants E2, E8; findings A1 – A7, A13, A15, A18)
- **Amends:** RFC-0002 §3.4, RFC-0003 §7.3, RFC-0004 §6.4 (drawer rows only)
- **Amended by:** [RFC-0015](0015-loop-cut-ownership-charter.md) (§2, §6.4, §7.1, §7.3, §11 step 5: key bridges are not built), [RFC-0016](0016-design-source-and-first-party-conformance.md) (§7.4 matrix columns)
- **Crates & Proofs:** `collet-tui` (new `canon`, `field`), `collet-proc`, `collet-diff`, `collet-index`, `collet-term` (`bridges`), `bins/stride` (`stride keys`), `lean/Collet/Canon.lean`, `tests/`

---

## 1. Problem

`collet-tui` shares a key *decoder* (`KeyDecoder`) and nothing above it. Each tool matches raw `KeyCode`s in its own reducer and declares its footer hints in a separate constant table. The results are the findings in RFC-0008 §2:

- The same key means different things in different tools (A1, A2, A3, A4).
- Two accepted RFCs assign one key to two actions (A5, A6).
- A documented chord is unreachable (A18), and nothing could have detected it, because hints and handlers are unrelated data (A7).
- Outside Collet, the nearest neighbours disagree in small ways that are all configurable (A13).

## 2. Design in One Paragraph

Keys resolve to **intents** through one table. The table has a fixed **canon** layer shared by every surface and a **local** layer per tool. A checker rejects any table in which a local binding collides with the canon or one chord is a prefix of another. The footer rail and the help overlay are *generated* from the same table, so a hint cannot disagree with its handler. The same table is exported to `tmux` and `yazi` as configuration.

---

## 3. Postures

What a key should do depends first on whether typing produces commands or text.

| Posture | Printable keys are | Surfaces | Governed by |
| :--- | :--- | :--- | :--- |
| **Command** | commands | `seam`, `gauge`, any alternate-screen surface | §4 |
| **Query** | text in a field | `stride pick`, `Ctrl-R`, `zi`, and any open field inside a Command surface | §5 |
| **Edit** | text in a buffer, modal | `stride` line editor, `$EDITOR` | RFC-0004 (out of scope here) |

A Command surface enters Query posture while a field is open and returns when it closes. That transition is the only posture change a surface may make.

---

## 4. The Canon: Command Posture

### 4.1 Intents

`tauten.v2.toml` caps enums at 16 variants, so intents are grouped:

```rust
pub enum Intent {
    Step(Unit, Dir),   // Unit: Row | HalfPage | Page | Stop | Landmark | File | Change
    Jump(Edge),        // Top | Bottom
    Pan(PanStep),      // Left | Right | Reset
    Find,              // open the find field
    Mark,              // toggle mark on the current item, then advance
    Activate,          // primary action on the current item
    Edit,              // hand the current location to $EDITOR
    Back,              // dismiss one layer (§4.4)
    Yank(YankWhat),    // Object | Reference
    Fold,              // toggle fold at cursor
    Focus(Dir),        // next / previous pane
    Help,
    Quit,
    Redraw,
    Local(LocalId),    // tool-specific; the canon assigns none
}
```

### 4.2 Bindings

| Intent | Keys | Notes |
| :--- | :--- | :--- |
| `Step(Row, ±)` | `j` / `k`, `↓` / `↑`, `Ctrl-N` / `Ctrl-P`, wheel (3 rows) | |
| `Step(HalfPage, ±)` | `Ctrl-D` / `Ctrl-U` | |
| `Step(Page, ±)` | `PgDn` / `PgUp`, `Ctrl-F` / `Ctrl-B` | |
| `Jump(Top / Bottom)` | `g` / `G`, `Home` / `End` | `g` acts at once and is idempotent, so `gg` also works |
| `Pan(Left / Right / Reset)` | `h` / `l`, `←` / `→`, `0` | no-op where nothing pans |
| `Find` | `/` | filters a list surface, searches a document surface |
| `Step(Stop, ±)` | `n` / `N` | search hits while a search is active; otherwise the surface's primary landmark |
| `Step(Landmark, ±)` | `]]` / `[[` | always the primary landmark, search or not |
| `Step(File, ±)`, `Step(Change, ±)` | `]f` / `[f`, `]c` / `[c` | where the surface has files or changes |
| `Mark` | `Space` | where items can be marked; on a surface with nothing to mark, `Space` is `Step(Page, +)` |
| `Activate` | `Enter` | |
| `Edit` | `e` | RFC-0010 §6 |
| `Back` | `Esc` | never quits an alternate-screen surface |
| `Yank(Object)` | `y` | OSC 52 |
| `Yank(Reference)` | `Y` | the object's address: `path:line`, PID, JSON path, commit id |
| `Fold` | `z` | |
| `Focus(±)` | `Tab` / `Shift-Tab` | |
| `Help` | `?`, `F1` | |
| `Quit` | `q`, `Ctrl-C` | `Ctrl-C` quits from any layer |
| `Redraw` | `Ctrl-L` | |

**Reserved, unbound.** `:` (command line), `&` (filter a document), `v` (range), `u` / `d`, `m` / `'`. A local layer may not use them. Reserving them now keeps later additions from breaking a tool.

**Left to local layers.** Digits, `+` / `-`, `<` / `>`, function keys, and every letter not named above.

**Why these.** Each row is the binding already shared by the largest number of neighbours (matrix in §7.4). `?` is help because that is its meaning in `lazygit`, `gitui`, `htop` and both Collet tools; `less` and `yazi` use it for backward search, which the canon expresses as `N`. `Space` as mark follows `htop`, `yazi`, `lazygit` and `tmux` copy-mode; the page-down exception preserves the one habit `less` and `man` users have.

### 4.3 Local layers after migration

| Tool | Local bindings | Changed from v0.2.0 |
| :--- | :--- | :--- |
| `gauge` | `x` / `F9` signal · `f` focus/filter active grove · `F` fold/group by grove · `p` procs · `t` / `F5` tree · `o` / `F6` ports (ADR-0005) · `Z` freeze · `P` `M` `T` `I` sort · `<` / `>` sort column · `r` reverse · `H` `K` threads · `S` Solaris · `C` / `1` cores · `+` / `-` interval · `F10` quit alias | signal `k` → `x` (`F9` kept); grove `g` / `G` → `f` / `F`; freeze `Space` → `Z`; `Space` → Mark; sort-by-PID `N` → `<` / `>`; canon `j`/`k`/`g`/`G` motion; `F10` kept as local Quit alias |
| `seam` | `s` split · `b` file rail · `w` wrap · `t` table · `J` / `K` file · `+` / `-` context | `p` removed (use `N`); unreachable `yf` removed (`Y` yanks `path:line`); `Y` (emit and quit) → `Enter` in `--pick-hunk` |

`gauge` keeps `htop` parity wherever the canon allows (`t`, `H`, `K`, `P`, `M`, `T`, `Z`, `F5`, `F9`, `F10`, `Space` to mark/tag). It moves signal from `k` to `x` (keeping `F9`) and grove focus/fold from `g`/`G` to `f`/`F` (mnemonic *focus* / *fold*). RFC-0002 justified `k` by muscle memory for one tool; the canon is muscle memory for all of them. No persisted one-time toast flag is added for the `k` → `x` change; release notes and the derived `KeycapRail` / `?` overlay announce `x` directly.

`Space` to mark in `gauge` implies a marked set the signal bar can act on. `gauge signal --stdin-jsonl` already accepts several targets, so this is a view change, not a new capability.

### 4.4 The `Back` ladder

Every Command surface defines an ordered list of dismissible layers. For `seam`: help overlay, open field, pending prefix, active search, marks. For `gauge`: help overlay, open field, signal bar, inspector, marks, grove scope, filter, and last the view itself, which returns to Procs (ADR-0005).

`Back` removes the topmost layer present and nothing else. With no layer present it does nothing. This is stated as a law (§8, C-V) because "what does `Esc` do here" is the question a user cannot answer today without trying.

---

## 5. The Canon: Query Posture

Printable keys always edit the query. Everything else is a control chord.

| Intent | Keys |
| :--- | :--- |
| `Step(Row, ±)` | `↓` / `↑`, `Ctrl-N` / `Ctrl-P`, `Ctrl-J` / `Ctrl-K` |
| `Step(Page, ±)` | `PgDn` / `PgUp` |
| `Mark` | `Tab` (multi-select only; otherwise `Tab` is `Activate`) |
| mark all | `Alt-A` |
| `Activate` | `Enter` |
| activate and run | `Alt-Enter` |
| `Back` / cancel | `Esc`, `Ctrl-G` |
| `Quit` | `Ctrl-C` |

Changes from v0.2.0: mark-all moves from `Ctrl-A` to `Alt-A`, because `Ctrl-A` is start-of-line in the field. `Space` no longer marks when the query is empty; a key whose meaning depends on whether you have typed yet is not predictable.

### 5.1 `LineField`

One pure text field replaces the three in `state_keys.rs`, `reducer_keys.rs` and `drawer.rs`.

| Action | Keys |
| :--- | :--- |
| Move by grapheme | `←` / `→`, `Ctrl-B` / `Ctrl-F` |
| Move by word | `Alt-B` / `Alt-F`, `Ctrl-←` / `Ctrl-→` |
| Start / end | `Ctrl-A` / `Ctrl-E`, `Home` / `End` |
| Delete | `Backspace`, `Delete`, `Ctrl-W` (word), `Ctrl-U` (to start) |
| Paste | bracketed paste, passed through `collet_term::sanitize` |
| Commit / cancel | `Enter` / `Esc` |

State is a grapheme sequence and a cursor, capped at 4096 bytes. `Ctrl-K` is deliberately not kill-to-end, because pickers use it for movement.

---

## 6. Mechanism

### 6.1 `collet-tui::canon`

```rust
pub struct KeyPress { pub code: KeyCode, pub mods: Modifiers }
pub struct Chord    { pub first: KeyPress, pub second: Option<KeyPress> }
pub struct Hint     { pub label: &'static str, pub short: Option<&'static str>, pub rank: u8 }
pub struct Binding  { pub chord: Chord, pub intent: Intent, pub hint: Option<Hint> }

pub struct Keymap<'a> { pub canon: &'a [Binding], pub local: &'a [Binding] }

pub enum Resolution { Intent(Intent), Pending, Unbound }

pub fn resolve(map: &Keymap<'_>, pending: Option<KeyPress>, key: KeyPress) -> Resolution;
pub fn check_keymap(map: &Keymap<'_>) -> Result<(), KeymapDefect>;
```

`check_keymap` rejects a keymap when:

1. two bindings share a chord (in either layer or across them);
2. a one-key chord is the first key of a two-key chord (so no timeout is ever needed);
3. a local binding uses a reserved key;
4. two local bindings share a `LocalId`;
5. a rank-0 hint is missing its short label.

Each tool's keymap is a `const`. A unit test in each domain crate calls `check_keymap` on it. Changing a key is a one-line edit and the test says whether it is legal.

Applied to v0.2.0, rule 2 rejects `seam`'s `y` together with `yf` and `yy` (A18), and rule 1 rejects the two RFC tables behind A5 and A6.

### 6.2 Reducers take intents

Each domain reducer keeps its `(State, Event) -> (State, Actions)` shape. The change is in the first step: the edge loop feeds `InputEvent`s through `resolve` and the reducer matches on `Intent` instead of `KeyCode`. `Intent::Local(id)` carries the tool's own actions. The three `handle_*_key` modules shrink to one match each.

### 6.3 Chrome is derived

- `KeycapRail` is built by filtering the active keymap for bindings with a hint, in rank order. The constant chord tables in `render_footer.rs` and `drawer_render.rs` are deleted.
- The help overlay lists every binding, canon first, then local, grouped by intent.

Because both read the table that `resolve` reads, E8 holds by construction. A test still asserts it: for every hint shown, resolving its chord yields the intent it labels.

**Next keys (ADR-0005).** While a chord prefix is pending, the surface lists the keys that can complete it, from `KeyMap::next_keys`. Each two-key binding carries a label of its own (`with_next`) when its help label covers several chords.

### 6.4 `stride keys` & `libstride.so` Binary-Size Guard

`stride keys list [--json]` prints the canon and each tool's local layer (`stride.keys.v1`). `stride keys apply` writes the bridge artifacts of §7 under `~/.config/collet/keys/`. Adoption follows RFC-0012.

**Packaging guard (`libstride.so <= 512 KiB`):** `libstride.so` is currently `~471 KiB`. All key-bridge templates and generators **must** live in `collet-term::bridges` / `bins/stride` and **never** be linked into `libstride.so` (which only needs `Query` posture key handling).

---

## 7. Key Bridges

### 7.1 `tmux` (verified against 3.8a)

`copy-mode-vi` already binds `j` / `k`, `g` / `G`, `Ctrl-D` / `Ctrl-U`, `/`, `q`, `Space` (begin selection). The bridge adds what is missing:

```tmux
set -g mode-keys vi
bind -T copy-mode-vi v      send -X begin-selection
bind -T copy-mode-vi y      send -X copy-pipe-and-cancel
bind -T copy-mode-vi Escape if -F '#{selection_present}' { send -X clear-selection } { send -X cancel }
bind -T copy-mode-vi n      if -F '#{search_present}' { send -X search-again }   { send -X next-prompt }
bind -T copy-mode-vi N      if -F '#{search_present}' { send -X search-reverse } { send -X previous-prompt }
bind -T copy-mode-vi ?      list-keys -T copy-mode-vi
```

`mode-keys vi` fixes A13. `search_present` and `selection_present` are documented format variables, which lets `n` / `N` follow the canon rule (search hits if searching, otherwise the primary landmark, here the shell prompt). The block as a whole must pass a PTY test against real `tmux` before this section is accepted.

### 7.2 Prompt marks (OSC 133)

Prompt jump in terminals/multiplexers and above-shell block segmentation in **`reel`** ([RFC-0013](0013-reel-transcript-relay.md)) both rely on shell-emitted `OSC 133` marks. **Readline framing is critical** so Bash's column counter never drifts:

| Mark | Sequence | Emitted | Readline `\x01...\x02` Framing |
| :--- | :--- | :--- | :--- |
| Prompt start | `ESC ] 133 ; A ST` | start of `PS1` | **Required** — emitted via `collet_term::PromptBuilder` (covered by `Collet.Term` Law I visible-width & balanced framing) |
| Prompt end | `ESC ] 133 ; B ST` | end of `PS1` | **Required** — emitted via `collet_term::PromptBuilder` (same Law I coverage) |
| Output start | `ESC ] 133 ; C ST` | `PS0` | **Must NOT** carry `\x01`/`\x02` (Bash writes `PS0` directly to the TTY outside Readline's prompt width estimator) |
| Command done | `ESC ] 133 ; D ; <exit> ST` | prompt hook *outside* `PS1` (or `printf` before `PS1` render) | **Must NOT** carry `\x01`/`\x02` |

`tmux(1)` documents `A` for `next-prompt` / `previous-prompt` and `C` for their `-o` flag. Windows Terminal and `reel` consume all four. Alacritty ignores them harmlessly. In Stage B, `libstride.so` draws the prompt and emits `A` and `B` directly around its rendered prompt without Readline literal markers (since Stage B bypasses Readline's `PS1` width scanner). `stride init bash` also exports `COLLET_STRIDE_INIT="v3:osc133"` so `stride doctor` (RFC-0012) can verify shell integration without inspecting unexported `PS1`.

### 7.3 `yazi` (verified against 26.9.1)

Defaults already match for movement, half-page, `/`, `n` / `N`, `y`, `q`, `Space` and `Enter`. One entry is needed:

```toml
[mgr]
prepend_keymap = [
  { on = "?", run = "help", desc = "Help" },
]
```

`g` remains a prefix in `yazi` (`gg` is top), which the canon tolerates because `gg` works on both sides.

### 7.4 Conformance matrix

✓ native · ⚙ after bridge · ≈ equivalent with a caveat · ✗ not available

| Intent | `seam` | `gauge` | `tmux` copy | `yazi` | `lazygit` 0.69 | `less` 668 | `hx` 25.07 |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| Row `j` / `k` | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Half page `Ctrl-D` / `Ctrl-U` | ✓ | ✓ | ✓ | ✓ | ✓ (main view) | ✓ | ✓ |
| Top / bottom `g` / `G` | ✓ | ✓ | ✓ | ≈ `gg` | ✗ `<` / `>` | ✓ | ≈ `gg` / `ge` |
| Find `/` | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Stops `n` / `N` | ✓ | ✓ | ⚙ | ✓ | ✓ | ✓ | ✓ |
| Mark `Space` | ✓ | ✓ | ✓ | ✓ | ✓ | – | – |
| Yank `y` | ✓ | ✓ | ⚙ | ✓ | ✗ `Ctrl-O` | ✗ | ✓ |
| Back `Esc` | ✓ | ✓ | ⚙ | ✓ | ✓ | ✗ | ✓ |
| Help `?` | ✓ | ✓ | ⚙ | ⚙ | ✓ | ✗ `h` | ✗ |
| Quit `q` | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ `:q` |

Columns for `seam` and `gauge` describe the state after §4.3. `lazygit` and `hx` are recorded, not bridged: rebinding `g` in `lazygit` collides with its own panel keys, and `hx` is in Edit posture. `less` matters less once RFC-0010 routes paging to `seam`.

---

## 8. Proof Obligations (`lean/Collet/Canon.lean`)

Five laws. All are about the generic machinery; none mentions a concrete key.

| | Law | Statement |
| :--- | :--- | :--- |
| **C-I** | Checker soundness | If `checkKeymap m` accepts, then for every key sequence at most one binding of `m` matches it. |
| **C-II** | No timeouts | If `checkKeymap m` accepts, `resolve` returns `Pending` only for a key that completes no chord, and resolution finishes within two keys. |
| **C-III** | Canon precedence | If `checkKeymap m` accepts, resolving any canon chord gives the same intent whatever the local layer is. |
| **C-IV** | Field invariants | For every `LineField` operation the cursor stays within bounds and on a grapheme boundary; `backspace (insert s g) = s`. |
| **C-V** | `Back` is well-founded | `depth (back s) < depth s` or `depth s = 0`, and `back` at depth 0 is the identity. |

`collet-calc canon` exposes `resolve` and the field operations for `tests/lean_differential.rs`. The concrete keymaps are not proved; they are checked (§6.1), per RFC-0008 §6.

---

## 9. Budgets

- `resolve`: no allocation, under 200 ns per key (linear scan of fewer than 64 bindings).
- No change to frame budgets. Rail generation happens once per keymap change, not per frame.
- `libstride.so <= 512 KiB` preserved (`collet-term::bridges` / key-bridge templates stay out of `libstride.so`).
- Net production SLOC should fall: three key modules and two chord tables are replaced by one table per tool.

---

## 10. Explored Alternatives

1. **Document a convention and fix the tools by hand (rejected).** That is how A5, A6 and A18 arose. A convention with no checker decays.
2. **User-configurable keymaps (deferred).** The machinery allows it, since a keymap is data. Shipping it now multiplies the conformance matrix before the canon has been used.
3. **Keep `k` as signal in `gauge` and exempt `gauge` from `j` / `k` (rejected).** An exemption for the most-used navigation keys defeats the purpose.
4. **Adopt Helix's grammar as the canon (rejected).** `$EDITOR` is `hx`, but every pager, list tool and multiplexer in the matrix follows the `vi` / `less` line, and so does `strop`.
5. **`?` as backward search, `h` as help, following `less` (rejected).** It would disagree with five of seven columns and take `h` away from panning.
6. **Timeout-based prefixes, as in Vim (rejected).** They add latency and a clock dependency to a pure reducer.

---

## 11. Implementation Breakdown

1. `collet-tui::canon` (intents, bindings, `resolve`, `check_keymap`) and `collet-tui::field` (`LineField`); `Canon.lean` C-I – C-V; `collet-calc canon`.
2. `seam`: keymap constant, reducer on intents, derived rail and help, `LineField` for search. Amend RFC-0003 §7.3.
3. `gauge`: same, plus the §4.3 remaps and the marked set. Amend RFC-0002 §3.4.
4. `stride` drawers: Query canon and `LineField`. Amend RFC-0004 §6.4.
5. `stride keys list|apply`; `tmux` and `yazi` artifacts; PTY test for the `tmux` block.
6. OSC 133 in `stride hook` and `libstride.so`.

Steps 2 – 4 are independent after step 1.

---

## 12. Resolved Decisions

1. **Grove keys in `gauge`:** Locked to **`f`** (focus/filter active grove) and **`F`** (fold/group by grove), replacing `o`/`O` and freeing `g`/`G` for canon top/bottom. `F10` stays as a local Quit alias.
2. **`Y` vs `e`:** Kept distinct everywhere. `Y` yanks the reference via OSC 52 without leaving the surface; `e` hands `Loc` to `$EDITOR` via `--locate=nul`.
3. **One-time `k` toast:** Rejected. No persisted flag is introduced; `x` / `F9` is surfaced cleanly in the derived `KeycapRail` and `?` help overlay.
