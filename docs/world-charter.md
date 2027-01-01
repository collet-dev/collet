# World Charter: Entities, Verbs and Objectives

> **Accepted by the owner on 1 January 2027, as proposed.** The choices marked "proposed" below are in force. Where this document records evidence against a choice, that choice is expected to be revised when the first checks are run; a revision is proposed to the owner, never made by an agent.

This document states what exists in Collet's world, who changes it, what the shipped tools do to it, and which properties those tools should have. It is the statement later checks are written against.

It links to, and does not repeat, [terminal-basis.md](terminal-basis.md) (carriers, bridges, flagship chains), [tier-1-admission.md](tier-1-admission.md) (which tools are in) and [`docs/basis/`](basis/) (`tools.toml`, `tasks.toml`). Those say what the tools are for; this adds the objectives, each objective's parameter, and the evidence each has today.

Verbs and behaviour are taken from the code at `e7ad58b` (just after `v0.7.0`) by reading it; where prose differs, both are given (§3, §6). `file:line` citations refer to that commit. Failures marked **[run]** were reproduced with installed binaries that report `0.7.0`, on temporary files and processes; the others were only read.

*Changes* and *observes* say what a verb does to the world; stdout and the clipboard are not counted as changes. A *parameter* is the project-specific choice that makes an objective precise. Choices for the owner are numbered D1 to D11, and P1 to P15 in §6.

Tiers of evidence: a *proof* here is a Lean theorem about a model of a pure function, tied to the Rust by differential tests; a *property test* runs the shipped binary on many generated cases; a *bounded model check* covers every case up to a size. An *example test* is one fixed case and is weaker than all three.

The models under `models/relational/` are being revised separately and are not counted as evidence here.

## 1. Entities

**D1.** Sections 1 to 3 are the world. Is anything missing, wrong, or not meant to be there?

| Entity | Definition | Code type |
| :--- | :--- | :--- |
| Process; process set | A Linux process, identified by (pid, start_ticks); marked ones, or a process group | `ProcessRef`; `SignalScope` |
| Cgroup / grove | A cgroup v2 path; a grove is one recognised by prefix | `CgroupPath`, `GroupKey` |
| Bound port | A listening socket, joined to its owning process when known | `BoundPortRow` |
| System snapshot | One sample of `/proc` and cgroup state | `SystemSnapshot` |
| Signal and outcome | A signal kind and a per-target outcome | `SignalKind`, `SignalOutcome` |
| Git state | HEAD, refs, object store, index, worktree | `OpenedRepo` |
| File diff, hunk, patch | The difference of two byte sequences; a patch is its text | `FileDiff`, `Hunk` |
| Document and lens | What `seam` shows, and the parser chosen for it | `DocumentKind` |
| Location | (path, line, col), 1-based | `ColletLocV1`, `LocationDoc` |
| Recording session | A live relay owning one PTY | `ReelSessionV1` |
| Ring | The session's bounded store of blocks; healthy or degraded | `ReelRing` |
| Block | One command line, its output and its exit status | `SealedSpan`, `ReelBlockV1` |
| Terminal | The tty and its mode: raw or cooked, alt-screen, size | `TtyGuard` |
| Shell session | A Bash process with prompt, marks, nonce, and Stage A or B | `StrideSession` |
| Command history | Commands run, with exit, duration, directory, session | `StrideStore`, `RecordInput` |
| Directory frecency | Visited directories with a decaying score | `JumpItemWire` |
| Index snapshot | The published read-only view behind ghost text | `IndexSnapshotView` |
| Known commands | `PATH` executables, builtins, aliases, functions | `PathCache` |
| Edit buffer | The 2D command line with modes and undo | `LineEditor` |
| Candidate record | One input record offered for choice | `PickRecord` |
| Secret | Text matching a credential pattern | `redact_command`, `decide_persist` (functions) |
| Palette | The one source of colours | `PaletteId`, `SemanticTokens` |
| Bridge artifact | A generated theme file or variable for another tool | `build_all_bridge_files` (function) |
| Adoption | The line in another tool's config that loads an artifact | `AdoptionClass`, `AdoptTarget` |
| Doctor check | One workstation fact: ok, warn, fail or skip | `DoctorCheckV1` |
| Wire envelope | Versioned JSON with tool, kind, time and data | `JsonEnvelope` |
| Key binding | A chord, its intent and its visible hint | `collet-tui` `canon` |
| Editor | The program that receives a location | only a `case` in `cli_init.rs:272-280` |
| Carrier; catalogue task | Bytes, Lines, Rec, Patch, Loc, Ref, Styled, Block; a start carrier, a goal carrier and a chain | prose only (strings in TOML, read by a test) |
| Surface | Any place a human reads or acts | prose only |

## 2. Outside actors

| Actor | What it changes without the tools |
| :--- | :--- |
| Kernel and time | Processes exit, pids are reused, groups fork during a fan-out, the clock moves, tmpfs fills |
| Other programs of the same user | git and editors write the repository; any program binds a port, edits a config or reads the ring; systemd and Podman create and remove cgroups |
| Dotfiles manager | Makes config destinations symlinks into a read-only store |
| The user by hand | Edits or deletes the history store, renames directories, edits rc files, sets `$EDITOR`, types a secret |
| Package manager | Adds and removes `PATH` executables; upgrades a tool while an older relay or init script is running |
| Upstream of a pipe | Closes early, stalls, or sends escape sequences |
| Terminal emulator | Resizes, closes, or ignores OSC sequences |
| Remote shell | Prints bytes that look like local prompt marks |

## 3. Tools and verbs as shipped

**†** marks a verb presented as an observer that also writes. Shared exit codes: 0 ok, 1 negative, 2 usage, 3 failure, 130 cancelled.

### gauge

| Verb | Effect | Emits |
| :--- | :--- | :--- |
| interactive views | observes | alt-screen |
| signal bar (`x`/`F9`, Enter) | changes: signals, or `cgroup.kill` | on-screen banner |
| `--summary`, `--json`, `--jsonl` | observes | text; envelopes `gauge.summary.v1`, `gauge.snapshot.v1` |
| `--ports`, `--procs --jsonl` | observes | text; `gauge.ports.v1`; lines `gauge.port.v1` (owner nullable), `gauge.proc.v1` |
| `gauge signal` (one target, or `--stdin-jsonl`) | changes: signals | a line per target, or `gauge.signal.v1` |

### seam

| Verb | Effect | Emits |
| :--- | :--- | :--- |
| view a git diff, file pair, file or stdin | observes | alt-screen; text with `-F` or `--inline` |
| `--pick-hunk` | observes | one unified patch |
| `--locate[=nul]` | observes | `path:line:col`, or the three fields each ended by NUL; nothing on cancel, exit 0 |
| `--json`, `--jsonl` | observes | `seam.diff.v1`; lines `seam.file_diff.v1`, `seam.totals.v1`; an error envelope on failure |

### stride

| Verb | Effect | Emits |
| :--- | :--- | :--- |
| `prompt` | observes | prompt text or `stride.prompt.v1` |
| `hook` | both: history, frecency, index snapshot | prompt text; store errors are swallowed |
| `record`, `jump add` | changes: history and frecency; frecency | nothing |
| `history`, `search` **†** | observes; opening the store creates it, or migrates an older schema (`wal.rs:172-204`) | text or `stride.history.v1`; the chosen command |
| `jump query` **†** | both: deletes rows of missing directories (`wal_query.rs:261-270`) | best path, or `stride.jump.v1` |
| `jump list`, `jump interactive` **†** | observe; no pruning, but open the store as above | text or envelope; the chosen path |
| `pick` | observes | chosen records, or projected columns |
| `complete` | observes | text; `--json` is a bare array |
| `theme env`, `theme check`, `theme list` | observe | `export` lines; text or JSON without an envelope |
| `theme apply` | changes: files in Collet's theme directory | `wrote PATH` lines |
| `theme adopt [--write]` | observes; with `--write`, same files as `apply`, never the user's configs | a plan per target |
| `theme osc` | changes: the terminal's live palette | OSC 4/10/11/12 |
| `doctor` | observes | table or `stride.doctor.v1` |
| `import --bash`, `--atuin` | changes: history, snapshot | a count |
| `init bash` | observes | a Bash script, which changes the shell when sourced |
| builtin `stride attach`, `detach`, `status` | change, change, observes: Readline hooks | `status` prints text |

### Shell functions generated by `stride init bash`

| Function | Emitted by | Effect |
| :--- | :--- | :--- |
| `z`, `zi` | `--with-z` | `cd`, through `jump query` and `jump interactive` |
| Ctrl-R | always | fills the line from `search` |
| `__collet_edit_loc` | `--verbs` | opens the editor from arguments, or from three NUL-ended fields on stdin |
| `seame`, `rgs`, `cks` | `--verbs`, if the name is free | `seam --locate=nul` into `__collet_edit_loc` |
| `gls` | `--verbs`, if the name is free | loop: `git log`, `pick`, `seam oid~1..oid` |
| Ctrl-T, Alt-C | `--verbs` | insert picked paths; `cd` to a picked directory |

### reel

| Verb | Effect | Emits |
| :--- | :--- | :--- |
| `exec` | changes: ring, child shell, terminal mode | the child's bytes and exit status |
| `last`, `out`, `list`, `locs` **†** | observe a block or the index; each increments `queries_served` in `stats.json` (`ring_fs.rs:411`) | output bytes; `reel.block.v1`, `collet.loc.v1` lines; envelopes |
| `status` | observes | text or `reel.status.v1` |

**Described in prose, not shipped:** `stride keys list` and `keys apply` (RFC-0009 §6.4); `stride doctor --fix`, `theme adopt --print` and `theme adopt TARGET…` (RFC-0012 §2.3; printing is the default without a flag).

**Shipped, not in prose:** `theme apply --dry-run`; `search --exit-zero`; `STRIDE_DISABLE_BUILTIN`; the hidden `reel __pty-child`; removal of missing directories by `jump query`.

## 4. Objectives

Four are proposed. An objective stays only if the owner has signed off its parameter, removing some verb or guard makes its check fail, and its counterexamples replay on the shipped binaries. No open issue tracks the open failures below.

### 4.1 Closure

**Statement.** For each pipeline the docs present, whatever the left command emits, the right command accepts, and the pipeline does what the text beside it says.

**Status:** failing, checked on 0.7.0 on 1 January 2027: [report](checks/O1-closure.md), issues #91, #92, #94, #106, #120, #121, #122, #123, #124, #125, #126.

**Parameter, D2: which compositions are intended.** (a) **Proposed:** the chains in terminal-basis §3, RFC-0010 §7 and RFC-0013 §6. (b) The 26 catalogue chains as well; proposed for later, once each has an executed command. (c) Every machine output into every Collet reader of the same carrier. **D3:** are git, rg, cargo and editors inside? Proposed yes, because the chains in (a) name them.

**Failures it catches** (all open):
- `reel locs --jsonl | stride pick … | __collet_edit_loc` opens nothing and returns 0. It is documented at `terminal-basis.md:69` and RFC-0013 §6. `pick` emits the JSON line unchanged; the function reads NUL-ended fields and returns at once when there is no NUL (`cli_init.rs:262`). **[run]**, on the function's text from the source.
- `gauge --ports --jsonl | … | gauge signal --stdin-jsonl`: a port row without an owner has a null `pid`, and one such line rejects the whole batch before any signal (`cmd_signal.rs:81-136`) **[run]**.
- `stride complete --json` prints a bare array (`cmd_run.rs:484-490`) although its help promises the Collet v1 envelope **[run]**.
- `… | xargs -r seam` passes one commit id, which means "that commit against the worktree" (`tasks.toml`, note above T14), not the commit's own diff. `gls` uses `oid~1..oid`.

**Evidence today.** *Example tests* of parts of chains: ports to pick to signal with altered start ticks (`tests/pty_smoke.rs:3172`); `reel locs` to `pick`, stopping before the editor (`:3921`); `seam <(reel out -2) <(reel out -1)` (`:3915`). `__collet_edit_loc` is checked only for presence and syntax (`:3719`). `tests/basis.rs` runs no tool. No property test, no proof.

**Planned check.** For each intended pairing, a test that runs the real pipeline, with a stub editor that records its arguments and a throwaway process as the signal target.

### 4.2 Safety

**Statement.** Whatever the named actors do between a tool's read and its write, none of the named bad outcomes happens.

**Status:** failing, checked on 0.7.0 on 1 January 2027: [report](checks/O2-safety.md), issues #95, #96, #131, #133, #134; #132 depends on a ruling (#136).

**Parameter, D4: which actors.** (a) Kernel and time: process exit and identifier reuse. (b) **Proposed:** (a) plus other programs of the same user, including dotfiles managers. (c) (b) plus hostile remote output; proposed as out of scope for now. The code already defends against (c) with a nonce on prompt marks, sanitising and a safe colour grammar, and has proofs and a test for it. Leaving it out of the objective does not retire those defences.

**Parameter, D5: which outcomes are bad.** **Proposed:** the wrong process signalled; a secret stored; a user's file changed; the terminal left unusable. Same-user *reading* of the ring is already an accepted risk (RFC-0013 §2.2).

**Failures it catches.**
- Open: `theme apply` replaces a symlinked destination by rename (`cmd_theme.rs:96-121`, `fs_atomic.rs:124-157`), while `adopt --write` refuses it (`cmd_theme.rs:225-233`) **[run]**.
- Suspected: the full-screen guard in `io/collet-tty` handles `SIGWINCH` only, so SIGTERM or SIGHUP may leave raw mode on; `reel` handles both (`bins/reel/src/guards.rs`).
- Fixed: popup rows left after Ctrl-C (`eff288e`); ghost text left on the line (#31, `baa9548`).

**Evidence today.**

| Outcome | Evidence and tier |
| :--- | :--- |
| Wrong process signalled | Proof of the decision only: `signal_deliver_iff_exact_match`, `signal_rejected_on_pid_reuse` (`lean/Collet/Proc.lean:249,240`). Example tests with scripted kernel answers (`pidfd.rs:297-375`) and mismatched start ticks (`pty_smoke.rs:430`); real pid reuse is not exercised. None for `cgroup.kill`, which goes by path with no identity check |
| Secret stored | Proof for the modelled patterns: `redact_eliminates_modeled_secrets` (`lean/Collet/Index.lean:812`). Example tests: disk audits of the store and the ring (`pty_smoke.rs:1156`, `:3804`) |
| User's file changed | Example tests of `adopt` refusing a symlinked user config (`cmd_theme.rs:521`, `pty_smoke.rs:3061`). None for `apply` |
| Terminal unusable | Example tests: mode restored on normal exit (`pty_smoke.rs:516`, `:790`). None for termination signals |

**Planned check.** A small model in which each actor may step between read and write, with a run showing the attempt reaching the guard; then each counterexample replayed on the binary.

### 4.3 Faithfulness

**Statement.** If two states of the world differ within what a tool says it shows, its output differs; and when a tool could not read its source, it says so and does not answer "nothing there".

**Parameter, D6: which difference is relevant.** (a) Any difference in the source, for example full `git diff` parity, including the untracked files and submodules `seam` omits. (b) Only differences within each tool's declared scope. (c) **Proposed:** (b), and "could not read" must differ from "nothing there". Each tool's scope then has to be written down; today it is spread over the RFCs.

**Failures it catches.**
- Open: a corrupt or unreadable git index is treated as an absent one and gives an empty diff with exit 0 (`git_loader.rs:121-131,199-205`) **[run]**.
- Open: `reel status` has no degraded field (`crates/collet-reel/src/schema.rs:73-79`), so a ring that stopped recording looks healthy; unreadable statistics are shown as zeros (`ring_fs.rs:403-408`).
- Open: `doctor` counts every ring directory holding `stats.json` as active, live or stale (`cmd_doctor_reel.rs:64-84`), and checks that theme artifacts exist, not that they are current (`cmd_doctor.rs:266-309`).
- Open: an interactive `gauge` keeps the old rows, without notice, when a rescan fails (`event_loop.rs:290-292`).
- Fixed: `seam` missed edits made in the same second as the index write (`d5de2d5`).

**Evidence today.** *Example tests* that a seeded difference appears: a bound port (`pty_smoke.rs:430`), worktree, staged and range diffs (`:673`), a stale colour in `doctor` (`:3061`). For "could not read": none found.

**Planned check.** Pairs of states per observer, defined from the real output formats; then a test on the binary for each pair, including damaged and unreadable sources.

### 4.4 Idempotence and determinism

**Statement.** Running a converging verb twice leaves the world as running it once did, and a verb's output depends only on its declared inputs.

**Parameter, D7: declared inputs.** (a) Arguments and stdin. (b) **Proposed:** (a) plus files, environment and terminal size. The clock and sampling windows are outside: envelopes carry a timestamp, `gauge` samples over time and frecency decays, so tests fix or mask them. (c) (b) plus the clock and sampling window.

**Parameter, D8: which verbs converge.** Proposed:
- **Yes:** `theme apply`, keeping text outside the sentinels (RFC-0012 §4 item 1); `theme adopt --write`; redaction and sanitising; and, though no intent is stated today, `stride attach`, sourcing the init script twice and reopening the store.
- **No:** `jump add`, `record` and `hook`, which count visits and runs; signals; `reel exec`.
- **Undecided:** `import`. Today each run adds an event and a count per row (`wal.rs:231-265`).

**An observer that writes makes repeated queries differ.** `reel` queries used to shift the `-n` numbers; fixed in `339d933` (ADR-0007). A line such as `seam <(reel out -2) <(reel out -1)` is still recorded, by design and with a unit test (`own.rs:88-130`), so repeating it compares other blocks. `jump query` deletes rows as it reads. Also fixed: a race in sniffing stdin (#38).

**Evidence today.** *Proof*: `redact_idempotent` (`lean/Collet/Index.lean:794`), `sanitize_idempotent` (`lean/Collet/Term.lean:272`), segmentation independent of chunk size (`lean/Collet/Reel.lean:399`). *Example tests*: `theme apply` twice (`cmd_theme.rs:462`), `reel` queries not recorded (`pty_smoke.rs:4033`). *None*: `import`, repeated `adopt --write`, and any property test on a shipped binary.

**Planned check.** Property tests on the shipped binaries with generated files and arguments: run twice, compare the files and the output.

## 5. Objectives not chosen, and why

**Controllability** (from every refusing state, a shipped verb leads out). There is evidence for it: a degraded ring has no way out within the session (`crates/collet-reel/src/ring.rs:94-97`); a history store that cannot be opened stops recording silently (`cmd_run.rs:134-156`); and one tracked symlink modified at or after the last index write makes the whole worktree diff fail with exit 3 (`git_loader.rs:52-58,270`) **[run]**. It waits because nobody has said which refusals are permanent. Two are stated as permanent: protected cgroups and a kernel without pidfd (RFC-0002 §2.7, §1.3). **D9:** three are undecided: permission denied when signalling another user's process; a degraded ring; a block that was evicted or never recorded.

**Coverage** (every object of a stated class can be handled). The 26-task catalogue is a requirement the owner maintains, not a property of the tools. The test behind "complete" and "structurally minimal" (`tests/basis.rs:483`, `:575`) searches edges written by hand in TOML and runs no tool; it shows that the two files agree. **D10:** is coverage wanted, and of which class? Candidates: the 26 tasks as executed commands; all pairs of carriers within three steps; or one class per tool, such as "every document kind can be located, yanked and searched" or "every process the kernel lists is shown".

**Minimality** (no verb's effect is obtainable from the others). It is a question to ask when a tool or verb is added or removed, not a standing law. Overlaps to look at then: `hook` with `prompt` plus `record`; `history` with `search`; `jump query` with `list` and `interactive`; `theme apply` with `adopt --write`; `reel last` with `reel out -1`; `reel locs` with `seam --lens=loc`; `reel status` with the `doctor` check; the signal bar with `gauge signal`; `--summary --json` with `--json`; `pick` with `--locate`; Alt-C with `zi`; ghost text with `search` and `complete`.

## 6. Where prose and code disagree

Each row is a decision for the owner: change the code, or change the prose.

| # | Prose | Code |
| :--- | :--- | :--- |
| P1 | `… pick --jsonl … \| __collet_edit_loc` opens the editor (`terminal-basis.md:69`, RFC-0013 §6) | The function reads NUL fields and does nothing (`cli_init.rs:262`). The catalogue's own T11 chain goes through `seam --lens=loc` instead |
| P2 | `… \| xargs -r seam`, or `seam "$oid"`, shows the picked commit (`terminal-basis.md:63`, RFC-0010 §3.4, §7) | One id compares with the worktree; `gls` uses `oid~1..oid` (`cli_init.rs:324-340`) |
| P3 | `complete --json` emits the v1 envelope (`spec_stride.rs:159`) | A bare array (`cmd_run.rs:484-490`) |
| P4 | `adopt --write` places Slot files and Include lines in the target's directory (RFC-0012 §2.3) | Writes only Collet's own directory (`cmd_theme.rs:214-243`) |
| P5 | `doctor` checks artifact freshness, pager routing, key bridges, skipped verbs, attached stage and OSC 52 (RFC-0012 §2.4) | 12 checks; of these only the git pager is covered (`cmd_doctor.rs:78-131`) |
| P6 | `COLLET_REEL=1` opts a session in (RFC-0013 §2.1) | Only `reel exec` starts a recording (`847d79e`) |
| P7 | A nested `reel exec` fails with `EXIT_FAILURE` (RFC-0013 §2.2) | Prints a note and runs the command (`bins/reel/src/main.rs:166-172,216-222`) |
| P8 | Ring at `reel/<tty>-<ticks>/`; `cmd=` percent-encoded (RFC-0013 §2.2, §2.3) | `reel-<tty>` (`ring_fs.rs:28`); base64 (`segmenter.rs:356-401`) |
| P9 | Cancelling a `--locate` session exits 130 (RFC-0011 §2.6); `seam` and `gauge` help list 130 (`spec_seam.rs:353`, `spec_gauge.rs:454`) | `seam` exits 0 with empty output (`seam/src/main.rs:381-393`); an interactive `gauge` exits 0 (`gauge/src/main.rs:325-327`) |
| P10 | Plain `init bash` ships `__collet_edit_loc`, `seame`, Ctrl-T and Alt-C (RFC-0010 §7) | Only with `--verbs` (`cli_init.rs:234`) |
| P11 | Alt-C lists `fd -t d`; `gls` keeps cursor and query (RFC-0010 §7) | Alt-C lists visited directories; `gls` starts a new `pick` each time (`cli_init.rs:324-365`) |
| P12 | Any other editor gets `$EDITOR +line path` (RFC-0010 §6.3) | It gets only the path (`cli_init.rs:279`) |
| P13 | With `--json`, errors also reach stdout as an envelope (RFC-0011 §2.5) | Only `seam` does this (`gauge/src/main.rs:325-331`, `stride/src/main.rs:392-397`, `reel/src/queries.rs:384`) |
| P14 | 18 of 26 tasks pass at M7 (`tasks.toml:7`; test name, `basis.rs:483`) | All 26 are marked passing at M7, and the test asserts 26 |
| P15 | RFC-0007 to RFC-0014 are "Next Milestones" (`README.md:45`) | The same file's status line calls them shipped (`README.md:9`) |

## 7. Strong statements in the docs today

| Statement | Where | What backs it | Tier |
| :--- | :--- | :--- | :--- |
| "complete across all 26 catalogue tasks", "structurally minimal" | `terminal-basis.md:50` | Search over hand-written TOML edges (`tests/basis.rs`) | none about the tools |
| "file-descriptor physics fixes exactly three positions … None can see what another owns" | `terminal-basis.md:42` | An argument; nothing executable | none |
| "No machine pipeline parses prose"; "A human never re-types"; changes "only by emitting a typed effect" (C1, C2, C5) | `terminal-basis.md:13-17` | Flags on TOML edges set by hand; typed effects exist in `gauge`, but no test names C5 | none |
| Records "emitted byte-for-byte in input order" | `terminal-basis.md:36` | `selectRecords_membership`; `pty_smoke.rs:3172`. Non-UTF-8 input is converted lossily and a trailing CR removed (`pick_record.rs:37-55`) | proof of selection; false for those inputs |
| "race-free `pidfd` signaling"; a recycled PID is "never" signalled | `README.md:15`, RFC-0002 §1.1, §7.2 | §4.2 | proof of the decision; example tests |
| "crash-safe SQLite WAL" | `README.md:17` | WAL with `synchronous=NORMAL`; no crash test | none |
| "Zero terminal breakage" on a ring error; "login is never broken" | RFC-0013 §3, §2.1 | Errors swallowed, a unit test, fallback tests (`pty_smoke.rs:4217`); no real full-disk test | example tests |
| Credentials "never touch SQLite WAL pages" | RFC-0001, `:266` | §4.2; holds for the listed patterns | proof for modelled patterns; example test |
| The prompt line "provably never wraps" | RFC-0004, `:159` | `fitPrompt_width_le_budget`, with a differential test | proof |
| `seam` is "strictly read-only" | RFC-0003 §1.3 | Effect lock; no write path seen | static effect check |
| "Neither mode ever writes through a symlink" (`adopt`) | RFC-0012 §2.3 | `cmd_theme.rs:521`; says nothing of `apply` | example test |
| `seam` "never forwards input bytes" (styled text) | RFC-0010 §3.1 | `parseSafeSgr_hygiene`, with a differential test | proof |
| "deterministic, Tauten-locked machine output" for every tool | `tier-1-admission.md:32` | Locks on envelopes; `complete`, `theme check` and `theme list` are outside them | static check, in part |
| "works cleanly across standard terminals" | `tier-1-admission.md:31` | One PTY harness | none per terminal |
| "complete, non-redundant workstation"; "Formally Verified Core" | project site | The TOML search; theorems about pure functions | none; proof for those functions |

A strong statement is allowed with three things attached: the parameter it is relative to, the bound examined, and the tier. **D11:** for each row marked "none", add evidence or weaken the wording?

## 8. Concerns outside the menu

- **Interruption halfway.** `theme apply` writes files one at a time and stops at the first error; a ring write is several steps.
- **Lost updates.** The relay and the queries both read, change and replace `stats.json` without a lock.
- **Silent caps and silent success.** `pick` cuts input at 32 MiB or 200,000 records; `hook` and ring errors are swallowed so that the shell is never disturbed.
- **Version skew.** A running relay or a sourced init script outlives an upgrade.
- **Time and size.** Sniffing at 100 and 180 ms, the 50 ms store wait, "sub-2 ms", "<10 ms", "<50 µs" and 512 KiB are claims about numbers. They belong to benchmarks and size checks, not to these objectives.
