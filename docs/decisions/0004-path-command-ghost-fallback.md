# ADR-0004: Fall Back to the `$PATH` Cache for Ghost Text on Never-Run Commands

- **Status:** Accepted
- **Date:** 2026-12-31
- **Amends / Refs:** RFC-0004 §2.3.1 (Tier 1 ghost text, DrvFS `$PATH` cache guard), GitHub Issue #21

## Context
RFC-0004 §2.3.1 defined Tier 1 ghost text as a pure history lookup: `prefix::suggest` over `stride-index.bin`. A command that had never been run therefore had no ghost text at all. Typing `gau` on a machine where `gauge` was installed but not yet used proposed nothing, although `libstride.so` already held `gauge` in its `$PATH` cache (it used that cache only for highlighting and for `Tab`). Users read this as "completion is not working": the proposal appears only from the second use on.

Reproduction on WSL2 with 55 `/mnt/c` directories on `$PATH` also showed the cache holding about 6,500 Windows names, of which 4,308 were `.dll` files and 363 were directories. DrvFS reports every file as executable, and slow mounts are never `stat()`-ed, so all of them were admitted as commands and filled the `Tab` popup.

## Decision
1. When history yields no suggestion and the buffer ends in a lone plain word in command position (word 0 of its `|`, `;`, `&` segment, bytes in `[A-Za-z0-9_.+-]`, no leading `.`), ghost text falls back to `collet_index::suggest_command`: the shortest cached `$PATH` executable or Bash builtin that strictly extends the word, ties broken bytewise.
2. A history match always outranks the fallback. A word that already names a known command gets no tail, so `ls` never grows into `lsblk`.
3. Candidates must themselves consist of plain command bytes, so the accepted text never needs quoting and cannot carry escape sequences from a hostile file name.
4. On 9p/DrvFS `$PATH` directories the cache admits only names ending in `.exe` or carrying no extension, and never directories. This is the rule RFC-0004 §2.3.1 already stated (`.exe` entries); NFS and CIFS mounts keep every entry. A `.exe` stays runnable and completable but ranks below native commands: the fallback proposes one only when no native command extends the word, and `rank_completions` places `.exe` prefix matches under native prefix matches and above fuzzy-only ones.
5. `PathCache` stores a sorted `Vec<String>`; lookups are a binary search and a scan of at most 256 neighbours. Nothing is forked, `stat()`-ed or read while typing.

## Explored & Rejected Alternatives
- **Keep ghost text history-only and rely on `Tab`:** Rejected. `Tab` did list `gauge`, but the report shows users expect the inline proposal first, and fish and zsh-autosuggestions both fall back to completions.
- **Rank fallback candidates by fuzzy score or by `$PATH` order:** Rejected. Ghost text must literally extend the buffer, and `$PATH` order would need a second index. With no usage data for a never-run command, shortest-then-bytewise is deterministic and prefers `git` over `git-receive-pack`.
- **Offer longer names once the word is a complete command:** Rejected. A tail on every finished command is noise and makes `Right` at end of line surprising.
- **`BTreeSet::range` over the existing set:** Rejected on size. It added 2.9 KiB to `libstride.so`, against 1.4 KiB for the sorted `Vec`, with 4 KiB of the 512 KiB budget left.
- **Scan the whole cache per keystroke:** Rejected. It is linear in the number of commands and breaks the Tier 1 latency budget on large `$PATH`s.
- **Deny-list `.dll` only on DrvFS:** Rejected. It leaves `.mof`, `.nls`, `.png` and some 900 other non-runnable names in the cache.
- **Hide `.exe` too:** Rejected. WSL interop runs them and people use `explorer.exe` and `wsl.exe` daily.

## Consequences & Verification Impact
- `crates/collet-index/src/prefix.rs` gains pure `suggest_command` and `is_drvfs_command_name`, and `complete.rs` gains `is_windows_exe` and the `.exe` demotion in `rank_completions` (`effects = []`, no panics, no indexing), with unit tests for ranking, command position, quoting and the scan bound.
- `bins/libstride/src/session.rs` (`suggest_ghost`) chains history, then the fallback; `bins/libstride/src/caches.rs` applies the DrvFS admission rule.
- `tests/pty_smoke.rs` (`stride_libstride_ghost_and_tab_propose_never_run_path_executable_pty`) drives real Bash in a PTY: a never-run executable and a symlinked one are proposed on the first prompt, accepted with `Right`, and completed with `Tab`.
- Not changed: aliases and shell functions are still absent from the known-command set, and `bins/stride/src/tier2_fs.rs` (Stage A `stride complete`) still admits every DrvFS entry.
