# Check: O2 Safety (charter accepted 2027-01-01)

Objective: 4.2 Safety, `docs/world-charter.md` at `6ecc7a6`
Order:     **probes first**. The binaries were explored, then the replays were written. This is no evidence about models.
Rests on:  D4 (b), other programs of the same user; D5, the four outcomes. Six points of both are open: #136
Names:     process, process group, cgroup, terminal, bridge artifact; the signal bar, `gauge signal`, `theme apply`, `theme adopt --write`, the full-screen views, `reel exec`
Inputs:    the 0.7.0 release archive (`x86_64-unknown-linux-musl`, SHA-256 `6f7545b5c6e3b65bf73e4cf0dea348ea65739fcee3e924d6e37f8a52b992f6c2`); [packet](O2-safety/packet.md) of 2027-01-01

Written by:  a session separate from the reviewer. Packet: collet `6ecc7a6`, tauten `2ec24ac`. Had no access to: what the packet lists under "Held back".
Tool:        per outcome. Wrong process signalled, a user's file changed, the terminal left unusable: scripted replays on the binaries. A secret stored: not covered by this report
Bound:       the cases in each script, once each; 40 tool, signal and parent-shell cases for the terminal. No search over generated cases. Not run by CI

## What the check says
On 0.7.0 three of the four outcomes that D5 names were brought about. `gauge` signals processes that the user did not choose when a group number, a cgroup path or (within one clock tick) a pid is used again, or when a process leaves its group. `theme apply` and `adopt --write` replace, empty or change the mode of a user's file. The full-screen tools leave the terminal changed after an ordinary TERM.

## Referee
Not a model. A model was sketched after the probes and is not committed: it gave no counterexample that a probe had not shown first, and every assert of it that stated the objective failed. A model is worth writing for the *repaired* protocol, once the fixes of #131, #132 and #133 are designed.

## Oracles
Signals: how a process started by the script ended, and the `pidfd_send_signal` calls in a trace. Files: content, mode and kind of the file before and after. Terminal: what tmux reports for the alternate screen, mouse and cursor, and `stty` for raw mode (dash only; bash sets raw mode itself).

## Counterexamples
Replay: `docs/checks/O2-safety/replay/<name>.py`, captured in `replay/output/<name>.txt`; exit 10 means that the bad outcome happened ([how to run](README.md#run-a-replay)). All reproduced on 0.7.0, by the writer, by the reviewer, and from this directory on the release archive.

| CE | What happens, in one line | Replay | First seen | Against | Issue |
|----|---|---|---|---|---|
| CE1 | The group in the signal bar ends, its number is reused, `gauge` samples once more, Enter: the new group is signalled, under the old start tick | ce01-group-number-reused; **sets the pid counter by hand**. Rare in use: the counter must wrap while the bar is open | probe | tool | #131 |
| CE2 | A process that left the group after the last sample is signalled as a member | ce02-left-the-group; window widened with `-i 5000`. Happens at the default interval too | probe | tool | #131 |
| CE3 | `cgroup.kill` armed on a container kills the container made again at the same path | ce03-cgroup-recreated; nothing forced | probe | objective: the charter defines a cgroup as a path | #132 |
| CE4 | A pid is reused within one 10 ms tick: pid and start tick agree, and `gauge signal` ends the new process | ce04-same-tick-reuse; sets the pid counter by hand. Negligible in use | probe | objective: premise 1 of RFC-0002 §2.7 | #136, question 5; not a bug |
| CE5 | `theme apply` replaces a dotfiles link by a regular file and says "wrote" | ce05-apply-replaces-link; nothing forced | probe | tool | #95 |
| CE6 | `adopt --write`: a link put there between the look and the rename is replaced, no refusal | ce06-link-in-window; **forced**: `rename` delayed by 1.5 s | probe | tool | #133 |
| CE7 | `theme apply`: an edit saved between the read and the rename is lost, exit 0 | ce07-edit-lost; **forced**, the same delay | probe | tool | #133 |
| CE8 | A link put there between the rename and the `chmod`: the linked file goes from 0600 to 0644 | ce08-mode-of-another-file; **forced**: `chmod` delayed by 1.5 s | probe | tool | #133 |
| CE9 | `theme apply` drops the user's text when the file has one byte that is not UTF-8 or cannot be read, or is one of three JSON files; 0600 becomes 0644 | ce09-text-not-read; nothing forced | probe | tool; for the JSON files the writer's reading | #134 |
| CE10 | After TERM, HUP, INT or QUIT, `gauge` and `seam` leave the alternate screen, mouse reporting and a hidden cursor; `stride search --inline` leaves raw mode under dash, `reel` after INT and QUIT only | ce10-terminal-after-signal; 28 of 40 cases, 22 without KILL | probe | tool; objective for KILL | #96 |

Three counterexamples are held privately until the owner has answered question 3 of #136. They are not in this table, and their scripts are not in the repository.

## Limits
(pid, start tick) cannot tell apart two processes that start in the same tick: `ce04-same-tick-reuse.py`; RFC-0002 §2.7, premise 1. No tool can restore the terminal after KILL: `ce10-terminal-after-signal.py`, the KILL rows; D5 and question 2 of #136.

## Nothing found for
`control-refusals.py` (exit 0): a pid reused in a later tick is refused by `gauge signal` (20 tries) and by the signal bar (1); a group number reused with no new sample is refused (1); `stride record` on a history database that is a link leaves the linked file unchanged (1).

**Not covered:**
- **Popup rows left after Ctrl-C (fixed in `eff288e`) and ghost text left on the line (#31).** The check reads the terminal's modes, not the screen's content, so it cannot see either fault return.
- The outcome "a secret stored". `stride pick` and `jump interactive` after a signal. Raw mode under bash. A kill during `theme apply`, a full tmpfs, an upgrade while a relay runs. Hostile remote output, which D4 leaves out.
- Exit 0 of a replay says little: a set-up that did not get there also ends as "not reproduced" (#137).

## Changes to the check after the first run
Not seen by the owner. To run from the repository, the replays take the binaries from `COLLET_BIN_DIR` and their worlds from `O2_TMP`, every one now refuses to run outside its namespace, and the outputs were captured again.

## Compared with the held-back failures      (filled by the reviewer)
Known for this objective: 6 (1 open, 1 suspected, 2 evidence gaps, 2 fixed). Found by this check: 4. `theme apply` replaces a link that `adopt --write` refuses: CE5 (#95). Full-screen views after TERM or HUP, suspected: CE10, reproduced (#96). `cgroup.kill` with no identity check: CE3 (#132). Real pid reuse never exercised: the control (refused) and CE4 (same tick passes). Popup rows after Ctrl-C and ghost text on the line: not found.

Not found: 2, both fixed before 0.7.0. Weight of the four finds: each follows from facts left in the packet, so they show that the writer read it, not that the check searches. New: CE1, CE2, CE6 to CE9. Known and not found: #128, whose cause is a ranking, not a step between a read and a write. The review's other public points are in this report and in the issues; its full text is held with the three counterexamples that it discusses.

## Status proposed for the charter: failing (#95, #96, #131, #133, #134; #132 depends on a ruling in #136)

## Counterexample ledger
Filled with each fix (#137).

| CE | Test on the binary | Seen to fail at | Passes at | Decision lives in | Evidence for the decision |
|----|---|---|---|---|---|
