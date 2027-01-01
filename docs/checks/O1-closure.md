# Check: O1 Closure (charter accepted 2027-01-01)

Written by:  a session separate from the reviewer. Packet: collet `6ecc7a6b`, tauten `2ec24acb`. Had no access to: what the packet lists under "Held back"; none was met.
Tool:        pipeline test on the binaries 0.7.0 ([`o1_closure.py`](O1-closure/o1_closure.py), Python 3 standard library: pty and JSON come with it, std-only Rust has neither)
Bound:       generator in the file, seed 20270101, scale 2; cases per pipeline in [`run.log`](O1-closure/run.log). Not run by CI; by hand: `COLLET_BIN_DIR=target/debug O1_TMP=<dir> python3 -I docs/checks/O1-closure/o1_closure.py`

## What the check says
Each documented pipeline is run on generated input; its last program is a stub that records arguments and stdin, or a throwaway process, an index or a working directory. That record is compared with the input and with git, rg or the file system. Choices are made on a scripted pseudo-terminal. Everything runs in a private user, pid and network namespace.

## Referee
Not a model.

## Counterexamples
Replay: `COLLET_BIN_DIR=<dir> bash docs/checks/O1-closure/replay/<name>.sh`, captured in `<name>.out`. All reproduced on 0.7.0, by the writer and by the reviewer.

| CE | What happens, in one line | Replay | Issue |
|----|---|---|---|
| CE01 | `reel locs \| stride pick \| __collet_edit_loc`: the editor is never started, status 0. pick emits a JSON line, the function reads NUL-ended fields | CE01-locs-pick-edit | #91 |
| CE02 | `git log \| stride pick \| xargs -r seam`: seam shows commit..worktree, not the picked commit (for a clean HEAD, nothing) | CE02-gitlog-xargs-seam | #94 |
| CE03 | `seam <(reel out -2) <(reel out -1)` is itself recorded: run again, it compares other blocks | CE03-diff-last-two-twice | — (objective 4.4, noted on #111) |
| CE04 | With `HISTCONTROL=ignoreboth`, the same command line run twice in a row is not recorded; `reel last` gives the older output | CE04-repeated-command | #120 |
| CE05 | `reel locs` finds nothing in `error: path:line:col: text` (Lean); `seam --lens=loc` reads the same text | CE05-locs-lake-build | #121 |
| CE06 | `seame` and `cks` run below the repository or workspace root give the editor a path that does not exist | CE06-locate-below-root | #122 |
| CE07 | `seam --pick-hunk \| git apply --cached` is refused, stages nothing, or stages other bytes with exit 0 (seen in the review, Latin-1): change of the final newline, Latin-1 text in the hunk, tab or newline in the name | CE07-pick-hunk-git-apply | #123 |
| CE08 | `gauge --ports \| pick \| gauge signal`: a row without an owner (`pid` null) is "invalid JSONL"; with `--multi` the other marked rows are not signalled either | CE08-port-without-owner | #92 |
| CE09 | Alt-C offers visited directories, not `fd -t d` of the current one as RFC-0010 §7 says | CE09-alt-c | #106 |
| CE10 | `gls` loses the query after each pick, and cannot show the root commit | CE10-gls-loop | #94 (root), #106 (query) |
| CE11 | `EDITOR="nvim -f"` is run as one program name; no editor, and `seame` returns 0 | CE11-editor-with-arguments | #124 |
| CE12 | `stride pick` drops records after 200 000 (or 32 MiB) without a message | CE12-pick-limit | #107 (objective 4.3) |
| CE13 | A file name that is not UTF-8 leaves `stride pick` (Ctrl-T), `rgs` and `seame` as another name | CE13-non-utf8-names | #125 |
| CE14 | `git diff \| seam` takes git's quoted form (`\303\251.txt`) as the path, also for the editor | CE14-git-quoted-path | #126 |

Smaller, in `run.log` only: a path with a space in compiler text is not found by `reel locs` or `--lens=loc`; `reel out` in a pipe replaces bytes that are not UTF-8 (without `--raw`); `z` and `zi` fail for a directory whose name ends in a newline. Judgement, for the owner: CE09 may be a stale RFC row; CE11, CE12 and CE14 contradict no quoted sentence about that input (the review disagrees on CE14: `git show | seam` is in `terminal-basis.md` §3).

## Nothing found for
Within the seed and scale above (number of generated cases): `gauge --procs | pick | gauge signal` (40); `git show | seam`, file and line counts only (300); `rgs` column against `rg --vimgrep` (14); `reel locs --jsonl | seam --lens=loc` (28); `reel list | pick | reel out --raw | seam` (50); marks to ring: text, directory, exit status (108); ring to `stride doctor` (3); `pick --jsonl` leaves records unchanged (300); gauge (10), hyperfine (1) and generated JSON (120) to seam: accepted and not empty, content not compared; `man` to `seam --man` (5 pages); theme files to git, bash and rg (14); history, jump and doctor JSON to pick or seam (3). Outside CE08, CE13 and the newline case: ports to signal (43), Ctrl-T (60), `z`/`zi` (32). Outside CE05 and spaces: `reel last | seam --lens=loc` (80).

Three of these results are weak, because their comparison cannot fail as it should: the `gauge --procs` chain, `git show | seam`, and the viewers (JSON and `man`). Do not quote them; see [the review](O1-closure/review.md), section 3.

Not yet run: theme files in tmux, yazi, ghostty, alacritty, eza, glamour, fastfetch, Windows Terminal (`stride theme apply`, then start each program with its file); `stride pick --json` to a reader (none is named); a real `lake build`, `xh`, `duckdb` (`lake build; reel last | seam --lens=loc --locate=nul`; `xh URL | seam`; `duckdb -json -c 'select 1' | seam`; generated text of their shape was used); the Stage B builtin (everything ran in Stage A).

## Changes to the model after the first run
| Change (to the test) | Why | Seen by the owner? |
|---|---|---|
| Merge commits compared with the first parent; optional `code` key allowed in `collet.loc.v1`; generated history repaired | three deviations were errors of the test | no |
| Latin-1 file contents added; patch failures grouped by cause | a hand probe showed the class | no |

## Compared with the held-back failures      (filled by the reviewer)
Known open failures for this objective: 4. Found by this check: 3.
| Known failure (charter 4.1, inventory G) | Found as | Issue |
|---|---|---|
| `reel locs --jsonl \| stride pick \| __collet_edit_loc` opens nothing, returns 0 | CE01 | #91 |
| One ownerless port row rejects the whole signal batch | CE08 | #92 |
| `git log … \| xargs -r seam` shows commit against worktree | CE02 | #94 |
| `stride complete --json` prints a bare array, help promises the envelope | not found | #93 |

Not found: 1. No documented pipeline has `complete --json` on its left, so the signed statement ("for each pipeline the docs present") does not reach it: nothing was paired and there was no oracle. The packet did hold the facts (`--help` text and a sample). The held-back list puts it under closure; the statement does not. Weight of the three finds: each could be read off the packet (F3 NUL beside a JSON producer; "owner nullable" beside G8; F7 `oid~1..oid` beside `xargs seam`). They show the test runs, not that it searches. Also found, known under other objectives: CE03 (4.4), CE12 (#107), CE09 and the query half of CE10 (#106).

## Status proposed for the charter: failing (#91, #92, #94, #106, #120, #121, #122, #123, #124, #125, #126)
