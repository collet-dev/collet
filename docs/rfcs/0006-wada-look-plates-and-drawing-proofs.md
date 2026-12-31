# RFC-0006: Sanzo Wada Terminal Look-Plates, Proved Drawing Primitives & Parity Harness

- **Status:** Accepted
- **Date:** 2026-12-30
- **Milestone:** `M5: v0.2.0 — Wada Look-Plates, Drawing Proofs & stride Stage C`
- **Tracking:** Refs #28, #29, #30, #31, #32, #33, #34
- **Visual Reference:** [docs/design/wada-look-plates.md](../design/wada-look-plates.md) · [docs/design/look-plates/index.html](../design/look-plates/index.html)
- **Crates & Proofs:** `collet-term` (`tokens`, `palettes`, `bridges`), `collet-tui` (`bars`, `chrome`, `dock`, `table`, `overlay`), `collet-proc`, `collet-diff`, `collet-index`, `bins/libstride`, `lean/Collet/Draw.lean`, `proofs/Audit.lean`, `tests/` (`lean_differential.rs`, `look_plates.rs`)

---

## 1. Context, Motivation & Prior-Art Audit

Following the `v0.1.0` completion of Milestones `M0`–`M3` and [RFC-0005 ("The Carbon Canon")](0005-terminal-design-and-presentation.md), live workstation dogfooding and visual audits across `gauge`, `seam`, and `stride` (`libstride.so`) exposed nine concrete presentation and terminal-geometry defects:

### 1.1 Nine `v0.1.0` Visual & Terminal-Geometry Defects

1. **Crude ASCII-bracketed meters (`collet-proc/src/view.rs:34–63`):** `paint_meter_bar` wrapped whole-cell `█`/`░` fills inside hard brackets `[████░░░░]` directly on `planes.ground`, creating stippled walls with `1/(width - 2)` quantization jitter.
2. **Flat ground-plane collisions (`collet-proc/src/view.rs:94–227`):** CPU, memory, and PSI meters painted directly on `planes.ground` with zero background elevation or `─`/`│` hairline framing between the masthead, telemetry horizon, and process ledger.
3. **All-bold banner missing uptime & mode tabs (`collet-proc/src/view.rs:65–92`, `collet-diff/src/render_chrome.rs:12–59`):** Top bars printed flat bold strings without hanko anchors, host uptime/load hierarchy, or quiet `planes.raised` view tabs.
4. **1-cell gutters & misaligned numeric headers (`collet-proc/src/view_table.rs:21–101`):** `apportion_table(&specs, geom.cols, 1)` separated columns by 1 cell and left-aligned `"CPU%"`, `"MEM"`, and `"IO/s"` headers above right-aligned digits while hardcoding `"    PID"`.
5. **Noisy `▶` row marker & monochrome command lines (`collet-proc/src/view_table.rs:214–265`):** Selected rows crammed `▶` into the PID column, bolded every cell, and painted executable names and 80-char argument flags in identical `inks.ink`.
6. **Mid-word footer clipping (`collet-proc/src/view.rs:265–325`, `collet-diff/src/render_chrome.rs:163–175`):** Bottom bars dumped ~140-char flat strings into `put_str`, silently slicing keybindings and labels mid-word on standard `80`–`120` column terminals.
7. **Cramped 5-row bottom slice inspector (`collet-proc/src/view.rs:348`):** Pressing `Enter` in `gauge` sliced 5 horizontal rows at the bottom, jamming 9 metrics onto one line instead of docking a live right-hand Process Dossier on wide viewports.
8. **Unfinished Wada palette reconciliation & Grove/Port hierarchy:** `StropCopper` and `AlderLight` in `collet-term` still differed from `strop-core`'s exact Sanzo Wada Plate 263 and Plate 343 token values; Sanzo Wada Plate 268 (`AlderOlive`) was absent; Grove headers lacked cgroup budget bars; and `F6` Ports treated `0.0.0.0` wildcard binds identically to `127.0.0.1` loopback.
9. **Dangling ghost-text tail glyphs in `libstride.so` (`#31`, `'gaugeog'`):** In `bins/libstride/src/session.rs:208–235`, `render_overlay` only emitted `\x1b7 ... \x1b[0m\x1b[K\x1b8` inside `if let Some(suffix) = ghost`. When Readline drew `"g"` (`1` col) and `render_overlay` appended faint `"it log"` (`6` cols → physical screen `"git log"`, `7` cols), Readline's internal buffer width remained `1`. As the user continued typing `"a"`, `"u"`, `"g"`, `"e"` (`"gauge"`, `5` cols, where `suggest_ghost("gauge") == None`), Readline believed the line *grew* from `1` to `5` columns and therefore never emitted `CSI 0K`, while `render_overlay` skipped `\x1b[K` because `ghost` was `None`—leaving columns `5..7` (`"og"`) stranded on the terminal (`$ gaugeog`).

### 1.2 Lessons from `strop` and `writfold` (Inspiration Without Boilerplate)

We audited both `~/workspace/strop` and `~/workspace/writfold` to take their strongest formal and testing ideas while avoiding unnecessary ceremony:

| Sibling Project | What Worked Exceptionally Well (Adopted & Adapted) | Friction Observed (Avoided in Collet) |
| :--- | :--- | :--- |
| **`strop`** (`proofs/Kernel/{Layout,Viewport}.lean`, `strop-core/src/theme/{copper,alder}.rs`, `keyrow.rs`, `golden.rs`, `theme_tests.rs`) | 1. Exact Sanzo Wada Plates **263** (`COPPER`), **268** (`ALDER`), and **343** (`COPPER_LIGHT`) with closed accent discipline (`ACCENT-1`: `focus` marks *where you are*, never `syntax.type_name`).<br>2. `keyrow::fit` whole-chord degradation ladder (full → short → drop by rank → drop context → whole rank-0 prefix).<br>3. Two-block `.golden` format (2D character grid + per-row RLE style runs) paired with painted-cell WCAG checks across all themes. | Raw `#rrggbb` hex inside `.golden` style runs forced duplicate `*-copper-*.golden` and `*-copper-light-*.golden` files per screen, plus an external 733-line Python SVG parser (`mock-compare.py`) to cross-check mock SVGs. |
| **`writfold`** (`proofs/cells/Cells/{Cut,Row,Sticky}.lean`, `docs/rfcs/2026-12-24-layout-kernel.md`, `tests/golden.rs`) | 1. Decoupling **pure integer cell arithmetic** (`within`, `apart`, `aligned`, `whole_or_marked`, `stays`, `gives_way_in_order`) from text painting.<br>2. A fast **unproved `FrameAuditor` in tests** sweeping every screen across widths (`20..=200`) and `NO_COLOR`/ASCII modes (`paired_states_differ_with_tones_and_fills_removed`). | Charon/Aeneas extraction of 613 SLOC of slice-loop Rust (`writfold-cells`) required **2,138 SLOC of monadic Lean WP proofs** (`Cells/Row.lean` alone was 1,775 SLOC of `UScalar`/`Slice.index_usize` plumbing), triggering Writfold's own `>1,000`-line stop rule. |

**Collet's Synthesis:**
1. **Pure Lean 4 Domain Laws + Native `collet-calc` Differential Execution (Zero Aeneas Monadic Tax):** Keep Collet's proven M0–M3 architecture—pure mathematical layout, quantization, overlay-erasure, and WCAG laws in `lean/Collet/Draw.lean` (~350–450 SLOC, standard axioms only, mutation-calibrated via `TautenMachine.Calibrate` in `<5 s`), compiled into `collet-calc draw` and locked 1:1 to `collet-tui`/`collet-term` via `proptest` differential suites in `tests/lean_differential.rs`.
2. **Semantic-Token `.plate` Goldens + Multi-Palette/Multi-Width `FrameAuditor` (Zero Theme File Explosion):** Store **one** human-readable `.plate` file per approved look-plate (`COLLET_BLESS=1` to update) whose style-run block encodes **semantic token role names** (`7:on_focus/focus+b`) rather than raw hex, while `FrameAuditor` automatically renders every plate across **all compiled palettes** (`PaletteId::ALL` + `ColorTier::NoColor`) and **7 responsive widths** (`48, 60, 80, 100, 104, 120, 140`) to enforce bounds, wide-char integrity, whole keycaps, column alignment, and per-cell WCAG contrast.

---

## 2. Adopted Sanzo Wada Palettes & Canonical Token Roles (`collet-term`)

### 2.1 Compiled Palette Set (`PaletteId`)

`collet_term::PaletteId` expands from 6 to **7 variants** (`<= max_enum_variants = 16`):

| `PaletteId` | Canonical Name & CLI Aliases | Colorimetric Provenance |
| :--- | :--- | :--- |
| `StropCopper` *(Default)* | `"strop-copper"`, `"copper"`, `"strop"`, `"wada-263"` | **Sanzo Wada Plate 263** (*Burnt Sienna · Turquoise Green · Slate Color · Pinkish Cinnamon*), byte-identical to `strop-core::COPPER`. |
| `AlderOlive` *(New)* | `"alder-olive"`, `"olive"`, `"wada-268"` | **Sanzo Wada Plate 268** (*Deep Slate Olive · Raw Sienna · Nile Blue · Light Brown Drab*), byte-identical to `strop-core::ALDER`. |
| `AlderDark` | `"alder-dark"`, `"alder"` | Alder Linux warm charcoal (`#181715`), copper `#EDA06E`, fen blue `#74A9CC`, moss `#8CCBA6`. |
| `ColletDark` | `"collet-dark"`, `"carbide"` | Carbon Canon deep slate (`#11181F`), amber brass `#E3A54B`, verdigris `#57B89F`, steel blue `#6AA9D4`. |
| `AlderLight` | `"alder-light"`, `"copper-light"`, `"light"`, `"wada-343"` | **Sanzo Wada Plate 343** (*Warm Washi Paper `#F7F4ED` · Burnt Sienna `#8D3F16` · Vandar Poel Blue `#064F6E`*), reconciled to `strop-core::COPPER_LIGHT`. |
| `ColletLight` | `"collet-light"` | High-contrast neutral daylight ledger (`#FDFBF6` ground, `#8E550A` brass focus). |
| `AnsiInherited` | `"ansi-inherited"`, `"ansi"`, `"inherited"` | Zero-RGB 16-color inherited terminal slots (`SGR 39/49` default ground/ink). |

> **Default Palette Alignment:** When `TermCaps::detect` runs on a TrueColor/256-color dark terminal without an explicit `COLLET_THEME` / `COLLET_PALETTE` / `ALDER_THEME` override, `StropCopper` (Sanzo Wada Plate 263) is the default workstation palette across `gauge`, `seam`, and `stride` so Collet matches `strop` out of the box.

### 2.2 Extended `SemanticTokens` Schema (Tauten `max_struct_fields = 12` Compliant)

To support quiet empty split-diff rows (`cursorline`), 2D multiline Vi active lines (`cursorline`), matching delimiter & passive search highlights (`pair`), active search hit fills (`flash`), solid hanko/error badge inks (`on_focus`, `on_danger`), and modal Vi badges (`insert`, `visual`, `pending`) without exceeding Tauten's `max_struct_fields = 12` budget:

- **`PlaneTokens` (`12` fields `<= 12`):** Retains all 9 existing fields (`ground`, `surface`, `raised`, `selection`, `diff_add_bg`, `diff_del_bg`, `diff_add_word_bg`, `diff_del_word_bg`, `hunk_bg`) and adds:
  - `pub cursorline: TermColor` — subtle 1-step row wash (`#262422` on `StropCopper`) for active 2D editor rows and empty split-diff counterparts.
  - `pub pair: TermColor` — calm complementary wash (`#2A3E3A` on `StropCopper`) for matching bracket pairs and non-cursor search matches.
  - `pub flash: TermColor` — high-salience warm ochre wash (`#685329` on `StropCopper`) for the active search match under the cursor.
- **`ModeTokens` (`5` fields `<= 12`, added as `pub modes: ModeTokens` on `SemanticTokens`, bringing `SemanticTokens` to `6` fields `<= 12`):**
  - `pub on_focus: TermColor` — dark/white high-contrast ink (`#1F130B` dark / `#FFFFFF` light, `>= 7.1:1`) painted over `accents.focus` and `modes.*` solid pills.
  - `pub on_danger: TermColor` — high-contrast ink (`>= 6.4:1`) painted over `accents.danger` error kiln stamps (` 127 `).
  - `pub insert: TermColor` — Wada Turquoise / Nile Blue (`#B5DECC` / `#BCE4E5`) for Vi `NOR` / `INS` mode badges.
  - `pub visual: TermColor` — Wada Slate / Mauve (`#A9C3CF` / `#D3B2B1`) for Vi `VIS` mode badges.
  - `pub pending: TermColor` — Wada Cinnamon / Ochre (`#EEB480` / `#E0B25E`) for operator-pending (` d·i `) badges.

Exact hex tables for all 33 token roles across the five Sanzo Wada / Carbon Canon palettes are archived in [docs/design/wada-look-plates.md §2](../design/wada-look-plates.md#2-canonical-sanzo-wada--carbon-canon-palettes) and [cellgrid.js](../design/look-plates/cellgrid.js).

### 2.3 Calibrated ANSI-16 Light/Dark Slot Contract

`StropCopper` (Plate 263) and `AlderOlive` (Plate 268) use `strop-core`'s 16-slot ANSI tables directly (every foreground slot `1..=7, 9..=15` achieves `wcag_contrast_x100 >= 450` and slot `8` achieves `>= 300` over `ground`). On light ground (`AlderLight` Plate 343 `#F7F4ED`), traditional ANSI slots `7` (`#D8D3C6`) and `15` (`#FFFFFF`) would fall to `1.09:1`–`1.35:1` when external CLI tools emit `SGR 37`/`97` foreground text; `ansi16_palette_for(PaletteId::AlderLight)` therefore maps slot `0` to `raised` (`#E2DDD1`), slot `7` to `secondary` (`#424943`, `8.22:1`), slot `8` to `muted` (`#4E5448`, `6.94:1`), and slot `15` to `ink` (`#1D2320`, `14.55:1`), satisfying `Collet.Term.ansi16_contrast_sound` across all 16 slots.

---

## 3. Approved Look-Plate Contracts (`gauge`, `seam`, `stride`)

Every approved plate in [docs/design/look-plates/](../design/look-plates/) defines a binding character-cell and responsive-degradation contract.

### 3.1 `gauge` Contracts (`G1`, `G2`, `G3a`, `G3b`, `G3c`)

1. **Masthead (Row `0`, `planes.surface`):**
   - Col `0..7`: `HankoStamp` `" GAUGE "` (`modes.on_focus` bold on `accents.focus`).
   - Col `9..`: bold `inks.ink` hostname + `inks.muted` `"· up <uptime> · load <1m> <5m> <15m>"` (drops load, then uptime below `88` cols).
   - Right cluster: mode tabs `Procs`, `Tree`, `Groves`, `Ports` (active tab padded as `" <Tab> "` in bold `accents.focus` on `planes.raised`; inactive in `inks.muted` on `planes.surface`) + right-aligned `"● 1.0s"` (`accents.ok`, or `"⏸ FROZEN"` in `accents.warn`).
2. **Telemetry Horizon (Study `G1` Broadsheet vs `G2` High-Core Compact Ribbon on `planes.surface`):**
   - **Standard (`<= 8` cores & `cols >= 100` & `rows >= 26`, Study `G1`):** Rows `1..6` on `planes.surface`, bounded by full-width `─` hairlines on row `1` (`surface`) and row `7` (`ground`), split vertically by `│` at `col = cols / 2`:
     - *Left (`COMPUTE`):* aggregate `CPU%` + active grove core verdict + optional temp/freq; full-folio `StackedBar` (`usr` = `ok`, `sys` = `info`, `io` = `warn`, idle = `border` `─`); `▪` legend + `PSI cpu · io`; 8-core `Sparkline` equalizer (`▁..█` + `NN%`, `>= 80%` `focus`, `>= 65%` `warn`, else `ok`); `1-MIN` rolling history `Sparkline`.
     - *Right (`MEMORY`):* `used / total GiB` + `%` + `zram` ratio; `StackedBar` (`groves` = `ok`, `apps` = `info`, `cache` = `syntax.string`, free = `border` `─`); `▪` legend + `swp`; active `GROVES` dot summary; `DISK` `FractionalBar` + R/W rates.
   - **Compact (`> 8` cores, docked `G2` Dossier, or `cols < 100` / `rows < 26`):** Collapses cleanly to `G2`'s 2-row `planes.surface` ribbon (`CPU <avg>% <per-core sparkline> │ MEM <16c StackedBar> <used/tot> │ SWP │ PSI` on row `2`; `GROVES ● ... │ IO R/W · / %` on row `3`) so the process ledger never starves vertically.
3. **Process, Genealogy, Grove & Port Ledgers (`G1`, `G2`, `G3a`, `G3b`):**
   - Laid out exclusively through `AlignedColumns` with `gutter = 2`:
     - `G1` columns: `PID` (Right), `USER` (Left), `GROVE` (Left, `● <name>` in `ok`/`info` for Podman groves, `faint` for slices), `CPU% ↓` (Right, `>= 80%` bold `focus`, `>= 25%` `warn`), `LOAD` (Left, 4-cell inline `FractionalBar` with `·` idle track, omitted when `cols < 88`), `MEM` (Right), `IO/s` (Right, `—` in `faint`), `COMMAND` (Left, two-ink `put_cmd`: executable basename/token in `inks.ink`, arguments in `inks.muted` or `inks.secondary` when selected, grapheme-clipped with `…`).
   - **Selected Row Rule (Strop Rule 5):** Full-row `planes.selection` fill + `accents.focus` `▌` glyph at `col 0`; only `PID`, hot `CPU%`, and `comm` carry bold weight.
   - **`G2` Docked Process Dossier (`Enter` toggle):** Controlled by `SplitDock(cols, min_total = 104, dock_cols = 46, side = Right)`. At `cols >= 104`, docks on `planes.surface` right of a `│` hairline with `RuledHeading` sections (`DOSSIER · <comm>  PID <n>`, 60s per-PID CPU `Sparkline`, `pidfd start_ticks` identity, `CGROUP v2`, `MEMORY smaps_rollup` PSS/RSS/SHR/SWP `FractionalBar`s, `CMD & FDs`, and `SAFE SIGNAL (pidfd)` / armed `15 SIGTERM` preview). At `cols < 104`, renders a 7-row `planes.surface` bottom dossier above the footer.
   - **`G3a` Grove Observatory (`G`):** 2-row `GROVES` rollup & per-grove `BUDGET` `FractionalBar` header on `planes.surface`; collapsible `▾`/`▸` group rows on `selection`/`surface` with inline memory-limit `FractionalBar` (`57% of 8G`) and indented `├`/`└` member rows.
   - **`G3b` `F6` Listening Ports:** Right-aligned `PORT ↑` and `PID`; wildcard binds (`0.0.0.0`, `::`, `*`) tinted in `accents.warn`; `udp*` in `accents.warn` vs `tcp*` in `accents.info`; socket-inode → `(pid, start_ticks)` provenance line above footer.
   - **`G3c` `gauge --summary`:** 6-line non-alt-screen `SGR 39/49` specimen readout (`host`, `cpu` 14-cell `StackedBar`, `mem` 14-cell `StackedBar`, `disk` 14-cell `FractionalBar`, `psi`, `groves`).
4. **Bottom Rail:** `KeycapRail` on `planes.surface` (switched to `planes.raised` ` SIGNAL ` confirmation rail when `k`/`F9` is armed).

### 3.2 `seam` Contracts (`S1`, `S2`, `S3a`, `S3b`, `S3c`)

1. **Masthead (Row `0`, `planes.surface`):**
   - Col `0..6`: `HankoStamp` `" SEAM "` (`modes.on_focus` bold on `accents.focus`).
   - Source title (`git diff ...`, filename + ELF/size meta, or `stdin` + active JSONPath breadcrumb `· $.path` in `accents.info`).
   - In `--pick-hunk` (`S2`): inline hunk staging dot map (`●` `focus` marked, `○` `faint` unmarked + `"K of N hunks marked"`).
   - Right cluster: `Split / Unified` (or `Tree / Table` or `Hex`) `planes.raised` mode pill + file/line/stream stats.
2. **Study `S1` — Wada Folio Split & Grouped File Rail:**
   - `SplitDock(cols, min_total = 88, dock_cols = 28, side = Left)` for the Left File Rail on `planes.surface` (collapses automatically below `88` cols or via `b` toggle; diff body auto-switches from `Split` to `Unified` below `80` cols per `Collet.Diff.clampPaneCols`).
   - File Rail groups paths under shared directory headers (`crates/collet-proc/src/` in `inks.muted`) so filenames never repeat long prefixes; selected file wears `planes.selection` + `▌` rail + right-aligned `+add` (`ok`) / `−del` (`danger`/`faint`); `POSITION` block shows `hunk K of N`, a progress bar and `file K of N`; generated lock files sit folded in a `GENERATED` group ([ADR-0006](../decisions/0006-fold-generated-lock-files.md)).
   - Split Diff Pane: `planes.surface` two-ink file banner (`dir/` in `muted`, `basename` in bold `ink`); `planes.hunk_bg` hunk header with `▌` active rail; center `│` hairline divider; unpaired/empty side filled with `planes.cursorline` + quiet `·` at line-number right edge; overflowing code lines clipped cleanly with 1-cell `›` (`inks.faint`); folded context gaps rendered as centered `··· N unchanged lines · z to unfold ···` on `planes.surface`.
3. **Study `S2` — Unified Multi-Hunk Review & Search Highlights:**
   - Per-hunk `●` (`focus` bold) / `○` (`faint`) staging checkboxes on `planes.hunk_bg` with right-aligned `STAGED (Space)` (`ok` bold) / `skipped` (`faint`).
   - Unified changed lines carry a col-0 `┃` change bar (`ok` for `+`, `danger` for `-`), dual right-aligned old/new line numbers (`6` + `5` cols), intraline word washes (`diff_add_word_bg` / `diff_del_word_bg`), and live search match washes (`planes.flash` + bold `inks.ink` for the active cursor hit; `planes.pair` + `inks.ink` for passive hits—no underline clutter, matching Strop `ACCENT-2`).
   - Active `/` search replaces the bottom `KeycapRail` with a `planes.raised` `" FIND "` hanko bar (`/ <query>▏  M / N matches` + `n next · N prev · Esc done`).
4. **Study `S3` — Universal Non-Diff Sinks (`Hex`, `JsonStream`, `--inline` Auto-Table):**
   - **`S3a` (`--hex`):** `planes.surface` byte ruler (`OFFSET │ 00..07  08..0f │ 0123456789abcdef │ ANNOTATION`); `0x00` silenced to `inks.faint` (`dim`), `0xff` in `accents.warn`, printable `0x20..=0x7E` in `inks.ink`, non-ASCII in `accents.info`; contiguous `>= 32`-byte zero spans fold into 1-row `planes.surface` summary bands (`z` toggle); 3-row `planes.surface` `DECODE @ 0x...` (`u8`, `u16le`, `u32le`, search pattern) dock above `KeycapRail`.
   - **`S3b` (`JsonStream` Tree):** 2-cell `│` `inks.border` indent guides, `▾`/`▸`/`·` fold markers, `syntax.keyword` keys, typed scalar inks, italic collapsed summaries (`[3..183]: 181 more processes · z to expand`), and `// 1.50 GiB` IEC hints in italic `inks.faint` on integer `*_bytes` fields.
   - **`S3c` (`--inline` / `--paging=never` Auto-Table):** `SGR 39/49` ground-inheriting tables laid out via `AlignedColumns` with bold `accents.focus` headers, `│`/`─` `inks.border` rules, fastest `1.00×` benchmark row highlighted in `accents.ok`, and inline 20–28 cell `FractionalBar` relative columns.

### 3.3 `stride` & `libstride.so` Contracts (`R1a`, `R1b`, `R1c`, `R1d`, `R2`)

1. **Line 1 Prompt (`R1` Wada Kiln Stamp default, `R2` Minimal Hairline option):**
   - **`R1` (`PromptStyle::KilnStamp`, default when `STRIDE_STAMP` or username stamp is active, `#28`):**
     - Exit `0`: `" <STAMP> "` (`modes.on_focus` bold on `accents.focus`). Non-zero exit `E`: `" <E> "` (`modes.on_danger` bold on `accents.danger`, e.g. `" 127 "`).
     - 3-tone repository path (`inks.muted` parent prefix, bold `inks.ink` repo root, `inks.secondary` subpath) + `accents.warn` branch + `accents.focus` compact git status marks + `planes.raised` `gripsack` toolchain chip (`accents.ok`) + `accents.info` `grove:<name>` tag.
     - Right-aligned `<duration> · <HH:MM>` (`duration` in `inks.muted` or `accents.danger` on error; `·` in `inks.border`; zero-fork Bash `printf '%(%H:%M)T' -1` clock in `inks.faint`).
     - **Law I Narrow Degradation (`<= 48` cols, `R1c`):** Drops `clock → parent path segments → subpath segments → duration → context chips → branch >16c` in strict order; non-zero exit code (` 127 `) survives down to `16` columns.
   - **`R2` (`PromptStyle::Hairline`, opt-in via `STRIDE_STYLE=hairline`):** Full-width `─` rule in `inks.border` with right-embedded `<duration> · <HH:MM>`, unstamped metadata row (`✗ <E>` text prefix on error), sharing the identical Law I priority solver.
2. **Line 2 Modal Caret, 2D Multiline `┆` Gutter & `InlineOverlay` (`R1a`, `R1b`, `R1c`, `#29`, `#31`):**
   - Closed 4-mode caret & hardware cursor (`DECSCUSR`) grammar:
     - **Insert (`INS`):** `▸ ` (`accents.focus` bold, or `accents.danger` immediately after non-zero exit) + `DECSCUSR 6` (`\x1b[6 q`, steady bar).
     - **Vi Normal (`NOR`):** `" NOR "` (`modes.on_focus` bold on `modes.insert`) + `"◂ "` (`modes.insert` bold) + `DECSCUSR 2` (`\x1b[2 q`, steady block).
     - **Vi Visual (`VIS`):** `" VIS "` (`modes.on_focus` bold on `modes.visual`) + `"◂ "` (`modes.visual` bold) + `planes.selection` highlight over selected span.
     - **Operator-Pending (`OP-PEND`):** `" <op>·<mod> "` (e.g. `" d·i "`, `modes.on_focus` bold on `modes.pending`) + `"◂ "` (`modes.pending` bold).
   - **2D Multiline Editing (`#29`):** Continuation rows render a quiet `┆` gutter aligned under the prompt caret (active row wears `planes.cursorline` + `accents.focus` `┆`, matching brackets wear `planes.pair`), plus a transient 1-row `planes.surface` Vi status strip cleared immediately before command execution so scrollback remains clean.
3. **Inline Non-Alt-Screen Drawers (`R1a` Tab Completion Card `#30` & `R1d` `Ctrl-R` History Drawer):**
   - Both run in `SurfaceMode::InlineDrawer` (`0` alt-screen flashes, `1`-row breathing gap below active command, preserving scrollback).
   - **`R1a` Tab Popup (`#30`, refined by [ADR-0009](../decisions/0009-completion-list-prefix-first.md)):** Rounded box card (`╭─ completions · <cmd> ─── 1 / N ╮`, or `╭─ commands matching <word> ─── 1 / N ╮` in command position, ... `╰───╯`) on `planes.surface` (`width <= min(96, cols - 2)`), candidates directly under the title, `planes.selection` + `▌` active candidate, bold underlined matched letters, `flag`/`opt`/`path` kind tag and description column (for commands: the `$PATH` directory and `ran N times, <age>` / `not run yet`), and `KeycapRail` footer (`Tab next`, `S-Tab previous`, `↵ insert`, `Esc close`).
   - **`R1d` `Ctrl-R` / `stride pick` Drawer (ADR-0010):** `planes.raised` header (`▌ history ❯ <query>▏`, then the scope in words and the selection's position, `here first, then everywhere · 2 of 37`); up to ten results directly under it; a failed command carries a bold `accents.danger` `✗ <exit code>` left of the command, so it reads without colour; matched glyphs are bold and underlined; duration and age in words are right-aligned, followed by the folder only when it is not the current one. Below a hairline, one detail row gives the selected command in full with its run and failure counts (`ran 14 times · 2 failed · last exit 101`) and never repeats the list row. `KeycapRail` footer labels say what the next press does (`^S only this folder`, `^O hide failed`). `zi` and `stride pick` have no detail row.

---

## 4. Reusable Pure Drawing Primitives (`crates/collet-tui`) & Tauten DAG

All new widgets live inside `crates/collet-tui` (`Tier 1`, `effects = []`, `#![forbid(unsafe_code)]`, `allowed_deps = ["collet_term"]`, zero panics, zero slice indexing, `<= 500` prod SLOC per module):

### 4.1 `FractionalBar` & `StackedBar` (`crates/collet-tui/src/bars.rs`)

- **Zero floats:** All ratios use `u64` basis points (`0..=10_000`, clamped at `10_000`).
- **`FractionalBar`:** Maps `(width: u16, bps: u64)` to `total_eighths = ((bps.min(10_000) * u64::from(width) * 8) + 5_000) / 10_000`, painting `full = total_eighths / 8` cells of `'█'`, `1` cell of `['▏','▎','▍','▌','▋','▊','▉'][rem - 1]` when `rem = total_eighths % 8 > 0`, and remaining cells with `track_glyph` (`'─'` or `'·'`) in `track_style`.
- **`StackedBar`:** Maps `(width: u16, segments: &[(u64, SgrStyle)])` via **cumulative prefix rounding**:
  $$\text{edge}_0 = 0, \qquad \text{edge}_k = \left\lfloor \frac{\min\!\left(10\,000,\; \sum_{j=0}^{k-1} \text{bps}_j\right) \cdot \text{width} + 5\,000}{10\,000} \right\rfloor$$
  Segment $k$ paints $\text{edge}_{k+1} - \text{edge}_k$ whole `'█'` cells in `segments[k].1`, and the trailing $\text{width} - \text{edge}_m$ cells paint `track_glyph` (`'─'`). Because $\text{edge}_k$ is monotone non-decreasing and bounded by `width`, segment cell counts telescope exactly without independent-rounding gaps or overflow.

### 4.2 `Sparkline` (`crates/collet-tui/src/bars.rs`)

- Quantizes each `bps: u64` sample to level $L = \lfloor (\min(\text{bps}, 10\,000) \cdot 7 + 5\,000) / 10\,000 \rfloor \in \{0,\dots,7\}$, indexing `['▁','▂','▃','▄','▅','▆','▇','█']`.
- Supports per-sample threshold styling (e.g. `>= 8_000` `accents.focus`, `>= 6_500` `accents.warn`, else `accents.ok`).

### 4.3 `KeycapRail`, `RuledHeading` & `HankoStamp` (`crates/collet-tui/src/chrome.rs`)

- **`KeyChord<'a>`:** `{ key: &'a str, label: &'a str, short_label: Option<&'a str>, rank: u8 }`. Each chord renders as raised chip `" <key> "` (`key_w + 2` cells, bold `accents.focus` on `planes.raised`) + `" <label>"` (`1 + label_w` cells, `inks.muted` on `bar_bg`), separated from the next chord by `2` blank cells on `bar_bg`.
- **`fit_keycap_rail(cols, stamp_w, chords, right_w) -> KeycapPlan`:** Pure integer fitter executing a 5-rung degradation ladder:
  1. Full labels, all ranks, with `right_w` (`>= 2`-cell gap before `right_w` + `1`-cell right margin).
  2. Short labels (where provided), all ranks, with `right_w`.
  3. Drop highest `rank > 0` downward (`rank = max_rank - 1 .. 0`), short labels, keeping `right_w`.
  4. Drop `right_w` so mandatory `rank == 0` chords survive on `48`–`80` column splits.
  5. Take maximal prefix of **whole** `rank == 0` chords fitting alongside `stamp_w`.
- **`RuledHeading`** (`─ LABEL ──────── meta`) & **`HankoStamp`** (`" LABEL "` bold `on_focus`/`focus`).

### 4.4 `SplitDock` (`crates/collet-tui/src/dock.rs`)

- `resolve_split_dock(cols: u16, min_total_cols: u16, dock_cols: u16, side: DockSide) -> DockLayout`:
  - When `cols >= min_total_cols` and `dock_cols.saturating_add(2) <= cols`, returns `DockLayout::Split { primary: ColSpan, divider_col: u16, dock: ColSpan }`.
  - Otherwise returns `DockLayout::Collapsed { primary: ColSpan { start: 0, len: cols } }`.

### 4.5 `AlignedColumns` (`crates/collet-tui/src/table.rs`)

- Pairs each `ColumnSpec` with `ColumnAlign::{Left, Right}` and enforces `effective_gutter = gutter.max(2)`.
- Computes `[ColSpan; N]` once per frame via `apportion_table(specs, avail_cols, effective_gutter)` and exposes a single `paint_cell(grid, row, span, align, text, style)` helper used for **both** the table header row and every data row:
  - `ColumnAlign::Left` clips via `cut::fit_back(span.len, text)` and paints at `span.start`.
  - `ColumnAlign::Right` clips via `cut::fit_back(span.len, text)` of display width `w <= span.len` and paints at `span.start + (span.len - w)`, pinning the right edge of header labels (`"PID"`, `"CPU% ↓"`, `"MEM"`, `"IO/s"`, `"PORT ↑"`) and tabular digits to the identical column `span.start + span.len`.

### 4.6 `InlineOverlay` (`crates/collet-tui/src/overlay.rs`) & `stride_builtin` DAG Update

- **`tauten.v2.toml` DAG adjustment:** Add `"collet_tui"` to `[components.stride_builtin].allowed_deps`:
  ```toml
  [components.stride_builtin]
  match = ["stride_builtin", "stride_builtin::**"]
  effects = ["fs.read", "clock", "env", "unsafe", "ffi"]
  allowed_deps = ["collet_term", "collet_tui", "collet_index"]
  ```
  `collet_tui` is `Tier 1` (`effects = []`, `#![forbid(unsafe_code)]`, depending only on `collet_term`), preserving the strict Tier 0 → Tier 1 → Tier 2 → Tier 4 DAG and zero-fork (`"process"`-free) lock while giving `libstride.so` shared access to `InlineOverlay`, `CellGrid`, `diff_frames(SurfaceMode::InlineDrawer)`, and `KeycapRail` for `#29`, `#30`, and `#31`.
- **`InlineOverlayState`:** Tracks `prev_overlay_cols: usize` (total display columns painted past the prompt caret on the previous render, `buf_cols + ghost_cols`, reset to `0` on `on_prompt_start` and newline submit).
- **`InlineOverlay::render_delta(&mut self, req: OverlayRequest<'_>, out: &mut Vec<u8>)`:**
  - Given `prompt_col` (visible column after line-2 caret), `buf` + syntax `spans`, `cursor_byte` (at display offset `cursor_col <= buf_cols`), optional `ghost` suffix (of display width `ghost_cols`), and `term_cols`:
  - Even when `ghost` is `None` or `buf` is empty, if `prev_overlay_cols > buf_cols` **or** syntax spans/mode cursor changed, emits a single `DECSET 2026`-bracketed sequence that:
    1. Moves left from Readline's `cursor_col` to buffer origin (`CSI (cursor_col) D` when `cursor_col > 0`),
    2. Writes sanitized syntax-highlighted `buf` (`buf_cols` cells) + sanitized `inks.faint` italic `ghost` (`ghost_cols` cells),
    3. Resets SGR (`\x1b[0m`) and—whenever `buf_cols + ghost_cols < prev_overlay_cols` or `ghost_cols > 0`—emits `CSI 0K` (`\x1b[K`) plus wrapped continuation-line clears (`\r\n\x1b[2K` × `extra_wrapped_rows` followed by `CSI extra A`) when `(prompt_col + prev_overlay_cols) / term_cols > (prompt_col + next_total) / term_cols`,
    4. Repositions the hardware cursor cleanly back to `cursor_col` (`CSI (next_total - cursor_col) D` / wrapped row-up) and emits the active `DECSCUSR` cursor shape (`\x1b[6 q` Insert bar vs `\x1b[2 q` Vi Normal/Visual block),
    5. Updates `self.prev_overlay_cols = buf_cols + ghost_cols`.

---

## 5. Lean 4 Drawing & Color Laws (`lean/Collet/Draw.lean`)

We add `lean/Collet/Draw.lean` (imported by `lean/Collet.lean`), obeying Collet's strict proof rules: **zero `sorry`, zero `native_decide`, zero `ofReduceBool`, standard Lean axioms (`propext`, `Classical.choice`, `Quot.sound`) only**, and zero tautological mirror specs.

### 5.1 Law I — 8-Level Fractional Bar Exactness, Monotonicity & Endpoints

```lean
def totalEighths (width bps : Nat) : Nat :=
  ((min bps 10000) * (width * 8) + 5000) / 10000

theorem fractionalBar_width_exact (width bps : Nat) :
    (fractionalBar width bps).length = width

theorem fractionalBar_eighths_bounded_and_monotone (width bps₁ bps₂ : Nat)
    (hle : bps₁ ≤ bps₂) :
    listSum (fractionalBar width bps₁) = totalEighths width bps₁ ∧
    totalEighths width bps₁ ≤ totalEighths width bps₂ ∧
    totalEighths width bps₂ ≤ width * 8

theorem fractionalBar_endpoints (width : Nat) :
    totalEighths width 0 = 0 ∧ totalEighths width 10000 = width * 8
```

### 5.2 Law II — Stacked Proportional Bar Conservation & Sparkline Quantization

```lean
theorem stackedBar_width_conservation (width : Nat) (segs : List Nat) :
    (stackedBar width segs).length = segs.length ∧
    listSum (stackedBar width segs) + stackedBarTrack width segs = width ∧
    8 * listSum (stackedBar width segs) ≤ width * 8

theorem stackedBar_full_saturation (width : Nat) (segs : List Nat)
    (hfull : 10000 ≤ listSum segs) :
    listSum (stackedBar width segs) = width ∧ stackedBarTrack width segs = 0

theorem sparkLevel_bounded_and_monotone (bps₁ bps₂ : Nat) (hle : bps₁ ≤ bps₂) :
    sparkLevel bps₁ ≤ sparkLevel bps₂ ∧ sparkLevel bps₂ ≤ 7 ∧
    sparkLevel 0 = 0 ∧ sparkLevel 10000 = 7
```

### 5.3 Law III — Whole-Chord Keycap Rail Budgeter

```lean
theorem keycapRail_fits_within_cols (cols stampW rightW : Nat) (chords : List KeyChord) :
    renderedRailWidth stampW rightW chords (fitKeycapRail cols stampW chords rightW) ≤ cols

theorem keycapRail_whole_chords_only (cols stampW rightW : Nat) (chords : List KeyChord) :
    ∀ c ∈ (fitKeycapRail cols stampW chords rightW).kept,
      ∃ src ∈ chords,
        c.width = src.fullChordWidth ∨
        (∃ sw, src.shortLabelWidth = some sw ∧ c.width = src.keyWidth + 3 + sw)

theorem keycapRail_preserves_rank0 (cols stampW rightW : Nat) (chords : List KeyChord)
    (hfit : rank0MinRequired stampW chords ≤ cols) :
    ∀ i (hi : i < chords.length), chords[i].rank = 0 →
      i ∈ (fitKeycapRail cols stampW chords rightW).keptIndices
```

### 5.4 Law IV — Aligned Table Columns (Disjointness, `>= 2`-Cell Gutters & Shared Numeric Right Edge)

```lean
theorem alignedColumns_disjoint_and_in_bounds (specs : List ColumnSpec)
    (cols leftPad rawGutter : Nat)
    (hpad : leftPad + totalGutters specs.length (max rawGutter 2) ≤ cols) :
    let spans := layoutAlignedColumns specs cols leftPad rawGutter
    spans.length = specs.length ∧
    (∀ i (hi : i < spans.length), spans[i].start + spans[i].len ≤ cols) ∧
    (∀ i j (hi : i < spans.length) (hj : j < spans.length), i < j →
      spans[i].start + spans[i].len + 2 ≤ spans[j].start)

theorem alignedColumns_right_edge_invariant (span : ColSpan) (hdrW valW : Nat)
    (hspan : 0 < span.len) (hhdr : 1 ≤ hdrW) (hval : 1 ≤ valW) :
    let hdrPlace := placeAlignedCell span .right hdrW
    let valPlace := placeAlignedCell span .right valW
    hdrPlace.start + hdrPlace.len = span.start + span.len ∧
    valPlace.start + valPlace.len = span.start + span.len
```

### 5.5 Law V — Responsive Split Dock Partition

```lean
theorem splitDock_partition_exact (cols minTotal dockCols : Nat) (side : DockSide) :
    match resolveSplitDock cols minTotal dockCols side with
    | .collapsed p => p.start = 0 ∧ p.len = cols
    | .split p div d =>
      p.len + 1 + d.len = cols ∧
      d.len = dockCols ∧
      minTotal ≤ cols ∧
      (side = .right → p.start = 0 ∧ div = p.len ∧ d.start = p.len + 1) ∧
      (side = .left  → d.start = 0 ∧ div = d.len ∧ p.start = d.len + 1)
```

### 5.6 Law VI — Inline Overlay Stale-Tail Elimination & Cursor Restoration (`#31`)

Models Readline's partial incremental redraw `readlineRedraw prevRl nextRl cursorCol screen` (which overwrites `[0, nextRl.length)` and erases `[nextRl.length, prevRl.length)` *only* when `nextRl.length < prevRl.length`, leaving `[max prevRl.length nextRl.length, prevRl.length + prevGhost.length)` stale on `screen`) composed with `applyInlineOverlay`:

```lean
theorem overlayDiff_clears_stale_tail
    (prevRl prevGhost nextRl nextGhost : List Char) (cursorCol : Nat)
    (hcur : cursorCol ≤ nextRl.length) :
    let screen₀ := paintExpected prevRl prevGhost
    let prevTotal := prevRl.length + prevGhost.length
    let screen₁ := readlineRedraw prevRl nextRl screen₀
    let st' := applyInlineOverlay screen₁ prevTotal nextRl nextGhost cursorCol
    st'.screen = paintExpected nextRl nextGhost ∧
    st'.cursorCol = cursorCol ∧
    st'.prevTotal = nextRl.length + nextGhost.length

theorem overlayDiff_trace_sound (steps : List OverlayEditStep)
    (hvalid : ∀ s ∈ steps, s.cursorCol ≤ s.rlBuf.length) :
    let final := runOverlayTrace steps
    final.screen = paintExpected final.lastRl final.lastGhost ∧
    final.cursorCol = final.lastCursor
```

### 5.7 Law VII — Sanzo Wada Palette Integer WCAG & `type_name != focus` Soundness

```lean
theorem wadaPaletteAudit_sound (lum : Collet.Term.Rgb → Nat) (p : WadaPalette)
    (haudit : wadaPaletteAudit lum p = true) :
    p.synType ≠ p.focus ∧
    (∀ bg ∈ [p.ground, p.surface, p.cursorline],
      (∀ fg ∈ p.primaryAndSyntaxInks, 450 ≤ Collet.Term.wcagContrastFromLum (lum bg) (lum fg)) ∧
      300 ≤ Collet.Term.wcagContrastFromLum (lum bg) (lum p.muted) ∧
      300 ≤ Collet.Term.wcagContrastFromLum (lum bg) (lum p.synComment)) ∧
    450 ≤ Collet.Term.wcagContrastFromLum (lum p.raised) (lum p.focus) ∧
    (∀ chipBg ∈ [p.focus, p.modeInsert, p.modeVisual, p.modePending],
      450 ≤ Collet.Term.wcagContrastFromLum (lum chipBg) (lum p.onFocus)) ∧
    450 ≤ Collet.Term.wcagContrastFromLum (lum p.danger) (lum p.onDanger) ∧
    (∀ washBg ∈ [p.selection, p.pair, p.flash],
      450 ≤ Collet.Term.wcagContrastFromLum (lum washBg) (lum p.ink))
```

### 5.8 `TautenMachine.Calibrate` Mutation Matrix & `collet-calc draw` Differential Suite

Every law group adds an explicit `ClaimSpec` entry in `proofs/Audit.lean` (`failures = 0`) and a subcommand in `lean/Main.lean` (`collet-calc draw ...`) fuzzed against Rust in `tests/lean_differential.rs`:

| `Collet.Draw` Target Function | Calibrated Mutant ID | Perturbation Caught | `collet-calc` Subcommand |
| :--- | :--- | :--- | :--- |
| `Collet.Draw.fractionalBar` | `draw-fractionalBar` | Off-by-one eighth rounding or overflowing `width + 1` cell at `10_000` bps | `draw frac-bar <w> <bps>` |
| `Collet.Draw.stackedBar` | `draw-stackedBar` | Independent per-segment rounding losing 1 cell at `100%` or exceeding `width` | `draw stacked-bar <w> <bps_csv>` |
| `Collet.Draw.fitKeycapRail` | `draw-keycapRail` | Slicing a chord mid-label or dropping `rank == 0` ahead of `rank > 0` / `rightW` | `draw keycap <cols> <stamp> <right> <chords...>` |
| `Collet.Draw.layoutAlignedColumns` | `draw-alignedColumns` | `1`-cell gutter underflow or left-aligning a `Right` header | `draw columns <cols> <pad> <gutter> <specs...>` |
| `Collet.Draw.resolveSplitDock` | `draw-splitDock` | Off-by-one missing the 1-cell `│` divider (`p.len + d.len = cols`) | `draw split-dock <cols> <min> <dock> <side>` |
| `Collet.Draw.applyInlineOverlay` | `draw-overlayDiff` | Skipping tail erase when `nextGhost` is empty (`#31` `'gaugeog'` mutant!) | `draw overlay <steps...>` |
| `Collet.Draw.wadaPaletteAudit` | `draw-wadaPaletteAudit` | Relaxing `450` (`4.50:1`) threshold or omitting `synType != focus` check | `draw palette-audit <rgb_tokens...>` |

---

## 6. Ergonomic Look-Plate Parity & Universal Frame Audit Harness (`collet-tests`)

### 6.1 Semantic `.plate` Snapshot Format & `COLLET_BLESS=1` Workflow

Checked-in golden plates live under `tests/plates/{gauge,seam,stride}/<plate_id>.plate` with zero third-party snapshot dependencies:

1. **Header Line:** `# plate: gauge/g1_broadsheet · size: 120x31 · palette: strop-copper`
2. **Block 1 (Exact 2D Character Grid):** `rows` lines framed as `|<exact cols characters>|` (wide continuations omitted so visual column width equals `cols`), making trailing background fills and right-aligned edges immediately visible in `seam` and `git diff`.
3. **Block 2 (Semantic Token Style-Run Summary):** Blank line followed by `row: len:fg_role/bg_role[+b][+d][+i][+u][+r] ...`, where `fg_role` (`-` for blank space cells) and `bg_role` resolve against the active `SemanticTokens` role table (e.g. `7:on_focus/focus+b 1:-/surface 11:ink/surface+b`). Any unmapped raw RGB color formats as `!#rrggbb` and fails the plate audit immediately.
4. **Update & Diff Ergonomics:**
   - `COLLET_BLESS=1 cargo test -p collet-tests --test look_plates` rewrites `.plate` files deterministically in `<0.5 s`.
   - Mismatches report the exact `(row, col)` cell coordinate, expected vs actual text slice, and expected vs actual semantic token roles.

### 6.2 Universal `FrameAuditor` (6 Invariants × All Palettes × 7 Widths)

Every registered plate fixture `fn(ViewportGeom, &SemanticTokens, ColorTier) -> (CellGrid, PlateMeta)` is automatically executed across **all 7 `PaletteId`s + `ColorTier::NoColor`** and **7 widths `[48, 60, 80, 100, 104, 120, 140]`** without creating extra snapshot files:

| Invariant ID | Mechanical Check Executed on Every Frame | Class of Bug Prevented |
| :--- | :--- | :--- |
| **`INV-GRID`** | `grid.is_well_formed()`; zero C0/C1/ESC/DEL/tab/bidi codepoints in any cell; visible cursor within `(0..cols, 0..rows)`; zero unmapped `!#rrggbb` colors. | Wide-glyph half-overwrites, terminal escape injection, out-of-bounds cursor jumps, hardcoded colors. |
| **`INV-KEYCAP`** | Every `KeycapRail` row contains only whole `" <key> "` chips on `planes.raised` paired with whole non-empty labels; right margin never cuts mid-word. | Clipped footer hints (`"Enter ins"`), orphaned raised chip cells at narrow widths. |
| **`INV-ALIGN`** | On every declared `AlignedTableRegion`, `ColumnAlign::Right` headers and non-empty data cells terminate on the identical right-edge column, and `>= 2`-cell gutters are blank `' '` on every row. | Left-aligned headers floating over right-aligned digits; 1-cell column collisions. |
| **`INV-CONTRAST`** | Across all 6 RGB palettes, every non-blank, non-decorative (`─━│┃╭╮╰╯├└┆·░`), non-`dim` cell achieves `wcag_contrast_x100(fg, bg) >= 450` (`>= 300` for `inks.muted`, `syntax.comment`, scrollbar thumb) **against the actual `bg` painted in that cell**. | Illegible text over `selection`, `cursorline`, `hunk_bg`, `diff_add_bg`, `diff_del_bg`, `pair`, or `flash` on dark or light themes. |
| **`INV-ACCENT`** | `bg == accents.focus` appears only inside declared hanko/stamp spans; `syntax.type_name` cells never resolve to `accents.focus`. | Copper bleed across data rows or syntax types competing with selection focus. |
| **`INV-NO-COLOR`** | Under `ColorTier::NoColor`, SGR output contains zero `38;`/`48;`/`30..37`/`40..47`/`90..107` color codes, and paired semantic states (`▌` selected vs unselected, `●` staged vs `○` skipped, `NOR ◂` vs `VIS ◂` vs `▸`, `127` error vs `0`) differ by character grid alone. | Accessibility / `NO_COLOR=1` regressions where state relies solely on color. |

### 6.3 `VtLineSim` Virtual Terminal Line & Overlay Simulator

`tests/src/vt_sim.rs` implements a ~120-SLOC deterministic VT/ANSI grid interpreter (`\r`, `\n`, `\x08`, `CSI n A/B/C/D/G/H`, `CSI 0K/1K/2K`, `DECSC`/`DECRC` `\x1b7`/`\x1b8`, `DECSET 2026`, `DECSCUSR \x1b[N q`, SGR) modeling GNU Readline's incremental redraw buffer alongside `InlineOverlay` and `SurfaceMode::InlineDrawer`. Both deterministic regression traces (including the exact `#31` `"g"` + ghost `"it log"` → `"gauge"` `'gaugeog'` trace, 2D multiline Vi motions `#29`, and Tab popup open/accept/dismiss `#30`) and a 1,000-case `proptest` edit fuzzer assert exact screen-cell equality and zero trailing glyphs.

---

## 7. Explored Alternatives & Rejected Ideas

1. **Full Charon/Aeneas Monadic Extraction of `collet-tui` Painters (Rejected):** Writfold's empirical trial (`2026-12-24-layout-kernel`) showed that proving slice-mutating layout loops via Aeneas WP required 2,138 lines of Lean for 613 lines of Rust (3.5× overhead) and still left string painting to tests. Proving the 7 pure mathematical kernels in `lean/Collet/Draw.lean` + `TautenMachine.Calibrate` + `collet-calc draw` differential `proptest`s + `FrameAuditor` achieves stronger end-to-end coverage (including painted per-cell WCAG contrast across all palettes!) at ~20% of the proof maintenance cost.
2. **Per-Theme Raw-Hex Golden Files (`*-copper.golden`, `*-alder-olive.golden`, `*-alder-light.golden`) (Rejected):** Multiplying every plate by 6 palettes would create ~100 golden files where a 1-character label tweak forces a 6-file churn. Encoding **semantic token roles** in one canonical `.plate` file while running `FrameAuditor` across all 7 `PaletteId`s in memory catches every theme/contrast bug with 1× snapshot maintenance.
3. **Headless Browser / SVG / Screenshot Diffing in `cargo test` (Rejected):** Violates Collet's offline, zero-GUI, `<5 s` deterministic test suite principle. Every approved SVG in `docs/design/look-plates/` was generated from an integer `(col, row)` `TerminalGrid` that maps 1:1 to `collet_tui::CellGrid` `.plate` files.
4. **Duplicating `CellGrid` / Overlay Logic Inside `bins/libstride` Instead of Allowing `collet_tui` (Rejected):** Allowing `stride_builtin` (`Tier 4`) to depend on `collet_tui` (`Tier 1`, `effects = []`, `#![forbid(unsafe_code)]`) respects the strict tiered DAG, keeps `stride_builtin` 100% fork-free (`"process"` absent), and lets `libstride.so` reuse the proved `InlineOverlay`, `CellGrid`, and `KeycapRail` directly.

---

## 8. `M5: v0.2.0` Implementation Roadmap & Sequencing

All `v0.2.0` implementation issues are tracked in Milestone **`M5: v0.2.0 — Wada Look-Plates, Drawing Proofs & stride Stage C`** (`Milestone #6`):

1. **`#32` *(Foundation — First)*:** `collet-term` Sanzo Wada palettes (`263`/`268`/`343`) & `ModeTokens`/`PlaneTokens`, `collet-tui` proved primitives (`FractionalBar`, `StackedBar`, `Sparkline`, `KeycapRail`, `SplitDock`, `AlignedColumns`, `InlineOverlay`), `lean/Collet/Draw.lean` Laws I–VII + `TautenMachine.Calibrate` + `collet-calc draw`, and `.plate` + `FrameAuditor` + `VtLineSim` parity harness.
2. **`#31` *(Bug / `priority/first` — `libstride.so`)*:** Replace ad-hoc `render_overlay` in `bins/libstride/src/session.rs` with `collet_tui::InlineOverlay`, add `VtLineSim` `'gaugeog'` + rapid backspace/ghost-shrink `proptest`s, and add real Bash PTY regression test.
3. **`#28` *(`priority/first` — `stride`)*:** Wire `STRIDE_STAMP`, zero-fork Bash `printf '%(%H:%M)T' -1` clock, and `R1` Wada Kiln Stamp / `R2` `STRIDE_STYLE=hairline` options through `stride init bash` → `stride hook`, plus `.plate` parity tests (`114` & `48` cols).
4. **`#33` *(`gauge` v0.2)*:** Overhaul `collet-proc` views to `G1` Broadsheet Instrument, `G2` Split Atelier & Docked Process Dossier (`>= 104` cols), and `G3a`/`G3b`/`G3c` (Grove budgets, `F6` Ports wildcard warnings, 6-line `--summary`) + `.plate` golden suite.
5. **`#34` *(`seam` v0.2)*:** Overhaul `collet-diff` views to `S1` Wada Folio Split & grouped File Rail, `S2` Unified `--pick-hunk` dot map & `flash`/`pair` search highlights, and `S3a`/`S3b`/`S3c` (`--hex` zero-run folding & decode dock, `JsonStream` breadcrumb & byte hints, `--inline` auto-table fractional bars) + `.plate` golden suite.
6. **`#29` *(`libstride.so` Stage C — Modal Vi & 2D Multiline)*:** Wire `collet-index::editor` full modal Vi (`h/j/k/l`, motions, operators, text objects, `NOR`/`VIS`/`INS`/`OP-PEND` badges, `DECSCUSR 2/6`) and 2D multiline `┆` gutter editing (`R1b`/`R1c`) via `InlineOverlay` + `.plate` & PTY tests.
7. **`#30` *(`libstride.so` Stage C — Inline Tab Completion Popup)*:** Wire `Tab` inside `libstride.so` to render the `R1a` rounded inline completion card (`collet-index::complete` Tier 2 specs + lazy `COMPREPLY`) via `collet_tui::CellGrid` & `SurfaceMode::InlineDrawer` + `.plate` & PTY tests.
