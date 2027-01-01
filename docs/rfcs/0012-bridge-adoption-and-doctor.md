# RFC-0012: Bridge Adoption & `stride doctor` — From Generated Files to a Verified Workstation

- **Status:** Accepted
- **Date:** 2026-12-31
- **Milestone:** `M7` (`v0.3.0`)
- **Tracking:** #43
- **Depends on:** [RFC-0008](0008-unified-experience-charter.md) (rung *Bridge*; invariants E1, E7; findings A12 – A16), [RFC-0009](0009-key-canon.md) §7 (key bridges), [RFC-0010](0010-universal-lenses.md) §7 – §8 (verbs, pager routing)
- **Amends:** RFC-0005 §3 (`collet-term::bridges`, `stride theme`)
- **Amended by:** [RFC-0015](0015-loop-cut-ownership-charter.md) (§2.2, §2.4, §3, §8 steps 4 and 6), [RFC-0016](0016-design-source-and-first-party-conformance.md) (§2.4, design-version check)
- **Crates:** `collet-term` (`bridges`), `bins/stride` (`cmd_theme`, new `cmd_doctor`), `collet-schema`

---

## 1. Problem

RFC-0005 made `collet-term` able to *generate* configuration for other tools. Generation is not adoption. On the workstation where it was built (2026-12-31):

- `stride theme apply` wrote 11 artifacts to `~/.config/collet/theme/`. Five are loaded: `env.sh` (through `stride theme env`), and by way of variables it or the dotfiles export, `ripgreprc`, `glamour.json` and the `eza` theme; plus `gitconfig-colors` (via `include.path` in `~/.gitconfig`). `tmux-theme.conf` and `yazi-theme.toml` are referenced by neither tool's config. The terminal-emulator artifacts and `fastfetch.jsonc` were not checked.
- The tools those files target are themed anyway, by hand, in the dotfiles repository: `tmux.conf`, `yazi/theme.toml`, `lazygit/config.yml`, `helix/themes/wada_copper.toml`, the `flyline` style block.
- The two sources have drifted. The dotfiles use `#e08a52` as the accent 142 times. `collet-term`'s `StropCopper` palette defines `accents.focus = #E8985F`. The generated `tmux-theme.conf` and the hand-written `tmux.conf` therefore describe two different status bars.
- Nobody was told. Nothing checks whether a generated file is loaded, stale, or contradicted.

So invariant E1 (one palette) is false on the reference machine, and the bridge mechanism cannot currently make it true.

### 1.1 A constraint the current design misses

Every file under `~/.config/<tool>/` on this workstation is a symlink into the `gripsack` store, and the targets are read-only (`-r--r--r--`). A bridge that edits the user's `tmux.conf` in place, which is what a sentinel block implies, either fails or writes into a content-addressed store it does not own. On a managed machine the *only* writable place is Collet's own directory, and the reference from the tool's config to it has to be made in the dotfiles source.

---

## 2. Design

Three parts: a manifest that says how each target adopts its artifact, a command that performs or prints the adoption, and a check that reports the truth.

### 2.1 Adoption classes

| Class | How the target loads the artifact | Collet writes outside its own directory? |
| :--- | :--- | :---: |
| **Env** | An environment variable set by `stride theme env` | no |
| **Slot** | The target loads a named theme from a directory it searches; Collet places a file there and the user's config names it once | one file in the target's theme directory |
| **Include** | The target's config has an include directive; one line points at Collet's artifact | one line, once |
| **Block** | No include and no slot; a sentinel-guarded block inside the user's file | yes, repeatedly |
| **Manual** | None of the above is safe; `doctor` prints what to paste | no |

Preference order is as listed. **Block** is the last resort, and is refused when the file is a symlink or not writable (§1.1); the command prints the block instead.

### 2.2 Target manifest

Each bridge target is one constant: tool name, supported version range, artifact generator, adoption class, the exact adoption line, and how `doctor` detects adoption.

| Target | Class | Artifact | Adoption |
| :--- | :--- | :--- | :--- |
| `LS_COLORS`, `EZA_COLORS`, `JQ_COLORS`, `BAT_THEME`, `GLAMOUR_STYLE`, pager variables | Env | `env.sh` | already adopted |
| `eza` | Env | `theme/eza/theme.yml` | `EZA_CONFIG_DIR` (set by hand in the dotfiles today; move into `env.sh`) |
| `ripgrep` | Env | `ripgreprc` | `RIPGREP_CONFIG_PATH`. Exclusive: it replaces any config the user had, so `doctor` warns if another was set |
| `git` | Include | `gitconfig-colors` | `[include] path = …` (adopted) |
| `tmux` | Include | `tmux-theme.conf`, `keys/tmux-keys.conf` | `source-file -q ~/.config/collet/theme/tmux-theme.conf` |
| `alacritty` | Include | `alacritty.toml` | `[general] import = ["…"]` |
| `helix` | Slot | `~/.config/helix/themes/collet.toml` | `theme = "collet"` |
| `yazi` | Slot | `~/.config/yazi/flavors/collet.yazi/flavor.toml` | `[flavor] dark = "collet"` in `theme.toml`; keys via `keymap.toml` (RFC-0009 §7.3) |
| `ghostty` | Slot | `~/.config/ghostty/themes/collet` | `theme = collet` |
| Windows Terminal | Slot | `…/Microsoft/Windows Terminal/Fragments/collet/collet.json` | none: fragments in that directory are loaded automatically. The directory exists on this workstation. The scheme must still be selected in a profile |
| `lazygit` | Include | `lazygit-theme.yml` | `--use-config-file` takes a comma-separated list (verified in 0.69.0); `LG_CONFIG_FILE` is the documented environment equivalent, which makes this an Env adoption |
| `gitui` | Slot | `~/.config/gitui/theme.ron` | the file name is the slot |
| `fastfetch`, `gh-dash` | Manual | snippet | printed |

Slot and Include paths for `helix`, `yazi`, `ghostty`, `alacritty` and Windows Terminal are taken from each project's documentation and must each be confirmed by a test against the pinned version before the target is marked supported.

**New generators needed:** `helix` (theme scopes from `SemanticTokens`), `lazygit`, `gitui`, and the full `tmux` status line. `yazi` moves from a partial `theme.toml` to a complete flavor. The existing `tmux` and `yazi` generators cover a fraction of what the hand-written files set, which is part of why they were not adopted.

### 2.3 Commands

```text
stride theme apply   [--theme P]            write artifacts under ~/.config/collet/ (unchanged)
stride theme adopt   [--print | --write] [TARGET…]
stride doctor        [--json] [--fix]
```

- `adopt --print` (default) prints, per target, the exact line or file to add and where. This is the mode for a managed home: the user copies the line into the dotfiles source once.
- `adopt --write` performs Slot and Include adoption directly, only when the destination is a regular, writable file that is not a symlink. Otherwise it falls back to printing and says why.
- Neither mode ever writes through a symlink.

After adoption, changing the palette is `stride theme apply --theme <P>` and nothing else. The hand-written theme files in the dotfiles can be deleted.

### 2.4 `stride doctor`

One read-only pass that reports each check as `ok`, `warn`, `fail`, or `skip`, in a table on a terminal and as `stride.doctor.v1` (`#[tauten::persisted]`, `TAU-P001`) with `--json`. Environment reads are captured once via a `#[tauten::startup]` `TermSnapshot` struct (preserving Tauten strict-ambient startup checks). Exit status follows RFC-0011: `0` when nothing fails, `1` (`EXIT_NEGATIVE`) when one or more applicable checks fail.

| Group | Check | How it is decided |
| :--- | :--- | :--- |
| **Artifacts** | Fresh | regenerate in memory and compare bytes with the file on disk |
| **Adoption** | Adopted | Env: the variable in `TermSnapshot` equals the expected value. Include / Slot: the target's config file contains the adoption line (literal match after resolving symlinks) |
| | Tool present and in range | `PATH` lookup; absent optional tools (`tmux`, `ghostty`, `alacritty`, `herdr`, …) emit **`skip`** and are **excluded from the denominator** (multiplexer-neutral scoring) |
| **Palette (E1)** | No competing source | the adopted target's config sets none of the keys the artifact sets, and flags legacy pre-`#1035` `#e08a52` drift against canonical Strop Copper `#E8985F`. Evaluated for targets whose manifest lists those keys; otherwise `skip` |
| **Pager (E3)** | Routed | `PAGER`, `MANPAGER`, `GIT_PAGER` or `core.pager`, `GH_PAGER`, `BAT_PAGER` name `seam` |
| **Keys (E2)** | Bridged | `tmux` and `yazi` key artifacts adopted (emits `skip` when tool is absent) |
| **Shell** | Prompt marks & init | Bash does **not** export `PS1` to child processes; `stride init bash` therefore exports `COLLET_STRIDE_INIT="v3:osc133"`, and `doctor` verifies `COLLET_STRIDE_INIT` plus the cached init file / `libstride.so` marker |
| | Verbs | each opt-in verb defined or skipped because the name was taken (named) |
| | Stage | whether `libstride.so` is attached |
| **Terminal** | Capabilities | truecolour, OSC 52, whether the emulator honours OSC 133, and on WSL2 when `herdr` config is present, an optional check confirming `host_cursor = "native"` |

`doctor` forks nothing (`0` forks) and runs no other tool: `stride` stays without the `"process"` effect. Everything is decided from files and `TermSnapshot`. That limits what it can know (it cannot ask `tmux` what it actually loaded), and the report says "configured", not "in effect".

`--fix` is `theme apply` followed by `theme adopt --write` for targets where that is safe.

The summary line gives the multiplexer-neutral conformance figure of RFC-0008 §5: `ok` checks over applicable (`ok + warn + fail`) checks, excluding `skip`.

---

## 3. Admitting a Bridge Target

By ADR, when:

1. the tool is pinned in at least one home's tool list;
2. it supports Env, Slot or Include adoption (Block and Manual targets are documented, not supported);
3. the generator is pure and covered by a snapshot test at the pinned version;
4. the manifest lists the keys the artifact sets, so `doctor` can detect a competing source.

---

## 4. Verification

No Lean laws. Tests:

1. **Sentinel idempotence.** `apply_sentinel_block(apply_sentinel_block(x, b), b) = apply_sentinel_block(x, b)`, and text outside the sentinels is preserved byte for byte. Property test.
2. **Generator snapshots.** One per target per palette family, plain text.
3. **Symlink refusal.** `adopt --write` against a symlinked or read-only destination writes nothing and prints the fallback. Uses `tempfile`.
4. **Doctor truth table.** Synthetic home directories for each `ok` / `warn` / `fail` path. Never the real `$HOME`.
5. **Contrast.** Every generated artifact uses only colours that pass the existing integer WCAG audit for its palette. This reuses `audit_palette_contrast`.

---

## 5. Migration on the Reference Workstation

1. **Canonical accent locked (RFC-0008 §11):** **`#E8985F`** (Sanzo Wada Plate 263 Burnt Sienna, matching `strop-core` and `collet-term/src/palettes.rs:42`). Legacy `#e08a52` occurrences in dotfiles migrate to `#E8985F`.
2. `stride theme apply`, then `stride theme adopt --print`.
3. In the dotfiles: add the adoption lines; delete the hand-written theme blocks in `tmux.conf`, `yazi/theme.toml`, `lazygit/config.yml`, `helix/themes/wada_copper.toml`; move `EZA_CONFIG_DIR` and the pager variables out of `interactive.bash`.
4. Run `stride doctor` in the dotfiles verification suite.

Step 3 removes more configuration than this RFC adds.

---

## 6. Non-Goals

1. `doctor` does not start, query or reload other programs.
2. No bridging of tools without an include, slot or environment mechanism.
3. No per-user overrides of generated artifacts. A user who wants different colours changes the palette.
4. No management of the dotfiles repository itself. Collet prints a line; where it goes is the user's layout.

---

## 7. Explored Alternatives

1. **Keep sentinel blocks as the main mechanism (rejected).** It cannot work on a `gripsack`-managed home (§1.1), and on an unmanaged one it makes Collet a co-author of files it does not own.
2. **Generate the whole config file for each tool (rejected).** It would overwrite everything else the user has set.
3. **Let the dotfiles import the palette from Collet at deploy time (rejected).** It moves generation into a second repository with its own templating, which is the split that produced the drift.
4. **Have `doctor` ask each tool for its effective config (rejected).** It needs subprocesses and per-tool parsing of human-oriented output.
5. **Skip adoption and document it (rejected).** That is the state described in §1.

---

## 8. Implementation Breakdown

1. Target manifest type and adoption classes in `collet-term::bridges`; migrate the existing targets.
2. `stride theme adopt` with symlink refusal.
3. `stride doctor` (artifacts, adoption, pager, shell groups) and `stride.doctor.v1`.
4. Complete `tmux` and `yazi` generators; new `helix`, `lazygit`, `gitui` generators.
5. Windows Terminal fragment, `ghostty` and `alacritty` slots, each behind a version-pinned test.
6. Key and palette groups in `doctor` once RFC-0009 §7 lands.

---

## 9. Resolved Decisions

1. **Command home:** `doctor` stays in `stride` (`stride doctor`), avoiding an extra front binary and reusing `collet-term::bridges` (which remains outside `libstride.so`).
2. **Zero-fork invariant:** "Configured, not in effect" is accepted; `stride` stays permanently without the `"process"` effect (`0` forks).
3. **Alder vs standalone:** `doctor` reports adoption uniformly across Alder Linux and standalone WSL2/Linux homes, excluding absent optional tools via `skip`.
