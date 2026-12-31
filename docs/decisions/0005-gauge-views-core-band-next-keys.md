# ADR-0005: `gauge` Views With a Way Back, a Core Band, and Next-Key Panels

- **Status:** Accepted
- **Date:** 2026-12-31
- **Amends / Refs:** RFC-0002 §3, RFC-0006 §3, RFC-0009 §4.3–§4.4 and §6.3, ADR-0003

## Context
Three things in `v0.6.0` could not be found by looking at the screen.

- **Views.** `F5` left Tree when pressed again, but the footer still said "F5 tree" there. `Esc`, `Tab` and clicks did nothing.
- **Cores.** Each core was one character and only the busiest had a number. Tree and the dossier drew every second core of 32, and windows under 100 columns drew only the last eight. `C` flipped a flag that no painter read.
- **Chords.** ADR-0003 moved many actions behind `g`, `z`, `s`, `]` and `[`, and nothing said what could follow them.

## Decision
| Area | Behaviour |
| :--- | :--- |
| View keys | `p` Procs, `t` / `F5` Tree, `F` Groves, `o` / `F6` Ports. The key is written on its tab. A view key opens its view and never closes it. |
| Stepping | `Tab` / `Shift-Tab` step through the views (`Focus(±)`), and tabs can be clicked. |
| `Back` | Leaving a view for Procs is the last layer of `gauge`'s `Esc` ladder. At Procs with nothing open it does nothing. |
| Tabs | The open tab is underlined, so it shows without colour. Tabs stay down to 48 columns: the host name gives way first, then the refresh time. Narrower windows keep every key and the open tab's name. |
| Core band | One tall column per core with its percentage and number. It opens by itself from 100×30, and `C` hides or shows it from 48×20. Without room for a number per core, each group of eight names its busiest; with more cores than cells, neighbours share a column and the title says so. |
| Closed band | Busy cores are listed by name with `+n` for the rest. No layout drops a core silently. |
| Colour | A core or process at 80% or more uses `warn`. `accents.focus` only marks where you are. |
| Selection | Procs keeps the top row selected until the user chooses a row; from then on the process is followed. |
| Next keys | After a chord prefix, `seam` and `gauge` list the keys that can follow, read from the live key table (`KeyMap::next_keys`). It appears at once and uses no timer. Every footer offers `?`. |

## Explored & Rejected Alternatives
- **`g` then a view letter:** Rejected. Two presses for a frequent action.
- **Number keys for views:** Rejected. Digits start counts (`10G`), and `gauge` would lose what `seam`, `stride` and `strop` have.
- **One horizontal bar per core, as in `htop`:** Rejected. It takes six process rows and hides the overall shape.
- **Keep view keys as toggles:** Rejected. The same key meaning "go" and "leave" is what hid the way back.

## Consequences & Verification Impact
- `t`, `F`, `F5` and `F6` no longer return to Procs when pressed twice. `Esc` or `p` does.
- An open band in a window under 36 rows replaces the lower two rows of the Broadsheet (groves, disk, swap). `C` brings them back.
- Tests check that a busy core is named or numbered at every size class, that layouts fit for 1 to 1024 cores, and that every chord has a label. `FrameAuditor` sweeps 1 to 256 cores with the band open and closed.
