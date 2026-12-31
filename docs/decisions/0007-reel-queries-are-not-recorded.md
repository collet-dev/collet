# ADR-0007: Do Not Record `reel`'s Own Query Commands

- **Status:** Accepted
- **Date:** 2026-12-31
- **Amends / Refs:** RFC-0013 §2.3 and §6

## Context
`reel list` followed by `reel last` printed the list again, and every query shifted the `-n` numbers the user had just read.

## Decision
The relay drops a sealed span whose command line is a `reel` query (`last`, `out`, `list`, `locs`, `status`), alone or heading a pipeline. A line that also sequences another command (`;`, `&&`, `||`, `&`, newline) is recorded, as is `reel exec`. The test is `collet_reel::is_reel_query_command`.

## Explored & Rejected Alternatives
- **Record everything and hide queries when listing:** Rejected. `list`, `last`, `locs`, `out`, `SEQ` and `-n` would each need the same filter, and queries would still take ring space.
- **Drop inside `ReelRing::push_sealed`:** Rejected. The ring mirrors `Collet.Reel`; which commands are worth keeping is relay policy, not a ring law.

## Consequences & Verification Impact
- Dropped queries take no sequence number. `reel.block.v1` and the Lean laws are unchanged.
- A session started by an older relay keeps recording queries until it is restarted.
- Invocations through an alias or a variable (`"$REEL" list`) are not recognised and are recorded.
- Covered by unit tests in `collet-reel::own` and the real-PTY test in `tests/pty_smoke.rs`.
