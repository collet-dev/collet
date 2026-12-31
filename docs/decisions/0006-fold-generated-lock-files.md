# ADR-0006: Open `seam` Reviews on the First Hand-Written Change

- **Status:** Accepted
- **Date:** 2026-12-31
- **Amends / Refs:** RFC-0003 §7.3, RFC-0006 §3.2

## Context
A diff that bumps dependencies lists `Cargo.lock` first, so the review opened on hundreds of generated lines before the first change a person wrote. Lock files still have to be reachable, counted and searchable.

## Decision
In the interactive review, files whose exact basename is a known lock file start folded to their header row, unless every file in the diff is one. The rail lists them under `GENERATED` with their counts; the header and `TO REVIEW` count the other files. `za` (or `Enter`) opens and closes them. Hunk and file motions skip a closed fold, and a search that matches inside one stops on its header row. `--pick-hunk`, `--locate`, `-F` one-screen output and every non-interactive output are unchanged.

The rail's `SUMMARY` block (hunk dots and add/delete bar) becomes `POSITION` (`hunk K of N`, a progress bar, `file K of N`), since the header already gives the line totals.

## Explored & Rejected Alternatives
- **Broad patterns (`*.lock`, `*-lock.*`):** Rejected. They would fold hand-written files.
- **Dropping folded hunks from the hunk table:** Rejected. Hunk positions, and the marks keyed by them, would shift on every fold.
- **Not searching folded files, as with context gaps:** Rejected. A gap holds unchanged lines; a folded file holds changes, so "0 matches" would be misleading.

## Consequences & Verification Impact
- The classifier is `collet_diff::generated`; fold state lives in `DiffDocument::folds`, and `collet_diff::folding` holds the policy and its tests.
- A streamed patch (`git diff | seam`) folds as files arrive. Once the user has pressed a key, only newly arrived files fold.
- A visual yank across a folded header copies the path, not the hidden lines.
- Look-plates `seam/s5_folded_lock*` lock the folded layout at 120 and 80 columns.
