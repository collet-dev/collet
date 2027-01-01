/*
 * Tier 1 as a basis: is each of `gauge`, `seam`, `stride`, `reel` needed, and do the four
 * suffice, for a sample of the task catalogue?
 *
 * World:  docs/world-charter.md §5 (coverage and minimality, which the charter did NOT choose as
 *         objectives). Nothing here is evidence for closure (§4.1).
 * Prose:  docs/terminal-basis.md, docs/rfcs/0007-basis-revision-and-tier1-audit.md
 * Tables: docs/basis/tools.toml, docs/basis/tasks.toml (copied by hand, same carriers)
 *
 * SCOPE. This searches a finite table written by hand. It has no mechanism and no adversary, and
 * it runs no tool: it shows what follows from the rows, not that any pipeline works. The charter
 * lists documented pipelines that fail today and that this table counts as fine. It covers 11
 * capabilities: 9 of the 26 catalogue tasks and 2 observations (the shell's address space, and
 * every byte of the terminal), with the 24 operators those tasks involve. `tests/basis.rs` makes
 * the same kind of search over the whole catalogue.
 * What this model adds is the exact necessity matrix for the sample, including the observations,
 * which have no carrier in the catalogue, and the effect of dropping C1, C2, C4 or the bound k <= 3.
 *
 * INPUT, not results: what each position reaches, where each tool sits, and every operator with
 * its carriers and closure flags. `bat` is retired (ADR-0013), but its rejected pager row is
 * still in tools.toml as the example for C4, so it is here too.
 *
 * Not modelled: C3 (latency), C5, C4 beyond a flag, and whether a carrier name means the same
 * bytes on both sides of a pipe.
 */
module ColletBasis

// ---------------------------------------------------------------------------
// Positions relative to bash
// ---------------------------------------------------------------------------

enum Substrate {
  BashAddressSpace,     // readline buffer, shell variables, prompt
  PtySlave,             // /dev/pts/N, the controlling terminal
  PtyMaster,            // the other end: every byte in both directions
  ExplicitPipeOrProc    // pipes, files, .git, /proc
}

abstract sig Position { reaches: set Substrate }
one sig Inside, Below, Above extends Position {}

abstract sig Tool { position: set Position }
abstract sig Tier1 extends Tool {}
one sig Gauge, Seam, Stride, Reel extends Tier1 {}
abstract sig Borrowed extends Tool {}
one sig Tmux, OtherBorrowed extends Borrowed {}    // OtherBorrowed: every other borrowed tool

fact positionTable {
  // What a position reaches: how Linux address spaces and PTYs work.
  Inside.reaches = BashAddressSpace + PtySlave
  Below.reaches = PtySlave + ExplicitPipeOrProc
  Above.reaches = PtyMaster + ExplicitPipeOrProc
  // Where a tool sits: `position` in tools.toml. A design choice, not a fact about Linux.
  Stride.position = Inside + Below
  Seam.position = Below
  Gauge.position = Below
  Reel.position = Above
  Tmux.position = Above
  OtherBorrowed.position = Below
}

// ---------------------------------------------------------------------------
// Operators (tools.toml)
// ---------------------------------------------------------------------------

enum Carrier {
  KernelPort, JsonlPorts, JsonPortsEnvelope, SignalTarget, PipelineSignalApplied,
  GitWorktree, UnifiedPatch, IndexUpdated,
  SearchQuery, JsonlRg, Loc, EditorSession,
  ShellHistory, CommandText,
  RustCrate, JsonlCargo,
  ManDb, ManStream, CoherentPagerView,
  SessionTranscript, JsonlLoc,
  GitHistory, CommitList, CommitRef, CommitDiffView,
  BytePair, DiffView
}

enum Closure { C1, C2, C4 }    // zero scraping, zero retyping, coherence

abstract sig Operator {
  tool: one Tool,
  from: one Carrier,
  to: one Carrier,
  violates: set Closure
}
one sig gauge_ports_jsonl, gauge_ports_json, jq_explode_ports, stride_pick_ports,
  gauge_signal_stdin, seam_pick_hunk, git_apply_cached, rg_json, seam_lens_rg_loc,
  manual_retype_rg_loc, strop_open_loc, stride_search_ctrl_r, cargo_check_json,
  seam_lens_cargo_loc, man_render, seam_styled_pager, bat_man_pager_incoherent, reel_locs,
  seam_lens_loc, git_log_jsonl, stride_pick_commit_record, cut_scrape_commit_hash,
  seam_show_commit_range, seam_diff_pair extends Operator {}

pred row[o: Operator, t: Tool, a, b: Carrier, bad: set Closure] {
  o.tool = t
  o.from = a
  o.to = b
  o.violates = bad
}

fact operatorTable {
  row[gauge_ports_jsonl, Gauge, KernelPort, JsonlPorts, none]
  row[gauge_ports_json, Gauge, KernelPort, JsonPortsEnvelope, none]
  row[jq_explode_ports, OtherBorrowed, JsonPortsEnvelope, JsonlPorts, none]
  row[stride_pick_ports, Stride, JsonlPorts, SignalTarget, none]
  row[gauge_signal_stdin, Gauge, SignalTarget, PipelineSignalApplied, none]
  row[seam_pick_hunk, Seam, GitWorktree, UnifiedPatch, none]
  row[git_apply_cached, OtherBorrowed, UnifiedPatch, IndexUpdated, none]
  row[rg_json, OtherBorrowed, SearchQuery, JsonlRg, none]
  row[seam_lens_rg_loc, Seam, JsonlRg, Loc, none]
  row[manual_retype_rg_loc, OtherBorrowed, JsonlRg, Loc, C2]
  row[strop_open_loc, OtherBorrowed, Loc, EditorSession, none]
  row[stride_search_ctrl_r, Stride, ShellHistory, CommandText, none]
  row[cargo_check_json, OtherBorrowed, RustCrate, JsonlCargo, none]
  row[seam_lens_cargo_loc, Seam, JsonlCargo, Loc, none]
  row[man_render, OtherBorrowed, ManDb, ManStream, none]
  row[seam_styled_pager, Seam, ManStream, CoherentPagerView, none]
  row[bat_man_pager_incoherent, OtherBorrowed, ManStream, CoherentPagerView, C4]
  row[reel_locs, Reel, SessionTranscript, JsonlLoc, none]
  row[seam_lens_loc, Seam, JsonlLoc, Loc, none]
  row[git_log_jsonl, OtherBorrowed, GitHistory, CommitList, none]
  row[stride_pick_commit_record, Stride, CommitList, CommitRef, none]
  row[cut_scrape_commit_hash, OtherBorrowed, CommitList, CommitRef, C1]
  row[seam_show_commit_range, Seam, CommitRef, CommitDiffView, none]
  row[seam_diff_pair, Seam, BytePair, DiffView, none]
}

// ---------------------------------------------------------------------------
// Capabilities (tasks.toml)
// ---------------------------------------------------------------------------

abstract sig Capability {}
abstract sig Task extends Capability { start: one Carrier, goal: one Carrier }
one sig T02, T04, T05, T08, T09, T10, T11, T14, T22 extends Task {}
abstract sig Observation extends Capability { substrate: one Substrate }
one sig ObserveShellState, ObserveEveryByte extends Observation {}

pred task[t: Task, a, b: Carrier] {
  t.start = a
  t.goal = b
}

fact capabilityTable {
  task[T02, KernelPort, PipelineSignalApplied]
  task[T04, GitWorktree, IndexUpdated]
  task[T05, SearchQuery, EditorSession]
  task[T08, ShellHistory, CommandText]
  task[T09, RustCrate, EditorSession]
  task[T10, ManDb, CoherentPagerView]
  task[T11, SessionTranscript, EditorSession]
  task[T14, GitHistory, CommitDiffView]
  task[T22, BytePair, DiffView]
  ObserveShellState.substrate = BashAddressSpace
  ObserveEveryByte.substrate = PtyMaster
}

// One stage: an operator of an available tool that breaks none of the enforced closures.
fun stage[tools: set Tool, enforced: set Closure, ops: set Operator]: Carrier -> Carrier {
  { a, b: Carrier | some o: ops |
      o.tool in tools and no o.violates & enforced and o.from = a and o.to = b }
}

fun upTo3[r: Carrier -> Carrier]: Carrier -> Carrier { r + r.r + r.r.r }

// The capability is there with the borrowed tools and the given Tier 1 tools.
pred provided[c: Capability, tools: set Tier1, enforced: set Closure] {
  c in Task implies
    c.start -> c.goal in upTo3[stage[tools + Borrowed, enforced, Operator]]
  c in Observation implies
    c.substrate in (tools + Borrowed).position.reaches
}

// ---------------------------------------------------------------------------
// Properties
// ---------------------------------------------------------------------------

assert Tier1Suffices {
  all c: Capability | provided[c, Tier1, Closure]
}

// Removing one tool loses exactly these capabilities. Every tool occurs, so none is redundant for
// this sample. ObserveEveryByte does not occur: `tmux` sits Above too, so `reel` is not needed to
// see every byte. `reel` is needed for T11, because no other operator reads the transcript.
fun necessity: Capability -> Tier1 {
  T02 -> (Gauge + Stride) + T04 -> Seam + T05 -> Seam + T08 -> Stride + T09 -> Seam
  + T10 -> Seam + T11 -> (Reel + Seam) + T14 -> (Stride + Seam) + T22 -> Seam
  + ObserveShellState -> Stride
}
assert EachTier1ToolIsNecessary {
  all c: Capability, t: Tier1 |
    not provided[c, Tier1 - t, Closure] iff c -> t in necessity
}

// Without one closure, a borrowed shortcut replaces a Tier 1 tool. The three shortcuts are rows
// that tools.toml holds in order to be rejected. (With all three closures
// the tool is necessary: that is the previous assert.)
assert ClosuresAreNecessary {
  provided[T14, Tier1 - Stride, Closure - C1]
  provided[T05, Tier1 - Seam, Closure - C2]
  provided[T10, Tier1 - Seam, Closure - C4]
}

// Without `gauge --ports --jsonl`, T02 needs a fourth stage (`jq`) to open the envelope.
assert JsonlPortsKeepsT02WithinThreeStages {
  let r = stage[Tool, Closure, Operator - gauge_ports_jsonl] {
    T02.start -> T02.goal not in upTo3[r]
    T02.start -> T02.goal in r.r.r.r
  }
}

check Tier1Suffices for 4 expect 0
check EachTier1ToolIsNecessary for 4 expect 0
check ClosuresAreNecessary for 4 expect 0
check JsonlPortsKeepsT02WithinThreeStages for 4 expect 0

run TableIsConsistent {} for 4 expect 1
