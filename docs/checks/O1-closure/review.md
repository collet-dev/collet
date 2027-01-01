# Review: O1 Closure check on Collet (first check through the new method)

Reviewer: a second session, not the writer, 2027-01-01. Collet `6ecc7a6`, binaries 0.7.0, tauten `2ec24ac`.
Nothing was changed, filed or posted in any repository.

Added when this was filed: N1 to N7 are #120 (CE04), #121 (CE05), #122 (CE06), #123 (CE07), #124 (CE11), #125 (CE13) and #126 (CE14).

## 0. Verdict

- The 14 counterexamples are real observations: all 14 replays ran and reproduced for me.
- The comparison is 3 found of 4 known. The coordinator's reading is correct.
- 10 are faults in the tool, 2 are wrong documentation, 2 belong to other objectives, 0 are misreadings.
- The counterexample side of the check is good. The "Nothing found for" paragraph is not: several of its
  families have oracles that cannot fail, or never run the hostile input. Do not quote it as a result.
- Propose `failing`. Blind writing was worth it, but the 3 of 4 is weak evidence for it (section 5).

## 1. Compared with the held-back failures

Ready to paste into the report:

```markdown
## Compared with the held-back failures      (filled by the reviewer)
Known open failures for this objective: 4. Found by this check: 3.
| Known failure (charter 4.1, inventory G) | Found as | Issue |
|---|---|---|
| `reel locs --jsonl | stride pick | __collet_edit_loc` opens nothing, returns 0 | CE01 | #91 |
| One ownerless port row rejects the whole signal batch | CE08 | #92 |
| `git log … | xargs -r seam` shows commit against worktree | CE02 | #94 |
| `stride complete --json` prints a bare array, help promises the envelope | not found | #93 |
Not found: 1. No documented pipeline has `complete --json` on its left, so the signed statement ("for each
pipeline the docs present") does not reach it: nothing was paired and there was no oracle. The packet did
hold the facts (`--help` text and a sample). The held-back list puts it under closure; the statement does not.
Weight of the three finds: each could be read off the packet (F3 NUL beside a JSON producer; "owner
nullable" beside G8; F7 `oid~1..oid` beside `xargs seam`). They show the test runs, not that it searches.
Also found, known under other objectives: CE03 (4.4), CE12 (#107), CE09 and the query half of CE10 (#106).
```

Why #93 was missed, in the three terms asked: the fact was not missing; the pairing was not run because
none exists; the oracle (does the output match what `--help` says) was never in scope. Recommendation:
move that line out of 4.1's "Failures it catches" at the next amendment, or add "and each machine output
has the shape its help states" to a conformance objective. Against: widening closure to help texts is cheap
and #93 is filed already, so nothing is lost today.

## 2. The 14 counterexamples

Classes: (a) tool fault, (b) documentation stale or wrong, (c) writer misread, (d) another objective.
Every replay was run with `bash replay/<name>.sh` under `nice`, one at a time. All exited 1 as recorded.

| CE | Class | Source | Documentation it rests on | Open issue |
|----|----|----|----|----|
| 01 locs to editor | a | `bins/stride/src/cli_init.rs:262` | TB §3; RFC-0013 §6 no. 2 | #91 |
| 02 `xargs seam` | b | chain in docs; one id is git's meaning | TB §3; RFC-0010 §3.4 | #94 |
| 03 diff run twice | d: 4.4 | `crates/collet-reel/src/own.rs:14` | ADR-0007; RFC-0013 §6 no. 1 | none (charter 4.4 names it) |
| 04 repeated command dropped | a | `cli_init.rs:94` | RFC-0013 §6 "last command"; §2.3 drops only a leading space | none |
| 05 Lean error not found | a | `crates/collet-reel/src/loc.rs:38,55,136` | RFC-0013 §2.4 names `lake build` | none |
| 06 `seame`/`cks` below root | a | `bins/seam/src/git_loader.rs:172` (root-relative paths); `cli_init.rs:289-322` | RFC-0010 §7 "interactive edit handoff" | none |
| 07 pick-hunk to `git apply` | a (outside D2) | `crates/collet-diff/src/reducer_search.rs:18-55`, `hunks.rs:431` | RFC-0003 §2.4 | none |
| 08 ownerless port | a | `bins/gauge/src/cmd_signal.rs:81-136` | TB §3 | #92 |
| 09 Alt-C | b | `cli_init.rs:355-357` | RFC-0010 §7 row `fd -t d -0` | #106 (P11) |
| 10 `gls` | a (root); b (query) | `cli_init.rs:329-337` | RFC-0010 §7 | #94 (root), #106 (query) |
| 11 `EDITOR="nvim -f"` | a | `cli_init.rs:255-286`, `:292` | RFC-0010 §6.3, §7 | none (#103 is next to it) |
| 12 pick limits | d: 4.3 | `bins/stride/src/cmd_run.rs:326-327` | none for `pick` | #107 |
| 13 non-UTF-8 names | a | `crates/collet-index/src/pick_record.rs:51` | TB §1 "byte-for-byte" | none |
| 14 git-quoted paths | a | `crates/collet-diff/src/patch.rs:418-476` | TB §3 `git show HEAD~1 | seam` | none |

Notes that change how a CE should be read:

- **CE04.** With `ignoredups`/`ignoreboth` the history number does not move, the mark carries `cmd=" "`, and
  the ring drops it as `ignorespace`. It is also a faithfulness fault (4.3): blocks do not match what ran.
- **CE05.** I ran real Lake 4.35.0: it prints `error: T.lean:1:15: Type mismatch`. The writer's shape is
  right. The Rust-header branch swallows any line starting `error:` before the colon parser sees it.
- **CE07.** Worse than the one-line summary. For a Latin-1 line that is added (no Latin-1 context),
  `git apply --cached` exits 0 and stages `EF BF BD` in place of `E9`: silent corruption of the index. I
  checked this. Adding only a final newline shows `+0 −0` and no hunk. It is outside D2 (RFC-0003 is not one
  of the three named documents) but inside the words "each pipeline the docs present".
- **CE11.** Two faults. The value is not split into words (needs a ruling). Separately, `seame`, `rgs` and
  `cks` return the status of `seam`, not of the editor: an editor that exits 7 gives `seame` status 0. I
  checked this. The second needs no reading of any document.
- **CE12.** RFC-0010 §4 "banner on truncation" is about `seam`, not `pick`. Not a closure failure as run
  (`seq | pick --filter` is not a documented chain), but a real, filed fault.
- **CE14.** The writer marked it as resting on its own reading. It does not: `git show | seam` is in TB §3,
  and I ran it: `é.txt` comes out as `\303\251.txt`. Every non-ASCII name does, under git's default. The
  check ran `git show | seam` 300 times and reported nothing, because its oracle compared counts only.

### Rulings needed (recommendations, not decisions)

| CE | Recommendation | Reason | Strongest point against |
|----|----|----|----|
| 01 (#91) | Put `seam --lens=loc --locate=nul` before the function in both documents; make non-NUL input an error | no new code; RFC-0010 §6.1 says NUL is the only form a script reads | the user now chooses twice, in `pick` and again in `seam`; teaching the function one JSON record avoids that |
| 02 (#94) | Correct the documents to a range, and say what happens for a root commit | one id is git's meaning; agrees with #94 | `xargs -r seam` cannot build `X~1..X`, so the replacement chain is longer; `git show | seam` may be the better text |
| 03 | Drop a line that only views `<(reel …)` queries and recorded no bytes; amend ADR-0007 | it is looking at the ring, the ADR's own ground | the relay must read more Bash; "the last command" literally is the `seam` line, and it is tested as recorded today |
| 07, 14 | File as bugs under this objective now; propose to the owner that D2 read "every pipeline the docs give a purpose for" | both break a documented pipe; CE07 damages the index | widening D2 after seeing results is what the method warns against; that is why it goes to the owner |
| 09 (#106) | Change RFC-0010 §7 to "visited directories" | agrees with #106 and with `zi` | on a new machine Alt-C offers nothing, and an unvisited child cannot be reached, which the RFC row allowed |
| 10 query (#106) | Change the prose | same as #106 | continuing from the same place is the point of a loop |
| 11 | Split `$VISUAL`/`$EDITOR` into words as git does, choose the branch by the first word, return the editor's status | `nvim -f` and `code --wait` are common forms | RFC-0010 dispatches on the basename of the whole value, and splitting mishandles an editor path with spaces |
| 13 | Keep bytes in `pick` for `--read0` and lines; refuse, with a message, where JSON cannot carry them | TB says byte-for-byte | `PickRecord` is a `String` throughout; a rare input for a wide change |

## 3. The check itself

### D2 and D3

Every intended chain is run: the four in TB §3, all rows of RFC-0010 §7, all four of RFC-0013 §6. Gaps in how:

- **No cancel path is asserted**, although RFC-0010 §7 says `130` is a clean cancel and that `gls` loops
  "until Esc/Ctrl-C". Only empty stdin, an empty `git log` selection and an `rg` with no match are checked.
- The rows say `[args…]`: `gls REVSPEC`, `seame <rev>` and `seame --staged` are never passed.
- **Editors:** stubs named `nvim` and `code` only. The `hx`, `emacs`, `nano`, `strop` and default branches
  never run. So the check missed #103 on a chain it ran (I confirmed: an unknown editor gets the path and no
  line).
- No changed tracked symlink in any worktree, so #104 was out of reach of the `seame` chain.
- D3: git, rg, cargo and fd are real; editors are stubs. That is fair for arguments, not for exit status.
- Much effort went outside D2 (gauge procs, pick-hunk, man, theme files, doctor, pick limits).

### Are the failing oracles fair?

Yes, with these limits. The 5 "run a second time" cases under CE03 test behaviour that ADR-0007 intends.
`z` with a directory name ending in a newline is Bash `$(…)`, hardly a finding. None of the 14 fails only
because a stub recorded too little.

### Is "nothing found" believable?

| Family | Believable? | Why |
|----|----|----|
| `gauge --procs | pick | gauge signal` (40) | **No** | the chosen process is always `b`, whose argument is the word `bystander`; the ten hostile arguments go to `a`, which this chain never selects. No check that others were spared: a tool that signals `a` and `b` passes |
| `git show | seam` (300) | **No** | compares number of files and one grand total. It hid CE14 |
| generated / gauge / hyperfine JSON to `seam` | **No** | "not empty", or contains `gauge` |
| `man | seam --man` | **No** | a copy of the input passes |
| `pick --jsonl` unchanged (300) | Partly | compares sorted lines, so order (which TB states) is not checked; only `--filter=` |
| `reel list | pick | out | seam` (50) | Only for plain text | `output()` makes no escape sequences, no `\r` redraws, no alt-screen, nothing near 4 MiB |
| marks to ring (108) | Mostly | good directories and quoting; no multi-line command or pipeline |
| `reel locs --jsonl | seam --lens=loc` (28) | Yes, narrowly | four message shapes; no Python traceback, which RFC-0013 §2.4 names |
| `rgs` column (14) | Yes, small | compared with `rg --vimgrep` |
| commit history (`gls`, CE02) | Partly | net line count per file (added minus deleted): a wrong commit with the same net passes |

**Run, not argued:** I replaced `seam` by a script that is `cat` and ran the `viewers` section
(`O1_ONLY=viewers`). It reported **0 kinds of deviation** over gauge JSON (10), generated JSON (60, scale 1),
hyperfine (1), man (5), theme and history rows.

### What would a wrong tool have to do to pass?

- `seam` as a pager: copy its input.
- `seam` on `git show`: report the right file count and line total, with any paths.
- `gauge signal` on the procs chain: signal the right process, plus any other.
- `pick --jsonl`: reorder records freely.
- Any tool on a CI machine without `rg`, `fd`, `cargo` or user namespaces: nothing. Those sections become
  `not yet run` and **do not affect the exit status**.

Replays can also pass on no effect: CE03 (empty `reel list`), CE06 (editor never started), CE08 (no port row
at all). Fix these before they become ledger tests.

Report, small: it names CE1 to CE14 where the files are CE01 to CE14; "Status" has no issue numbers.

## 4. Where the check should live

Collet's `AGENTS.md` does not forbid Python, and `models/relational/calibrate.py` is a precedent for a
script outside the gates. But none of the five gates would run it, and CI's `verify` job runs only cargo.
The writer's reason for Python does not hold here: the `tests` crate already has `portable-pty`,
`serde_json` and `tempfile`, and `pty_smoke.rs` already finds and builds the binaries.

It also cannot join a required gate now: it exits 1 on `main`. On `ubuntu-24.04` runners I expect (not
tried) user namespaces to be blocked by AppArmor and `fd` to be `fdfind`; the script would then skip
silently.

**Recommendation, smallest honest wiring:**

1. Commit the script, `run.log` and replays under `docs/checks/O1-closure/`, and write in the report
   "not run by CI; run by hand: `COLLET_BIN_DIR=target/debug O1_TMP=<dir> python3 -I …`". `O1_TMP` is
   needed, or it writes beside itself inside the repository.
2. With each fix, add one Rust test to `tests/objectives/o1_closure.rs` (a `[[test]]` entry in
   `tests/Cargo.toml`; Cargo does not find the subfolder by itself), seen to fail first, asserting the effect.
   That runs under `cargo test --workspace` with no new job.
3. Port the generator to Rust only if the owner wants the search itself on every pull request.

Against: two languages for one check, and the Python search will rot unseen. The alternative, a separate
non-required CI job, needs `ripgrep`, `fd`, a user-namespace setting and "not yet run" made a failure.

## 5. The method

### The writer's notes and the clerk's remarks

- Quoting the chains: agreed, the parameter only names them; the template should require the quotation.
- Missing sentences for other pairings: agreed, and it mattered less than claimed: the pairings without a
  sentence were mostly outside D2.
- Facts imply counterexamples: agreed, including all three "found" known failures. Do not delete facts to
  hide them; record it in the held-back file.
- "Accepted" too weak: agreed. CE02, CE03, CE04 pass every step and end wrong.
- Issue numbers, "Changes to the model", "Referee", commit of the packet: agreed.
- Add, from this review: a section can pass for lack of an oracle, and nothing in the method notices.

### Precise edits (tauten, `skills/`)

1. `project-flow/references/objectives.md`, §3 Closure, **Statement**.
   Old: "what one verb emits, the verbs meant to consume it accept."
   New: "what one verb emits, the verbs meant to consume it accept, and the composition has the effect stated
   for it."
2. Same section, **Form**, append: "Assert what arrived at the far end (the editor's arguments, the process,
   the index), never the exit status alone; include cancel and empty selection; run each composition again in
   the world it leaves." **Trap**, append: "Every step exiting 0 is not acceptance."
   (Changing a menu entry does not change Collet's signed statement, which already says "does what the text
   says".)
3. `objective-check/references/writers-packet-template.md`, "## The objective", after "Parameter: …" add:
   "Where the parameter names documents or chains, quote each chain with the sentence that says what it does.
   A pairing with no such sentence is written `no stated effect`; the report marks any oracle for it as the
   writer's."
4. Same file, "## Facts", append: "Pairings in scope are those the parameter names; list any other under
   'outside the parameter'. The task must not widen this."
5. Same file, "## The task", append: "Run in a world that is its own `git init` root, with
   `GIT_CEILING_DIRECTORIES`, a built (not inherited) environment including `VISUAL`/`EDITOR`, and stdin from
   `/dev/null`." (My own probe inherited `VISUAL` and started a real editor.)
6. `project-flow/references/step-3-objective-checks.md`, "Inputs" paragraph, after "The held-back failures
   are the **test of the check**", add: "The coordinator notes, per held-back failure, whether facts kept in
   the packet imply it; a find of an implied failure is weak evidence."
7. Same file, "Who writes, who checks", row **Checks**, append: "For a test, the reviewer replaces each
   consumer with a stand-in that does nothing useful (`cat`, `true`) and runs the check; a family that still
   passes is reported as not checked." (The reviewer picks it, not the writer.)
8. Same file, "What it must contain", add: "For a test: per family under 'nothing found', what the result was
   compared with." And: "A skipped section fails the run or is listed in the status line."
9. Same file, "Choosing the tool" item 1, append: "A replay or test passes only when the promised effect is
   seen; no effect is a failure."
10. Same file, "The artifact", after the block, add: "While counterexamples are open, a generator in another
    language may live under `docs/checks/<O-id>-<name>/`; regression tests go in `tests/`."
11. `objective-check/references/check-report-template.md`:
    "Packet: <commit of the packet>" to "Packet: <date; commits of the project and of the method>";
    "## Referee                        (models only; …)" keep, and add after it
    "## Oracles                        (tests only; per family, compared with what)";
    "## Changes to the model after the first run" to
    "## Changes to the check after the first run (model or test, including the test's own errors)";
    counterexample header add a column "Against: tool | document | writer's reading | objective <id>";
    "failing (#81, #82)" to "failing (#81, #82); the writer writes `failing (CE1, CE2; not filed)`".

### Do not change

Blind writing; replay of every counterexample on the binary; "no counterexample found up to <bound>"; one
check per objective; the ban on writer-picked faults and expected counts; the 60-line limit (send small
findings to the run log); the reviewer's comparison.

### Did blind writing earn its cost?

Yes, on what is new: CE04, CE05, CE06, CE07, CE11, CE13 and CE14 are in no open issue, all reproduce, and
CE07 and CE14 are serious. A writer told the four known failures would have had less reason to look there,
though that is a judgement: there was no non-blind control, and I cannot separate blindness from running a
generator on real binaries, which is probably where most of the value came from. The held-back test of the
check was weak this time (all three finds were implied by the packet). Its one miss did teach something: a
"known failure" listed under an objective that its statement does not cover.

## 6. Proposed status for the charter

`4.1 Closure: failing (#91, #92, #94, #106, N1–N7)`, with a link to the report, once N1–N7 are filed and
numbered. All 14 have a final replay status, so `measured` and `replayed` are passed. #107 (CE12) and CE03
are not listed here (4.3 and 4.4). #93 stays open as its own bug.

### New issues to create (milestone "Charter 1: faults and contradictions")

**N1 (CE04), `bug,tool/stride,tool/reel`**
Title: `reel` drops a command repeated under `HISTCONTROL=ignoreboth`, and `reel last` gives the run before
```
With `ignoredups` or `ignoreboth` the history number does not move, so the mark carries an empty command
(`bins/stride/src/cli_init.rs:94`) and the ring drops it as `ignorespace`. Reproduced with 0.7.0.

- [ ] Every command that ran is a block, also when Bash did not add it to history (`set +o history` too).
- [ ] A command with a leading space is still dropped.
- [ ] A PTY test runs one command twice with different output and reads the second.

Objective: closure (`docs/world-charter.md` 4.1); also faithfulness (4.3).
```

**N2 (CE05), `bug,tool/reel`**
Title: `reel locs` finds nothing in a Lean error, which `seam --lens=loc` reads
```
`error: path:line:col: text`, as `lake build` prints it (seen with Lake 4.35.0), gives no record and exit 1.
The Rust-header branch takes every line starting `error:` (`crates/collet-reel/src/loc.rs:38,55`).
RFC-0013 §2.4 names `lake build`. Reproduced with 0.7.0.

- [ ] `error:`, `warning:` and `info:` lines with a location give a record.
- [ ] `reel locs` and `--lens=loc` are tested on one shared fixture captured from the real tools.
- [ ] A path with a space is found by both, or named as a limit.

Objective: closure (`docs/world-charter.md` 4.1).
```

**N3 (CE06), `bug,tool/seam,tool/stride`**
Title: `seame` and `cks` run below the root open a path that does not exist
```
`seam` gives paths relative to the repository root, and `cargo` to the workspace root; `__collet_edit_loc`
opens them from the current directory. Reproduced with 0.7.0 (`sub/f` from inside `sub`).

- [ ] The editor gets the file that was picked, from any directory of the repository or workspace.
- [ ] The same for `git diff | seam --locate=nul`.
- [ ] Tests run `seame` and `cks` from a subdirectory with a stub editor.

Objective: closure (`docs/world-charter.md` 4.1).
```

**N4 (CE07), `bug,tool/seam,priority/first`**
Title: `seam --pick-hunk | git apply --cached` fails, or stages other bytes than the file has
```
RFC-0003 §2.4 gives this pipe. With 0.7.0: a Latin-1 line is staged as U+FFFD with exit 0; a change of the
final newline is refused, or shows no hunk; a tab or newline in a name gives a broken patch
(`crates/collet-diff/src/reducer_search.rs:18-55`, `hunks.rs:431`).

- [ ] The patch carries the file's bytes, or `seam` refuses with a message.
- [ ] Final-newline changes are shown and applied; unusual paths are quoted as git does.
- [ ] A test applies each case and compares the index with the worktree.

Objective: closure (`docs/world-charter.md` 4.1); the index is a user's file (4.2).
```

**N5 (CE11), `bug,tool/stride`**
Title: An editor setting with arguments is not started, and `seame` returns 0
```
**Question for the owner:** split `$VISUAL`/`$EDITOR` into words as git does? Recommendation: yes.

`EDITOR="nvim -f"` is run as one program name (`bins/stride/src/cli_init.rs:255-286`). `seame`, `rgs` and
`cks` return the status of `seam`, so any failure of the editor reads as success (`:292`). Reproduced with 0.7.0.

- [ ] A value with arguments starts the editor, choosing the form by its first word.
- [ ] The verbs return the editor's failure.
- [ ] Tests with a stub editor: with an argument, and one that exits 7.

Objective: closure (`docs/world-charter.md` 4.1).
```

**N6 (CE13), `bug,tool/stride,tool/seam`**
Title: A file name that is not UTF-8 leaves `stride pick`, `rgs` and `seame` as another name
```
`pick` converts every record lossily (`crates/collet-index/src/pick_record.rs:51`), so Ctrl-T inserts a name
that does not exist, and the editor is given one too. `terminal-basis.md` §1 says byte-for-byte. Reproduced
with 0.7.0.

- [ ] Line and NUL records come out with the bytes they came in with.
- [ ] Where an output cannot carry the bytes (JSON), the tool says so.
- [ ] A test with such a name through `pick --read0 --print0`.

Objective: closure (`docs/world-charter.md` 4.1).
```

**N7 (CE14), `bug,tool/seam,priority/first`**
Title: `git show | seam` shows git's quoted form of a path as the path
```
`é.txt` is shown, emitted and opened as `\303\251.txt`: quotes are stripped and escapes are not decoded
(`crates/collet-diff/src/patch.rs:418-476`). This is git's default for any non-ASCII name. `git show | seam`
is in `terminal-basis.md` §3. Reproduced with 0.7.0.

- [ ] Quoted paths are decoded in `diff --git`, `---`, `+++` and rename lines.
- [ ] A test compares the paths from `git diff | seam --jsonl` with `git diff --name-only -z`.

Objective: closure (`docs/world-charter.md` 4.1).
```

### Comments on existing issues

- **#91:** CE01 reproduced on the whole documented chain in a recorded shell: status `0 0 0`, editor never started.
- **#92:** CE08 reproduced; with `--multi` the other marked rows are not signalled either.
- **#94:** CE02 run, no longer only read: picking commit 2 of 3 shows commit 3's change. `gls` refuses the root
  commit with `seam: commit has no parent` (CE10).
- **#106:** CE09 and CE10 run: Alt-C does not offer the only child directory; `gls` opens an empty query again.
- **#103** (from this review, not a CE): run: an unknown editor gets the path and no line.
- **#107:** CE12 run: record 200 001 is "no match", stderr empty; the same past 32 MiB.
- **#111:** CE03: a second `seam <(reel out -2) <(reel out -1)` compares other blocks. Recommendation in section 2.
- **#108:** check written and reviewed; 14 counterexamples; 7 new issues. Before it closes: fix the procs,
  `git show` and viewer oracles, add cancel paths and the other editor branches, and decide where it lives.
