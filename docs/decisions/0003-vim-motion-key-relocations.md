# ADR-0003: Relocate Colliding `seam` and `gauge` Keys onto Chords for Vim Motions

- **Status:** Accepted
- **Date:** 2026-12-31
- **Amends / Refs:** RFC-0003 §7.3, RFC-0009 §4.2–§4.4, RFC-0014 §3.1 and §6, GitHub Issues #49–#53

## Context
RFC-0014 gives `seam` a text cursor with Vim motions and `gauge` the list-level subset. Law C-I (`check_keymap`) forbids a key from being both a complete binding and the first half of a chord. RFC-0014 §3.1 listed the `g`, `z`, `y` and `v` collisions, but the full motion set also claims `b`, `t`, `e` and `w` in `seam`, and `H`, `M` and digits in `gauge`, all of which already had a meaning.

## Decision
Motions win the plain key; the displaced action moves to a two-key chord, or keeps an existing alias.

| Surface | Action | `v0.5.1` | `v0.6.0` |
| :--- | :--- | :--- | :--- |
| `seam`, `gauge` | top | `g` | `gg` (`Home` unchanged) |
| `seam` | fold | `z` | `za` (`Enter` unchanged in JSON and gaps) |
| `seam` | file rail | `b` | `gb` |
| `seam` | JSON table | `t` | `gt` |
| `seam` | open in `$EDITOR` | `e` | `gf` everywhere; `e` and `Enter` still work in `Locations` and under `--locate` |
| `seam` | yank object / hunk / JSONPath | `y` | `yh` (`yy` yanks the line) |
| `seam` | wrap toggle | `w` | removed: it flipped a flag no painter read |
| `gauge` | threads | `H`, `K` | `gh`, `K` |
| `gauge` | sort | `P` `M` `I` `T` | `sc` `sm` `si` `st`; `P`, `I`, `T` unchanged |
| `gauge` | per-core view | `C`, `1` | `C` (`1` starts a count) |

`gauge` receives no text motions, so `f`, `F`, `t` and `x` keep their meaning there. Under `--locate`, picking a location is the whole task, so `e` stays the handoff and word-end is not available in that mode.

## Explored & Rejected Alternatives
- **A timeout to tell `g` from `gg`:** Rejected. Law C-IV requires resolution without timers, and a delay on `g` would be felt on every press.
- **A leader key for the motions:** Rejected. It defeats the purpose, which is muscle memory shared with `strop`, `stride` and Vim.
- **Drop `H`/`M`/`L` from `gauge` to keep `H` and `M`:** Rejected. The same key would mean "threads" in one instrument and "top of screen" in the other. `htop` users lose `M`, but keep `P`, `I`, `T`.
- **Keep `w` as wrap in modes without words:** Rejected. The toggle had no effect in any mode.

## Consequences & Verification Impact
- `check_keymap` and `Collet.Canon` accept both keymaps in every mode, and footers and `?` help are derived from the same tables, so neither can advertise a retired key.
- Counts, `H`/`M`/`L` and `zt`/`zz`/`zb` come from one implementation in `collet-tui::motion`, proved in `Collet.Motion` and compared against it by `tests/lean_differential.rs`.
- `gauge` paints before it scrolls: the painter reports the table's real first row and height back to the reducer (`GaugeEvent::TableLayout`). The former fixed `rows - 8` estimate could leave the selected row below the visible table.
- `v0.5.1` habits that change meaning silently rather than doing nothing: `seam` `b`, `e`, `t`, `w` now move the cursor, and `gauge` `H`, `M` now move the selection. The release notes list them first.
