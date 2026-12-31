# Sanzo Wada Terminal Look-Plates Specification

- **Status:** Approved Visual Reference (`v0.2.0` / Milestone `M5`)
- **Normative RFC:** [RFC-0006: Sanzo Wada Look-Plates, Proved Drawing Primitives & Parity Harness](../rfcs/0006-wada-look-plates-and-drawing-proofs.md)
- **Executable Reference Studio:** [docs/design/look-plates/index.html](look-plates/index.html) (`cellgrid.js`, `plates-gauge.js`, `plates-seam.js`, `plates-stride.js` — 100% offline, zero external dependencies, integer `(col, row)` `CellGrid` SVGs)

---

## 1. Design Philosophy

Every Collet surface (`gauge`, `seam`, `stride` + `libstride.so`) is constructed strictly on an integer `(col, row)` character-cell grid grounded in Sanzo Wada's *A Dictionary of Color Combinations* (Plates **263**, **268**, and **343**) and **The Carbon Canon** ([RFC-0005](../rfcs/0005-terminal-design-and-presentation.md)):

1. **Tonal Plane Stepping Over ASCII Chrome:** Sections separate via calm background plane elevation (`ground` → `surface` → `raised` → `selection`) and 1-cell `─` / `│` hairlines in `inks.border`—never double-line ASCII boxes or `[████░░░░]` bracketed stipple walls.
2. **Closed Accent Discipline:** Warm burnt sienna / copper (`accents.focus`) marks **where you are** (masthead/prompt hanko stamp, `▌` active row/hunk rail, keycap letters, hot `>= 80%` load)—never code type names (`syntax.type_name` stays cool Turquoise/Nile Blue) or passive chrome.
3. **Sub-Cell Precision Without Floats:** Telemetry and benchmark meters use 8-level Unicode fractional left blocks (`█ ▉ ▊ ▋ ▌ ▍ ▎ ▏`), cumulative-edge stacked bars, and 8-level lower vertical sparklines (`▁ ▂ ▃ ▄ ▅ ▆ ▇ █`) driven exclusively by integer basis points (`0..=10_000`).
4. **Whole-Chord Narrow Degradation:** Bottom keycap rails (`KeycapRail`) and prompts (`fit_prompt`) drop lower-priority chords/segments as whole units when terminal width shrinks—never clipping a keycap or label mid-word.

---

## 2. Canonical Sanzo Wada & Carbon Canon Palettes

All five look-plate palettes (plus `ColletLight` and `AnsiInherited`) pass integer WCAG 2.1 contrast (`>= 4.50:1` primary/accent/syntax inks over `ground`, `surface`, and `cursorline`; `>= 3.00:1` `muted`/comment inks; `>= 4.50:1` `focus` keycaps on `raised` and `on_focus`/`on_danger` over solid badges):

| Token Role | `StropCopper` (Wada 263, Default) | `AlderOlive` (Wada 268) | `AlderDark` | `ColletDark` | `AlderLight` (Wada 343) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| `planes.ground` | `#201E1C` | `#1A2019` | `#181715` | `#11181F` | `#F7F4ED` |
| `planes.surface` | `#2A2826` | `#232B21` | `#211F1C` | `#162029` | `#EFEBE1` |
| `planes.raised` | `#35322F` | `#2F382C` | `#2A2723` | `#1C2833` | `#E2DDD1` |
| `planes.cursorline` | `#262422` | `#20271E` | `#1E1C19` | `#151E27` | `#F1EDE4` |
| `planes.selection` | `#2F4149` | `#34423B` | `#293840` | `#243443` | `#E3C993` |
| `planes.pair` | `#2A3E3A` | `#2C3F37` | `#263834` | `#1D3338` | `#CFE0DC` |
| `planes.flash` | `#685329` | `#5F4A22` | `#5D4824` | `#574620` | `#E9BE6C` |
| `planes.diff_add_bg` | `#243530` | `#213527` | `#1B2B21` | `#142C26` | `#E0EBDF` |
| `planes.diff_del_bg` | `#3F2A24` | `#3D2A24` | `#311D1C` | `#2F1A1C` | `#F4DFDA` |
| `planes.diff_add_word_bg` | `#2F4F45` | `#2F5238` | `#274131` | `#1E4439` | `#BBD8C4` |
| `planes.diff_del_word_bg` | `#663527` | `#66382A` | `#4B2927` | `#492528` | `#EEBCB4` |
| `planes.hunk_bg` | `#272C32` | `#253129` | `#22282F` | `#192634` | `#E8EFF5` |
| `inks.ink` | `#EFEBE3` | `#ECE9DC` | `#EFEBE3` | `#EAE5DB` | `#1D2320` |
| `inks.secondary` | `#D0CABF` | `#C9CBBA` | `#CAC4B9` | `#C6CCD2` | `#424943` |
| `inks.muted` | `#968F85` | `#B2B6A3` | `#948E83` | `#8493A0` | `#4E5448` |
| `inks.faint` | `#777169` | `#798270` | `#6D675E` | `#5D6C78` | `#7E7A71` |
| `inks.border` | `#403D39` | `#37402F` | `#3A352F` | `#283745` | `#D3CBBE` |
| `accents.focus` | `#E8985F` | `#E29A52` | `#EDA06E` | `#E3A54B` | `#8D3F16` |
| `accents.ok` | `#A4D3BD` | `#B4CF86` | `#8CCBA6` | `#57B89F` | `#28583F` |
| `accents.info` | `#A9C3CF` | `#BCE4E5` | `#74A9CC` | `#6AA9D4` | `#064F6E` |
| `accents.warn` | `#EEB480` | `#E0B25E` | `#E6B863` | `#E0B04E` | `#60470C` |
| `accents.danger` | `#EF9584` | `#F0998A` | `#EC8179` | `#E57B73` | `#8F2E25` |
| `modes.on_focus` | `#1F130B` | `#1C1206` | `#181410` | `#11161C` | `#FFFFFF` |
| `modes.on_danger` | `#1F130B` | `#1C1206` | `#1C1211` | `#1C1212` | `#FFFFFF` |
| `modes.insert` (Vi `NOR` / `INS`) | `#B5DECC` | `#BCE4E5` | `#8CCBA6` | `#57B89F` | `#28583F` |
| `modes.visual` (Vi `VIS`) | `#A9C3CF` | `#D3B2B1` | `#74A9CC` | `#6AA9D4` | `#064F6E` |
| `modes.pending` (Vi `d·i`) | `#EEB480` | `#E0B25E` | `#E6B863` | `#E0B04E` | `#60470C` |
| `syntax.keyword` | `#A9C3CF` | `#DCAB9F` | `#74A9CC` | `#6AA9D4` | `#064F6E` |
| `syntax.string` | `#B9CF9B` | `#B4CF86` | `#8CCBA6` | `#57B89F` | `#3D5626` |
| `syntax.type_name` | `#B5DECC` | `#BCE4E5` | `#C0A3E8` | `#B69DE8` | `#0D5C74` |
| `syntax.function` | `#EFEBE3` | `#ECE9DC` | `#EFEBE3` | `#EAE5DB` | `#1D2320` |
| `syntax.constant` | `#B9CF9B` | `#B4CF86` | `#E6B863` | `#E0B04E` | `#3D5626` |
| `syntax.comment` | `#968F85` | `#B2B6A3` | `#948E83` | `#8493A0` | `#4E5448` |
| `syntax.operator` | `#D0CABF` | `#C9CBBA` | `#ADA69B` | `#9EADBA` | `#424943` |

---

## 3. Approved Plate Catalog

### 3.1 `gauge` — System & Grove Observatory ([plates-gauge.js](look-plates/plates-gauge.js))

| Plate ID | Canonical Grid | Key Visual & Structural Elements |
| :--- | :---: | :--- |
| **`G1` · Broadsheet Instrument** (`default` & `signal`) | `120×31` (`80×24` narrow) | Row `0` ` GAUGE ` hanko stamp (`on_focus`/`focus`) + host/uptime/load + `Procs / Tree / Groves / Ports` tabs (`raised` active pill) + `● 1.0s` pulse. Rows `1..6` recessed 2-folio `planes.surface` horizon split by `│` at col `60`: Left `COMPUTE` verdict + stacked `usr/sys/io` bar + `▪` legend + 8-core `▁..█` equalizer + 1-min sparkline; Right `MEMORY` stacked `groves/apps/cache` bar + active grove dots + `DISK` `FractionalBar`. Row `8` right-aligned numeric headers (`PID`, `CPU% ↓`, `MEM`, `IO/s`) with `>= 2`-cell gutters + 4-cell inline `LOAD` micro-bar (`····` idle track). Selected row wears `planes.selection` + col-0 `▌` rail + two-ink command (`comm` in `ink`, args in `muted`). Row `30` `KeycapRail` (or ` SIGNAL ` `pidfd` confirmation bar). |
| **`G2` · Split Atelier & Process Dossier** (`default` & `signal`) | `120×31` (`<104c` bottom fallback) | Compact 2-row high-core (`16–64+` core) sparkline horizon on `planes.surface`. `SplitDock` at col `73` (`>= 104` cols): Left `F5` genealogy tree (`├─`, `└─`, `│`) with `▌` selection rail; Right 46-col `planes.surface` Process Dossier with `RuledHeading` sections (`DOSSIER · <comm>  PID <n>`, 60s CPU sparkline, `pidfd start_ticks` identity, `CGROUP v2`, `MEMORY smaps_rollup` PSS/RSS/SHR/SWP `FractionalBar`s, `CMD & FDs`, and `SAFE SIGNAL (pidfd)` / armed `15 SIGTERM` dock). |
| **`G3a` · Grove Observatory (`G`)** | `120×31` | 2-row `GROVES` rollup & `BUDGET` fractional bars on `planes.surface`. Collapsible grove header rows (`▾ grove:alder-dev` on `selection`/`surface` with inline `FractionalBar` against cgroup memory limit, e.g. `57% of 8G`) above indented member trees (`├`, `└`), plus folded systemd slices (`▸ slice:...`). |
| **`G3b` · `F6` Listening Ports** | `120×26` | Right-aligned `PORT ↑` & `PID`, wildcard `0.0.0.0`/`::` binds highlighted in `accents.warn`, `● grove` attribution, two-ink owner commands, and bottom inode → `pidfd (pid, start_ticks)` provenance line above `KeycapRail`. |
| **`G3c` · `gauge --summary`** | `106×13` (6-line inline) | Non-alt-screen `SGR 39/49` ground-inheriting 6-line readout (`host`, `cpu` 14-cell `StackedBar`, `mem` 14-cell `StackedBar`, `disk` 14-cell `FractionalBar`, `psi`, `groves`). |

### 3.2 `seam` — Diff, Pager, Hex & Universal Data Sink ([plates-seam.js](look-plates/plates-seam.js))

| Plate ID | Canonical Grid | Key Visual & Structural Elements |
| :--- | :---: | :--- |
| **`S1` · Wada Folio Split** (`split` & `sidebar`) | `120×31` (`<88c` rail collapse, `<80c` unified) | Row `0` ` SEAM ` hanko stamp + source label + `Split / Unified` tabs + `4 files · +48 −19`. `SplitDock` 28-col Left File Rail on `planes.surface` (`FILES` ruled heading, shared directory group header eliminating repeated prefixes, `▌` selected file, `+add`/`−del` counts, `SUMMARY` hunk dots `● ○ ○` + `StackedBar`). Right 91-col split pane: `putPath` two-ink file banner, `planes.hunk_bg` header with `▌` active rail, center `│` divider, Turquoise `syntax.type_name`, `planes.cursorline` + `·` empty paired rows, grapheme-safe `›` horizontal clip mark, centered `··· 38 unchanged lines · z to unfold ···` band, and `KeycapRail`. |
| **`S2` · Unified & `--pick-hunk`** (`pick` & `search`) | `120×31` | Row `0` hunk staging dot map (`● ● ○  2 of 3 hunks marked`). Per-hunk `●` (`focus` staged) / `○` (`faint` skipped) badges + `STAGED (Space)` / `skipped` status on `planes.hunk_bg`. Unified rows carry col-0 `┃` change rail (`ok`/`danger`), dual right-aligned old/new line numbers, intraline word washes, and live `/frac` search highlighting (`planes.flash` bold active match vs `planes.pair` passive matches, plus ` FIND ` raised bottom bar). |
| **`S3a` · `seam --hex`** | `120×29` | Columnar `OFFSET │ 00..07  08..0f │ 0123456789abcdef │ ANNOTATION` ruler on `planes.surface`. `0x00` bytes dimmed to `inks.faint`, `0xff` in `accents.warn`, printable ASCII in `inks.ink`, non-ASCII in `accents.info`. Contiguous `>= 32`-byte zero runs fold into `surface` bands (`z` toggle). 3-row `DECODE @ 0x...` (`u8`, `u16le`, `u32le`, search match) dock above `KeycapRail`. |
| **`S3b` · `JsonStream` Tree** | `120×29` | Row `0` active JSONPath breadcrumb (`· $.tasks.processes[0].mem`) + `Tree / Table` tabs + `● streaming · N frames`. 2-col `│` indent guides, `▾`/`▸`/`·` fold glyphs, italic collapsed array/object previews, and `// 1.50 GiB` human byte hints on `*_bytes` keys. |
| **`S3c` · `--inline` Auto-Table** | `116×23` (inline stdout) | Non-alt-screen `SGR 39/49` specimen tables (`hyperfine --export-json`, `duckdb -json`, `gauge --jsonl`) with `accents.focus` bold aligned headers, `│`/`─` `inks.border` rules, winning `1.00×` row in `accents.ok`, and inline `FractionalBar` relative speed / share meters. |

### 3.3 `stride` & `libstride.so` — Prompt, 2D Vi Editor & Inline Drawers ([plates-stride.js](look-plates/plates-stride.js))

| Plate ID | Canonical Grid | Key Visual & Structural Elements |
| :--- | :---: | :--- |
| **`R1a` · Wada Kiln Stamp + Tab Popup** | `114×23` | Line 1: ` TAREK ` hanko stamp (`on_focus`/`focus`) + 3-tone repo path (`muted` parent, bold `ink` repo root, `secondary` subpath) + `warn` branch + `focus` git marks + `raised` `gripsack` chip + `info` `grove:` tag + right-aligned `duration · clock`. Line 2: `▸ ` copper Insert caret + live highlighted Bash command + faint italic ghost suffix + right `INS` tag. Inline non-alt-screen `94×14` rounded Tab completion card (`╭─ completions · <cmd> ─── 1 / N ╮` ... `╰───╯`) on `planes.surface` with `▌` selection, bold prefix highlight, `flag`/`opt` kind column, description, and `KeycapRail` footer. |
| **`R1b` · Vi `NORMAL` 2D Multiline** | `114×21` | ` NOR ` (`on_focus`/`modes.insert`) chip + `◂ ` caret on line 1; `┆` continuation gutter + `planes.cursorline` on active line + solid block cursor (`DECSCUSR 2`) + `planes.pair` matching `(` `)` delimiters across true 2D multiline buffer (zero Bash `PS2 >` lock-in); transient 1-row `NORMAL  row 2/3 · col 31` status strip; closed 4-mode grammar (`INSERT` `▸` `DECSCUSR 6`, `NORMAL` ` NOR ◂ ` `DECSCUSR 2`, `VISUAL` ` VIS ◂ `, `OP-PEND` ` d·i ◂ `). |
| **`R1c` · Vi `VISUAL` + Error `127` Stamp** | `114×17` | Non-zero exit flips kiln stamp to cinnabar ` 127 ` (`on_danger`/`danger`). ` VIS ` (`on_focus`/`modes.visual`) + `◂ ` + `planes.selection` span + `VISUAL CHAR` transient strip. Demonstrates Law I 48-col priority degradation (`clock → abbrev parent → abbrev sub → duration → chips → branch cap`), keeping ` 127 ` intact down to 16 cols. |
| **`R1d` · `Ctrl-R` History Drawer** | `114×21` | Prompt remains anchored above non-alt-screen `SurfaceMode::InlineDrawer` (`planes.surface` body, `planes.raised` header/footer). `▌ history ❯ <query>▏` + scope in words and `2 of 37`; up to ten results; bold `accents.danger` `✗ <code>` left of a failed command; bold underlined match positions + right-aligned duration, age in words, folder when not the current one; detail row with run and failure counts + `KeycapRail` footer (ADR-0010). |
| **`R2` · Minimal Hairline Option** | `114×24` | Optional `prompt.style = "hairline"` (`STRIDE_STYLE=hairline`) unstamped mode using a full-width `─` rule with right-aligned `duration · clock` and text-only `✗ 127` error prefix, sharing the exact same Law I priority degradation solver as `R1`. |
