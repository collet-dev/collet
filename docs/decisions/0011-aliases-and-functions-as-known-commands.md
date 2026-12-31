# ADR-0011: Aliases and Functions Are Known Commands, Read From Bash's Own Tables

- **Status:** Accepted
- **Date:** 2026-12-31
- **Amends / Refs:** RFC-0004 §2.3.1 (`KnownCommands`), §2.5.2 (clean-room C-ABI boundary), ADR-0004, ADR-0008, GitHub Issue #21

## Context
`libstride.so` knew two kinds of command: files on `$PATH` and Bash builtins. Bash itself looks a command word up as an alias first, then as a function, then as a builtin, and only then on `$PATH`.

So an alias such as `gst` or a function such as `mkcd` was painted as an unknown command while it was typed, got no ghost text until it had been run and recorded, and was missing from the `Tab` list. For someone whose daily commands are mostly aliases, the line editor called most of what they typed a mistake.

The usual way to list aliases and functions is `alias` and `declare -F`, which need a subshell or a builtin call that prints. RFC-0004 forbids a fork on the typing path, and `libstride.so` has about 5 KiB left of its 512 KiB budget.

## Decision
The names come from Bash itself, at no cost while typing:

1. `libstride.so` runs inside Bash, so it reads the two tables Bash keeps in memory: `aliases` and `shell_functions`. Both are `HASH_TABLE *` globals exported by the Bash binary and declared in the headers Bash installs for loadable builtins (`hashlib.h`). `bash_abi.rs` declares the two structs clean-room, as it already does for `struct builtin` and `WORD_LIST`.
2. The tables are walked at the prompt boundary, never on a keystroke. The walk first folds the stored key hashes into a 64-bit fingerprint and copies the names only when the fingerprint differs from the last prompt.
3. The names are held in `PathCache` as two entries ahead of the `$PATH` directories, named `alias` and `function`. They are merged into the one sorted command list, so the existing code for the unknown-command colour, ghost text and `Tab` needs no change.
4. The `Tab` list shows `alias` or `function` in the column where a `$PATH` command shows its directory. A name that is both an alias and a file on `$PATH` shows `alias`, because that is what Bash runs.
5. If a symbol is missing or a table pointer is NULL (no alias defined yet), the list is empty and nothing else changes.

## Explored & Rejected Alternatives
- **`all_aliases()` and `all_shell_functions()`:** Rejected after measuring. They return what is needed, but sort on every call. With 3,500 functions one call took 23–33 ms, at every prompt. They also allocate an array that the caller must free.
- **`find_alias()` / `find_function()` per command word:** Rejected. They answer "is this name known", which fixes the colour, but cannot list names for ghost text or `Tab`.
- **Run `compgen -A alias -A function` through Bash:** Rejected. It evaluates shell code from a Readline hook and writes through Bash's output machinery; capturing that needs a pipe or a fork.
- **Compare only the entry counts to detect a change:** Rejected. `unalias a; alias b=...` on one line keeps the count and would leave the list stale.
- **Keep the names in a separate list beside the `$PATH` commands:** Rejected. Ghost text must choose the best name across both, which the merged list already does.

## Consequences & Verification Impact
Measured on the real shell in a private tmux session, with temporary `HOME`, `STRIDE_DB` and `STRIDE_INDEX`:

- Cost at a prompt, measured with 40 aliases and 465 functions (`bash-completion` loaded): about 40 µs. With 3,500 functions: about 0.25 ms. A prompt after a definition changed pays the copy and the merge once: 0.9 ms for 500 names, 2.1 ms for 3,500.
- Names appear at the next prompt after they are defined, which is the first time they can be typed as a command.
- `libstride.so` grows by 2,128 bytes to 521,376 (limit 524,288). It makes no new system call and declares no new foreign function: the tables are found with the `dlsym` lookup already used for Readline's variables.
- This adds two structs to the clean-room ABI: `HASH_TABLE` and `BUCKET_CONTENTS`. They were checked against Bash 5.3.9 at run time (the PTY test below); for 5.1 and 5.2 they were not run, and the claim rests on Bash's `hashlib.h` alone.
- `libstride.so` attaches to Bash 5.1 and later, including a future major version. A Bash that changed these structs would need the same care as one that changed `struct builtin`. As a guard, a table that reports more than 2^20 buckets is not walked.
- Function names that begin with `_` (completion helpers) are offered only when the typed word begins with `_`, since `Tab` lists prefix matches first (ADR-0009).
- `stride complete` (Stage A) runs as a separate process and cannot see the shell's aliases or functions.
- Tests: `aliases_and_functions_are_known_proposed_and_listed_ahead_of_path` (`session.rs`) covers the cache; `stride_libstride_ghost_and_tab_propose_never_run_path_executable_pty` defines an alias and a function in a real Bash and requires ghost text for one and `Tab` completion for the other.
