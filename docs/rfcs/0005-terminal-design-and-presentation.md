# RFC-0005: Unified Terminal Design Language & Presentation Bridges ("The Carbon Canon")

- **Status:** Accepted
- **Milestone:** M3 / M4 (Cross-Tool Design Language & Universal Presentation)
- **Tracking:** Refs #6, #26, #27
- **Amended by:** [RFC-0015](0015-loop-cut-ownership-charter.md) (§3, generators for removed tools, `BAT_THEME` included), [RFC-0016](0016-design-source-and-first-party-conformance.md) (§3, where generators live), [RFC-0017](0017-pace-benchmark-runner.md) (§4, `hyperfine` projection)
- **Crates & Binaries:** `collet-term` (`tokens`, `contrast`, `bridges`), `collet-diff` (`syntax_contrast`, `hex`, `json_doc`, `render_inline`), `bins/stride` (`stride theme`), `bins/seam` (`--paging=never`, `--inline`, `--hex`), `lean/Collet/Term.lean`

## 1. Motivation

Collet instruments (`gauge`, `seam`, `stride`) live inside a larger terminal workstation shared across **Alder Linux**, **Strop**, **Writfold**, and "Borrowed Giants" (`ripgrep`, `eza`, `jq`, `bat`, `yazi`, `tmux`, `git`, `glamour`, `fastfetch`, `hyperfine`, `duckdb`). Without a single compiled visual grammar and pure configuration bridge:

1. **Plane drift:** `STROP_COPPER` previously diverged from `strop-core`'s warm charcoal planes (`#201E1C` / `#2A2826` / `#35322F`).
2. **Semantic collision:** Syntax highlighting previously aliased `SyntaxRole::Type` onto `accents.focus`, causing code types to compete visually with active selection/cursor chrome.
3. **Hostile defaults in borrowed tools:** WSL2 DrvFS mounts trigger blinding green `ow`/`tw` backgrounds in GNU `LS_COLORS`, while `jq`, `eza`, `ripgrep`, `bat`, `tmux`, and terminal emulators each expect incompatible theme formats.
4. **Fragmented inspection sinks:** Users had to leave `seam` to inspect binary payloads (`hexdump`/`hexyl`), structured JSON/JSONL streams (`gauge --jsonl`, `hyperfine --export-json`), or one-shot non-AltScreen inline diffs (`delta`).

## 2. The Carbon Canon: Six Unified Visual Laws

Every surface across `alder`, `strop`, `writfold`, and `collet` obeys six deterministic laws:

1. **Law 1 — Ground & Elevation Hierarchy (`ground < surface < raised < selection`):** Three calm neutral planes (`ground`, `surface`, `raised`) plus `selection`. `STROP_COPPER` locks exactly to `strop-core` (`#201E1C` / `#2A2826` / `#35322F`). Inline non-AltScreen emitters (`seam --inline`, `stride prompt`) inherit terminal ground via `SGR 39/49` unless painting explicit diff washes.
2. **Law 2 — Singular Focus Chrome:** `accents.focus` is reserved exclusively for active cursor focus, prompt emphasis, and confirmed action bars. `SyntaxTokens::type_name` is strictly distinct from `accents.focus` across all compiled RGB palettes.
3. **Law 3 — Integer WCAG 2.1 Contrast (`>= 4.5:1` / `>= 3.0:1`):** Zero `f32`/`f64` floats. `collet_term::contrast::{relative_luminance_millionths, wcag_contrast_x100}` computes deterministic integer luminance and contrast ratios (`x100`, where `450 == 4.50:1`). Every primary ink, accent, syntax token, and ANSI-16 foreground slot (`1..=7`, `9..=15`) meets `>= 4.50:1` over `ground` and `surface` (`>= 3.00:1` for `muted` and ANSI slot `8`).
4. **Law 4 — Honest Capability Degradation (`TrueColor -> Ansi256 -> Ansi16 -> NoColor`):** `TermCaps::detect` resolves `PaletteId::from_name` centrally (`strop-copper`/`copper`/`strop`, `alder-dark`/`alder`, `alder-light`/`light`, `collet-dark`/`carbide`, `collet-light`, `ansi`/`ansi-inherited`). Under `NO_COLOR`, all color SGR parameters are suppressed while structural attributes (`bold`, `underline`, `reverse`) remain intact.
5. **Law 5 — Hairline Framing & Zero Background Noise:** Dividers use crisp 1-cell box hairlines (`│`, `─`) in `inks.border`; zero-value hex bytes (`0x00`) dim to `inks.faint`; `LS_COLORS` strips `ow`/`tw` green background fills (`ow=34;4:tw=34;4`).
6. **Law 6 — Escape Non-Injection & Sentinel Safety:** Untrusted strings always pass through `collet_term::sanitize`. Managed CLI configs written by `stride theme apply` use `# >>> collet-theme managed begin >>>` / `# <<< collet-theme managed end <<<` sentinels so user customizations outside managed blocks are preserved idempotently.

## 3. Pure Presentation Bridges (`collet-term::bridges`) & `stride theme`

`crates/collet-term/src/bridges/` stays strictly `effects = []` and `#![forbid(unsafe_code)]`:

- **`bridges::env_vars`:** Emits deterministic POSIX/Bash exports for `COLLET_THEME`, `LS_COLORS` (zero WSL2 `ow`/`tw` background fills), `EZA_COLORS`, 24-bit `JQ_COLORS`, `BAT_THEME="ansi"`, `RIPGREP_CONFIG_PATH`, `GH_PAGER="seam -F"`, and `GLAMOUR_STYLE`.
- **`bridges::terminal`:** Emits Windows Terminal JSON schemes, Ghostty/Alacritty themes, and live `OSC 4/10/11/12` dynamic palette escape sequences.
- **`bridges::cli_configs`:** Emits sentinel-guarded `ripgreprc`, `eza/theme.yml`, `yazi-theme.toml`, `tmux-theme.conf`, `gitconfig-colors`, `glamour.json`, and `fastfetch.jsonc`.
- **`stride theme <env|apply|osc|check|list>`:** Zero-fork (`effects` excludes `"process"`) edge CLI in `bins/stride` that prints shell exports (`env`), emits `OSC 4/10/11/12` (`osc`), audits integer WCAG 2.1 contrast (`check`), lists palettes (`list`), or atomically writes sentinel-guarded theme artifacts under `~/.config/collet/theme/` (`apply`).

## 4. `seam` as Universal Presenter (`Hex`, `JsonStream`, `--paging=never`)

`collet-diff` extends `DocumentKind` into a closed 4-variant universal read-only presentation sink:

- **`DocumentKind::Diff`:** Existing Histogram/Myers split & unified diff reviewer, extended with FIFO `<(...)` streaming, multi-hunk `Space` marking in `--pick-hunk`, and `--locate` (`path:line:col` handoff).
- **`DocumentKind::PlainText`:** Existing 7-role syntax-highlighted code & stream pager.
- **`DocumentKind::Hex` (`--hex` or auto-engaged on binary files):** $O(1)$ virtualized 16-byte rows (`row_offset = row * 16`), `faint` `0x00` silencing, hairline `│` dividers, `/` hex+ASCII search, and `y` OSC 52 yank.
- **`DocumentKind::JsonStream` (auto-detected on JSON/JSONL streams):** Pure JSON/JSONL parser supporting Tree view (`z` fold/unfold with 1-line previews) and Auto-Table view (`t` toggle via `collet_tui::apportion_table`), including automatic `hyperfine --export-json` (`mean ± σ` + relative speedup) projection.
- **Inline Rendering (`--paging=never` / `--inline`):** `collet_diff::render_inline` renders any `DocumentKind` directly to `stdout` with `SGR 39/49` ground inheritance and zero `/dev/tty` open, serving as a drop-in `git` / `gh` diff formatter and one-shot structured table presenter.

## 5. Formal Verification Obligations (Lean 4)

1. `Collet.Term.wcagContrastX100_symm`, `Collet.Term.wcagContrastX100_ge_100`, and `Collet.Term.ansi16_contrast_sound` in `lean/Collet/Term.lean` (audited + mutation-calibrated via `TautenMachine.Calibrate` + differentially verified against Rust in `tests/lean_differential.rs`).
2. `Collet.Diff.hex_row_offset_bijection` and `Collet.Diff.json_fold_preserves_preorder` in `lean/Collet/Diff.lean` (audited + calibrated + differentially verified).
