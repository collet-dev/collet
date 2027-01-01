# Formal Terminal Completeness Basis ($\mathcal{B}_2$)

Plain `/bin/bash` is already Turing-complete—and operationally miserable when engineers or agents must regex-scrape `ps aux`, `ss -tulpn`, `git diff`, or re-run slow commands just to recover a printed path. This document records the revised, **multiplexer-agnostic** operational spanning basis **$\mathcal{B}_2$** ([RFC-0007](rfcs/0007-basis-revision-and-tier1-audit.md), [RFC-0013](rfcs/0013-reel-transcript-relay.md)) for a Linux x86\_64 & WSL2 developer terminal.

Full mathematical exposition & 26-task catalogue: <https://github.com/collet-dev/collet/wiki/Terminal-Completeness-Basis>

---

## 1. Typed Carriers, Coupled Planes & Five Bridge Morphisms

Fix an explicit catalogue $T$ of engineering tasks (`docs/basis/tasks.toml`, verified by real typed-morphism BFS reachability and Tier 1 irredundancy checks in `tests/basis.rs`). A basis $\mathcal{B}_2$ is **operationally complete for $T$ at bound $k \le 3$** iff every task in $T$ has a type-checked witness chain of at most $k$ tool invocations (counting each domain process invocation; 0-fork shell glue does not add a stage, whereas reshaping pipes like `jq`/`cut` do) satisfying five closures:

- **C1 (Zero-Scraping):** No machine pipeline parses prose intended for a human, with one explicit audited opt-in carve-out for the shared `Loc` extractor (`reel locs` / explicit `seam --lens=loc`, never auto-sniffed on arbitrary pipes).
- **C2 (Zero-Retyping):** A human never re-types or re-locates a datum (`path:line:col`, PID, commit OID) that a tool in the chain already held in structured form.
- **C3 (Latency):** $< 2\text{ ms}$ median per keystroke and prompt process, $< 16\text{ ms}$ per TUI frame, $< 50\text{ }\mu\text{s}$ per PTY relay chunk.
- **C4 (Coherence):** Every $\mathcal{H}$ surface conforms to the Unified Experience Charter ([RFC-0008](rfcs/0008-unified-experience-charter.md)).
- **C5 (Reified Effects):** An $\mathcal{H}$ surface mutates workstation state only by emitting a typed effect applied by an $\mathcal{M}$ morphism.

### Carriers ($\tau$)

$$\tau ::= \text{Bytes} \mid \text{Lines} \mid \text{Rec}\langle s\rangle \mid \text{Patch} \mid \text{Loc} \mid \text{Ref}\langle d\rangle \mid \text{Styled} \mid \text{Block}$$

- **Machine / Pipe Plane ($\mathcal{M}$):** $f : \text{Stream}\langle\tau_1\rangle \to \text{Stream}\langle\tau_2\rangle$.
- **Interactive TTY Plane ($\mathcal{H}$):** pure Mealy state reducers $V : S_d \times \text{Event}_{\text{TTY}} \to S_d' \times \text{Effect}$ bound explicitly to `/dev/tty` (separated cleanly from `stdin`/`stdout` data pipes).

### Five Bridges ($\mathcal{H} \leftrightarrows \mathcal{M}$)

| Bridge | Signature | Realised by |
| :--- | :--- | :--- |
| **Reify ($\eta$)** | $\mathcal{H} \to \text{Rec}\langle s\rangle$ | `gauge --json`/`--jsonl`, `gauge --ports/--procs --jsonl`, `seam --json`, `stride history/doctor --json` |
| **View-Select ($\sigma$)** | $\text{Stream}\langle\tau\rangle \xrightarrow{\pi,\ /dev/tty} \text{List}\langle\text{Sub}(\tau)\rangle$ | `stride pick` (`--jsonl --show`, `--delimiter/--show/--emit`, `--read0/--print0`), `seam` (`--pick-hunk`, `--locate=nul`, `Locations`) |
| **Handoff ($\mu$)** | $\text{Loc} \to \mathcal{H}_{\text{editor}}$ | `seam --locate=nul` + `__collet_edit_loc` (`strop`, `hx`, `nvim`, …) |
| **Recall ($\rho$)** | $\text{Session} \to \text{Stream}\langle\text{Block}\rangle$ | **`reel`** (`last`, `out`, `list`, `locs` — `M9`, [RFC-0013](rfcs/0013-reel-transcript-relay.md)) |
| **Lift ($\Omega$)** | $(\mathcal{S} \to \tau) \to \text{Stream}_t \mid \text{Dist}$ | `watchexec` ($\Omega_{\text{watch}}$), `hyperfine` ($\Omega_{\text{bench}}$) |

$\sigma$ obeys **Order-Preserving Membership** ($\sigma(xs) \subseteq \text{Sub}(xs)$ emitted byte-for-byte in input order while rendering a human projection $\pi$) and **Pager Degeneracy** (selecting nothing yields a read-only pager).

---

## 2. Three Structural Positions & Minimality of `|Tier 1| = 4`

Linux file-descriptor physics fixes exactly **three positions** relative to `/bin/bash`. None can see what another owns:

| Position | Relationship to `bash` | Can observe | Tier 1 Instrument(s) |
| :--- | :--- | :--- | :--- |
| **Inside** | Loaded into Bash's address space | Readline buffer, shell vars, prompt, completions | **`stride`** (`libstride.so`) |
| **Below** | Foreground child on `/dev/tty` | Data explicitly piped or read from `/proc`/`.git`/files | **`stride`** (CLI/pick), **`seam`** (read-only sink), **`gauge`** (live kernel lens) |
| **Above** | Owns PTY master between terminal & `bash` | Every byte in both directions without assuming `tmux` | **`reel`** (`M9`, [RFC-0013](rfcs/0013-reel-transcript-relay.md) — zero-emulation, zero-TUI transcript relay) |

Stateless $\mathcal{M}$-morphisms (`ripgrep`, `fd`, `sd`, `jq`, `duckdb`, `xh`, `watchexec`, `hyperfine`, `eza`, `bat`, `dust`, `hexyl`) remain pinned Borrowed Giants. Framing/multiplexing (`herdr`, `tuios`, `tmux`, native terminal tabs) and editing (`strop`, `hx`, `nvim`) remain cleanly outside Tier 1. Thus **`|Tier 1| = 4`** (`gauge`, `seam`, `stride`, `reel`) is both **complete** across all 26 catalogue tasks (once `M7`–`M9` land) and **structurally minimal** (verified by irredundancy check in `tests/basis.rs`) in a **multiplexer-agnostic** workstation.

---

## 3. Executable Basis Gate & Flagship $k \le 3$ Closures

Completeness (via typed-morphism BFS reachability) and Tier 1 minimality (via irredundancy check) are verified mechanically by `tests/basis.rs` (embedding `docs/basis/{tools,tasks}.toml` via `include_str!` to keep `collet_tests` at `effects = []`, `M7` #39):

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

### Relational models

`models/relational/` holds four Alloy 6 models, each checked up to the sizes stated in its file. None is a proof and none runs a Collet binary. Three check one mechanism against an adversary; `ColletBasis.als` only searches a table. Each file states its premises and what it leaves out. For the objectives they relate to, see the [world charter](world-charter.md).

| Model | What holds in it | What it does not show |
| :--- | :--- | :--- |
| `PidfdSignal.als` (charter §4.2) | The pidfd phases of `gauge signal`, with processes exiting and PIDs reused between any two syscalls: a signal goes to the process named by the effect consumed for it, which has lived since it was confirmed; `Gone` is reported only when that process is dead. Premises: no PID reuse within one clock tick, and every confirmed pair came from a live process | Either premise, and a run shows the wrong process signalled without each ([RFC-0002 §2.7](rfcs/0002-gauge-process-observatory.md)); `cgroup.kill`; C5; that every confirmed target is tried: in the code an I/O error ends a fan-out; `Gone` for a live process whose `stat` cannot be parsed |
| `ReelRing.als` (charter §4.3) | Blocks and payloads match what the shell ran, whatever unnonced marks, output and screen switches others write. Premises: no other writer has the session nonce, and marks arrive whole | Either premise. A remote host does not have the nonce; a local program of the same user can read it. An unterminated `ESC ]` from any writer hides the next mark, which no model or Lean law covers; how a leading space is recognised |
| `PickSelection.als` (charter §4.3) | The loop `select_records` writes the records at the chosen indices, in input order, each once, whatever the order of the indices. Lean proves this for all lengths | How marks become indices; `stride pick --json`, which lists in rank order; field projection (L-IVb) |
| `ColletBasis.als` (charter §5, not an objective) | In a hand-copied part of `tools.toml` and `tasks.toml` (9 of 26 tasks, 2 observations): all are reachable, which Tier 1 tool each one needs, and what dropping C1, C2, C4 or $k \le 3$ changes. `reel` is needed to open a printed path (T11), not to see every byte: `tmux` sits Above too | That any pipeline works; the rows themselves, including positions and closure flags; the other 17 tasks |

`models/relational/calibrate.py` runs every command, plants the faults of `mutants.json` and checks that they are caught, and runs tauten's `alloy-referee`, which disables each clause to see whether some check notices. It is run by hand, not in CI.
