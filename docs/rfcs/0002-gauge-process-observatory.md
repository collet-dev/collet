# RFC-0002: `gauge` — Linux & WSL2 Process, cgroups v2, PSI & Grove Observatory

- **Status:** Accepted (Wave 2 Tier 1 Instrument Admission)
- **Date:** 2026-12-30
- **Charter & Upstream Architecture:**
  - [docs/tier-1-admission.md](../tier-1-admission.md) (Tier 1 Tool Admission Charter)
  - [docs/rfcs/0001-monorepo-architecture.md](0001-monorepo-architecture.md) (Workspace DAG, `tauten.v2.toml`, Lean 4 + `TautenMachine.Calibrate` harness, Dual-Home packaging)
- **Workspace Targets:**
  - Pure Domain Crate: `crates/collet-proc` (Tier 2, `effects = []`, `#![forbid(unsafe_code)]`)
  - Deployable Binary: `bins/gauge` (Tier 4, static `x86_64-unknown-linux-musl`, `#![forbid(unsafe_code)]`)
  - Formal Verification: `lean/Collet/Proc.lean` · `collet-calc proc` · `proofs/Audit/{Bounds,Refinements}.lean`
- **Milestone:** `M1: gauge (Process & System Observatory)`

---

## 0. Tier 1 Admission & Dual-Home Evaluation

`gauge` replaces `htop`, `bottom` (`btm`), and `procs` as Collet's single daily Linux and WSL2 process and system observatory. Per [docs/tier-1-admission.md](../tier-1-admission.md), it satisfies **all three** admission criteria and **all four** pillars of the Dual-Home Guarantee:

| Charter Requirement | How `gauge` Satisfies It |
| :--- | :--- |
| **Criterion 1: Real Upstream Gap or Bloat** | `htop` is aging autotools/ncurses C with raw-PID `kill(2)` TOCTOU races, requiring `conda-forge` shared-library prefixes on minimal hosts, and emits zero `--json` output or one-shot `--summary`. Modern Rust alternatives fragment the workflow: `bottom` sacrifices dense process-table muscle memory for multi-pane dashboard widgets, while `procs` is a one-shot `ps` replacement lacking live sampling, PSI, cgroup v2 rollups, and signaling. |
| **Criterion 2: High-Leverage Stack Coherence** | Built directly on cgroups v2, Pressure Stall Information (`/proc/pressure/*`), and Collet's semantic tokens (`collet-term`). Automatically attributes processes to rootless Podman `groves` (`alder-dev`, `work-wsl`), containers, and systemd units—working seamlessly both from the Alder Linux host and inside `--pid host` groves (`g` current-grove toggle, `G` group-by-grove rollup) with **zero** Alder/D-Bus/Podman-socket coupling. |
| **Criterion 3: Bounded, Formally Verifiable Core** | All `/proc` parsing, `(Pid, StartTicks)` identity joins, clamped fixed-point rate calculus, deepest-prefix cgroup partitioning, and cycle-breaking process tree projection reside in pure `crates/collet-proc` (`effects = []`, zero panics, zero slice indexing) and are proved in `lean/Collet/Proc.lean` against `collet-calc proc`. |
| **Dual-Home Guarantee** | Ships as a single $\le 1.2\text{ MiB}$ static `x86_64-unknown-linux-musl` binary (`0` dynamic `.so` deps, `0` `"net"` effects). Renders crisply across Alacritty, Ghostty, Windows Terminal/WSL2, Alder Terminal, `tmux`, and SSH; degrades silently when PSI or zram is absent; pairs its interactive `AltScreen` TUI and `<30 ms` `--summary` with `#[tauten::persisted]`-locked `--json` / `--jsonl` output. |

---

## 1. Problem Statement & Explicit Non-Goals

### 1.1 Daily Workflows Served

Developers and operators on Linux workstations, WSL2, SSH servers, and containerized `groves` reach for a process monitor in five concrete daily loops:

1. **Interactive Build / LSP / Agent Runaway Triage (`gauge`):** Identifying which `rustc`, `rust-analyzer`, `lake`, test binary, or subagent process is saturating CPU cores, exhausting RAM/swap, or thrashing disk I/O—filtering live via `/`, inspecting its parent-child tree via `F5`, checking full `argv` / cgroup / PSS memory / open FD count via `Enter`, and terminating it cleanly without losing scroll context.
2. **Grove, Container & Systemd Slice Attribution (`G` / `g`):** Answering *"How much total RAM and CPU is my `alder-dev` Podman grove (or `docker` build container, or `user.slice` background service) consuming right now?"*—collapsing 40 child processes into a single hierarchical cgroup v2 rollup row, or toggling `g` inside a `--pid host` grove to isolate only processes belonging to the active grove.
3. **Verified Process & Subtree Teardown (`k` / `F9`):** Sending `SIGTERM`, `SIGKILL`, `SIGINT`, `SIGHUP`, or `SIGSTOP`/`SIGCONT` to a runaway process, process group (`PGID`), or an entire cgroup v2 subtree (`cgroup.kill`) with the target's identity verified on a kernel handle (`pidfd_open`) for processes and process groups, so that a recycled PID is not signaled by mistake under the premises of §2.7. `cgroup.kill` goes by path.
4. **Instant Terminal Health Check (`gauge --summary`):** Running a zero-TUI, 6-line terminal health readout (`host`, `cpu`, `mem`, `disk`, `psi`, `groves`) over SSH or between builds in `<30 ms` wall time without entering `AltScreen`.
5. **Composable Bash & Agent Telemetry (`gauge --json` / `gauge --jsonl`):** Piping deterministic, integer-unit system and process snapshots directly into `jq`, `nu -c`, Python/Polars scripts, or autonomous debugging agents without brittle `ps aux | awk` text scraping.

### 1.2 Why Existing Upstream Tools Fall Short

| Failure Axis | `htop` (C + `ncurses`) | `bottom` (`btm`, Rust) | `procs` (Rust) | **`gauge` (`collet`)** |
| :--- | :--- | :--- | :--- | :--- |
| **Packaging & Dependencies** | Dynamic `libncursesw` / autotools C; needs `conda-forge` in minimal `gripsack` prefixes | Large dependency graph (`ratatui` + `crossterm` + `sysinfo`) | Standalone Rust binary, but one-shot only | **$\le 1.2\text{ MiB}$ static `musl`**, zero dynamic libraries |
| **Visual Density vs Chrome** | Dense, battle-tested process table & muscle memory | Dashboard multi-pane sparklines starve the process table | Static table dump; no live TUI | **htop-dense table** + compact header meters (`0` chart bloat) |
| **Signal Safety (PID Reuse)** | Raw `kill(pid, sig)` — vulnerable to TOCTOU PID recycling | Raw `kill(pid, sig)` — vulnerable to TOCTOU PID recycling | N/A (no signal UI) | **`pidfd_open` + `(pid, starttime)` + `fdinfo`** + `cgroup.kill` |
| **cgroups v2 & Groves** | Flat raw cgroup string column; no hierarchical sum/collapse | No cgroup v2 / Podman grove attribution or rollup | Flat string column only | **Deepest-prefix Grove / Container / Unit rollup (`G`, `g`)** |
| **Linux PSI Stall Telemetry** | Optional partial meters; weak WSL2 absence handling | Absent | Absent | **First-class `/proc/pressure/{cpu,memory,io}`** + clean WSL2 fallback |
| **Machine Contract** | None (interactive `ncurses` only) | None (interactive TUI only) | `--json` (unversioned floats, one-shot only) | **Schema-locked `--json` & streaming `--jsonl`** (`TAU-P001`, integer units) |

### 1.3 Explicit Non-Goals (Permanent Scope Ceiling)

To preserve a small, verifiable, sub-millisecond instrument, `gauge` will **never** build:

1. **Zero dashboard widgets, braille time-series charts, or ASCII art bloat.** No multi-pane historical CPU graphs, network waveform plots, battery gauges, or `btop`-style decorative borders. Header meters use single-line tri-segment bars (`CPU`, `MEM`, `PSI`) that auto-compact on high-core-count machines so the process table always retains $\ge 70\%$ of terminal height.
2. **Zero background collector daemons, time-series storage, or Prometheus/HTTP exporters.** `gauge` holds at most two consecutive snapshots (`prev`, `curr`) in memory to compute differential rates. The `"net"` effect is statically forbidden across the workspace in `tauten.v2.toml`.
3. **Zero D-Bus, Podman REST socket, systemd IPC, GTK/Wayland, or eBPF/kernel-module coupling.** `gauge` operates 100% unprivileged over standard Linux VFS pseudo-filesystems (`/proc`, `/sys/fs/cgroup`, `/sys/block/zram*`) and Linux syscalls (`pidfd_open`, `pidfd_send_signal`, `statvfs`). It never connects to `/run/user/<uid>/podman/podman.sock` or `org.freedesktop.systemd1`.
4. **Zero hardware-minutiae sprawl.** No `dlopen("libnvidia-ml.so")`, no SMART disk ioctl probing, no fan-curve control, and no `strace`/`lsof` ptrace attachment inside `gauge`.
5. **Zero raw-PID `kill(2)` fallback.** If `pidfd_open` is unavailable or `(pid, start_ticks)` verification fails, `gauge` fails closed without sending any signal.

---

## 2. State-of-the-Art Linux Telemetry & Systems Algorithms ("Shoulders of Giants")

### 2.1 Process Identity & The PID Recycling Invariant (`ProcessRef`)

On busy Linux workstations (`pid_max = 32768` by default, or up to `PID_MAX_LIMIT = 4_194_304`), build systems (`cargo test`, Ninja, parallel shell pipelines) spawn and reap thousands of short-lived processes per second, wrapping numeric PIDs faster than a 1 Hz TUI refresh cycle.

Following `alder-proc`'s **PS2 Identity Discipline**, `collet-proc` never keys rate baselines, selection cursors, parent-child links, or signal commands by raw `Pid` alone:

```rust
/// Valid Linux user/kernel task identifier (`1..=4_194_304`; PID 0 idle swapper excluded).
#[tauten::refined(value >= 1 && value <= 4_194_304, serde)]
#[tauten::persisted]
pub struct ValidPid(u32);

/// Monotonic kernel `CLOCK_BOOTTIME` clock ticks at task `fork()` (field 22 `starttime` of
/// `/proc/<pid>/stat`), immutable for the entire lifetime of the kernel `task_struct`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StartTicks(pub u64);

/// Globally unique lifetime process identity on a booted kernel instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProcessRef {
    pub pid: ValidPid,
    pub start_ticks: StartTicks,
}
```

**MN2 Absence Discipline ("Absent Is Never Zero"):** Adopted directly from `alder-proc`:
- Any metric whose kernel source is unreadable (`EACCES` on `/proc/<pid>/io` for another UID's task), undelegated (`io.stat` on rootless cgroups without `+io` delegation), or disabled in kernel config (`/proc/pressure/*` on WSL2 kernels built with `CONFIG_PSI=n`) is represented as `Option::None` (rendered as `—` in TTY and `null` in `--json`), **never** coerced to `0`.
- Any `/proc/<pid>/*` read encountering `ENOENT` or `ESRCH` (`errno == 3`, returned by Linux `procfs` when a task exits while its directory is being traversed) maps cleanly to `TaskReadOutcome::Vanished`, omitting only that departed task without aborting the scan or dropping a TUI frame.

### 2.2 Total, Zero-Panic `/proc` & `/sys` Parsing Algorithms

Every parser in `crates/collet-proc::parse` is a pure function `(&str) -> Result<T, ParseError>` (or `(&[u8]) -> T` for `cmdline`) obeying `deny_panics = true` and `deny_indexing = true`, property-tested against arbitrary adversarial byte sequences:

1. **Adversary-Safe `/proc/<pid>/stat` Framing (`O(n)` Single Pass):**
   - A process can set `task->comm` via `prctl(PR_SET_NAME)` (or carry executable names) containing spaces, newlines, and unbalanced or nested parentheses—for example: `4821 (Web Content (1)) S 1402 ...`.
   - Naive `split_whitespace()` shifts every subsequent field index and produces silent telemetry corruption or parse crashes.
   - **Algorithm:** Locate the **first** `'('` (`open = bytes.iter().position(...)`) and the **last** `')'` (`close = bytes.iter().rposition(...)`) with `open < close`. Extract `comm = text.get(open + 1..close)` (sanitized via `collet-term::sanitize`). Slice `tail = text.get(close + 2..)` and iterate whitespace-delimited tokens 0-indexed from field 3 (`state`):
     - `tail[0]` (field 3): `state` (`R`, `S`, `D`, `T`, `t`, `Z`, `X`, `I`)
     - `tail[1]` (field 4): `ppid` (`0` $\to$ `None`, `1..=4_194_304` $\to$ `Some(ValidPid)`)
     - `tail[2]` (field 5): `pgrp` (process group ID for PGID signaling)
     - `tail[11]` (field 14) + `tail[12]` (field 15): `utime + stime` via `checked_add` (`cpu_ticks: u64`)
     - `tail[16]` (field 19): `nice` (`i32`, `-20..=19`)
     - `tail[17]` (field 20): `num_threads` (`u32`)
     - `tail[19]` (field 22): `starttime` (`StartTicks`)
     - `tail[20]` (field 23): `vsize` (virtual memory bytes)
     - `tail[21]` (field 24): `rss_pages` (multiplied via `checked_mul(page_size_bytes)`)

2. **Two-Tier Memory Accounting (Avoiding Kernel `mmap_lock` Contention):**
   - **1 Hz Hot Scan Path (`O(1)` per PID, zero VMA walk):** Reads `/proc/<pid>/statm` (`size`, `resident`, `shared` pages $\times$ startup `page_size`) and `/proc/<pid>/status` (`Uid:`, `VmRSS:`, `VmSwap:`, `Threads:`). In the Linux kernel (`fs/proc/task_mmu.c`), `statm` and `status` read atomic `mm_struct` counters in $O(1)$ without walking the process's Virtual Memory Area (VMA) tree.
   - **Lazy `Enter` Inspector Path (Single Selected PID Only):** Reads `/proc/<pid>/smaps_rollup` (`Pss:`, `Private_Clean:`, `Private_Dirty:`, `Shared_Clean:`, `Shared_Dirty:`, `Referenced:`) and counts directory entries in `/proc/<pid>/fd` **only** for the currently inspected `ProcessRef` (verifying `start_ticks` before and after). Never scanning `smaps_rollup` or `fd/` across all $P$ processes prevents `mmap_lock` contention on multi-gigabyte `rust-analyzer` / JVM / browser heaps and keeps 500-PID scan time $< 1.5\text{ ms}$.
   - **Whole-Machine Memory (`/proc/meminfo` + `/sys/block/zram*/mm_stat`):**
     - `used_bytes = MemTotal.saturating_sub(MemAvailable)` (respecting the kernel's page-cache watermark availability calculation rather than misleading `MemTotal - MemFree`).
     - `cache_bytes = Cached.checked_add(SReclaimable)`.
     - Optional `Swap { total, free }` and summed `/sys/block/zram*/mm_stat` (`orig_data_size`, `compr_data_size`), gracefully `None` when swap or zram is unconfigured.

3. **Exact Kernel CPU Tick Decomposition (`/proc/stat`):**
   - Parses aggregate `cpu` and per-core `cpu0..cpuN` lines (`user`, `nice`, `system`, `idle`, `iowait`, `irq`, `softirq`, `steal`).
   - **Guest-Time Non-Duplication Invariant:** Fields 9 and 10 (`guest`, `guest_nice`) are **intentionally excluded** from `total_ticks`. In Linux `kernel/sched/cputime.c` (`account_guest_time`), `guest` ticks are already added to `cpustat[CPUTIME_USER]` and `guest_nice` to `cpustat[CPUTIME_NICE]`. Including them a second time inflates KVM/WSL2 host CPU totals above 100%.
   - Decomposes each `CoreTicks` sample into:
     $$\text{user} = u + n,\quad \text{sys} = s + \text{irq} + \text{softirq} + \text{steal},\quad \text{iowait} = \text{io},\quad \text{idle} = \text{id}$$
     $$\text{busy} = \text{user} + \text{sys},\qquad \text{total} = \text{busy} + \text{iowait} + \text{idle}$$
     preserving both `alder-proc`'s `busy` vs `total` Utilization Law and the tri-segment (`user` / `sys` / `iowait`) bar breakdown in `collet-dev.github.io`.

4. **Static-`musl` Safe Username Resolution (`/etc/passwd` Memoization):**
   - Calling libc `getpwuid_r` from a static `musl` binary cannot load glibc NSS plugins (`libnss_systemd.so`, `libnss_sss.so`) and incurs per-lookup file churn if uncached.
   - `collet-proc::parse::passwd_map` parses `/etc/passwd` (`name:x:uid:...`) once per session (reloading only if `/etc/passwd` `mtime` changes) into a `BTreeMap<u32, String>`. Unknown UIDs (systemd `DynamicUser=yes` or unmapped container subuids) format deterministically as decimal UID strings (`"65534"`).

5. **Untrusted Command-Line Sanitization (`/proc/<pid>/cmdline`):**
   - Joins NUL-separated `argv` bytes via `String::from_utf8_lossy`, falling back to bracketed `[comm]` for kernel threads (`cmdline.is_empty()`), and passes every string through **`collet-term::sanitize`** at construction time so malicious local processes (`perl -e '$0="\e]52;c;...\a"'`) can never inject terminal CSI/OSC escapes or bidi overrides into `gauge`'s TTY output.

### 2.3 Monotonic Clamped Fixed-Point Rate Calculus (`collet-proc::rates`)

All utilization ratios and throughput rates use integer-only arithmetic (`u64` / `u128` intermediates, **zero `f32`/`f64`**), outputting Sovel-refined basis points (`10_000 bps == 100.00%`):

1. **Core & Machine CPU Utilization (`cpu_unit_bps` $\in [0, 10\,000]$):**
   Given consecutive `CoreTicks` samples `prev` and `next`:
   - If `next.total <= prev.total` or `next.busy < prev.busy` (CPU hotplug offline/online cycle or counter reset), return `None` (or `0` bps for idle `next.total == prev.total` with `next.busy == prev.busy`).
   - Otherwise let $\Delta \text{total} = \text{next.total} - \text{prev.total} \ge 1$ and $\Delta \text{busy} = \min(\text{next.busy} - \text{prev.busy},\ \Delta \text{total})$:
     $$\text{cpu\_unit\_bps} = \left\lfloor \frac{\Delta \text{busy} \times 10\,000}{\Delta \text{total}} \right\rfloor \in [0, 10\,000]$$
   - Tri-segment meter shares (`user_bps`, `sys_bps`, `iowait_bps`) are similarly clamped so `user_bps + sys_bps + iowait_bps <= 10_000` is invariant on every frame.

2. **Per-Process CPU Load (`proc_cpu_bps` $\in [0, 10\,000 \times N_{\text{cores}}]$):**
   Given matched `ProcessRef` readings `(prev_ticks, next_ticks)`, kernel `user_hz: NonZeroU64` (`100` on Linux x86\_64), logical core count `n_cores: CoreCount`, and monotonic sample interval `dt_us: PositiveMicros`:
   - Convert $\Delta \text{ticks} = \text{next\_ticks}.\text{saturating\_sub}(\text{prev\_ticks})$ to CPU microseconds $\Delta \text{cpu\_us} = \lfloor \frac{\Delta \text{ticks} \times 1\,000\,000}{\text{user\_hz}} \rfloor$ using `u128` checked multiplication.
   - Compute raw Irix-mode basis points ($10\,000 = 100.00\%$ of **one** core) and clamp at the physical multi-core ceiling $10\,000 \times N_{\text{cores}}$ so jiffy quantization jitter between `CLOCK_MONOTONIC` and `/proc/<pid>/stat` never produces impossible $> 100\% \times N_{\text{cores}}$ spikes:
     $$\text{proc\_cpu\_bps} = \min\!\left(10\,000 \times N_{\text{cores}},\ \left\lfloor \frac{\Delta \text{cpu\_us} \times 10\,000}{\Delta t_{\mu\text{s}}} \right\rfloor\right)$$
   - When `solaris_mode` (`I` key toggle) is enabled in the view layer, display divides by $N_{\text{cores}}$ into `UnitBps` ($[0, 10\,000]$).

3. **Identity-Safe $O(P)$ Merge-Join (`process_rates`):**
   - Both `prev` and `next` `ProcSnapshot`s maintain records sorted strictly by `ProcessRef = (ValidPid, StartTicks)`.
   - `process_rates(prev, next, dt_us)` runs a linear **two-pointer merge scan** in $O(|prev| + |next|)$ time with zero hash allocations. If PID `42` existed at `(42, 700)` in `prev` and was recycled at `(42, 815)` in `next`, the merge scan treats `(42, 700)` as exited and `(42, 815)` as newborn (`rate = None` on its initial tick)—**never** subtracting `700`'s counters from `815`'s!

4. **Why `--summary` Uses a `25 ms` Micro-Delta Window by Default:**
   - `/proc/stat` counters are cumulative since boot. A single read of `/proc/stat` can only compute *boot-lifetime average CPU%*, which is useless for diagnosing an active spike.
   - Meanwhile, `/proc/meminfo`, `/proc/loadavg`, `statvfs`, `/proc/pressure/*` (`avg10`), and process RSS are instantaneous ($< 3.5\text{ ms}$).
   - Therefore, `gauge --summary` reads `(proc_stat_0, proc_io_0)` at $t_0$, performs disk `statvfs` + `meminfo` + `cgroup` parsing during a `25 ms` window (`--sample-ms 25`, overridable with `--sample-ms 0` for `< 4 ms` zero-wait loadavg-only output), and reads `proc_stat_1` at $t_1$—delivering **true instantaneous CPU%** inside a **$< 30\text{ ms}$** total wall-clock budget.

### 2.4 Pressure Stall Information (PSI — `/proc/pressure/{cpu,memory,io}`)

Linux's Pressure Stall Information (Johannes Weiner, Linux 4.20+) measures **resource contention** directly—distinguishing healthy 95% RAM cache utilization from thrashing memory reclaim (`memory some/full`), and distinguishing queued runnable threads (`cpu some`) from storage stalls (`io full`).

- **Format:**
  ```text
  some avg10=0.40 avg60=0.18 avg300=0.05 total=18492014
  full avg10=0.10 avg60=0.04 avg300=0.01 total=4102933
  ```
  (Note: `/proc/pressure/cpu` omits `full` on older kernels or reports `full avg10=0.00` on newer kernels; `collet-proc` models `full: Option<PsiLine>` accordingly.)
- **Zero-Float Fixed-Point Parser:** `parse_psi_avg_bps("0.40")` parses integer whole + two fractional digits directly into `UnitBps` (`40` bps $= 0.40\%$, clamped to `10_000` for `100.00%`), avoiding locale/float drift.
- **Instantaneous Stall Rate Between Ticks:** In live TUI and `--jsonl` streaming modes, `gauge` also computes exact window stall basis points from cumulative microseconds: $\Delta \text{stall\_bps} = \min(10\,000, \lfloor \frac{\Delta \text{total\_us} \times 10\,000}{\Delta t_{\mu\text{s}}} \rfloor)$, exposing sub-second stall bursts before the 10-second `avg10` EWMA reacts.
- **Graceful WSL2 & Custom-Kernel Degradation:** Standard Microsoft WSL2 kernels without `CONFIG_PSI=y` (or kernels booted with `psi=0`) return `ENOENT` or `EOPNOTSUPP` on `/proc/pressure/*`. `bins/gauge` maps this to `PsiReading::Unsupported`:
  - TUI hides the `PSI` header meter line cleanly (reclaiming 1 row for the process table, zero broken `"PSI: N/A"` clutter) and omits PSI from the bottom status summary.
  - `--summary` omits the `psi` line (or prints `psi     unavailable (CONFIG_PSI disabled)` only under `--verbose`).
  - `--json` serializes `"psi": null`.

### 2.5 cgroups v2 & Zero-Coupling Podman Grove / Systemd Attribution

Every process on modern Linux (Ubuntu 22.04+, Fedora, Arch, Debian 12+, Alder Linux, and WSL2 systemd) has a unified cgroup v2 membership line `0::/<segments>` in `/proc/<pid>/cgroup` (with optional trailing `" (deleted)"` stripped).

#### How `gauge` Discovers Podman `groves` With Zero Alder or Socket Coupling

In Alder Linux (`groves-core::spec::CONTRACT`) and standalone Distrobox/Podman setups:
1. Rootless Podman places each container inside a delegated systemd user scope such as:
   `/user.slice/user-1000.slice/user@1000.service/user.slice/libpod-<container_id>.scope` (plus optional inner sub-cgroups `/container` or nested app scopes).
2. Every grove created by Alder `groves` (or Distrobox) runs with `--pid host` and injects `CONTAINER_ID=<grove_name>` and `container=podman` into the container entrypoint's environment (`/proc/<leader_pid>/environ`).
3. **Memoized Single-Read Discovery (Zero D-Bus, Zero Podman Socket):**
   - Whenever `bins/gauge` encounters a new `libpod-*.scope` (or `grove-*.scope`) cgroup path prefix not yet in its in-memory `CgroupHintCache`, it reads `/proc/<pid>/environ` **at most once** for the earliest-`StartTicks` accessible process in that scope, extracting `CONTAINER_ID` (if present and valid UTF-8 identifier, sanitized via `collet-term::sanitize`).
   - That `(CgroupPath, leader: ProcessRef) -> GroveHint` mapping is cached for the lifetime of `leader` (`O(1)` lookup on all subsequent 1 Hz ticks) and passed as pure data `&[GroveHint]` into `collet-proc::attribute`.

#### Pure Hierarchical Classifier & Deepest-Prefix Partition (`collet-proc::attribute`)

`collet-proc` classifies every process into a total, mutually exclusive `GroupKey`:

```rust
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GroupKey {
    /// Named Alder Grove or Distrobox rootless container (e.g., `alder-dev`, `work-wsl`).
    Grove(String),
    /// Standard OCI container without grove metadata (`podman:<8hex>`, `docker:<8hex>`, `lxc:<name>`).
    Container { runtime: ContainerRuntime, id: String },
    /// Freedesktop / systemd XDG application scope/service (`app-*-<app_id>-*.scope`, `\xNN` unescaped).
    App(String),
    /// Systemd service or user session unit (`systemd-journald.service`, `tmux-spawn-*.scope`).
    Unit(String),
    /// Uncategorized host user processes, `init.scope`, and kernel threads.
    Host,
}
```

- **Deepest-Prefix Precedence Rule (Matching `alder-proc` PS1):** If an application (`app-flatpak-...scope`) or sub-service is spawned *inside* a grove's cgroup subtree (`/user.slice/.../libpod-<id>.scope/...`), the enclosing grove's `GroveHint` (or deepest explicit container scope) takes precedence over generic unit classification so every process running inside a grove rolls up into that grove's totals.
- **Exact Partition & Conservation:** Every `ProcessRef` in a `ProcSnapshot` belongs to **exactly one** `GroupKey`. Consequently, in `G` (**Group-by-Grove / Cgroup Rollup**) mode:
  $$\sum_{g \in \text{Groups}} g.\text{process\_count} = |\text{Snapshot}|,\qquad \sum_{g \in \text{Groups}} g.\text{rss\_bytes} = \text{Snapshot}.\text{total\_rss\_bytes}$$
- **Dual Accounting Honesty (Process Sum vs Kernel Cgroup Controller):** For each active `Grove` or `Container` cgroup path, `bins/gauge` also reads `/sys/fs/cgroup/<path>/{memory.current,memory.max,cpu.stat,pids.current}` when readable. In `G` rollup rows and `--json`, process-summed RSS (`rss_bytes`) and kernel cgroup accounting (`cgroup_memory_current_bytes`, which includes page cache and kernel slab charged to the container) are kept as distinct typed fields—never silently conflated.

### 2.6 Temporal-Causality & Cycle-Safe Process Tree Projection (`F5`)

Because `/proc` is scanned directory-by-directory without freezing the kernel scheduler, raw `(pid -> ppid)` edges observed in a single scan are **not guaranteed to form a tree**:
1. A parent may exit mid-scan before its child is reparented to PID 1 / subreaper (`dangling ppid`).
2. A parent PID `A` may exit, be reaped, and be **recycled** by a younger process `A'` (`A'.start_ticks > B.start_ticks`) before `B`'s `stat` is read (`imposter parent`).
3. Under synthetic/adversarial `/proc` fixtures—or theoretical same-jiffy (`10 ms`) PID wrap-around races—two or more records could exhibit a self-loop (`A.ppid == A.pid`) or cycle (`A -> B -> A`).

**Algorithm (`collet-proc::tree::build_forest`, $O(P \log P)$ Deterministic, Total, Termination-Guaranteed):**

1. **Unique PID Candidate Lookup:** Index live snapshot records by `ValidPid` (if a non-atomic scan somehow observed two distinct `StartTicks` for the same `ValidPid`, deduplicate at `ProcSnapshot::new` by retaining the newer `StartTicks`, guaranteeing at most one live record per `ValidPid`).
2. **Temporal Causality Filter:** For each process $c$, candidate parent $p = \text{by\_pid}(c.\text{ppid})$ is accepted as a tentative parent **if and only if**:
   $$p.\text{pid} \ne c.\text{pid} \quad \land \quad p.\text{start\_ticks} \le c.\text{start\_ticks}$$
   Any edge where $p.\text{start\_ticks} > c.\text{start\_ticks}$ is **severed immediately**: a parent cannot be born strictly after its child in monotonic `CLOCK_BOOTTIME` ticks, so $p$ is provably a recycled PID imposter!
3. **3-Color Same-Tick Cycle Severing:** Notice that strict inequality $p.\text{start\_ticks} < c.\text{start\_ticks}$ already forbids cycles across distinct ticks; a cycle can only exist among nodes sharing the **exact same** `start_ticks` jiffy. Run a deterministic iterative 3-color (`Unvisited`, `Visiting`, `Visited`) traversal in ascending `ProcessRef` order over the `parent` pointers (`indegree <= 1` functional graph): any pointer reaching a `Visiting` node is severed (`parent = None`), promoting that cycle's least `ProcessRef` to a forest root in $O(P)$ time.
4. **Sibling Sort & Iterative Bounded Flatten:** Within every parent (and at the root level), sort children by the active sort key (default: descending subtree/node `CPU%`, tie-broken by ascending `ProcessRef`). Flatten iteratively with an explicit work-stack (zero recursion stack-overflow hazard, enforcing `tauten` `max_nesting_depth = 4`), emitting `TreeRow { process: ProcessRef, depth: u16, connector: TreeConnector }` (`├─ `, `└─ `, `│  `).

### 2.7 Process, PGID & Cgroup v2 Signaling (`pidfd` + `cgroup.kill`)

For a single process and for each member of a process group, `gauge` verifies the identity of the target on a `pidfd` before it signals, using `rustix` (`#![forbid(unsafe_code)]`). Under the two premises stated in item 1 below, a recycled PID is not signalled. The third granularity, `cgroup.kill`, goes by path and checks no process identity:

```mermaid
sequenceDiagram
    participant U as User (k / F9 -> Enter)
    participant R as collet-proc Reducer (Pure)
    participant E as bins/gauge Edge (rustix)
    participant K as Linux Kernel (pidfd & procfs)

    U->>R: Confirm Signal(ProcessRef { pid, start_ticks }, sig)
    R->>E: GaugeEffect::SendSignal { target, sig }
    E->>K: 1. fd = pidfd_open(pid, 0)
    alt ESRCH (process already reaped)
        K-->>E: Errno::SRCH
        E-->>R: SignalResult::Gone (0 signals sent)
    else Opened pinned task handle fd
        K-->>E: OwnedFd (pinned to kernel struct pid)
        E->>K: 2. read /proc/<pid>/stat -> live_start_ticks
        E->>K: 3. read /proc/self/fdinfo/<fd> -> fd_pid
        alt live_start_ticks != target.start_ticks OR fd_pid != target.pid
            E->>K: close(fd)
            E-->>R: SignalResult::Gone (PID recycled; aborted safely!)
        else Identity & handle verified
            E->>K: 4. pidfd_send_signal(fd, sig)
            K-->>E: Ok / ESRCH / EPERM
            E-->>R: SignalResult::{Sent, Gone, PermissionDenied}
        end
    end
```

1. **What Each Verification Step Contributes, and the Premises:**
   - `pidfd_open(pid, 0)` (Linux 5.3+, WSL2 5.15+/6.6+) acquires an `OwnedFd` bound to the kernel `struct pid`. The kernel does not retarget it: after the process exits and is reaped, `fd` refers to nobody. Everything below relies on this.
   - What if `target` was recycled *before* `pidfd_open` ran? Step 2 reads `/proc/<pid>/stat` while `fd` is open and verifies `live_start_ticks == target.start_ticks`. This is the check that keeps a signal from an impostor.
   - What if `pidfd_open` opened $P_1$ and $P_1$ exited and was reaped before Step 4? The signal cannot reach whoever holds `<pid>` next, because `fd` does not retarget: `pidfd_send_signal` returns `ESRCH`. Step 3 reads `/proc/self/fdinfo/<fd>`, which reports `Pid: -1` (or `0`) once $P_1$ is reaped, and aborts earlier with the same `Gone`. Step 3 is **defence in depth**: it does not change who is signalled.
   - **Premise 1, not closed by these steps:** a PID is not reused within the `USER_HZ` tick (10 ms) in which its previous holder *started*. If $P_1$ started in tick $T$, exited, and $P_2$ took `<pid>` in the same tick $T$ before `pidfd_open`, then `fd` is bound to $P_2$, `start_ticks` and `fdinfo` both match, and $P_2$ is signalled. `(pid, start_ticks)` cannot tell the two lifetimes apart. By default Linux hands out PIDs cyclically, so the PID range of the namespace would have to wrap within one tick; a process privileged over the namespace can also choose the next PID directly.
   - **Premise 2:** `target` was read from a live process. This is so for a row confirmed in the TUI. `gauge signal --stdin-jsonl` and `--start-ticks` take the pair from the caller, and a pair that names nobody yet can match a process that starts later.
   - `models/relational/PidfdSignal.als` takes the first bullet as given, checks the two after it against a process table that may change between any two syscalls, within the bounds stated in the file, and shows what happens without each premise. It is a model of the protocol, not a test of the binary, and it does not cover `cgroup.kill`.
2. **Supported Signals (`SignalKind`):**
   - `SIGTERM` (`15`, default polite termination), `SIGKILL` (`9`, force kill), `SIGINT` (`2`, interrupt), `SIGHUP` (`1`, reload config), `SIGSTOP` (`19`, pause execution), `SIGCONT` (`18`, resume execution), `SIGUSR1` (`10`), `SIGUSR2` (`12`).
3. **Process Group Delivery (`SignalScope::ProcessGroup { pgid }`):**
   - Rather than calling raw `kill(-pgid, sig)` (which blindly signals any task currently in `pgid` without `StartTicks` verification), `bins/gauge` enumerates the snapshot's live `ProcessRef` members with `pgrp == pgid` and delivers `sig` to each member individually via the 3-step `pidfd` protocol, reporting `(sent_count, gone_count)`.
4. **Atomic Grove / Cgroup v2 Teardown (`SignalScope::CgroupKill { path }` on Linux 5.14+):**
   - Fork-bombs or parallel compiler trees inside a grove/container can `fork()` faster than userspace `/proc` iteration. Linux 5.14+ provides `/sys/fs/cgroup/<path>/cgroup.kill`: writing `"1\n"` acquires `css_set_lock` in kernel space and atomically delivers `SIGKILL` to every task in the cgroup hierarchy.
   - **Pure Safety Guard (`collet-proc::signal::validate_cgroup_kill`):** Static domain invariant rejects protected system slices (`/`, `/init.scope`, `/system.slice`, `/user.slice`, `/user.slice/user-<uid>.slice`, `/user.slice/user-<uid>.slice/user@<uid>.service`, `machine.slice` root)—permitting `cgroup.kill` **only** on leaf container scopes (`libpod-*.scope`, `docker-*.scope`, `grove-*.scope`) or explicit leaf `app-*` / service sub-cgroups at depth $\ge 3$.
   - **Graceful Kernel `< 5.14` Fallback:** If `cgroup.kill` returns `ENOENT` or `EACCES`, `bins/gauge` falls back to 3-step `pidfd` `SIGKILL` across all verified `ProcessRef` members attributed to that cgroup.

### 2.8 Clean Extension Seam for Listening Sockets & Ports (`collet-proc::net`)

To ensure a future **Ports / Listening Sockets** tab (`F6` / `gauge --ports`) lands cleanly without refactoring `collet-proc` or adding network libraries:

1. **Pure `/proc/net/{tcp,tcp6,udp,udp6}` Hex Parser (`collet-proc::parse::net_sockets`):**
   - Parses kernel socket tables (`sl`, `local_address:port` little-endian hex words, `rem_address:port`, `st` state e.g. `0A` = `TCP_LISTEN` / `07` = `UDP_CLOSE`, `uid`, `inode: u64`) with **zero** `libc::getaddrinfo`, zero DNS lookups, and zero `"net"` effects (`effects = []` preserved!).
2. **Lazy Inode $\to$ `ProcessRef` Join Trait (`SocketOwnerMap`):**
   - `collet-proc` defines a pure join `join_listening_sockets(sockets: &[RawKernelSocket], inode_owners: &BTreeMap<u64, ProcessRef>) -> Vec<BoundPortRow>`.
   - `bins/gauge` only walks `/proc/<pid>/fd/*` (`readlink` matching `socket:[<inode>]`, bracketed by `start_ticks` pre/post verification) when the Ports tab or `--ports` flag is active—keeping default process-view `fd/` syscall overhead at **zero**.

---

## 3. Interactive UX, Keybinding Contract & Visual Mocks

The visual layout, column order, semantic token usage, and status bar match the interactive Tier 1 contract study at [**`collet-dev.github.io` (`#panel-gauge`)**](https://collet-dev.github.io/) word-for-word.

### 3.1 Live `AltScreen` Observatory + Inline `k`/`F9` Signal Bar

Rendered via `collet-tui` (`SurfaceMode::AltScreen`, `DECSET 2026` synchronized updates, `collet-term::SemanticTokens` where `focus` Brass `#E3A54B` / Alder Copper `#EDA06E` highlights only the active cursor row, high-CPU hot values $> 25\%$, and active confirmation chip):

```text
 gauge — linux 6.12.9 · alder-workstation (grove: alder-dev) · 1.0s sample
 CPU 0 [████████░░░░░░░░░░░░░░░░░]  23.0%   CPU 2 [█████░░░░░░░░░░░░░░░░░░░░]  14.1%
 CPU 1 [█████████████████░░░░░░░░]  51.2%   CPU 3 [████████████░░░░░░░░░░░░░]  35.4%
 MEM   [██████████░░░░░░░░░░░░░░░] 12.1G / 32.0G (cache 8.4G · zram 0B)
 PSI   [█░░░░░░░░░░░░░░░░░░░░░░░░] cpu 0.4% · mem 0.0% · io 0.1%
   PID USER     GROVE / CGROUP     CPU% ▼    MEM    IO/s COMMAND
  1840 tarek    alder-dev             4.1   218M    1.8M cargo test --workspace --locked
▶ 1842 tarek    alder-dev            44.2  1.39G   14.2M ├─ rustc --crate-name collet_proc --edition=2024
  2109 tarek    alder-dev            28.6   890M    0.4M └─ lake build Collet.Proc
   904 tarek    host                  6.4   312M    0.2M strop ~/workspace/collet
   918 tarek    host                  5.2   640M    0.1M └─ rust-analyzer --stdio
  1512 tarek    work-wsl              3.1   164M    0.0M podman machine --rootless
   412 tarek    host                  1.4    42M    0.0M tmux: server (3 sessions)
   429 tarek    host                  0.6    18M    0.0M └─ bash (libstride.so loaded)
  2290 tarek    host                  0.4     9M    0.0M    └─ gauge
   102 root     systemd               0.3    28M    0.0M /usr/lib/systemd/systemd-journald
 SIGNAL ▶ PID 1842 (start 948120 · rustc) │ [15 TERM]  9 KILL  2 INT  1 HUP  19 STOP  p PGID  │ Enter send · Esc cancel
 / filter  F5 tree  G groves  g my-grove  H threads  P/M/I sort  k/F9 signal  Enter inspect  Space freeze │ 148 tasks · 4 groves · 0.34 ms
```

**Responsive High-Core-Count Header Scaling:**
- `1..=4` logical CPUs: 1 or 2 meter columns showing every core + `MEM` + `PSI` ($\le 6$ header rows).
- `5..=16` logical CPUs: 2 or 4 meter columns ($\le 6$ header rows).
- `17+` logical CPUs (e.g., 32–128 thread workstations): Compact aggregate `CPU AVG` + 4 quartile/top-busy core summary bars by default (superseded by the per-core band of ADR-0005), guaranteeing header meters never consume more than $25\%$ of `viewport.rows`.

### 3.2 `G` Group-by-Grove / Cgroup v2 Rollup View & `Enter` Process Inspector

Pressing `G` collapses processes into hierarchical `GroupKey` rows sorted by summed `CPU%` (or active sort column); pressing `Enter` or `→` on a group expands its member processes inline, while pressing `Enter` on a process opens the bottom **Process Inspector** drawer (triggering lazy single-PID `smaps_rollup` + `fd` count reads):

```text
   TASKS KIND      GROVE / CGROUP          CPU% ▼   RSS SUM   CG.MEM / MAX    IO/s TOP COMMAND
▶  3     grove     alder-dev                 76.9     2.49G    3.12G / max   16.4M rustc --crate-name collet_proc
   1     grove     work-wsl                   3.1      164M     240M / 8.0G   0.0M podman machine --rootless
   6     host      host (user.slice)         14.0     1.02G        — / max    0.3M strop ~/workspace/collet
  38     unit      systemd (system.slice)     0.8      412M    1.05G / max    0.1M systemd-journald
───────────────────────────────────────── INSPECTOR · PID 1842 (start_ticks 948120) ─────────────────────────────────────────
 cmdline  rustc --crate-name collet_proc --edition=2024 crates/collet-proc/src/lib.rs --crate-type lib -C opt-level=3
 identity pid 1842 · ppid 1840 (cargo) · pgid 1840 · uid 1000 (tarek) · state R (running) · nice 0 · threads 8 · open fds 27
 cgroup   /user.slice/user-1000.slice/user@1000.service/user.slice/libpod-8f3c1a9e.scope (grove: alder-dev · cpuset 0-15)
 memory   rss 1.39 GiB · pss 1.31 GiB · private_dirty 1.28 GiB · shared 112 MiB · swap 0 B · vsize 4.82 GiB
 cpu/io   cpu 44.2% (total 18.42s) · read 14.2 MiB/s (cum 412 MiB) · write 1.1 MiB/s (cum 89 MiB) · cwd /home/tarek/Projects/collet
```

### 3.3 `--summary` One-Shot Terminal Mode (`gauge --summary`)

Matches `collet-dev.github.io`'s 6-line contract (`<30 ms` with default 25 ms CPU delta, `<4 ms` with `--sample-ms 0`; respects `NO_COLOR`; omits `psi` or `groves` lines cleanly when absent on vanilla hosts):

```text
$ gauge --summary
host    alder-workstation (Linux 6.12.9 · x86_64 · up 4d 11h 22m)
cpu     30.9% avg (user 25.1% · sys 4.8% · io 1.0%) · load 1.42 1.18 0.96
mem     12.1 GiB / 32.0 GiB (37.8%) · swap 0 B / 8.0 GiB · zram ok
disk    / 184 GiB / 512 GiB (35.9%) · /home 92 GiB / 1.0 TiB (9.2%)
psi     cpu some 0.4% · mem some 0.0% · io some 0.1%
groves  alder-dev (3 procs · 2.5G) · work-wsl (1 proc · 164M)
```

### 3.4 Complete Keybinding & CLI Contract

| Key(s) | Action (`GaugeEvent` $\to$ Pure `GaugeState` Transition) |
| :--- | :--- |
| `↑` / `↓`, `Ctrl-P` / `Ctrl-N`, Wheel | Move selection cursor up / down (selection tracks `ProcessRef`, staying pinned to the same process across resorts!) |
| `PgUp` / `PgDn`, `Ctrl-U` / `Ctrl-D`, `Home` / `End` | Page scroll & jump to top/bottom of visible rows |
| `/` | Focus live incremental substring filter bar (matches `command`, `comm`, `user`, `grove/cgroup`, or decimal `PID`; `Enter` commits, `Esc` clears) |
| `P` / `M` / `I` / `N` / `T` | Sort by `CPU%` (`P`), `MEM` (`M`), `IO/s` (`I`), `PID` (`N`), or `TIME+` (`T`); `r` reverses sort direction |
| `t` / `F5` | Open `Tree` (cycle-safe parent-child hierarchy with `├─ ` / `└─ ` box connectors). `Esc` or `p` returns to Procs, `Tab` steps through the views ([ADR-0005](../decisions/0005-gauge-views-core-band-next-keys.md)) |
| `C` | Hide or show the per-core band (ADR-0005) |
| `G` | Toggle **Group-by-Grove / Cgroup v2 Rollup** mode (collapsing groves, containers, app scopes, and units with summed CPU/RSS/IO) |
| `g` | Toggle **Current Grove / Scope Filter** (isolates active `$CONTAINER_ID` grove when inside a grove, or selected row's `GroupKey` on host) |
| `H` | Toggle user-space thread (`TID`) expansion (`/proc/<pid>/task/<tid>`) |
| `K` | Toggle kernel threads visibility (`[kthreadd]` children, hidden by default for signal-to-noise clarity) |
| `k` or `F9` | Open inline **Race-Free Signal Confirmation Bar** for selected `ProcessRef` (`←`/`→` or digit shortcuts select signal/scope; **`Enter` required** to dispatch via `pidfd`; `Esc` cancels) |
| `Enter` (when signal bar closed) | Toggle **Process Inspector** drawer for selected `ProcessRef` (or expand/collapse selected group in `G` mode) |
| `Space` | Freeze / unfreeze live display updates (`[FROZEN]` badge in header; navigation, `/`, sort, and `Enter` inspector remain 100% interactive on the frozen snapshot!) |
| `+` / `-` | Adjust sample interval (`250 ms`, `500 ms`, `1000 ms` default, `2000 ms`, `5000 ms`) |
| `I` (Shift+I) | Toggle Irix (`100% = 1 core`, default) vs Solaris (`100% = all cores`) CPU% scaling |
| `?` / `F1`, `q` / `F10` / `Ctrl-C` | Toggle compact keybind help overlay / clean exit restoring `termios` via `TtyGuard` |

> **Why `k` Opens Signal Confirmation (Matching `htop`):** Preserving `htop`'s muscle-memory `k` / `F9` binding for process signaling eliminates friction when retiring `htop`. Because `k` opens a non-destructive inline confirmation bar (cancelable with `Esc`, dispatching only on explicit `Enter`), an accidental `k` press by a Vim user never harms a process, while `↑`/`↓` and `Ctrl-P`/`Ctrl-N` provide immediate vertical navigation.

**CLI Invocation Modes:**
- `gauge` — Interactive `AltScreen` observatory on `/dev/tty` (if `stdout` is piped without `--summary`, defaults cleanly to `gauge --json` single snapshot!).
- `gauge --summary [--sample-ms 25]` — One-shot 6-line human summary on TTY (or `gauge.summary.v1` JSON if `--json` is passed).
- `gauge --json [--sample-ms 100]` — Deterministic `gauge.snapshot.v1` JSON envelope on `stdout`.
- `gauge --jsonl [-i 1000] [-n COUNT]` — Streaming newline-delimited `gauge.snapshot.v1` envelopes on `stdout` every `i` ms (stops cleanly after `COUNT` frames or `SIGINT`/`EPIPE`).
- View pre-selectors: `--filter <QUERY>`, `--grove <NAME>`, `--tree`, `--group-by-grove`, `--sort <cpu|mem|io|pid|grove>`, `--threads`.

---

## 4. Schema-Locked `--json` / `--jsonl` Contract (`collet-schema` + `TAU-P001`)

Per [RFC-0001 §3.2](0001-monorepo-architecture.md#32-collet-schema-tier-0--schema-locked---json----jsonl-contract), `gauge` emits zero IEEE-754 floating-point values on the wire, orders all maps/collections deterministically (`BTreeMap` / canonical sort keys), locks every payload struct with `#[tauten::persisted]` in `tauten-persisted.lock` (`TAU-P001`), and keeps every struct within `tauten.v2.toml`'s `max_struct_fields = 12` budget.

### 4.1 Persisted Wire ADTs (`crates/collet-proc/src/schema.rs`)

```rust
use collet_schema::{JsonEnvelope, ToolName};
use serde::{Deserialize, Serialize};

/// Wire kind discriminator for full process + machine snapshots (`gauge --json` / `gauge --jsonl`).
pub const KIND_SNAPSHOT_V1: &str = "gauge.snapshot.v1";
/// Wire kind discriminator for compact one-shot summaries (`gauge --summary --json`).
pub const KIND_SUMMARY_V1: &str = "gauge.summary.v1";

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GaugeSnapshotV1 {
    pub sample_window_ms: u64,
    pub host: HostWireV1,
    pub cpu: MachineCpuWireV1,
    pub memory: MemoryWireV1,
    pub disk_io: Option<DiskIoWireV1>,
    pub psi: Option<PsiWireV1>,
    pub groups: Vec<GroupRollupWireV1>,
    pub processes: Vec<ProcessWireV1>,
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GaugeSummaryV1 {
    pub sample_window_ms: u64,
    pub host: HostWireV1,
    pub cpu: MachineCpuWireV1,
    pub memory: MemoryWireV1,
    pub filesystems: Vec<MountUsageWireV1>,
    pub psi: Option<PsiWireV1>,
    pub groups: Vec<GroupRollupWireV1>,
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostWireV1 {
    pub hostname: String,
    pub kernel_release: String,
    pub arch: String,
    pub uptime_ms: u64,
    pub logical_cpus: u32,
    pub active_grove: Option<String>,
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineCpuWireV1 {
    pub total_bps: Option<u64>,          // 0..=10_000 (10_000 == 100.00%)
    pub user_bps: Option<u64>,           // 0..=10_000
    pub sys_bps: Option<u64>,            // 0..=10_000
    pub iowait_bps: Option<u64>,         // 0..=10_000
    pub per_core_bps: Vec<Option<u64>>,  // Indexed 0..logical_cpus
    pub freq_mhz: Option<u32>,
    pub temp_mdeg_c: Option<i32>,        // -40_000..=150_000 millidegrees C
    pub loadavg_x100: [u64; 3],          // [1m, 5m, 15m] * 100 (e.g. 1.42 -> 142)
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryWireV1 {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub used_kib: u64,
    pub used_bps: u64,                   // 0..=10_000
    pub cache_bytes: u64,
    pub swap_total_bytes: Option<u64>,
    pub swap_used_bytes: Option<u64>,
    pub zram_stored_bytes: Option<u64>,
    pub zram_compressed_bytes: Option<u64>,
}

#[tauten::persisted]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskIoWireV1 {
    pub read_bytes_total: u64,
    pub write_bytes_total: u64,
    pub read_bytes_per_sec: Option<u64>,
    pub write_bytes_per_sec: Option<u64>,
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MountUsageWireV1 {
    pub mount_point: String,
    pub fs_type: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub used_bps: u64,                   // 0..=10_000
}

#[tauten::persisted]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PsiResourceWireV1 {
    pub some_avg10_bps: u64,             // 0..=10_000
    pub some_avg60_bps: u64,             // 0..=10_000
    pub full_avg10_bps: Option<u64>,     // None when kernel omits `full` on cpu
    pub some_total_ms: u64,
}

#[tauten::persisted]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PsiWireV1 {
    pub cpu: Option<PsiResourceWireV1>,
    pub memory: Option<PsiResourceWireV1>,
    pub io: Option<PsiResourceWireV1>,
}

#[tauten::persisted]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupKindWireV1 {
    Grove,
    Container,
    App,
    Unit,
    Host,
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupRollupWireV1 {
    pub kind: GroupKindWireV1,
    pub name: String,
    pub cgroup_path: String,
    pub process_count: u32,
    pub cpu_bps: Option<u64>,            // 10_000 == 100.00% of one core
    pub rss_bytes: u64,
    pub rss_kib: u64,
    pub io_read_bytes_per_sec: Option<u64>,
    pub io_write_bytes_per_sec: Option<u64>,
    pub cgroup_memory_current_bytes: Option<u64>,
    pub cgroup_memory_max_bytes: Option<u64>,
}

#[tauten::persisted]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStateWireV1 {
    Running,
    Sleeping,
    DiskSleep,
    Stopped,
    TracingStop,
    Zombie,
    Idle,
    Other,
}

#[tauten::persisted]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessMetricsWireV1 {
    pub cpu_bps: Option<u64>,            // 0..=10_000 * logical_cpus
    pub cpu_time_ms: u64,
    pub rss_bytes: u64,
    pub rss_kib: u64,
    pub shared_bytes: u64,
    pub swap_bytes: Option<u64>,
    pub io_read_bytes_per_sec: Option<u64>,
    pub io_write_bytes_per_sec: Option<u64>,
}

#[tauten::persisted]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessWireV1 {
    pub pid: u32,
    pub start_ticks: u64,
    pub ppid: Option<u32>,
    pub pgid: u32,
    pub uid: u32,
    pub user: String,
    pub state: TaskStateWireV1,
    pub threads: u32,
    pub group_kind: GroupKindWireV1,
    pub group_name: String,
    pub metrics: ProcessMetricsWireV1,
    pub command: String,
}
```

### 4.2 Example Canonical Envelope (`gauge --summary --json`)

```json
{
  "schema_version": 1,
  "tool": "gauge",
  "kind": "gauge.summary.v1",
  "generated_at_unix_ms": 1798639996000,
  "data": {
    "sample_window_ms": 25,
    "host": {
      "hostname": "alder-workstation",
      "kernel_release": "6.12.9",
      "arch": "x86_64",
      "uptime_ms": 386520000,
      "logical_cpus": 16,
      "active_grove": "alder-dev"
    },
    "cpu": {
      "total_bps": 3090,
      "user_bps": 2510,
      "sys_bps": 480,
      "iowait_bps": 100,
      "per_core_bps": [2300, 5120, 1410, 3540],
      "freq_mhz": 4150,
      "temp_mdeg_c": 54000,
      "loadavg_x100": [142, 118, 96]
    },
    "memory": {
      "total_bytes": 34359738368,
      "available_bytes": 21367462298,
      "used_bytes": 12992276070,
      "used_kib": 12687769,
      "used_bps": 3781,
      "cache_bytes": 9019431321,
      "swap_total_bytes": 8589934592,
      "swap_used_bytes": 0,
      "zram_stored_bytes": 0,
      "zram_compressed_bytes": 0
    },
    "filesystems": [
      {
        "mount_point": "/",
        "fs_type": "btrfs",
        "total_bytes": 549755813888,
        "used_bytes": 197568495616,
        "available_bytes": 352187318272,
        "used_bps": 3593
      }
    ],
    "psi": {
      "cpu": { "some_avg10_bps": 40, "some_avg60_bps": 18, "full_avg10_bps": null, "some_total_ms": 18492 },
      "memory": { "some_avg10_bps": 0, "some_avg60_bps": 0, "full_avg10_bps": 0, "some_total_ms": 120 },
      "io": { "some_avg10_bps": 10, "some_avg60_bps": 4, "full_avg10_bps": 2, "some_total_ms": 4102 }
    },
    "groups": [
      {
        "kind": "grove",
        "name": "alder-dev",
        "cgroup_path": "/user.slice/user-1000.slice/user@1000.service/user.slice/libpod-8f3c1a9e.scope",
        "process_count": 3,
        "cpu_bps": 7690,
        "rss_bytes": 2673868800,
        "rss_kib": 2611200,
        "io_read_bytes_per_sec": 16777216,
        "io_write_bytes_per_sec": 419430,
        "cgroup_memory_current_bytes": 3350074163,
        "cgroup_memory_max_bytes": null
      }
    ]
  }
}
```

---

## 5. Latency, Memory & Packaging Budgets

Measured on target Linux `x86_64` and WSL2 workstations (`500` active tasks, `16` logical CPUs, `120x40` terminal viewport):

| Metric | Hard Budget | Engineering Mechanism Enforcing Budget |
| :--- | :--- | :--- |
| **Cold start to first TTY frame (`gauge`)** | **$< 8.0\text{ ms}$** Linux / **$< 12.0\text{ ms}$** WSL2 | Static `musl` binary (`0` shared-lib relocations), single initial `/proc` scan (`rate = None` on frame 0, first rate delta scheduled at $+250\text{ ms}$ bootstrap tick then $1.0\text{ s}$ cadence). |
| **One-shot `gauge --summary` compute** | **$< 4.0\text{ ms}$** CPU ($< 30\text{ ms}$ wall w/ 25 ms delta) | Single reusable 16 KiB scratch buffer for `/proc/<pid>/{stat,statm,cgroup}`; skips `/proc/<pid>/io`, `smaps_rollup`, and `fd/` during `--summary`. |
| **Per-sample `/proc` + cgroup + PSI scan** | **$< 1.5\text{ ms/sample}$** ($< 0.15\%$ of 1 core @ 1 Hz) | `openat` + `read` into pre-allocated buffer (zero per-file `String` heap allocation before parse); memoized `/etc/passwd` and `CgroupHintCache`; lazy inspector-only `smaps_rollup` & `fd` count. |
| **Pure reducer + `CellGrid` diff render** | **$< 400\ \mu\text{s/frame}$** (`< 0.4 ms`) | $O(P)$ two-pointer rate join, viewport-clamped row painting (paints only visible `viewport.rows` cells, not all $P$ rows), row-damage `DECSET 2026` single `write_all` flush. |
| **UI-only keystroke latency (`/`, cursor, sort)** | **$< 150\ \mu\text{s}$** | Pure `GaugeState` transition re-projects the cached current snapshot without touching `/proc` or `/sys`. |
| **Steady-state Resident Memory (RSS)** | **$\le 4.0\text{ MiB}$** | Retains strictly two `ProcSnapshot` buffers (`prev`, `curr`, swapped in place) and two `CellGrid` buffers (`prev_frame`, `next_frame`); zero history accumulation. |
| **Static `x86_64-unknown-linux-musl` binary** | **$\le 1.2\text{ MiB}$** stripped | Zero `ratatui`/`crossterm`/`sysinfo`/`tokio`/`clap_derive` bloat; hand-written CLI flag parser; `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`. |

---

## 6. Crate & Tauten 2.1 (`v2.1.0`) Architectural Boundaries

```mermaid
flowchart LR
    subgraph Pure["crates/collet-proc (Tier 2 · effects = [] · #![forbid(unsafe_code)])"]
        TY["types.rs (#[tauten::refined] quantities & ProcessRef)"]
        PA["parse.rs (Total /proc, cgroup v2, PSI & socket parsers)"]
        RA["rates.rs (Monotonic clamped u128 fixed-point rate engine)"]
        AT["attribute.rs (Deepest-prefix Grove / Container / Unit partition)"]
        TR["tree.rs (Temporal-causality + 3-color cycle-free forest)"]
        SG["signal.rs (Signal bar reducer & protected-cgroup guard)"]
        ST["state.rs + view.rs (Pure GaugeState reducer & CellGrid/Summary views)"]
        SC["schema.rs (#[tauten::persisted] SnapshotV1 & SummaryV1)"]
    end

    subgraph Edge["bins/gauge (Tier 4 · effects = [fs.read, fs.write, clock, env, process])"]
        MA["main.rs (#[tauten::startup] strict caps & CLI mode dispatch)"]
        PF["procfs.rs (Scratch-buf /proc+/sys reader, GroveHintCache, lazy inspector)"]
        FD["pidfd.rs (rustix pidfd_open + stat + fdinfo verifier & cgroup.kill)"]
        LP["loop.rs (Zero-thread poll over collet-tty + sample timer)"]
    end

    MA --> LP
    LP --> PF
    LP --> FD
    PF --> PA
    PF --> TY
    LP --> ST
    LP --> SC
    ST --> RA
    ST --> AT
    ST --> TR
    ST --> SG
```

### 6.1 Module Inventory & SLOC Budgets ($\le 500$ Prod SLOC per File)

| File | Component | Effects | Est. Prod SLOC | Responsibility & Invariants |
| :--- | :--- | :--- | :---: | :--- |
| `crates/collet-proc/src/types.rs` | `collet_proc` | `[]` | ~180 | Sovel `#[tauten::refined]` `UnitBps`, `CoreCount`, `PositiveMicros`, `ValidPid`; `StartTicks`, `ProcessRef`, `CgroupPath`, checked quantity wrappers. |
| `crates/collet-proc/src/parse.rs` | `collet_proc` | `[]` | ~380 | Total parsers for `/proc/<pid>/{stat,statm,status,io,cgroup,cmdline,smaps_rollup}`, `/proc/{stat,meminfo,loadavg,uptime,diskstats}`, PSI, cgroup v2, zram, `/etc/passwd`. |
| `crates/collet-proc/src/net.rs` | `collet_proc` | `[]` | ~140 | Extension seam: pure `/proc/net/{tcp,tcp6,udp,udp6}` hex socket parser + `join_listening_sockets` inode-to-`ProcessRef` join. |
| `crates/collet-proc/src/rates.rs` | `collet_proc` | `[]` | ~190 | `cpu_unit_bps`, `proc_cpu_bps`, `byte_rate_per_sec`, $O(P)$ sorted `ProcessRef` merge-join `process_rates`, `group_rates`. |
| `crates/collet-proc/src/attribute.rs` | `collet_proc` | `[]` | ~220 | `GroupKey`, `GroveHint`, systemd `\xNN` unescaper, `classify_cgroup`, deepest-prefix `attribute_snapshot` & group usage rollups. |
| `crates/collet-proc/src/tree.rs` | `collet_proc` | `[]` | ~210 | Temporal-causality filter (`parent.start <= child.start`), iterative 3-color cycle breaker, deterministic `flatten_forest` with connectors. |
| `crates/collet-proc/src/signal.rs` | `collet_proc` | `[]` | ~150 | `SignalKind`, `SignalScope`, `SignalBarState`, `verify_signal_target` pure decision predicate, `validate_cgroup_kill` slice protection guard. |
| `crates/collet-proc/src/state.rs` | `collet_proc` | `[]` | ~320 | `GaugeState` ($\le 12$ fields), `GaugeEvent`, `GaugeEffect`, pure `step`, `ProcessRef`-pinned selection tracking across sorts & filters. |
| `crates/collet-proc/src/view.rs` | `collet_proc` | `[]` | ~390 | Read-only `render_alt_screen` (`CellGrid` meters, table, `G` rollup, `Enter` inspector, `k` signal bar) & `format_summary` (`NO_COLOR` aware). |
| `crates/collet-proc/src/schema.rs` | `collet_proc` | `[]` | ~210 | `#[tauten::persisted]` `GaugeSnapshotV1`, `GaugeSummaryV1` & sub-records (`TAU-P001`), pure snapshot-to-wire projection. |
| `bins/gauge/src/main.rs` | `gauge` | `fs.*,clock,env,process` | ~160 | `#[tauten::startup]` capability minting (`TAU-S050`/`TAU-S051`), zero-dep CLI parser, TTY vs `--summary` vs `--json`/`--jsonl` dispatch. |
| `bins/gauge/src/procfs.rs` | `gauge` | `fs.read,clock` | ~340 | Scratch-buffer `/proc` + `/sys/fs/cgroup` + `statvfs` scanner, `GroveHintCache` (`CONTAINER_ID` single-read), lazy inspector `smaps_rollup`/`fd` reader. |
| `bins/gauge/src/pidfd.rs` | `gauge` | `fs.read,fs.write,process` | ~170 | `rustix::process::{pidfd_open, pidfd_send_signal}` 3-step verifier, `PidfdPort` trait (for scripted edge tests), guarded `cgroup.kill` writer. |
| `bins/gauge/src/event_loop.rs` | `gauge` | `fs.*,clock,env,process` | ~210 | Zero-thread synchronous `poll` loop over `collet-tty` (`#[tauten::must_finish]` `TtyGuard`) + monotonic sample deadline (`deny_join_handle_drop = true`). |

### 6.2 Strict Capability Minting (`TAU-S050` / `TAU-S051`) & Linear Guards

1. `bins/gauge/src/main.rs` is the **sole** `#[tauten::startup]` function in `gauge`. It captures `TermEnv` + `CONTAINER_ID` into an immutable `StartupEnv`, mints `WallClock`, `MonotonicClock`, `ReadDir` handles for `/proc`, `/sys`, and `/etc/passwd`, and passes narrow capabilities into `ProcScanner` and `SignalDriver` (no ambient `std::env::var` or `SystemTime::now` calls anywhere downstream).
2. Interactive mode wraps `/dev/tty` in `collet_tty::TtyGuard` (`#[tauten::must_finish]`), guaranteeing at compile time that every early return, `q` exit, or I/O error explicitly calls `.finish()` to leave `AltScreen`, restore `termios`, and show the cursor.

---

## 7. Lean 4 Proof Obligations (`lean/Collet/Proc.lean`) & `collet-calc proc` Differential Oracle

All theorems in `lean/Collet/Proc.lean` obey RFC-0001's **Anti-Tautology Charter** (zero mirror specs, zero `sorry`, zero `native_decide`, zero `ofReduceBool`, audited via `Lean.collectAxioms` to depend strictly on `[propext, Classical.choice, Quot.sound]`).

### 7.1 Sovel `#[tauten::refined]` Bridge (`proofs/Audit/Bounds.lean`)

`bash proofs/emit.sh` extracts `crates/collet-proc`'s Sovel refinements into `proofs/Audit/Refinements.lean`:

| Rust Sovel Type (`collet-proc::types`) | Refinement Predicate | Lean Bridge Soundness Theorem (`Bounds.lean`) | `first_invalid_rejected` Non-Vacuity Witness |
| :--- | :--- | :--- | :--- |
| `UnitBps(u64)` | `value <= 10_000` | `Proc.cpuUnitBps_accepted`, `Proc.psiBps_accepted` | `collet_proc_types_UnitBps_check 10001 = false` |
| `CoreCount(u32)` | `value >= 1 && value <= 65_536` | `Proc.coreCount_clamped_accepted` | `collet_proc_types_CoreCount_check 0 = false ∧ ... 65537 = false` |
| `PositiveMicros(u64)` | `value >= 1` | `Proc.sampleWindow_accepted` | `collet_proc_types_PositiveMicros_check 0 = false` |
| `ValidPid(u32)` | `value >= 1 && value <= 4_194_304` | `Proc.validPid_accepted` | `collet_proc_types_ValidPid_check 0 = false ∧ ... 4194305 = false` |

### 7.2 Non-Tautological Domain Theorems (`lean/Collet/Proc.lean`)

#### Law Group I — Monotonic Clamped Rate Calculus (`Collet.Proc.Rates`)

1. **`cpuUnitBps_le_10000`**:
   $$\forall\, (\text{prev next} : \text{CoreTicks}),\quad \text{cpuUnitBps prev next} \le 10\,000$$
   *(Holds unconditionally, even when kernel `busy` delta exceeds `total` delta due to tick accounting skew.)*
2. **`cpuUnitBps_zero_of_regressed`**:
   $$\forall\, (\text{prev next} : \text{CoreTicks}),\quad (\text{next.total} \le \text{prev.total} \lor \text{next.busy} \le \text{prev.busy}) \implies \text{cpuUnitBps prev next} = 0$$
   *(Counter wrap-around, VM snapshot restore, or CPU core hotplug never underflows or emits a bogus spike.)*
3. **`cpuUnitBps_monotone_busy`**:
   $$\forall\, b_1\, b_2\, \Delta t,\quad \Delta t > 0 \implies b_1 \le b_2 \implies \text{ratioBps } b_1\, \Delta t \le \text{ratioBps } b_2\, \Delta t$$
4. **`triSegment_sum_le_10000`**:
   $$\forall\, (\text{prev next} : \text{CoreTicks}),\quad \text{let } (u, s, io) := \text{triSegmentBps prev next};\quad u + s + io \le 10\,000$$
   *(Guarantees the stacked `user + sys + iowait` meter bar in `collet-tui` can never overflow `100%` of the meter track width.)*
5. **`procCpuBps_bounded_and_antitone_dt`**:
   $$\forall\, \text{p n hz dt cores},\quad \text{procCpuBps p n hz dt cores} \le 10\,000 \times \text{cores}$$
   and for fixed $\Delta \text{ticks}, \text{hz}, \text{cores}$ with $0 < dt_1 \le dt_2$, $\text{procCpuBps}(\dots, dt_2) \le \text{procCpuBps}(\dots, dt_1)$.

#### Law Group II — `(Pid, StartTicks)` Identity & Signal Safety (`Collet.Proc.Signal`)

6. **`signal_rejected_on_pid_reuse`**:
   $$\forall\, (\text{target live} : \text{ProcessRef})\, (\text{fdOk} : \text{Bool}),\quad \text{target.pid} = \text{live.pid} \implies \text{target.startTicks} \ne \text{live.startTicks} \implies \text{verifySignal target (some live) fdOk} = \text{SignalDecision.gone}$$
   *(When the start ticks differ, the decision is `gone`, even if an opened `pidfd` check reports `fdOk = true`. This is a law about the decision, not about the kernel.)*
7. **`signal_deliver_iff_exact_match`**:
   $$\forall\, \text{target liveOpt fdOk},\quad \text{verifySignal target liveOpt fdOk} = \text{SignalDecision.deliver} \iff (\text{liveOpt} = \text{some target} \land \text{fdOk} = \text{true})$$
8. **`rateJoin_disjoint_across_startTicks`**:
   In `processRates prev next dt`, if `(pid, s₁) ∈ prev` and `(pid, s₂) ∈ next` with $s_1 \ne s_2$ and `(pid, s₂) ∉ prev`, then `lookupRate (pid, s₂) (processRates prev next dt) = none` *(a newborn process on a recycled PID never inherits its predecessor's tick baseline)*.
9. **`cgroupKill_rejects_protected_slices`**:
   $$\forall\, p \in \{[\,],\ [\text{"init.scope"}],\ [\text{"system.slice"}],\ [\text{"user.slice"}]\},\quad \text{validateCgroupKill } p = \text{false}$$

#### Law Group III — Deepest-Prefix Grove & Cgroup Attribution (`Collet.Proc.Attribute`)

10. **`attribute_exact_partition`**:
    For every `snapshot` with duplicate-free `ProcessRef`s (`snapshot.NodupKeys`) and any `hints : List GroveHint`:
    $$\forall\, r \in \text{snapshot},\quad (\text{attributeSnapshot snapshot hints}).\text{countMembership } r.\text{ref} = 1$$
    *(Every live process belongs to **exactly one** `GroupKey`—never dropped and never double-counted across overlapping nested cgroup prefixes.)*
11. **`attribute_deepest_prefix_wins`**:
    If `h₁, h₂ ∈ hints` both match `r.cgroup` (`h₁.path <+: r.cgroup` and `h₂.path <+: r.cgroup`) with `h₁.path.length < h₂.path.length`, then `assignGroup r.cgroup hints ≠ h₁.key` *(unless another deeper hint also carries `h₁.key`; specifically, the selected prefix depth is maximal among all matching hints)*.
12. **`attribute_rss_and_count_conserved`**:
    $$\sum_{g \in \text{attributeSnapshot } S\, H} g.\text{members.length} = S.\text{length} \quad \land \quad \sum_{g \in \text{attributeSnapshot } S\, H} g.\text{rssSum} = \sum_{r \in S} r.\text{rssBytes}$$

#### Law Group IV — Temporal-Causality & Acyclic Process Tree Projection (`Collet.Proc.Tree`)

13. **`forest_respects_temporal_causality`**:
    For every parent-child edge `(parent, child)` emitted by `buildForest snapshot`:
    $$\text{parent.ref} \ne \text{child.ref} \quad \land \quad \text{parent.startTicks} \le \text{child.startTicks}$$
    *(No older process is ever parented under a younger recycled-PID imposter, and self-loops are impossible.)*
14. **`flattenForest_exact_permutation_and_parent_precedes_child`**:
    For **any** arbitrary `snapshot` (including graphs with self-loops `r.ppid = some r.pid` and multi-node cycles `A -> B -> C -> A` at identical `startTicks`), `flat := flattenForest (buildForest snapshot)` satisfies:
    - **Bijection / Conservation:** `flat.map (·.ref)` is a duplicate-free permutation of `snapshot.map (·.ref)` (`flat.length = snapshot.length` and `∀ ref, ref ∈ flat.map (·.ref) ↔ ref ∈ snapshot.map (·.ref)`).
    - **Topological Depth Soundness:** Every row with `row.depth = d + 1` is preceded at some index $i < j$ by its resolved parent at `depth = d`.

### 7.3 `TautenMachine.Calibrate` Mutation Targets (`proofs/Audit.lean`)

`proofs/Audit.lean` registers 6 `ClaimSpec` calibration targets for `Collet.Proc` to prove non-vacuity (`failures = 0`):

| `ClaimSpec.fn` | Guarding Theorems | Mutant Tag & Real Bug Caught |
| :--- | :--- | :--- |
| `Collet.Proc.cpuUnitBps` | `cpuUnitBps_le_10000`, `cpuUnitBps_zero_of_regressed`, `cpuUnitBps_monotone_busy` | `proc-cpuUnitBps`: catches removing `min dBusy dTotal` clamp or wrapping subtraction on `next < prev`. |
| `Collet.Proc.triSegmentBps` | `triSegment_sum_le_10000` | `proc-triSegmentBps`: catches independent ceiling-rounding of `user`, `sys`, `iowait` summing to `10001` bps. |
| `Collet.Proc.verifySignal` | `signal_rejected_on_pid_reuse`, `signal_deliver_iff_exact_match` | `proc-verifySignal`: catches weakening `startTicks` equality or ignoring `fdOk = false` (`fdinfo` reap check). |
| `Collet.Proc.validateCgroupKill` | `cgroupKill_rejects_protected_slices` | `proc-validateCgroupKill`: catches off-by-one depth checks allowing `/user.slice` or `/` `cgroup.kill`. |
| `Collet.Proc.attributeSnapshot` | `attribute_exact_partition`, `attribute_deepest_prefix_wins`, `attribute_rss_and_count_conserved` | `proc-attributeSnapshot`: catches first-match instead of deepest-prefix match or dropping unmatched host PIDs. |
| `Collet.Proc.flattenForest` | `forest_respects_temporal_causality`, `flattenForest_exact_permutation_and_parent_precedes_child` | `proc-flattenForest`: catches dropping nodes inside `ppid` cycles or accepting `parent.startTicks > child.startTicks`. |

### 7.4 Native Differential Oracle (`collet-calc proc` & `tests/lean_differential.rs`)

`lean/Main.lean` exposes four deterministic subcommands exercised by `tests/lean_differential.rs` (`proptest` with $\ge 512$ generated cases per law + curated adversarial edge corpus):

1. `collet-calc proc rates` — Feeds pairs of `(CoreTicks, CoreTicks)` and `(ProcSnapshot, ProcSnapshot, dt_us, user_hz, n_cores)` (including counter regressions, recycled PIDs, `dt_us = 1`, `u64::MAX / 2` ticks); asserts bit-identical `UnitBps`, tri-segment `(u, s, io)`, and per-`ProcessRef` CPU/IO rates against `collet_proc::rates`.
2. `collet-calc proc attribute` — Feeds arbitrary cgroup v2 path hierarchies + `GroveHint` tables (overlapping nested groves, `app-*` scopes inside groves, escaped `\x2d` unit names); asserts identical `GroupKey` partition and summed usage against `collet_proc::attribute`.
3. `collet-calc proc tree` — Feeds adversarial `ppid` graphs (self-loops, 2-cycles, 5-cycles with identical `start_ticks`, younger recycled `ppid` imposters, orphan chains); asserts identical `TreeRow` sequence `(ProcessRef, depth, connector)` against `collet_proc::tree`.
4. `collet-calc proc signal-check` — Feeds `(target_ref, live_ref_opt, fd_matches, cgroup_path)` combinations; asserts identical `SignalDecision` and `validate_cgroup_kill` verdicts against `collet_proc::signal`.

---

## 8. Explored Alternatives & Rejected Ideas (Decision Log)

Refining or reversing any decision `DG1`–`DG6` below during implementation requires a concise ADR in `docs/decisions/NNNN-<slug>.md`.

### DG1: Purpose-Built Total Parsers + Scratch Buffers (`collet-proc`) vs `sysinfo` / `procfs` Crates
- **Decision:** Implement ~380 SLOC of zero-panic total `/proc` + cgroup v2 + PSI text parsers in `crates/collet-proc` paired with reusable buffer reads in `bins/gauge`.
- **Rejected Alternatives:** `sysinfo` (`0.33+`) or `procfs` (`0.17+`).
- **Why:**
  1. `sysinfo` tightly couples `/proc` filesystem I/O with state mutation (violating `collet-proc`'s `effects = []` Tauten boundary), stores CPU percentages as `f32` floats, keys processes by raw `Pid` without `ProcessRef` `(Pid, StartTicks)` guarantees, and lacks cgroups v2 grove rollups and PSI.
  2. `procfs` allocates heavily per PID per tick, performs eager parsing of fields `gauge` never displays, and cannot satisfy `tauten.v2.toml`'s workspace-wide pure domain verification and zero-float wire rules.

### DG2: Cgroup v2 Path + Memoized Single-Read `CONTAINER_ID` Discovery vs Podman Socket / Systemd D-Bus
- **Decision:** Attribute groves, containers, and systemd units purely from `/proc/<pid>/cgroup` paths enriched by a memoized single-read of `/proc/<leader_pid>/environ` (`CONTAINER_ID`) for `libpod-*.scope` cgroups.
- **Rejected Alternatives:** Querying Podman's REST API over `/run/user/<uid>/podman/podman.sock`, invoking `podman ps --format json`, or querying `org.freedesktop.systemd1` over D-Bus (`zbus`).
- **Why:** Connecting to Unix sockets requires the `"net"` effect (forbidden workspace-wide in `tauten.v2.toml`), spawning `podman ps` adds $30\text{–}90\text{ ms}$ per call, and D-Bus coupling violates the Dual-Home Charter (breaking minimal containers, SSH sessions without a user bus, and WSL2 non-systemd sessions). Memoized cgroup-leader discovery is `< 50 µs` on cold discovery, `0 µs` cached, `0` sockets, and `0` Alder dependencies.

### DG3: Three-Step `rustix` `pidfd_open` + `stat` + `fdinfo` Delivery vs `libc::kill(pid, sig)`
- **Decision:** Deliver all process and PGID signals exclusively through `rustix::process::pidfd_open` + `start_ticks` check + `/proc/self/fdinfo/<fd>` `Pid:` check + `pidfd_send_signal`, failing closed whenever identity cannot be established.
- **Rejected Alternative:** Direct `kill(pid, sig)` or falling back to `kill(pid, sig)` when `pidfd_open` fails.
- **Why:** Linux 5.3+ (2019) and all supported WSL2 kernels (5.15 / 6.6) support `pidfd_open` and `pidfd_send_signal` natively. Falling back to raw `kill(pid, sig)` reintroduces the exact TOCTOU PID-recycling hazard `ProcessRef` is designed to prevent.

### DG4: Lazy Single-PID `smaps_rollup` & `fd/` Inspection vs Eager Per-Tick PSS/FD Scanning
- **Decision:** Read `/proc/<pid>/{stat,statm,status,cgroup,io}` on the 1 Hz scan loop, and read `/proc/<pid>/smaps_rollup` + `/proc/<pid>/fd` entry count **only** for the single selected process when the `Enter` Process Inspector is open (or when the future Ports tab is active).
- **Rejected Alternative:** Computing PSS memory (`smaps_rollup`) and open FD count for all 500 processes on every 1 Hz tick.
- **Why:** Kernel `smaps_rollup` walks every VMA of a task while holding `mmap_lock` for read. Doing so across hundreds of processes every second induces measurable tail-latency spikes in memory-intensive workloads (`rustc`, browsers, databases) and blows the `< 1.5 ms` per-sample scan budget by $>10\times$.

### DG5: `25 ms` Micro-Delta Window in `gauge --summary` vs Cumulative Boot-Average `/proc/stat`
- **Decision:** Default `gauge --summary` to a `25 ms` two-sample `/proc/stat` window (`--sample-ms 25`, with `--sample-ms 0` opt-out for instant `< 4 ms` loadavg-only mode).
- **Rejected Alternative:** Computing CPU% from a single `/proc/stat` reading divided by `/proc/uptime`.
- **Why:** Dividing cumulative `/proc/stat` ticks by boot uptime reports a machine's *4-day historical average* (e.g. `4.2%`) even when all 16 cores are pegged at `100%` right now. A `25 ms` window overlaps disk/memory/cgroup reads and delivers true instantaneous CPU utilization in `< 30 ms` wall time, imperceptible to human typing.

### DG6: Unprivileged `/proc` + `/sys/fs/cgroup` VFS Reads vs eBPF / Netlink `TASKSTATS`
- **Decision:** Use unprivileged `/proc` and `/sys/fs/cgroup` reads exclusively.
- **Rejected Alternative:** Attaching eBPF `sched_switch` / `block_rq_issue` tracepoints or opening Netlink `TASKSTATS` sockets.
- **Why:** Both eBPF (`CAP_BPF` / `CAP_PERFMON` + kernel BTF availability) and Netlink `TASKSTATS` (`CAP_NET_ADMIN` + forbidden `"net"` socket family) fail unprivileged out-of-the-box usage on standard workstations, rootless groves, and custom WSL2 kernels.

---

## 9. Milestone `M1` Implementation Plan & GitHub Issues

Implementation proceeds after `M0` (`collet-term`, `collet-schema`, `collet-tui`, `io/collet-tty`, and the Lean 4 + Tauten 2.1 workspace harness) lands, decomposed into five dependency-ordered issues in **Milestone #2 (`M1: gauge (Process & System Observatory)`)**:

| Order | Issue | Title & Scope | Labels |
| :---: | :---: | :--- | :--- |
| **1** | [#12](https://github.com/collet-dev/collet/issues/12) | **Implement `collet-proc` core types, Sovel refinements, and total `/proc` + cgroup v2 + PSI parsers** (`types.rs`, `parse.rs`, `net.rs` socket seam, `proofs/Audit/Bounds.lean` non-vacuity checks, adversarial `proptest` parser suite) | `tool/gauge`, `architecture`, `tauten`, `proof`, `priority/first` |
| **2** | [#13](https://github.com/collet-dev/collet/issues/13) | **Implement & prove `Collet.Proc` Lean 4 laws, rate/grove/tree/signal engines, and `collet-calc proc` differential oracle** (`rates.rs`, `attribute.rs`, `tree.rs`, `signal.rs`, `lean/Collet/Proc.lean` 14 theorems, `TautenMachine.Calibrate` 6 mutant specs, `tests/lean_differential.rs`) | `tool/gauge`, `proof`, `tauten`, `priority/first` |
| **3** | [#14](https://github.com/collet-dev/collet/issues/14) | **Implement `collet-proc` pure `GaugeState` reducer, interactive TUI views, and `TAU-P001` `--json` / `--jsonl` schemas** (`state.rs`, `view.rs`, `schema.rs`, `GaugeSnapshotV1` & `GaugeSummaryV1` wire locks in `tauten-persisted.lock`, `collet-dev.github.io` visual parity & `NO_COLOR` golden buffer tests) | `tool/gauge`, `architecture`, `tauten` |
| **4** | [#15](https://github.com/collet-dev/collet/issues/15) | **Implement `bins/gauge` synchronous `/proc` + cgroup v2 + PSI edge snapshotter and race-free `pidfd` / `cgroup.kill` signaler** (`procfs.rs`, `pidfd.rs`, `GroveHintCache`, lazy inspector `smaps_rollup`/`fd` reader, scripted `PidfdPort` & synthetic `/proc` conformance suite) | `tool/gauge`, `architecture`, `tauten` |
| **5** | [#16](https://github.com/collet-dev/collet/issues/16) | **Wire `bins/gauge` CLI modes (`AltScreen` TUI, `--summary`, `--json`, `--jsonl`), PTY smoke suite, and Linux/WSL2 budget verification** (`main.rs` `#[tauten::startup]`, `event_loop.rs`, `tests/pty_smoke.rs`, static `x86_64-unknown-linux-musl` size/INTERP check, §5 latency/RSS benchmarks) | `tool/gauge`, `packaging`, `tauten` |
