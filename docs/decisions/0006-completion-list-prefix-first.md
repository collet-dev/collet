# ADR-0006: Completion List: Prefix Matches First, and Commands Say Where They Live

- **Status:** Accepted
- **Date:** 2026-12-31
- **Amends / Refs:** RFC-0004 §2.3.2 (Tier 2 `Tab` completers), RFC-0006 §3.3 (`R1a` card), ADR-0004, GitHub Issue #21

## Context
`rank_completions` scored prefix matches (`1000 - length`) above subsequence (fuzzy) matches, but kept both in one list. Typing `gau` and pressing `Tab` on a machine with `gauge` installed listed 22 commands: `gauge` first, then `gawkbug`, `gtk-launch`, `gnusha1sum`, `cargo-about` and so on, each of which merely contains `g`, `a`, `u` in that order.

Two things followed. The list answered a question nobody asked, since a person who types `gau` means a name that begins with it. And `Tab` could not complete `gauge` directly, although it was the only command starting with `gau`: the fuzzy matches made the result ambiguous, so the list opened and a second key was needed.

RFC-0004 §2.3.2 already describes fuzzy matching as a fallback for paths ("case-smart prefix + Smith-Waterman fuzzy fallback"), without saying what happens when both kinds match.

The list itself said little about commands. Every row read `cmd   command`: a kind tag and a description that repeated it. The footer showed which cache answered and how fast, which helps nobody choose.

## Decision
1. When at least one candidate starts with the typed word, `rank_completions` returns only the candidates that start with it. Their order is unchanged: shorter names first, kind bonus, and Windows `.exe` commands below native ones (ADR-0004).
2. When no candidate starts with the word, the subsequence matches are returned as before, so a typo or an abbreviation such as `gsm` still finds `gnusha1sum`.
3. A single remaining candidate is inserted directly by `Tab`, without opening the list. This rule already existed; decision 1 is what lets it apply.
4. The rule lives in the pure ranker, so `libstride.so` (`Tab` in the line editor) and `stride complete` (Stage A) behave the same for commands, paths, flags, git refs and `COMPREPLY` results.
5. In `libstride.so` a command row shows two columns in place of the tag and description: the first `$PATH` directory that holds the command (the one Bash runs it from, `~` for the home directory, `builtin` for builtins), and its history, as `ran 3 times, 2 weeks ago` or `not run yet`.
6. Both come from memory: the per-directory `$PATH` cache (ADR-0005) and the loaded `stride-index.bin`. Nothing is read or `stat()`-ed on `Tab`. A run is a recorded command line whose first word is the command, also behind `sudo`. `not run yet` is shown only when the snapshot holds the whole history (fewer than its 8,192-entry cap); otherwise, and when no snapshot is loaded, the column stays empty.
7. The card title names what is listed (`commands matching gau`, or `completions · cargo` for arguments), the first candidate sits directly under it, and the typed letters are bold and underlined wherever they match, so they also read without colour. The footer reads `Tab next`, `S-Tab previous`, `↵ insert`, `Esc close`, and no longer shows a source or a timing.

## Explored & Rejected Alternatives
- **Keep both and separate them with a rule line:** Rejected. The list still opens for a unique prefix match, which is the complaint.
- **Drop fuzzy matching altogether:** Rejected. It is the only way to reach a long name from an abbreviation, and the RFC specifies it for paths.
- **Complete to the longest common prefix first, as Readline does:** Rejected for now. It changes what `Tab` inserts when several names share a prefix and deserves its own decision; nothing here prevents it later.
- **Apply the rule in `libstride.so` only:** Rejected. Stage A and Stage C would rank the same word differently.
- **Count how many Windows files were left out, as the mock-up does:** Rejected as not truthful. `.dll` and similar names are dropped while a directory is read and can never be listed, and `.exe` commands are not left out, only ranked lower.
- **Resolve each candidate with `stat()` or `command -v` on `Tab`:** Rejected. It is I/O on a keystroke, slow on `/mnt/c`, and the cache already knows the answer.
- **Always say `not run yet` when no run is found:** Rejected. A full snapshot has dropped its oldest commands, so the claim could be false.

## Consequences & Verification Impact
- `crates/collet-index/src/complete_rank.rs` (new; split out of `complete.rs`, which was at its 500-line limit) holds `rank_completions`, `is_windows_exe` and the kind bonus, `effects = []`.
- Unit tests: `windows_exe_ranks_below_native_prefix_matches_and_fuzzy_is_a_fallback` (pure ranker) and `tab_inserts_a_unique_prefix_match_and_lists_fuzzy_ones_only_as_a_fallback` (`libstride` session).
- `tests/pty_smoke.rs` (`stride_libstride_ghost_and_tab_propose_never_run_path_executable_pty`) now types `zql`, which is a prefix of one command and a subsequence of another: `Tab` then `Enter` must run the command, which fails if the list opens.
- `Tab` on `gau` with the `$PATH` of the original report: 22 candidates before, `gauge` inserted directly after.
- `collet_index::IndexSnapshotView::command_runs` and `is_complete`, `collet_index::relative_age` (new `age.rs`) and the card in `complete_card.rs` are pure and unit-tested (`command_runs_count_lines_that_start_with_the_command_word`, `ages_read_as_plain_words_at_every_scale`, `command_card_shows_where_a_command_lives_and_whether_it_was_run`, `narrow_card_drops_the_history_column_before_the_place`).
- `bins/libstride/src/complete_fs.rs` (`describe_commands`) fills the two columns for at most 48 ranked candidates; `command_list_says_where_each_command_lives_and_whether_it_was_run` covers it. `tests/plates/stride/r1a_tab_popup.plate` is re-blessed and passes the `FrameAuditor` sweep.
- `SNAPSHOT_MAX_ENTRIES` moves from `bins/stride/src/wal.rs` to `collet-index`, so writer and reader share the cap.
