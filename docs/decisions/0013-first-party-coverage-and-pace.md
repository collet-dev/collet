# ADR-0013: Retire Borrowed Tools That First-Party Surfaces Cover, and Name the Benchmark Runner `pace`

- **Status:** Accepted
- **Date:** 2027-01-01
- **Amends / Refs:** RFC-0015 D2, D6, D12, §4, §6, §8, §10; RFC-0017 (name); RFC-0003 §1.3 item 5; RFC-0010 §8 and §13 item 2; extends the removal list of ADR-0012; #62, #64, #79

## Context

RFC-0015 and RFC-0017 were accepted with three points left open or provisional, and the owner settled them the same day.

1. **Highlighted print.** `bat` and `seam` both print highlighted files, in two looks. RFC-0015 §10 left the choice open and RFC-0003 and RFC-0010 kept `bat`.
2. **Agent harness.** RFC-0015 D12 listed the third-party `pi` beside `writfold` as a borrowed loop with a recorded gap, although D2 says that a loop is first-party or not in the set.
3. **The benchmark runner's name.** RFC-0017 used a working name.

The owner's reason for the first two is one rule: use what we built as much as possible. RFC-0015 had already applied it to `hexyl` without stating it.

## Decision

1. Where a first-party surface covers a function, the borrowed tool for that function leaves the set. What the first-party surface lacks is its backlog, not a reason to keep both.
2. `seam` is the one front door for highlighted print. `bat` leaves the set.
3. The agent-harness loop is first-party only: `writfold` today, with `tally` and the planned `heft` named by the owner. `pi` leaves the set.
4. The owned benchmark runner is `pace`: `bins/pace`, `crates/collet-pace`, `lean/Collet/Pace.lean`, `collet-calc pace`, `pace.bench.v1`. `bench` stays the word a person types.

## Explored & Rejected Alternatives

- **Keep `bat` as the one-shot printer:** it has 188 listed syntaxes against `seam`'s 24, a plain style, and it passes text through a pipe unchanged. Rejected: it keeps two looks for one file, and each of those gaps can be closed in `seam`.
- **Keep `bat` in the set until `seam` has caught up:** the safer order. Rejected as a statement of what the set is, because a gap would then be a standing reason not to finish. The order of work still respects it: the pin and the `cat` alias go when #64's checklist is done.
- **Keep `pi` as a recorded gap:** honest, but it made one borrowed loop an exception to D2 while a first-party harness exists.

## Consequences & Verification Impact

- `seam` 0.7.0 drops tab characters in everything it prints, always draws a line-number gutter, and opens the pager when its output is a pipe. These come first in #64. RFC-0015 §10 has the full list and how it was checked.
- `bat.highlight` leaves `docs/basis/tools.toml`, and a `seam` operator for printing a file is added. `bat.man_pager_incoherent` is the gate's only coherence counterexample, so the gate must keep it, marked as outside the set, or gain another (#58).
- `BAT_THEME`, `BAT_PAGER` and the `bat` target of `stride theme adopt` are removed (#60).
- `stride doctor` no longer lists a third-party harness as a known gap (#61).
- No code, effect, dependency tier or schema changes with this record.
