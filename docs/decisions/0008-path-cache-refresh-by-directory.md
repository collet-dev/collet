# ADR-0008: Refresh the `$PATH` Cache by Directory and Read Slow Mounts While Idle

- **Status:** Accepted
- **Date:** 2026-12-31
- **Amends / Refs:** RFC-0004 §2.3.1 (DrvFS `$PATH` cache guard), ADR-0004, GitHub Issue #21

## Context
RFC-0004 §2.3.1 promised that Windows `$PATH` entries never stall a Linux prompt: the cache is rebuilt only when `$PATH` changes, and 9p/DrvFS directories are read at most once per session. The implementation instead kept one timestamp for the whole cache and read every directory again 60 seconds later, at the next prompt.

On WSL2 with 43 `/mnt/c` directories on `$PATH`, measured from the loaded library to the first prompt and from `Enter` to the next prompt:

| | Before | After |
| :--- | :--- | :--- |
| First prompt of a session | 145–185 ms | 9–13 ms |
| Prompt after 60 s without one | 189–216 ms | under 2 ms |
| Any other prompt | 0.4–0.7 ms | 0.4–0.7 ms |

A single `open()` of a 9p directory costs about 3 ms, so even finding out that a directory is slow by `statfs` costs 125 ms across that `$PATH`.

## Decision
1. `PathCache` keeps one record per `$PATH` directory: its executable names, its mtime, and whether it sits on a slow mount (9p/DrvFS, CIFS, SMB, NFS).
2. Slow directories are recognised without touching them, from `/proc/self/mountinfo` (`collet_index::parse_slow_mounts`, read only when `$PATH` changes). The `statfs` magic seen during a scan still corrects a directory that `mountinfo` did not reveal, such as a symlink into `/mnt/c`.
3. At a prompt, a native directory costs one `stat()`. It is read again only when its mtime changed, or when a file that was not executable at the last scan (at most 16 are remembered per directory) has become executable, since `chmod +x` leaves the directory mtime alone.
4. A slow directory is never read at a prompt. It is read once per session from the `rl_getc` hook, one directory per pass, and only while `poll()` shows no key waiting. A changed `$PATH` keeps what is known and reads only directories not seen before.
5. `/bin` and `/usr/bin` are one directory (same device and inode) and are read once.

## Explored & Rejected Alternatives
- **Keep the 60 s timer but skip slow mounts:** Rejected. Native directories would still be read every minute for nothing, and a new command would stay unknown for up to a minute. The mtime check is cheaper and immediate.
- **Read slow mounts at the first prompt only:** Rejected. It is what the RFC literally says, but it still delays every new terminal by 125–185 ms.
- **A background thread:** Rejected by RFC-0004 §1 (no hidden threads in `libstride.so`); a thread inside Bash would also survive into forked children.
- **Classify by `statfs` alone:** Rejected. The call needs an open descriptor, and the `open()` is the slow part.
- **Never read slow mounts:** Rejected. `explorer.exe`, `code` and `wsl.exe` would be painted as unknown commands and lose ghost text and `Tab`.

## Consequences & Verification Impact
- A key pressed during the idle pass waits for the directory in progress: about 3 ms, 6 ms for `system32`, once per session. Until the pass ends (about 130 ms after the first prompt) Windows commands are not yet known.
- Readline runs Bash's signal hook only after an interrupted `read()`, so a `Ctrl-C` caught during the idle pass was acknowledged but left Bash waiting for one more key. The `rl_getc` hook now calls `rl_check_signals` and `rl_signal_event_hook` before each blocking read, as `rl_getc` itself does on `EINTR`. `stride_libstride_sigint_erases_popup_and_vi_status_strip_pty` fails without this when `$PATH` holds slow directories.
- Commands added to a slow directory during a session are not seen until the next session. This is the RFC's rule.
- `bins/libstride/src/path_cache.rs` (new) holds the cache; `ffi.rs` runs the idle pass; `crates/collet-index/src/mounts.rs` (new, `effects = []`) parses `mountinfo`.
- Unit tests: `native_dir_is_read_again_only_when_its_mtime_changes`, `slow_mount_dir_is_never_read_at_a_prompt_and_only_once_per_session`, `deepest_mount_decides_whether_a_path_directory_is_slow`. `tests/pty_smoke.rs` (`stride_libstride_ghost_and_tab_propose_never_run_path_executable_pty`) still covers the native path end to end.
- `libstride.so` reads the monotonic clock through libc and drops `.eh_frame_hdr`, which freed 11 KiB of the 512 KiB budget for this and the following changes.
