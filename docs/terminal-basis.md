# Formal Terminal Completeness Basis (𝓑)

Plain `/bin/bash` is already Turing-complete—and operationally miserable when engineers or agents must regex-scrape `ps aux`, `ss -tulpn`, or `git diff` prose. This document records the **operational spanning basis** audited across all eight workstation domains of a Linux x86\_64 & WSL2 developer terminal.

Live web edition: <https://collet-dev.github.io/basis.html>

## 1. Coupled Planes & Four Bridge Morphisms

A CLI basis $\mathcal{B}$ is **operationally complete** over workstation state $\mathcal{S} = \prod_{d=1}^{8} S_d$ iff every daily engineering task factors into a short chain ($k \le 3$) obeying **Zero-Scraping Closure** and **Interactive Latency Closure** ($<2\text{ ms}$ prompt/keystroke, $<16\text{ ms}$ frame):

- **Machine / Pipe Plane ($\mathcal{M}$):** $f : \text{Stream}\langle\tau_1\rangle \to \text{Stream}\langle\tau_2\rangle$ over $\tau \in \{\text{Bytes}, \text{Lines}, \text{SchemaJSON}, \text{UnifiedPatch}\}$.
- **Interactive TTY Plane ($\mathcal{H}$):** pure state-reducer lenses $V : S_d \times \text{Event}_{\text{TTY}} \to S_d' \times \text{Effect}$ bound explicitly to `/dev/tty`.
- **Bridge Morphisms ($\mathcal{H} \leftrightarrows \mathcal{M}$):**
  1. **Reification ($\eta : \mathcal{H} \to \mathcal{M}$):** schema-locked integer-unit `--json` / `--jsonl` (`TAU-P001`).
  2. **Inspection Sink ($\epsilon_{\text{view}} : \mathcal{M} \to \mathcal{H}$):** virtualized `/dev/tty` paging (`... | seam`).
  3. **Interactive Choice ($\chi : \text{Stream}\langle\tau\rangle \xrightarrow{\text{/dev/tty}} \text{Option}\langle\tau\rangle$):** fuzzy selection (`... | stride pick`).
  4. **Temporal Lift ($\Omega$):** reactive filesystem watch (`watchexec`, $\Omega_{\text{watch}}$) and statistical benchmarking (`hyperfine`, $\Omega_{\text{bench}}$).

## 2. Structural Minimality of Tier 1 (`|Tier 1| = 3`)

Stateless $\mathcal{M}$-morphisms (`ripgrep`, `fd`, `sd`, `jq`, `duckdb`, `xh`, `watchexec`, `hyperfine`, `hexyl`) already run near hardware limits in mature native binaries. Stagnant unsafe C (`htop`, `less`, `ss`, Readline) and heavy runtime bloat (`hunk`, `atuin`, `starship` + `flyline`) concentrate at the **three `/dev/tty` human-loop attachment points**:

1. **REPL & Inline Choice** $\longrightarrow$ `stride` (+ `libstride.so`)
2. **Read-Only Artifact & Stream Sink** $\longrightarrow$ `seam`
3. **Live Runtime Lens & Controller** $\longrightarrow$ `gauge`

## 3. Zero-New-Binary Algebraic Closures

To close every pairwise composition across all 8 domains without adding a 4th binary or any new Tauten effects:

- **`stride pick [--multi] [--json]`:** closes the Choice Morphism ($\chi$) using `collet-index::fuzzy` + `SurfaceMode::InlineDrawer` (`0` forks).
- **`gauge` `F6` Ports + `gauge --ports [--json]` + `gauge signal --pid P --start-ticks T`:** closes Port $\to$ Owning Grove/`ProcessRef` $\to$ TOCTOU-free `pidfd` signaling (`0` `"net"`).
- **`seam` `DocumentKind::Jsonl`:** turns `... | seam` into a universal sink for structured `--json`/`--jsonl` telemetry with 1-row summaries and `z` tree folding (`0` forks).
- **`seam` FIFO `<(...)` streaming + multi-hunk `Space`/`--pick-hunk` + `--locate`:** makes Bash process-substitution diffing work, enables read-only split-pane `git add -p`, and hands `path:line:col` cleanly to `$EDITOR` (`0` forks).
