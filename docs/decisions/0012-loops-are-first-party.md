# ADR-0012: Make Every Loop First-Party and End the Bridge Rung at Loops

- **Status:** Accepted
- **Date:** 2027-01-01
- **Amends / Refs:** RFC-0001 §6 D2, RFC-0005 §3, RFC-0007 §3.2 and §6, RFC-0008 §3, §4, §5, §9–§11, RFC-0009 §7, RFC-0012 §2–§3; specified in [RFC-0015](../rfcs/0015-loop-cut-ownership-charter.md); #55

## Context

RFC-0008 set the goal that the terminal looks, feels and behaves the same wherever a human reads or acts, and gave four rungs to reach it: Own, Present, Bridge, Borrow. Layout, interaction grammar, on-screen hints and terminal hygiene cannot be changed from outside a tool, and all of them belong to whichever program holds the input loop. Bridging a loop therefore never reaches the goal. The Own test asks only about capability, so cohesion could not trigger ownership either.

The ladder was also about to remove first-party surfaces: an accepted strop RFC cites it to delete strop's folder buffers in favour of `yazi` and its git graph and branch manager in favour of `seam` and `lazygit`.

RFC-0001 §6 requires a numbered record when one of its foundational decisions is refined. This is that record; RFC-0015 is the specification.

## Decision

1. Surfaces are classified as loop, stream, plumbing or host. A loop is first-party or it is not in the set. Nothing is bridged into a borrowed loop.
2. A Drive rung sits between Present and Own: an owned interactive surface that drives a borrowed engine, which is either the upstream binary through its documented machine interface or a linked library with no presentation of its own.
3. `strop` is first-party and owns the editing, git and file-navigation loops. `lazygit`, `gitui`, `tuicr`, `gh-dash`, `hx`, `nvim`, `yazi`, `hexyl` and `fastfetch` leave the set.
4. Multiplexers are neither owned nor bridged. The gap is recorded.
5. RFC-0001 D2 is refined: the unit of admission is a surface, and a new binary needs an effect that no existing binary holds.

RFC-0001 D1, D3, D4 and D5 are unchanged.

## Explored & Rejected Alternatives

- **Better bridges:** appealing because it needs no new surface. Rejected: the carriers that matter are out of reach, and upstream configuration schemas are the least stable boundary there is.
- **Own every tool:** the simplest rule to state. Rejected: streams and plumbing have no interaction grammar to unify, and their flags are shared with scripts and agents.
- **A git console inside Collet:** rejected in RFC-0007 §6, and still rejected. The objects are text and locations, which makes strop the host.

## Consequences & Verification Impact

- `docs/basis/tools.toml` records a surface class per operator, and `tests/basis.rs` rejects a witness that passes through a borrowed loop (#58). T26 (resume a session) has no first-party route and becomes a recorded gap.
- The `tmux`, `yazi` and `fastfetch` generators leave `collet-term::bridges`, and the multiplexer and `yazi` checks leave `stride doctor` (#60). `conformance_pct` in `stride.doctor.v1` changes meaning (#61), which needs its own look at `tauten-persisted.lock`.
- No effect, dependency tier or schema changes with this record. Each implementing issue carries its own.
