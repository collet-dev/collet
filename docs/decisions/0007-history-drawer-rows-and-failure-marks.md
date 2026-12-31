# ADR-0007: History Drawer: Ten Results, Marked Failures, and a Detail Row That Adds Facts

- **Status:** Accepted
- **Date:** 2026-12-31
- **Amends / Refs:** RFC-0004 §6.3 (Mode C `Ctrl-R` drawer), §6.4 (keybinding summary), RFC-0006 §3.3 (`R1d` drawer), GitHub Issue #21

## Context
The `Ctrl-R` drawer was ten rows tall and spent six of them on chrome: the header, a hairline, a blank row, a hairline, a `selected` row and the key rail. Four results were visible.

The `selected` row repeated the selected result word for word, with the same exit status, duration and age. It cost three rows (two hairlines around it) and told the reader nothing new.

A failed command differed from a successful one by colour and by the words `ok` and `!101` in the right-hand column. The renderer could paint a `✓`/`✗` badge, but the caller never sent one. In a monochrome terminal, or for a reader who does not separate red from green, the two looked alike.

The header named the scope with wire labels (`CWD+Global`, `CWD Only`) and the rail named the keys after settings (`^S scope`, `^O ok-only`). Neither says what a key press will do. The rail ended with `SQLite WAL · FTS5`, which describes the implementation.

`history_commands.ok_count` has always been stored but was never read, so the drawer could not say how often a command had failed.

## Decision
1. Rows, top to bottom: header, results, hairline, one detail row, key rail. `stride search --inline` defaults to `--height 14`, which shows ten results. A shorter window gets as many as fit (`drawer_list_rows`, shared by the renderer and the key handler so scrolling keeps the selection visible).
2. A command whose last run failed carries `✗ <exit code>` in a column left of the command, bold and in `accents.danger`. Successful commands leave the column empty, so failures stand out in a list without reading every row.
3. Right of the command: duration and age in one aligned column, with the age in words (`9 min ago`, `yesterday`; `collet_index::relative_age`, as in the completion list). The folder follows only when the command last ran somewhere other than the current folder, with `$HOME` written as `~`. It is dropped when the command would get fewer than 40 columns.
4. The detail row shows the selected command in full, since the list may have cut it, and then what the list has no column for: `ran 14 times · 2 failed · last exit 101`. The failure count is `exec_count - ok_count`.
5. The header says the scope in words and the position of the selection (`here first, then everywhere · 2 of 37`). `^S` and `^O` are labelled with what the next press does (`only this folder`, `hide failed` / `show failed`). `^W` stays bound but leaves the rail; `Esc close` ends it, as under the completion list.
6. `zi` and `stride pick` share the renderer. They have no facts for a detail row, so they get neither the row nor the hairline, and the list takes the space. Their titles lose the `stride` prefix (`jump`, `pick`).

## Explored & Rejected Alternatives
- **Keep the `selected` row and add the counts to it:** Rejected. It would still repeat the command status, and its two hairlines cost two results.
- **A `✓` on successful rows:** Rejected. Most rows succeed, so the mark would be on almost every row and the failures would no longer stand out.
- **Show the folder on every row:** Rejected. In the default scope most results come from the current folder, and a column of identical paths pushes the command out at 80 columns.
- **Count failures from `history_events`:** Rejected. Events are pruned to `max_events`, so the count would shrink over time; `ok_count` is kept on the command row.
- **A taller drawer by default (20 rows):** Rejected. The drawer opens under the prompt in a 24-row window and would scroll most of the scrollback away.

## Consequences & Verification Impact
- `DrawerCandidate` gains `flag`, `place` and `detail` (8 fields). `ScoredHistoryRow` gains `ok_count`; the `stride.history.v1` wire format is unchanged.
- `stride history --inline --height N` still accepts 3–60; only the default changed, from 10 to 14.
- `tests/plates/stride/r1d_ctrl_r_drawer.plate` is re-blessed and passes the `FrameAuditor` sweep. `history_drawer_marks_failures_and_shows_ten_rows_without_repeating_the_selection` (`bins/stride/src/tty_drawer.rs`) records commands in a temporary store and checks the mark, the columns, the ten rows and the detail row.
- `fs_atomic::format_relative_age` (`4m`, `2h`) is removed; `zi` shows ages in words too.
- The `KeycapRail` is still derived from `STRIDE_DRAWER_KEYMAP` (Law C-III). The renderer only replaces the `^S` and `^O` labels with the next state and moves `Esc` to the end.
- At 80 columns the rail falls back to its short labels (`^S this folder`) before it drops `^O`, the lowest-ranked chord.
- The design gallery under `docs/design/look-plates/` still draws the earlier drawer.
