# ADR-0006: Offer Fuzzy Completions Only When Nothing Starts With the Word

- **Status:** Accepted
- **Date:** 2026-12-31
- **Amends / Refs:** RFC-0004 §2.3.2 (Tier 2 `Tab` completers), ADR-0004, GitHub Issue #21

## Context
`rank_completions` scored prefix matches (`1000 - length`) above subsequence (fuzzy) matches, but kept both in one list. Typing `gau` and pressing `Tab` on a machine with `gauge` installed listed 22 commands: `gauge` first, then `gawkbug`, `gtk-launch`, `gnusha1sum`, `cargo-about` and so on, each of which merely contains `g`, `a`, `u` in that order.

Two things followed. The list answered a question nobody asked, since a person who types `gau` means a name that begins with it. And `Tab` could not complete `gauge` directly, although it was the only command starting with `gau`: the fuzzy matches made the result ambiguous, so the list opened and a second key was needed.

RFC-0004 §2.3.2 already describes fuzzy matching as a fallback for paths ("case-smart prefix + Smith-Waterman fuzzy fallback"), without saying what happens when both kinds match.

## Decision
1. When at least one candidate starts with the typed word, `rank_completions` returns only the candidates that start with it. Their order is unchanged: shorter names first, kind bonus, and Windows `.exe` commands below native ones (ADR-0004).
2. When no candidate starts with the word, the subsequence matches are returned as before, so a typo or an abbreviation such as `gsm` still finds `gnusha1sum`.
3. A single remaining candidate is inserted directly by `Tab`, without opening the list. This rule already existed; decision 1 is what lets it apply.
4. The rule lives in the pure ranker, so `libstride.so` (`Tab` in the line editor) and `stride complete` (Stage A) behave the same for commands, paths, flags, git refs and `COMPREPLY` results.

## Explored & Rejected Alternatives
- **Keep both and separate them with a rule line:** Rejected. The list still opens for a unique prefix match, which is the complaint.
- **Drop fuzzy matching altogether:** Rejected. It is the only way to reach a long name from an abbreviation, and the RFC specifies it for paths.
- **Complete to the longest common prefix first, as Readline does:** Rejected for now. It changes what `Tab` inserts when several names share a prefix and deserves its own decision; nothing here prevents it later.
- **Apply the rule in `libstride.so` only:** Rejected. Stage A and Stage C would rank the same word differently.

## Consequences & Verification Impact
- `crates/collet-index/src/complete_rank.rs` (new; split out of `complete.rs`, which was at its 500-line limit) holds `rank_completions`, `is_windows_exe` and the kind bonus, `effects = []`.
- Unit tests: `windows_exe_ranks_below_native_prefix_matches_and_fuzzy_is_a_fallback` (pure ranker) and `tab_inserts_a_unique_prefix_match_and_lists_fuzzy_ones_only_as_a_fallback` (`libstride` session).
- `tests/pty_smoke.rs` (`stride_libstride_ghost_and_tab_propose_never_run_path_executable_pty`) now types `zql`, which is a prefix of one command and a subsequence of another: `Tab` then `Enter` must run the command, which fails if the list opens.
- `Tab` on `gau` with the `$PATH` of the original report: 22 candidates before, `gauge` inserted directly after.
