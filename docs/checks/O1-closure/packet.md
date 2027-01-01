# Packet: O1 Closure

Prepared by: coordinator, 2027-01-01. Charter accepted 2027-01-01, at collet commit `6ecc7a6bc04f950191440a5580834de9c35d9bf4`.

## The task

Try to break the objective below. Deliver counterexamples, or say that none was found and to what bound. Write one check, and its report from check-report-template.md.

## The world

From the charter's header: accepted by the owner on 1 January 2027, as proposed. The charter states what exists in Collet's world, who changes it, what the shipped tools do to it, and which properties those tools should have. Verbs and behaviour were taken by reading the code at `e7ad58b` (just after `v0.7.0`); `file:line` citations refer to that commit. *Changes* and *observes* say what a verb does to the world; stdout and the clipboard are not counted as changes.

### Charter section 1. Entities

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

### Charter section 2. Outside actors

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

### Charter section 3. Tools and verbs as shipped

**†** marks a verb presented as an observer that also writes. Shared exit codes: 0 ok, 1 negative, 2 usage, 3 failure, 130 cancelled.

#### gauge

| Verb | Effect | Emits |
| :--- | :--- | :--- |
| interactive views | observes | alt-screen |
| signal bar (`x`/`F9`, Enter) | changes: signals, or `cgroup.kill` | on-screen banner |
| `--summary`, `--json`, `--jsonl` | observes | text; envelopes `gauge.summary.v1`, `gauge.snapshot.v1` |
| `--ports`, `--procs --jsonl` | observes | text; `gauge.ports.v1`; lines `gauge.port.v1` (owner nullable), `gauge.proc.v1` |
| `gauge signal` (one target, or `--stdin-jsonl`) | changes: signals | a line per target, or `gauge.signal.v1` |

#### seam

| Verb | Effect | Emits |
| :--- | :--- | :--- |
| view a git diff, file pair, file or stdin | observes | alt-screen; text with `-F` or `--inline` |
| `--pick-hunk` | observes | one unified patch |
| `--locate[=nul]` | observes | `path:line:col`, or the three fields each ended by NUL; nothing on cancel, exit 0 |
| `--json`, `--jsonl` | observes | `seam.diff.v1`; lines `seam.file_diff.v1`, `seam.totals.v1`; an error envelope on failure |

#### stride

| Verb | Effect | Emits |
| :--- | :--- | :--- |
| `prompt` | observes | prompt text or `stride.prompt.v1` |
| `hook` | both: history, frecency, index snapshot | prompt text |
| `record`, `jump add` | changes: history and frecency; frecency | nothing |
| `history`, `search` **†** | observes; opening the store creates it, or migrates an older schema (`wal.rs:172-204`) | text or `stride.history.v1`; the chosen command |
| `jump query` **†** | both: deletes rows of missing directories (`wal_query.rs:261-270`) | best path, or `stride.jump.v1` |
| `jump list`, `jump interactive` **†** | observe; no pruning, but open the store as above | text or envelope; the chosen path |
| `pick` | observes | chosen records, or projected columns |
| `complete` | observes | text, or JSON with `--json` |
| `theme env`, `theme check`, `theme list` | observe | `export` lines; text or JSON |
| `theme apply` | changes: files in Collet's theme directory | `wrote PATH` lines |
| `theme adopt [--write]` | observes; with `--write`, same files as `apply`, never the user's configs | a plan per target |
| `theme osc` | changes: the terminal's live palette | OSC 4/10/11/12 |
| `doctor` | observes | table or `stride.doctor.v1` |
| `import --bash`, `--atuin` | changes: history, snapshot | a count |
| `init bash` | observes | a Bash script, which changes the shell when sourced |
| builtin `stride attach`, `detach`, `status` | change, change, observes: Readline hooks | `status` prints text |

#### Shell functions generated by `stride init bash`

| Function | Emitted by | Effect |
| :--- | :--- | :--- |
| `z`, `zi` | `--with-z` | `cd`, through `jump query` and `jump interactive` |
| Ctrl-R | always | fills the line from `search` |
| `__collet_edit_loc` | `--verbs` | opens the editor from arguments, or from three NUL-ended fields on stdin |
| `seame`, `rgs`, `cks` | `--verbs`, if the name is free | `seam --locate=nul` into `__collet_edit_loc` |
| `gls` | `--verbs`, if the name is free | loop: `git log`, `pick`, `seam oid~1..oid` |
| Ctrl-T, Alt-C | `--verbs` | insert picked paths; `cd` to a picked directory |

#### reel

| Verb | Effect | Emits |
| :--- | :--- | :--- |
| `exec` | changes: ring, child shell, terminal mode | the child's bytes and exit status |
| `last`, `out`, `list`, `locs` **†** | observe a block or the index; each increments `queries_served` in `stats.json` (`ring_fs.rs:411`) | output bytes; `reel.block.v1`, `collet.loc.v1` lines; envelopes |
| `status` | observes | text or `reel.status.v1` |

## The objective

(Charter section 4.1.)

**Statement:** For each pipeline the docs present, whatever the left command emits, the right command accepts, and the pipeline does what the text beside it says.

**Parameter:**

- **D2, which compositions are intended?** The chains in terminal-basis §3, RFC-0010 §7 and RFC-0013 §6.
- **D3, are git, rg, cargo and editors inside?** Yes, because those chains name them.
- Owner's words: accepted "as proposed" (1 January 2027).

### The chains the parameter names

Quoted from the documents, with the text beside them.

`docs/terminal-basis.md`, section 3:

```sh
# Port -> pick -> verified pidfd signal (k = 3, zero jq, M8)
gauge --ports --jsonl | stride pick --jsonl --show command,local_port | gauge signal --stdin-jsonl

# Commit history -> pick -> diff viewer (k = 3, no seam log, M8; direct known commit is `git show HEAD~1 | seam` or `seam HEAD~2..HEAD~1`)
git log --format=$'%h\t%cr\t%an\t%s' | stride pick --delimiter=$'\t' --show 1,2,3,4 --emit 1 | xargs -r seam

# Diff last two command outputs without re-running (k = 3, multiplexer-agnostic, M9)
seam <(reel out -2) <(reel out -1)

# Jump straight to a failing location from the previous command (k = 3, M9)
reel locs --jsonl | stride pick --jsonl --show path,line,text | __collet_edit_loc
```

RFC-0010, section 7:

| Verb / Widget | Expansion | Closes |
| :--- | :--- | :--- |
| `seame [args…]` | `seam --locate=nul "$@"` → `__collet_edit_loc` (treats exit `130` as clean cancel) | interactive edit handoff |
| `rgs PATTERN [rg args…]` *(opt-in `--verbs`)* | `rg --json … \| seam --locate=nul` → `__collet_edit_loc` | task 5 |
| `cks [cargo args…]` *(opt-in `--verbs`)* | `cargo check --message-format=json … \| seam --locate=nul` → `__collet_edit_loc` | task 9 |
| `gls [REVSPEC]` *(opt-in `--verbs`)* | looping `git log --format=$'%h\t%cr\t%an\t%s' … \| stride pick --delimiter=$'\t' --show 1,2,3,4 --emit 1` → `seam "$oid"`, preserving cursor & query across picks until `Esc`/`Ctrl-C` (`130`) | task 14 |
| `Ctrl-T` widget | `fd -0 \| stride pick --read0 --print0 --multi` → insert quoted paths at Readline cursor | task 6 |
| `Alt-C` widget | `fd -t d -0 \| stride pick --read0 --print0` → `cd` | directory choice |
| `z`, `zi`, `pick` | as today (treating exit `130` as clean cancel) | task 7 |

RFC-0013, section 6:

```sh
# 1. Diff the outputs of the last two commands (k = 3, zero re-runs)
seam <(reel out -2) <(reel out -1)

# 2. Pick a file:line from the last failed build/test output and jump into $EDITOR (Task 11, k = 3)
reel locs --jsonl | stride pick --jsonl --show path,line,text | __collet_edit_loc

# 3. Inspect last command output with explicit Locations lens (e.g. Lean `lake build`, k = 2)
reel last | seam --lens=loc --locate=nul

# 4. Browse session transcript history, pick a block, and inspect it in seam (Task 12, k = 3)
reel list --jsonl | stride pick --jsonl --show seq,exit,cmd | reel out --stdin-jsonl --raw | seam
```

## Facts

From an inventory of the code at `e7ad58b`, made by reading. Paths are relative to the repository. `TB` is `docs/terminal-basis.md`; `RFC-n` and `ADR-n` are `docs/rfcs/000n-*` and `docs/decisions/000n-*`. G, S, T, L, F and R numbers name the verbs of section C. Some remarks were left out (see the last section).

### A. Entities

| # | Entity | Definition | Prose | Code type | Where |
|---|---|---|---|---|---|
| N1 | Process | A Linux process identified by (pid, start_ticks), not pid alone | RFC-0002 §2.1 | `ProcessRef`, `ProcessRecord` `crates/collet-proc/src/types.rs:151,474` | both |
| N2 | Process set | Marked processes, or the members of a process group | RFC-0002 §2.7 | `SignalScope` `crates/collet-proc/src/signal.rs:117` | both |
| N3 | Cgroup / grove | A cgroup v2 path; a grove or container is one recognised by prefix | RFC-0002 §2.5 | `CgroupPath` `types.rs:211`, `GroupKey` `attribute.rs:30` | both |
| N4 | Bound port | A listening socket joined to its owning process when known | RFC-0002 §2.8 | `BoundPortRow` `crates/collet-proc/src/net.rs:68` | both |
| N5 | System snapshot | One sample of `/proc` and cgroup state | RFC-0002 §4 | `SystemSnapshot` `crates/collet-proc/src/schema.rs:59` | both |
| N6 | Signal and outcome | A signal kind plus a per-target outcome | RFC-0002 §2.7 | `SignalKind`, `SignalOutcome` `signal.rs`, `bins/gauge/src/pidfd.rs:196` | both |
| N7 | Git state | HEAD, refs, object store, index, worktree | RFC-0003 §2.6 | `OpenedRepo` `bins/seam/src/git_loader.rs:100-119` | both |
| N8 | File diff / hunk / patch | The difference of two byte sequences; a patch is its unified text | RFC-0003 §2, §3; `Patch` in TB §1 | `Hunk`, `FileDiff` `crates/collet-diff/src/model.rs:209,278` | both |
| N9 | Document and lens | What `seam` shows, and the parser chosen for the input | RFC-0010 §2 | `DocumentKind` `crates/collet-diff/src/virtual_index.rs:251` | both |
| N10 | Location | (path, line, col), 1-based | RFC-0010 §6.1; `Loc` in TB §1 | `ColletLocV1` `crates/collet-schema/src/loc.rs:32`; `LocationDoc` `crates/collet-diff/src/locations.rs:19` | both |
| N11 | Recording session | A live relay owning one PTY, keyed by tty number and start_ticks | RFC-0013 §2.2 | `ReelSessionV1` `crates/collet-reel/src/schema.rs:98` | both |
| N12 | Ring | The session's bounded store of blocks on tmpfs, healthy or degraded | RFC-0013 §2.2, §3 | `ReelRing` `crates/collet-reel/src/ring.rs:57` | both |
| N13 | Block | One command line, its output bytes and exit status | RFC-0013 §2.3; `Block` in TB §1 | `SealedSpan` `segmenter.rs:122`; `ReelBlockV1` `schema.rs:56` | both |
| N14 | Terminal | The tty and its mode: raw/cooked, alt-screen, size | RFC-0001 §3; TB §1 plane H | `TtyGuard` `io/collet-tty/src/lib.rs:101` | both |
| N15 | Shell session | A Bash process with prompt, marks, nonce, and Stage A or B | RFC-0004 §2.5.1; RFC-0009 §7.2 | `StrideSession` `bins/libstride/src/session.rs:126`; script in `bins/stride/src/cli_init.rs` | both |
| N16 | Command history | Commands run, with exit, duration, cwd, repo, session | RFC-0004 §2.2.1 | `StrideStore`, `RecordInput` `bins/stride/src/wal.rs:166,129` | both |
| N17 | Directory frecency | Visited directories with a decaying score | RFC-0004 §2.2.4, §2.2.6 | `JumpItemWire` `crates/collet-index/src/schema.rs:184`; table `directory_frecency` `wal.rs:442` | both |
| N18 | Index snapshot | `stride-index.bin`, the published read-only view behind ghost text | RFC-0004 §2.3.1 | `IndexSnapshotView` `crates/collet-index/src/prefix.rs:121` | both |
| N19 | Known commands | PATH executables, builtins, aliases, functions | ADR-0004, 0008, 0011 | `PathCache` `bins/libstride/src/path_cache.rs` | both |
| N20 | Edit buffer | The 2D command line with modes and undo | RFC-0004 §2.4 | `LineEditor` `crates/collet-index/src/editor.rs:112` | both |
| N21 | Candidate record | One input record offered for choice, kept unchanged | RFC-0010 §5 | `PickRecord` `crates/collet-index/src/pick_record.rs:28` | both |
| N22 | Secret | Text matching a credential pattern | RFC-0004 §2.2.2 | `redact_command`, `decide_persist` `crates/collet-term/src/redact.rs:48,72` | both |
| N23 | Palette | The one source of colours | RFC-0005, RFC-0008 E1 | `PaletteId`, `SemanticTokens` `crates/collet-term/src/tokens.rs:79,224` | both |
| N24 | Bridge artifact | A generated theme file or variable for another tool | RFC-0005; RFC-0012 §2.2 | `build_all_bridge_files` used at `bins/stride/src/cmd_theme.rs:104` | both |
| N25 | Adoption | The line in another tool's config that loads an artifact; classes Env, Slot, Include, Block, Manual | RFC-0012 §2.1 | `AdoptionClass`, `AdoptTarget` `cmd_theme.rs:246`, `crates/collet-index/src/doctor.rs` | both |
| N26 | Doctor check | One workstation fact: ok, warn, fail or skip | RFC-0012 §2.4 | `DoctorCheckV1` `crates/collet-index/src/doctor.rs:78` | both |
| N27 | Wire envelope | Versioned JSON with tool, kind, time, data | RFC-0001 §3.2 | `JsonEnvelope` `crates/collet-schema/src/envelope.rs:36` | both |
| N28 | Key binding | A chord, its intent and its visible hint | RFC-0009; RFC-0008 E2, E8 | `crates/collet-tui` `canon` | both |
| N29 | Editor | The program that receives a location | RFC-0010 §6.3; TB bridge μ | only the `case` in `cli_init.rs:272-280` | both |
| N30 | Carrier τ | Bytes, Lines, Rec, Patch, Loc, Ref, Styled, Block | TB §1 | no Rust type; strings in `docs/basis/*.toml` | prose only |
| N31 | Catalogue task | A named start carrier, goal carrier and chain, k ≤ 3 | TB §1; RFC-0007 §4 | parsed by `tests/basis.rs:230`, not by any tool | prose only |
| N32 | Surface | Any place a human reads or acts; eight classes | RFC-0008 §3 | none | prose only |

No code-only entity of substance was found. Minor: the error envelope (`envelope.rs:85`) and the PTY child trampoline (`bins/reel/src/pty_spawn.rs:24`).

### B. Outside actors

| Entity | Who changes it without the tools (prose) | What code defends against |
|---|---|---|
| Process | It exits and the kernel reuses its pid (RFC-0002 §2.1, §2.7); hostile `comm` names (§2.2) | pidfd plus start_ticks plus fdinfo check `bins/gauge/src/pidfd.rs:144-161`; total parsers; `sanitize` |
| Process set | Members fork or exit during fan-out (RFC-0002 §2.7) | Each member verified, gone ones counted `pidfd.rs:163-192` |
| Cgroup | Podman/systemd create and remove it; protected slices (RFC-0002 §2.7) | `validate_cgroup_kill` `signal.rs:177-189` |
| Port | Any process binds or closes | Owner join bracketed by start_ticks (RFC-0002 §2.8); null owner allowed `schema_ports.rs:85-98` |
| Git state | git, editors and other writers, concurrently | Racy-git rule `git_loader.rs:262-268`; `O_NOFOLLOW` reads `:52-58` |
| Piped input | Upstream closes, stalls, or sends hostile escapes (RFC-0003 §2; RFC-0010 §3.1) | Caps and a truncation flag `bins/seam/src/stdin_stream.rs:20,128-138`; SGR grammar; EPIPE-safe writes |
| Ring | tmpfs fills or denies writes (RFC-0013 §3); same-uid readers accepted (§2.2); relay killed | Degraded flag `bins/reel/src/ring_fs.rs:230-234`; stale purge `:172-183`; live check `:358` |
| Block boundaries | A remote `ssh` shell forges OSC 133 marks (RFC-0013 §2.2) | Nonce match `segmenter.rs:397-402` |
| Terminal | User resizes; a program leaves alt-screen or raw mode on; the terminal closes | `SIGWINCH` `io/collet-tty/src/lib.rs:128`; SIGTERM/SIGHUP `bins/reel/src/guards.rs:57-104` |
| Shell session | User's rc files, other prompt tools, Bash version, name collisions (RFC-0010 §7) | `type -t` guards `cli_init.rs:288-324`; Stage A fallback `:47-70`; `PS1='\$ '` `:158` |
| History store | Concurrent shells and groves share it (RFC-0001 §5); user edits or deletes it | WAL, 50 ms busy timeout `wal.rs:182-187`; symlink and non-regular refusal `fs_atomic.rs:70-81` |
| Directory | Deleted or renamed by anyone | Missing ones skipped and removed on query `bins/stride/src/wal_query.rs:244-270` |
| Known commands | Package installs, PATH edits, slow Windows mounts (ADR-0004, 0008) | Per-directory refresh; DrvFS name filter |
| Secret | The user types one; a program prints one (RFC-0004 §2.2.2; RFC-0013 §2.3) | Redaction before persistence `redact.rs:48`, `ring.rs:148-153` |
| Theme artifact, adoption | User; the gripsack store, whose targets are read-only symlinks (RFC-0012 §1.1) | Symlink refusal in `adopt` `cmd_theme.rs:225,266`; sentinel blocks |
| Editor | The user sets `$VISUAL`/`$EDITOR` | Basename `case`, default branch `cli_init.rs:269-280` |
| Clipboard | The terminal may ignore OSC 52 | – |

### C. Verbs as shipped

Exit codes, shared (`envelope.rs:10-20`): 0 ok, 1 negative, 2 usage, 3 failure, 130 cancelled. "W/O": changes the world (W), observes (O), both (B). "env" means a `JsonEnvelope` with the named kind. Every command also has `--help`; those are not counted.

#### gauge (8)
| # | Verb | Reads | Writes | Emits | Refuses when | W/O |
|---|---|---|---|---|---|---|
| G1 | `gauge` (interactive views: procs, tree, groves, ports, inspector) | /proc, cgroups, PSI | clipboard by OSC 52 (`y`/`Y`) | alt-screen; exits 0 (`main.rs:325-327`) | /proc or tty cannot open → 3 | O |
| G2 | signal bar (`x`/`F9`, then Enter) | selected or marked processes, pgid, cgroup | sends a signal, or writes `cgroup.kill` | on-screen banner `state.rs:429-431` | gone, permission denied, protected cgroup, pidfd unsupported `pidfd.rs:196-237` | W |
| G3 | `--summary` [`--json`] | as G1, 25 ms window | – | human text, or env `gauge.summary.v1` | `--jsonl` combined → 2 `cli.rs:112-118` | O |
| G4 | `--json`; also any non-TTY stdout | as G1 | – | env `gauge.snapshot.v1` `cli.rs:154-156` | as G1 | O |
| G5 | `--jsonl` [-i, -n] | as G1, repeatedly | – | one envelope per line | EPIPE ends it | O |
| G6 | `--ports` [`--json`, `--jsonl`] | /proc/net, fd links | – | text; env `gauge.ports.v1`; flat lines `gauge.port.v1` (owner fields nullable) | mode conflict → 2 | O |
| G7 | `--procs --jsonl` [`--grove`] | as G1 | – | flat lines `gauge.proc.v1`; without `--jsonl` falls to G4 | – | O |
| G8 | `gauge signal` (pid + start-ticks, or `--stdin-jsonl`) [`--json`] | flat or `{data:…}` lines `cmd_signal.rs:80-107` | sends signals | text line per target, or env `gauge.signal.v1`; 3 if any not delivered `:149,171` | unknown signal → 3 | W |

#### seam (7)
| # | Verb | Reads | Writes | Emits | Refuses when | W/O |
|---|---|---|---|---|---|---|
| S1 | git diff: worktree, `--staged`, `A`, `A..B`, `A...B` | .git objects, index, worktree | clipboard by OSC 52 | alt-screen, or text with `-F`/`--inline` | not a repo; bare repo; bad revision → 3 `git_loader.rs:100-106,194-197` | O |
| S2 | file pair (also `<(…)`) | two files | as S1 | as S1 | unreadable file | O |
| S3 | view a file or stdin; lenses auto, diff, styled, man, hex, json, loc, rg-json, cargo-json, plain | file or pipe | as S1 | as S1. A failed explicit JSON lens falls back to plain text `stdin_init.rs:232-258` | no /dev/tty → 3 | O |
| S4 | `--inline` / `--paging=never` | as S1–S3 | – | text on stdout | as above | O |
| S5 | `--pick-hunk` | diff | – | one unified patch on stdout, after terminal restore `loop_tty.rs:123-127` | cursor on no hunk: toast, no exit | O |
| S6 | `--locate` [`=nul`] | any document | – | `path:line:col`, or `path NUL line NUL col NUL`. Cancel gives empty output, exit 0 `main.rs:381-393` | – | O |
| S7 | `--json[=compact\|full]`, `--jsonl` | diff; stdin always parsed as a patch `main.rs:163-172` | – | env `seam.diff.v1`; lines `seam.file_diff.v1` then `seam.totals.v1`; error envelope on failure `:396-407` | – | O |

`--exit-code` gives 1 when differences exist, never for interactive or inline stdin (`main.rs:154,190`).

#### stride (20)
| # | Verb | Reads | Writes | Emits | Refuses when | W/O |
|---|---|---|---|---|---|---|
| T1 | `prompt` | cwd, .git, env | – | PS1 text, or env `stride.prompt.v1` | – | O |
| T2 | `hook` | as T1 plus the command | history, frecency, index snapshot | PS1 text | – | B |
| T3 | `record` | command | as T2 | nothing | as T2 | W |
| T4 | `history` | store | – | text, env or lines `stride.history.v1` | store cannot open → 3 | O |
| T5 | `search` [`--inline`] | store | – | chosen command; cancel 130 | as T4 | O |
| T6 | `jump add DIR` | – | frecency | nothing | as T4 | W |
| T7 | `jump query` | frecency, filesystem | deletes rows of missing directories `wal_query.rs:261-270` | best path; no match 1; with `--json` env `stride.jump.v1`, exit 0 even when empty `cmd_run.rs:246-260` | as T4 | B |
| T8 | `jump list` | frecency | none; does not prune `cmd_run.rs:263` | text or env | as T4 | O |
| T9 | `jump interactive` | frecency | none; does not prune `tty_drawer.rs:198` | path; cancel 130 | as T4 | O |
| T10 | `pick` (lines, `--jsonl`, `--delimiter`/`--emit`, `--read0`/`--print0`, `--multi`, `--filter`) | stdin | – | chosen records unchanged, or projected columns; empty or none 1; cancel 130; `--json` envelope with `cancelled` | reads at most 32 MiB or 200 000 records `cmd_run.rs:326-327,394-402` | O |
| T11 | `complete` | specs, PATH, git refs | – | text, or JSON with `--json` `cmd_run.rs:462-496` | – | O |
| T12 | `theme env` | palette | – | `export` lines | – | O |
| T13 | `theme apply` [`--dry-run`] | palette, existing files | artifacts under `~/.config/collet/theme` | `wrote PATH` lines | stops at the first write error `cmd_theme.rs:106-119` | W |
| T14 | `theme adopt` [`--write`] | user configs | with `--write`, same artifacts as T13; never user configs | per-target plan or snippet; exit 0 | symlinked destination `:225-233` | B |
| T15 | `theme osc` | palette | the terminal's live palette | OSC 4/10/11/12 | – | W |
| T16 | `theme check` | palette | – | text or JSON `:329-390`; 1 if contrast fails | – | O |
| T17 | `theme list` | palettes | – | text or JSON | – | O |
| T18 | `doctor` | env, config files, ring directories | – | table or env `stride.doctor.v1`; 1 if any check fails | – | O |
| T19 | `import --bash` / `--atuin` | foreign history | history, snapshot | `imported N commands` | unreadable source → 3 `wal_import.rs:19,46` | W |
| T20 | `init bash` [`--with-z --verbs --cmd`] | – | – (the sourced script changes the shell) | Bash script | – | O |

#### libstride builtin (3) and shell functions from `init bash` (10)
| # | Verb | Effect and emission | Refuses / special | W/O |
|---|---|---|---|---|
| L1 | `stride attach` | replaces three Readline hooks `bins/libstride/src/ffi.rs:93-117` | unresolved symbols → failure, then Stage A | W |
| L2 | `stride detach` | restores the saved hooks `:119-131` | – | W |
| L3 | `stride status` | text: attached or detached `:133` | – | O |
| F1 | `z` (`--with-z`) | `cd`, through T7 | passes T7's status through `cli_init.rs:210` | W |
| F2 | `zi` | `cd`, through T9 | 130 becomes 0 `:220` | W |
| F3 | `__collet_edit_loc` (`--verbs` only) | opens the editor. Reads arguments or NUL-separated path, line, col `:255-286` | – | W |
| F4 | `seame` | S6 into F3 | defined only if the name is free; maps 130 and 1 to 0 `:288-298` | W |
| F5 | `rgs` | `rg --json` into S6 into F3 | as F4 | W |
| F6 | `cks` | `cargo check` JSON into S6 into F3 | as F4 | W |
| F7 | `gls` | loop: `git log`, T10, then `seam oid~1..oid` `:324-340` | – | O |
| F8 | Ctrl-T | `fd`, T10 multi, inserts quoted paths `:342-353` | interactive shells only | W |
| F9 | Alt-C | T9, then `cd` `:355-365` | 130 and 1 become 0 | W |
| F10 | Ctrl-R | T5, fills the line `:191` | as above | W |

#### reel (6)
| # | Verb | Reads | Writes | Emits | Refuses when | W/O |
|---|---|---|---|---|---|---|
| R1 | `exec` (also bare `reel`) | the PTY | ring; child shell; terminal mode | child's bytes unchanged; child's exit or 128+signal | never refuses to start the shell: disabled, non-TTY, nested or failed set-up all run the plain command with a note `main.rs:205-222`. Raw-mode failure → 3 `:224-237` | W |
| R2 | `last` [-n] | newest block | `queries_served` | output bytes, raw on TTY, stripped when piped `queries.rs:84-94` | no session 3; no block 1 | B |
| R3 | `out` (-K, SEQ, `--stdin-jsonl`) | a block | as R2 | as R2; bad or evicted input lines skipped `crates/collet-reel/src/query.rs:68-82` | as R2 | B |
| R4 | `list` | index | as R2 | table, lines `reel.block.v1`, env `reel.list.v1` | as R2 | B |
| R5 | `locs` [-n] | a block | as R2 | text, lines `collet.loc.v1`, env `reel.locs.v1` | none found → 1 `:268-270` | B |
| R6 | `status` | session, stats | none | text or env `reel.status.v1` `:318-346` | no session → 3 | O |

Total: **54 shipped verbs** (8 + 7 + 20 + 3 + 10 + 6).

### D. Composition

| Producer → consumer | Format | Documented |
|---|---|---|
| G6 → T10 → G8 | `gauge.port.v1` lines | documented (TB §3, task 2) |
| G7 → T10 → G8 | `gauge.proc.v1` lines | documented (RFC-0010 §5) |
| S5 → `git apply --cached` | unified patch | documented (RFC-0003 §2.4, task 4) |
| `rg --json` → S6 | rg events | documented |
| `cargo --message-format=json` → S3/S6 | cargo events | documented |
| `lake build` text → `seam --lens=loc` | text | documented |
| S6 `=nul` → F3 | NUL triple | documented (RFC-0010 §6) |
| R5 `--jsonl` → T10 → F3 | `collet.loc.v1` line | documented (TB §3; RFC-0013 §6) |
| R5 → `seam --lens=loc` | `collet.loc.v1` | documented (task 11) |
| R2 → `seam --lens=loc --locate=nul` | stripped text | documented (RFC-0013 §6) |
| R4 `--jsonl` → T10 → R3 `--stdin-jsonl` → S3 | `reel.block.v1` | documented (RFC-0013 §6) |
| `seam <(R3) <(R3)` | text via FIFO | documented |
| `git log` → T10 → `xargs seam` | tab columns, commit id | documented (TB §3) |
| `git diff`/`git show` → S3 | patch, ANSI allowed | documented |
| G5 → S3, hyperfine JSON → S4 | JSON | documented |
| `man` → S3, xh, duckdb → S3 | overstrike; JSON | documented |
| `fd -0` → T10 | NUL records | documented |
| R1 ring → T18 | `stats.json` | documented |
| T20 marks → R1 | OSC 133 with nonce | documented |
| T13 files → other tools | config files | documented |
| T4, T8, T18 lines → T10 or S3 | envelope lines | merely possible |
| T10 `--json` → any Collet reader | envelope | merely possible |

**Special cases**
- Empty stdin → G8: no results, exit 0. Empty stdin → T10: exit 1.
- Alt-screen output is not recorded; the block carries a flag (`segmenter.rs`).
- `seam` never sniffs text for locations; `--lens=loc` must be asked for (TB C1).

### E. Refusing states

| # | State | What puts the world there | Shipped way out |
|---|---|---|---|
| X1 | Target process gone or pid reused | exit, reap, reuse | re-list (G6/G7 or the next frame) and signal again |
| X2 | Permission denied on a signal | another user's process | none in the tool |
| X3 | Protected cgroup | the chosen path | none; designed to be permanent (RFC-0002 §2.7) |
| X4 | Kernel without pidfd | old kernel | none; fails closed by design (RFC-0002 §1.3 item 5) |
| X5 | Batch with a line that is not a target record | a malformed record | correct the record upstream |
| X6 | Not a repository, bare, or unknown revision | cwd or argument | change cwd or argument |
| X8 | No controlling tty | cron, CI, closed terminal | `--inline`, `--json` |
| X9 | No hunk or location under the cursor | cursor position | move; quit |
| X10 | No live recording session | not started; relay exited; stale ring; key mismatch (`ring_fs.rs:330-371`) | `reel exec` (the error says so); a stale ring is purged by the next start on that tty |
| X11 | Ring already owned by a live relay, or nested | second relay | runs the plain shell |
| X12 | Ring degraded | any ring write error | a new session starts clean |
| X13 | Block evicted or absent | FIFO limits, ignorespace, query skipping | none; exit 1 |
| X14 | History store cannot open | symlink, non-regular file, lock beyond 50 ms, damage | none shipped |
| X16 | Theme destination is a symlink | gripsack or dotfiles manager | T14 refuses and prints the line to add at the source |
| X17 | Builtin cannot load | Bash < 5.1, musl, missing file | automatic Stage A |
| X18 | `doctor` failure | unset init variable, no artifacts, old hex colour | each check prints a hint; the user acts |
| X19 | Verb name already taken | user's alias or binary | none; verb not defined |
| X20 | Contrast audit fails | palette | another palette |

### F. Converging verbs

| Verb | Intent stated |
|---|---|
| T13 `theme apply` twice = once; text outside the sentinels kept | RFC-0012 §4 item 1; RFC-0005 Law 6 |
| T14 `adopt --write` | RFC-0012 §2.3 |
| Redaction: redact(redact x) = redact x | RFC-0004 §5.1 Law II |
| Sanitising text | RFC-0001 §4 |
| L1 `attach` | none found in prose |
| T20 sourced twice | none found |
| R2–R5 queries do not shift `-n` | ADR-0007 |
| Store schema migration | RFC-0004 §2.2.1 (schema) |
| Viewport clamp | RFC-0001 §4 |

T6 adds a visit by design.

## Real formats

`formats/` in a staging directory, [`docs/checks/formats/`](../formats/README.md) in the repository: `--help` of every binary and subcommand, and one sample of each machine output with its command. All from binaries that print version `0.7.0`, built at `6ecc7a6bc04f950191440a5580834de9c35d9bf4`.

## Method

Read at tauten commit `2ec24acbe42ba780efdb41f5d896220bc205da60`. In a staging directory, copies are under `method/`.

- Sections 3, 4, 7 and 8 of [objectives.md](https://github.com/tauten-dev/tauten/blob/2ec24acbe42ba780efdb41f5d896220bc205da60/skills/project-flow/references/objectives.md).
- The report form: [check-report-template.md](https://github.com/tauten-dev/tauten/blob/2ec24acbe42ba780efdb41f5d896220bc205da60/skills/objective-check/references/check-report-template.md). Its rows are examples, not about this project.

## Held back from you

Something was left out on purpose: why this objective is here, the failures it is expected to catch, today's evidence and the planned check (the rest of charter section 4), charter sections 5 to 8, remarks in the facts that state a failure, known failures, strong statements and earlier verdicts, the issue tracker for this objective, and earlier models of this project. Do not look for them. If you come across one, say so in the report.
