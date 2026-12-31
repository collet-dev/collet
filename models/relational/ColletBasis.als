/*
 * Spec: docs/terminal-basis.md, docs/basis/tools.toml, docs/basis/tasks.toml,
 *       docs/rfcs/0002-gauge-observatory.md, docs/rfcs/0007-basis-revision-and-tier1-audit.md,
 *       docs/rfcs/0010-universal-lenses.md, docs/rfcs/0013-reel-transcript-relay.md
 * Model: models/relational/ColletBasis.als
 *
 * Executable Alloy 6.2 Relational & Electrum Temporal Adversary Model for Collet (B_2).
 *
 * Honest Scope & Non-Overlapping Verification Boundary (`bounded-model`):
 *   - Bounded relational & temporal model checking (`for 3..4`, `2..9 steps`); pure functional
 *     parsers, codecs, and real `docs/basis/{tools,tasks}.toml` 26-task BFS checks live in Rust
 *     unit/property tests and `tests/basis.rs`.
 *   - Authoritative Boundaries Modeled:
 *       1. Linux 3-Plane FD Physics (Inside, Below, Above) & Nonce-Isolated Recall (`reel`):
 *          process address-space & PTY master/slave FD visibility proving why Inside (`libstride.so`)
 *          and Below (`stride`, `seam`, `gauge`) physically cannot read prior sibling child stdout
 *          written to `/dev/pts/N`, necessitating an Above PTY master (`reel`), with session-nonce
 *          isolation against remote `ssh` OSC 133 spoofing, AltScreen pause, and `ignorespace`.
 *       2. Coupled Planes & Reified Effects (`C5`): interactive `/dev/tty` Mealy reducers (H)
 *          never mutate workstation state directly; every mutation requires a strictly prior
 *          reified effect consumed by a machine-plane (M) morphism.
 *       3. Projected Sub-Object Selection (`L-IVa` / Pager Degeneracy) & `k <= 3` Closure:
 *          `sigma_pi(xs) <=_ord xs` preserves exact input record multiplicity and strict relative
 *          input order, empty selection yields empty output and zero effects, and schema-locked
 *          `RecPortJsonl` is both sufficient and necessary under `C1` (Zero-Scraping) and `C2`
 *          (Zero-Retyping) for `k <= 3` interactive port signaling.
 *       4. Race-Free 4-Phase `ProcessRef(pid, start_ticks)` `pidfd` Signaling (`bins/gauge/src/pidfd.rs`):
 *          under an active multi-shot OS PID-reuse adversary interleaved before or between
 *          `open_pidfd(pid)`, `read_live_stat(pid)`, `read_fdinfo(handle)`, and
 *          `pidfd_send_signal(handle)`, `gauge signal` never authorizes a reaped handle and
 *          never delivers a signal to a recycled impostor process.
 *       5. `|Tier 1| = 4` Structural Minimality & Honest Borrowed-Editor Attribution:
 *          with `__collet_edit_loc` / `strop.open_loc` honestly modeled as borrowed (`no ownerTool`,
 *          matching `docs/basis/tools.toml`), all four Tier 1 instruments (`gauge`, `seam`,
 *          `stride`, `reel`) are jointly sufficient and individually irredundant under `C1`, `C2`, `C4`.
 *
 * Calibration (`TAU-A105` Two-Law Soundness):
 *   - Zero inline `Mutant_*` assertions in this file; zero `0`-scope subsystem disables.
 *   - Non-Tautology Probe (`TAU-A105a`): stripping `fact ColletProtocolAndTraces` (or all `fact`
 *     blocks) flips 5/5 `check` assertions from UNSAT to SAT.
 *   - True Single-Line Perturbation Mutants (`TAU-A105b`, `models/relational/mutants/M01..M20_*.als`):
 *     each drops/weakens one guard and executes the byte-identical `assert <Inv>` (`expect 1`).
 */
module ColletBasis

open util/ordering[Ticks] as TickOrd
open util/ordering[SeqIdx] as IdxOrd

enum Bool { True, False }

// ============================================================================
// 1. Linux 3-Plane FD Physics (`Inside`, `Below`, `Above`) & Recall (`reel`)
// ============================================================================

enum Position { Inside, Below, Above }

abstract sig FdSubstrate {}
// Bash virtual memory: Readline line buffer, shell variables, prompt, cwd.
one sig BashAddressSpace extends FdSubstrate {}
// Slave PTY `/dev/pts/N` (`/dev/tty` controlling terminal for foreground children).
one sig PtySlave extends FdSubstrate {}
// Master PTY fd (`/dev/ptmx`) sitting between host terminal emulator and `/bin/bash`.
one sig PtyMaster extends FdSubstrate {}
// Explicit pipes, files, `.git`, and live `/proc` snapshots passed directly to a child.
one sig ExplicitPipeOrProc extends FdSubstrate {}

one sig FdPhysicsWorld {
  accessible: Position -> set FdSubstrate
}

fun accessibleSubstrates[posSet: set Position]: set FdSubstrate {
  posSet.(FdPhysicsWorld.accessible)
}

// Kernel PTY causality law: historical bytes written to `/dev/pts/N` by an exited sibling
// are physically observable iff the observer held `PtyMaster` while the sibling ran.
pred canPhysicallyObservePriorSiblingPts[posSet: set Position] {
  PtyMaster in accessibleSubstrates[posSet]
}

// Owned Tier 1 instruments (`|Tier 1| = 4`).
abstract sig Tier1Tool {
  positions: set Position
}
one sig StrideTool extends Tier1Tool {} // Inside (`libstride.so`) + Below (`stride` CLI / `pick`)
one sig SeamTool   extends Tier1Tool {} // Below (diff/hunk reviewer, coherent pager & diagnostic lens)
one sig GaugeTool  extends Tier1Tool {} // Below (live `/proc` + cgroups + ports + `pidfd` signal)
one sig ReelTool   extends Tier1Tool {} // Above (zero-emulation PTY relay & OSC 133 `Block` ring)

// Session-nonce & AltScreen OSC 133 block segmentation (`reel`, Laws R-I & R-III).
sig SessionNonce {}
sig PtsOutputSpan {
  markNonce: lone SessionNonce,
  inAltScreen: one Bool,
  ignorespace: one Bool
}

one sig ReelRing {
  activeNonce: one SessionNonce,
  sealedSpans: set PtsOutputSpan
}

pred sealedIntoReelRing[span: PtsOutputSpan, hostNonce: SessionNonce] {
  span.markNonce = hostNonce
  span.inAltScreen = False
  span.ignorespace = False
}

pred fdPhysicsAndReelProtocol {
  FdPhysicsWorld.accessible[Inside] = BashAddressSpace + PtySlave
  FdPhysicsWorld.accessible[Below]  = PtySlave + ExplicitPipeOrProc
  FdPhysicsWorld.accessible[Above]  = PtyMaster + ExplicitPipeOrProc

  StrideTool.positions = Inside + Below
  SeamTool.positions   = Below
  GaugeTool.positions  = Below
  ReelTool.positions   = Above

  all s: ReelRing.sealedSpans | sealedIntoReelRing[s, ReelRing.activeNonce]
}

// ============================================================================
// 2. Typed Carriers, Projected Sub-Object Selection (`L-IVa`) & `k <= 3` Basis
// ============================================================================

enum Carrier {
  KernelPortCarrier,        // Live kernel listening-port snapshot (`KernelPort`)
  SessionTranscriptCarrier, // Above-shell recorded session transcript (`SessionTranscript`)
  GitWorktreeCarrier,       // Working tree unstaged diff (`GitWorktree`)
  RustCrateCarrier,         // Rust workspace build target (`RustCrate`)
  ManStreamCarrier,         // Rendered manpage stream (`ManStream`)
  ShellHistoryCarrier,      // Interactive shell history (`ShellHistory`)
  JsonArrayEnvelope,        // Legacy B_1 JSON envelope wrapping `.data.ports[]` (`Json<ports_envelope>`)
  RecPortJsonl,             // Schema-locked `Stream<Rec<gauge.port.v1>>` (`Jsonl<ports>`)
  RecLocJsonl,              // Schema-locked `Stream<Rec<collet.loc.v1>>` (`Jsonl<loc>`)
  RecDiagJsonl,             // Structured compiler diagnostic stream (`Jsonl<cargo>`)
  LocHandoff,               // Resolved `(path, line, col)` location datum (`Loc`)
  UnifiedPatchCarrier,      // Selected unified diff patch (`UnifiedPatch`)
  SignalReceipt,            // Verified `pidfd` signal outcome (`PipelineSignalApplied`)
  StagedIndexReceipt,       // Staged git index update (`IndexUpdated`)
  EditorOpenedAtLoc,        // Borrowed `$EDITOR`/`strop` opened at `(path, line, col)` (`EditorSession`)
  ViewedDiff,               // Virtualized side-by-side / unified diff view (`DiffView`)
  CoherentPagerView,        // Carbon Canon coherent pager surface (`CoherentPagerView`)
  CommandTextCarrier        // Recalled shell command line (`CommandText`)
}

abstract sig Operator {
  ownerTool: lone Tier1Tool, // `none` = Borrowed Giant / 0-fork shell glue (`jq`, `git`, `cargo`, `strop`/`__collet_edit_loc`)
  inCarrier: one Carrier,
  outCarrier: one Carrier,
  scrapesProse: one Bool,    // Violates C1 (Zero-Scraping) if True
  requiresRetype: one Bool,  // Violates C2 (Zero-Retyping) if True
  violatesC4: one Bool       // Violates C4 (Coherence) if True
}

one sig OpGaugePortsJsonl, OpGaugePortsEnvelope, OpJqExplodePorts,
        OpStridePickPort, OpGaugeSignalJsonl, OpStrideSearchHistory,
        OpReelLocsJsonl, OpStridePickLoc, OpSeamLensLoc,
        OpBorrowedCargoCheckJson, OpSeamLensDiagLoc, OpBorrowedEditLoc,
        OpSeamPickHunk, OpBorrowedGitApplyCached,
        OpReelOutDiffSeam, OpSeamStyledPager,
        OpProseScrapePorts, OpManualRetypePort, OpManualRetypeDiagLoc,
        OpIncoherentLessPager extends Operator {}

pred cleanOp[op: Operator] {
  op.scrapesProse = False
  op.requiresRetype = False
  op.violatesC4 = False
}

pred operatorCatalogueProtocol {
  // T02 (B_2): `gauge --ports --jsonl | stride pick --jsonl | gauge signal --stdin-jsonl` (k = 3)
  OpGaugePortsJsonl.ownerTool = GaugeTool
  OpGaugePortsJsonl.inCarrier = KernelPortCarrier and OpGaugePortsJsonl.outCarrier = RecPortJsonl
  cleanOp[OpGaugePortsJsonl]

  // Legacy B_1 envelope emitter (`gauge --ports --json`) -> forces `jq` stage (k = 4 > 3)
  OpGaugePortsEnvelope.ownerTool = GaugeTool
  OpGaugePortsEnvelope.inCarrier = KernelPortCarrier and OpGaugePortsEnvelope.outCarrier = JsonArrayEnvelope
  cleanOp[OpGaugePortsEnvelope]

  // Borrowed Giant `jq -c '.data.ports[]'`
  no OpJqExplodePorts.ownerTool
  OpJqExplodePorts.inCarrier = JsonArrayEnvelope and OpJqExplodePorts.outCarrier = RecPortJsonl
  cleanOp[OpJqExplodePorts]

  // `stride pick --jsonl --show ...` (L-IVa order-preserving projected selection)
  OpStridePickPort.ownerTool = StrideTool
  OpStridePickPort.inCarrier = RecPortJsonl and OpStridePickPort.outCarrier = RecPortJsonl
  cleanOp[OpStridePickPort]

  // `gauge signal --stdin-jsonl`
  OpGaugeSignalJsonl.ownerTool = GaugeTool
  OpGaugeSignalJsonl.inCarrier = RecPortJsonl and OpGaugeSignalJsonl.outCarrier = SignalReceipt
  cleanOp[OpGaugeSignalJsonl]

  // T08: `stride search --inline`
  OpStrideSearchHistory.ownerTool = StrideTool
  OpStrideSearchHistory.inCarrier = ShellHistoryCarrier and OpStrideSearchHistory.outCarrier = CommandTextCarrier
  cleanOp[OpStrideSearchHistory]

  // T11: `reel locs --jsonl` -> (`seam --lens=loc --locate` OR `stride pick --jsonl`) -> borrowed `__collet_edit_loc`
  OpReelLocsJsonl.ownerTool = ReelTool
  OpReelLocsJsonl.inCarrier = SessionTranscriptCarrier and OpReelLocsJsonl.outCarrier = RecLocJsonl
  cleanOp[OpReelLocsJsonl]

  OpStridePickLoc.ownerTool = StrideTool
  OpStridePickLoc.inCarrier = RecLocJsonl and OpStridePickLoc.outCarrier = LocHandoff
  cleanOp[OpStridePickLoc]

  OpSeamLensLoc.ownerTool = SeamTool
  OpSeamLensLoc.inCarrier = RecLocJsonl and OpSeamLensLoc.outCarrier = LocHandoff
  cleanOp[OpSeamLensLoc]

  // T09: borrowed `cargo check --message-format=json` -> `seam --lens=loc --locate` -> borrowed `__collet_edit_loc`
  no OpBorrowedCargoCheckJson.ownerTool
  OpBorrowedCargoCheckJson.inCarrier = RustCrateCarrier and OpBorrowedCargoCheckJson.outCarrier = RecDiagJsonl
  cleanOp[OpBorrowedCargoCheckJson]

  OpSeamLensDiagLoc.ownerTool = SeamTool
  OpSeamLensDiagLoc.inCarrier = RecDiagJsonl and OpSeamLensDiagLoc.outCarrier = LocHandoff
  cleanOp[OpSeamLensDiagLoc]

  // Honest attribution (`docs/basis/tools.toml` `strop.open_loc` / `__collet_edit_loc`): borrowed (`no ownerTool`)!
  no OpBorrowedEditLoc.ownerTool
  OpBorrowedEditLoc.inCarrier = LocHandoff and OpBorrowedEditLoc.outCarrier = EditorOpenedAtLoc
  cleanOp[OpBorrowedEditLoc]

  // T04: `seam --pick-hunk | git apply --cached`
  OpSeamPickHunk.ownerTool = SeamTool
  OpSeamPickHunk.inCarrier = GitWorktreeCarrier and OpSeamPickHunk.outCarrier = UnifiedPatchCarrier
  cleanOp[OpSeamPickHunk]

  no OpBorrowedGitApplyCached.ownerTool
  OpBorrowedGitApplyCached.inCarrier = UnifiedPatchCarrier and OpBorrowedGitApplyCached.outCarrier = StagedIndexReceipt
  cleanOp[OpBorrowedGitApplyCached]

  // T22: `seam <(reel out -2) <(reel out -1)`
  OpReelOutDiffSeam.ownerTool = SeamTool
  OpReelOutDiffSeam.inCarrier = SessionTranscriptCarrier and OpReelOutDiffSeam.outCarrier = ViewedDiff
  cleanOp[OpReelOutDiffSeam]

  // T10: `man <page> | seam --man`
  OpSeamStyledPager.ownerTool = SeamTool
  OpSeamStyledPager.inCarrier = ManStreamCarrier and OpSeamStyledPager.outCarrier = CoherentPagerView
  cleanOp[OpSeamStyledPager]

  // C1 counterexample (`ss -tulpn | awk ...`): prose scraping
  no OpProseScrapePorts.ownerTool
  OpProseScrapePorts.inCarrier = KernelPortCarrier and OpProseScrapePorts.outCarrier = RecPortJsonl
  OpProseScrapePorts.scrapesProse = True and OpProseScrapePorts.requiresRetype = False and OpProseScrapePorts.violatesC4 = False

  // C2 counterexamples: human visually reads `gauge` port view / compiler JSON and manually retypes PID or path:line
  no OpManualRetypePort.ownerTool
  OpManualRetypePort.inCarrier = KernelPortCarrier and OpManualRetypePort.outCarrier = RecPortJsonl
  OpManualRetypePort.scrapesProse = False and OpManualRetypePort.requiresRetype = True and OpManualRetypePort.violatesC4 = False

  no OpManualRetypeDiagLoc.ownerTool
  OpManualRetypeDiagLoc.inCarrier = RecDiagJsonl and OpManualRetypeDiagLoc.outCarrier = LocHandoff
  OpManualRetypeDiagLoc.scrapesProse = False and OpManualRetypeDiagLoc.requiresRetype = True and OpManualRetypeDiagLoc.violatesC4 = False

  // C4 counterexample (`bat.man_pager_incoherent`): legacy `less` keymap breaks Carbon Canon coherence
  no OpIncoherentLessPager.ownerTool
  OpIncoherentLessPager.inCarrier = ManStreamCarrier and OpIncoherentLessPager.outCarrier = CoherentPagerView
  OpIncoherentLessPager.scrapesProse = False and OpIncoherentLessPager.requiresRetype = False and OpIncoherentLessPager.violatesC4 = True
}

pred operatorAdmitted[op: Operator, enabledTools: set Tier1Tool] {
  op.scrapesProse = False
  op.requiresRetype = False
  op.violatesC4 = False
  (some op.ownerTool) implies (op.ownerTool in enabledTools)
}

// Reachability in <= 3 domain-process stages under C1 (Zero-Scraping), C2 (Zero-Retyping), and C4 (Coherence).
pred reachableInK3[startC, goalC: Carrier, allowedOps: set Operator, enabledTools: set Tier1Tool] {
  (some o1: allowedOps |
    operatorAdmitted[o1, enabledTools] and
    o1.inCarrier = startC and o1.outCarrier = goalC)
  or
  (some o1, o2: allowedOps |
    operatorAdmitted[o1, enabledTools] and operatorAdmitted[o2, enabledTools] and
    o1.inCarrier = startC and o1.outCarrier = o2.inCarrier and o2.outCarrier = goalC)
  or
  (some o1, o2, o3: allowedOps |
    operatorAdmitted[o1, enabledTools] and operatorAdmitted[o2, enabledTools] and
    operatorAdmitted[o3, enabledTools] and
    o1.inCarrier = startC and o1.outCarrier = o2.inCarrier and
    o2.outCarrier = o3.inCarrier and o3.outCarrier = goalC)
}

// Interactive port-signaling task (`T02`) requires an interactive selection stage (`OpStridePickPort`)
// between port discovery (`KernelPortCarrier`) and signal delivery (`SignalReceipt`) within k <= 3.
pred interactivePortSignalInK3[allowedOps: set Operator, enabledTools: set Tier1Tool] {
  (some o1, o2: allowedOps |
    (o1 = OpStridePickPort or o2 = OpStridePickPort) and
    operatorAdmitted[o1, enabledTools] and operatorAdmitted[o2, enabledTools] and
    o1.inCarrier = KernelPortCarrier and o1.outCarrier = o2.inCarrier and o2.outCarrier = SignalReceipt)
  or
  (some o1, o2, o3: allowedOps |
    (o1 = OpStridePickPort or o2 = OpStridePickPort or o3 = OpStridePickPort) and
    operatorAdmitted[o1, enabledTools] and operatorAdmitted[o2, enabledTools] and
    operatorAdmitted[o3, enabledTools] and
    o1.inCarrier = KernelPortCarrier and o1.outCarrier = o2.inCarrier and
    o2.outCarrier = o3.inCarrier and o3.outCarrier = goalCarrierSignal)
}

fun goalCarrierSignal : one Carrier { SignalReceipt }

// Projected Sub-Object Selection (`sigma_pi`: Law L-IVa & Pager Degeneracy).
sig SeqIdx {}
sig DisplayRow {}
sig JsonlRecord {
  displayProjection: one DisplayRow
}

sig SelectionRun {
  inputStream: SeqIdx -> lone JsonlRecord,
  chosenPositions: set SeqIdx,
  outputStream: SeqIdx -> lone JsonlRecord,
  originSlot: SeqIdx -> lone SeqIdx,
  emittedEffects: set ReifiedEffect
}

pred validProjectedSelection[sel: SelectionRun] {
  all i: sel.chosenPositions | some sel.inputStream[i]

  all outIdx: SeqIdx |
    (some sel.outputStream[outIdx]) iff (some sel.originSlot[outIdx])
  sel.originSlot[SeqIdx] = sel.chosenPositions

  all outIdx: SeqIdx | some sel.originSlot[outIdx] implies {
    sel.outputStream[outIdx] = sel.inputStream[sel.originSlot[outIdx]]
  }

  // Strict input-order preservation (`L-IVa`: `sigma_pi(xs) <=_ord xs`).
  all disj o1, o2: SeqIdx |
    (some sel.originSlot[o1] and some sel.originSlot[o2] and IdxOrd/lt[o1, o2])
      implies IdxOrd/lt[sel.originSlot[o1], sel.originSlot[o2]]

  // Pager Degeneracy: empty selection emits zero reified effects.
  (no sel.chosenPositions) implies no sel.emittedEffects
}

// ============================================================================
// 3. Coupled Planes (`C5` Reified Effects) & Multi-Shot 4-Step `pidfd` Game
// ============================================================================

sig Pid {}
sig Ticks {}

sig Proc {
  assignedPid: one Pid,
  birthTicks: one Ticks
}

abstract sig ReifiedEffect {}
sig SignalProcEffect extends ReifiedEffect {
  effPid: one Pid,
  effTicks: one Ticks
}
sig StagePatchEffect extends ReifiedEffect {
  effPatchId: one PatchAtom
}
sig PatchAtom {}

// Exact 4-phase state machine of `send_one_verified` in `bins/gauge/src/pidfd.rs`:
// `open_pidfd(pid)` -> `read_live_stat(pid)` -> `read_fdinfo(&handle)` + `verify_signal_target` -> `send_signal(&handle)`
enum SigPhase { SigIdle, SigPidfdOpened, SigStatRead, SigVerifiedReady, SigFinished }

enum StepTrigger { TriggerTtyKey, TriggerPipeMorphism, TriggerKernelOS, TriggerIdle }

one sig World {
  // --- Kernel process table & monotonic boot clock (`H_MonotonicStartTicks`) ---
  var nowTicks: one Ticks,
  var liveAtPid: Pid -> lone Proc,
  var deadProcs: set Proc,
  var signaledProcs: set Proc,

  // --- Workstation mutable domain state (staged patches + delivered signals) ---
  var stagedPatches: set PatchAtom,

  // --- Interactive TTY plane (H) Mealy view state & reified effect outbox ---
  var ttyCursorIdx: lone SeqIdx,
  var pendingEffects: set ReifiedEffect,
  var stepTrigger: one StepTrigger,

  // --- Multi-shot `gauge signal` `pidfd` verification state (`bins/gauge/src/pidfd.rs`) ---
  var authorizedTargets: set Proc,
  var intendedTarget: lone Proc,
  var reqPid: lone Pid,
  var reqTicks: lone Ticks,
  var pinnedPidfdProc: lone Proc,
  var statTicksSnap: lone Ticks,
  var sigPhase: one SigPhase
}

pred distinctProcLifetimesProtocol {
  all disj p1, p2: Proc |
    (p1.assignedPid = p2.assignedPid) implies (p1.birthTicks != p2.birthTicks)
}

pred init {
  World.nowTicks = TickOrd/first
  some p0: Proc {
    p0.birthTicks = TickOrd/first
    all pid: Pid | pid = p0.assignedPid implies World.liveAtPid[pid] = p0 else no World.liveAtPid[pid]
  }
  no World.deadProcs
  no World.signaledProcs
  no World.stagedPatches
  no World.ttyCursorIdx
  no World.pendingEffects
  World.stepTrigger = TriggerIdle
  no World.authorizedTargets
  no World.intendedTarget
  no World.reqPid
  no World.reqTicks
  no World.pinnedPidfdProc
  no World.statTicksSnap
  World.sigPhase = SigIdle
}

pred unchangedKernelAndSignals {
  World.nowTicks' = World.nowTicks
  World.liveAtPid' = World.liveAtPid
  World.deadProcs' = World.deadProcs
  World.signaledProcs' = World.signaledProcs
}

pred unchangedSigDriver {
  World.authorizedTargets' = World.authorizedTargets
  World.intendedTarget' = World.intendedTarget
  World.reqPid' = World.reqPid
  World.reqTicks' = World.reqTicks
  World.pinnedPidfdProc' = World.pinnedPidfdProc
  World.statTicksSnap' = World.statTicksSnap
  World.sigPhase' = World.sigPhase
}

// --- H-Plane Pure Mealy Transitions (`/dev/tty` interactive surfaces: `seam`, `stride pick`, `gauge`) ---

pred hStepNavigateTui[idx: SeqIdx] {
  World.ttyCursorIdx' = idx
  World.pendingEffects' = World.pendingEffects
  World.stagedPatches' = World.stagedPatches
  World.stepTrigger' = TriggerTtyKey
  unchangedKernelAndSignals
  unchangedSigDriver
}

pred hStepReifyPatchEffect[e: StagePatchEffect] {
  e not in World.pendingEffects
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.pendingEffects' = World.pendingEffects + e
  World.stagedPatches' = World.stagedPatches // C5: H-plane NEVER mutates `stagedPatches` directly!
  World.stepTrigger' = TriggerTtyKey
  unchangedKernelAndSignals
  unchangedSigDriver
}

// Multi-shot H-Plane signal reification: can re-arm whenever previous run is `SigIdle` or `SigFinished`.
pred hStepReifySignalEffect[p: Proc, e: SignalProcEffect] {
  World.sigPhase in SigIdle + SigFinished
  no (World.pendingEffects & SignalProcEffect)
  World.liveAtPid[p.assignedPid] = p
  e.effPid = p.assignedPid
  e.effTicks = p.birthTicks

  World.ttyCursorIdx' = World.ttyCursorIdx
  World.pendingEffects' = World.pendingEffects + e
  World.stagedPatches' = World.stagedPatches // C5: zero direct mutation!
  World.authorizedTargets' = World.authorizedTargets + p
  World.intendedTarget' = p
  World.reqPid' = e.effPid
  World.reqTicks' = e.effTicks
  no World.pinnedPidfdProc'
  no World.statTicksSnap'
  World.sigPhase' = SigIdle
  World.stepTrigger' = TriggerTtyKey
  unchangedKernelAndSignals
}

// --- M-Plane Effect Application Morphisms (`git apply --cached`, `gauge signal`) ---

pred mStepApplyPatchEffect[e: StagePatchEffect] {
  e in World.pendingEffects
  World.pendingEffects' = World.pendingEffects - e
  World.stagedPatches' = World.stagedPatches + e.effPatchId
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.stepTrigger' = TriggerPipeMorphism
  unchangedKernelAndSignals
  unchangedSigDriver
}

// `gauge signal` Step 1 (`open_pidfd`): pins the kernel `struct pid` currently at `reqPid`.
pred mStep1_GaugeOpenPidfd[e: SignalProcEffect] {
  e in World.pendingEffects
  World.sigPhase = SigIdle
  World.reqPid = e.effPid
  World.reqTicks = e.effTicks

  World.pendingEffects' = World.pendingEffects - e
  World.stagedPatches' = World.stagedPatches
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.authorizedTargets' = World.authorizedTargets
  World.intendedTarget' = World.intendedTarget
  World.reqPid' = World.reqPid
  World.reqTicks' = World.reqTicks
  no World.statTicksSnap'
  World.stepTrigger' = TriggerPipeMorphism
  unchangedKernelAndSignals

  some World.liveAtPid[e.effPid] implies {
    World.pinnedPidfdProc' = World.liveAtPid[e.effPid]
    World.sigPhase' = SigPidfdOpened
  } else {
    no World.pinnedPidfdProc'
    World.sigPhase' = SigFinished
  }
}

// `gauge signal` Step 2a (`read_live_stat`): reads `start_ticks` from `/proc/<reqPid>/stat`.
pred mStep2a_GaugeReadLiveStat {
  World.sigPhase = SigPidfdOpened
  World.stagedPatches' = World.stagedPatches
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.pendingEffects' = World.pendingEffects
  World.authorizedTargets' = World.authorizedTargets
  World.intendedTarget' = World.intendedTarget
  World.reqPid' = World.reqPid
  World.reqTicks' = World.reqTicks
  World.stepTrigger' = TriggerPipeMorphism
  unchangedKernelAndSignals

  some World.liveAtPid[World.reqPid] implies {
    World.pinnedPidfdProc' = World.pinnedPidfdProc
    World.statTicksSnap' = (World.liveAtPid[World.reqPid]).birthTicks
    World.sigPhase' = SigStatRead
  } else {
    no World.pinnedPidfdProc'
    no World.statTicksSnap'
    World.sigPhase' = SigFinished
  }
}

// `gauge signal` Step 2b (`read_fdinfo` + `verify_signal_target`):
// checks `statTicksSnap == reqTicks` AND `/proc/self/fdinfo/<pidfd>` `Pid: == reqPid`
// (i.e. `pinnedPidfdProc` has NOT exited/been reaped since `open_pidfd` and `read_live_stat`!).
pred mStep2b_GaugeVerifyStatAndFdinfo {
  World.sigPhase = SigStatRead
  World.stagedPatches' = World.stagedPatches
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.pendingEffects' = World.pendingEffects
  World.authorizedTargets' = World.authorizedTargets
  World.intendedTarget' = World.intendedTarget
  World.reqPid' = World.reqPid
  World.reqTicks' = World.reqTicks
  World.stepTrigger' = TriggerPipeMorphism
  unchangedKernelAndSignals

  (World.statTicksSnap = World.reqTicks and
   some World.pinnedPidfdProc and
   World.pinnedPidfdProc not in World.deadProcs and
   World.liveAtPid[World.reqPid] = World.pinnedPidfdProc)
  implies {
    World.pinnedPidfdProc' = World.pinnedPidfdProc
    World.statTicksSnap' = World.statTicksSnap
    World.sigPhase' = SigVerifiedReady
  } else {
    no World.pinnedPidfdProc'
    no World.statTicksSnap'
    World.sigPhase' = SigFinished
  }
}

// `gauge signal` Step 3 (`pidfd_send_signal`): delivers strictly via the pinned kernel `pidfd` handle.
pred mStep3_GaugePidfdSendSignal {
  World.sigPhase = SigVerifiedReady
  some pinned: World.pinnedPidfdProc {
    (pinned not in World.deadProcs and World.liveAtPid[pinned.assignedPid] = pinned)
      implies World.signaledProcs' = World.signaledProcs + pinned
      else World.signaledProcs' = World.signaledProcs
  }
  World.nowTicks' = World.nowTicks
  World.liveAtPid' = World.liveAtPid
  World.deadProcs' = World.deadProcs
  World.stagedPatches' = World.stagedPatches
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.pendingEffects' = World.pendingEffects
  World.authorizedTargets' = World.authorizedTargets
  World.intendedTarget' = World.intendedTarget
  World.reqPid' = World.reqPid
  World.reqTicks' = World.reqTicks
  no World.pinnedPidfdProc'
  no World.statTicksSnap'
  World.sigPhase' = SigFinished
  World.stepTrigger' = TriggerPipeMorphism
}

// --- OS / Adversary Transitions (Interleaved at ANY Point, Including Between `stat` and `fdinfo`!) ---

pred adversaryKillAndRecyclePid[pid: Pid, victim, impostor: Proc] {
  World.liveAtPid[pid] = victim
  impostor != victim
  impostor not in World.deadProcs
  impostor not in World.liveAtPid[Pid]
  impostor.assignedPid = pid
  TickOrd/gt[impostor.birthTicks, World.nowTicks]

  World.nowTicks' = impostor.birthTicks
  World.deadProcs' = World.deadProcs + victim
  World.liveAtPid' = World.liveAtPid ++ (pid -> impostor)
  World.signaledProcs' = World.signaledProcs
  World.stagedPatches' = World.stagedPatches
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.pendingEffects' = World.pendingEffects
  World.stepTrigger' = TriggerKernelOS
  unchangedSigDriver
}

pred adversaryProcExits[pid: Pid, victim: Proc] {
  World.liveAtPid[pid] = victim
  World.nowTicks' = World.nowTicks
  World.deadProcs' = World.deadProcs + victim
  World.liveAtPid' = World.liveAtPid - (pid -> victim)
  World.signaledProcs' = World.signaledProcs
  World.stagedPatches' = World.stagedPatches
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.pendingEffects' = World.pendingEffects
  World.stepTrigger' = TriggerKernelOS
  unchangedSigDriver
}

pred stutter {
  World.stepTrigger' = TriggerIdle
  World.stagedPatches' = World.stagedPatches
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.pendingEffects' = World.pendingEffects
  unchangedKernelAndSignals
  unchangedSigDriver
}

fact ColletProtocolAndTraces {
  fdPhysicsAndReelProtocol
  operatorCatalogueProtocol
  all sel: SelectionRun | validProjectedSelection[sel]
  distinctProcLifetimesProtocol
  init
  always (
    (some idx: SeqIdx | hStepNavigateTui[idx])
    or (some e: StagePatchEffect | hStepReifyPatchEffect[e])
    or (some p: Proc, e: SignalProcEffect | hStepReifySignalEffect[p, e])
    or (some e: StagePatchEffect | mStepApplyPatchEffect[e])
    or (some e: SignalProcEffect | mStep1_GaugeOpenPidfd[e])
    or mStep2a_GaugeReadLiveStat
    or mStep2b_GaugeVerifyStatAndFdinfo
    or mStep3_GaugePidfdSendSignal
    or (some pid: Pid, v, imp: Proc | adversaryKillAndRecyclePid[pid, v, imp])
    or (some pid: Pid, v: Proc | adversaryProcExits[pid, v])
    or stutter
  )
}

// ============================================================================
// 4. Authoritative Safety & Soundness Assertions (`expect 0`, MUST Be UNSAT)
// ============================================================================

// Assertion 1: Linux 3-Plane FD Physics & Nonce-Isolated Recall (`reel`).
assert ThreePlaneFdPhysicsAndReelIsolation {
  not canPhysicallyObservePriorSiblingPts[Inside + Below]
  and
  BashAddressSpace in accessibleSubstrates[StrideTool.positions]
  and
  not canPhysicallyObservePriorSiblingPts[(Tier1Tool - ReelTool).positions]
  and
  (all t: Tier1Tool |
    canPhysicallyObservePriorSiblingPts[t.positions] iff t = ReelTool)
  and
  (all span: ReelRing.sealedSpans |
    span.markNonce = ReelRing.activeNonce and
    span.inAltScreen = False and
    span.ignorespace = False)
}

// Assertion 2 (Closure C5 — Strict Two-Step Reified-Effect Causality):
// Workstation state starts clean, never mutates on a `/dev/tty` key event, and every newly
// staged patch or delivered signal is causally preceded in a strictly earlier state by a
// reified effect in `World.pendingEffects` (consumed when applied).
assert C5_InteractiveReducersNeverMutateDirectly {
  no World.stagedPatches and no World.signaledProcs
  always (
    (World.stepTrigger' = TriggerTtyKey implies (
      World.stagedPatches' = World.stagedPatches and
      World.signaledProcs' = World.signaledProcs
    ))
    and
    (all pa: World.stagedPatches' - World.stagedPatches |
      some e: World.pendingEffects |
        e.effPatchId = pa and e not in World.pendingEffects')
    and
    (all pr: World.signaledProcs' - World.signaledProcs |
      once (some e: World.pendingEffects |
        e.effPid = pr.assignedPid and
        e.effTicks = pr.birthTicks and
        pr not in World.signaledProcs))
  )
}

// Assertion 3 (Law L-IVa, Pager Degeneracy & `k <= 3` JSONL C1/C2 Closure):
// Projected selection preserves exact selected record multiplicity and strict relative input
// order without naming `originSlot`, empty selection emits zero records and zero effects, and
// `OpGaugePortsJsonl` (`RecPortJsonl`) is both sufficient and necessary under C1 & C2 for `k <= 3`.
assert LIVa_ProjectedSelectionSoundnessAndK3Closure {
  (all sel: SelectionRun | {
    sel.outputStream[SeqIdx] = sel.inputStream[sel.chosenPositions]
    all r: JsonlRecord |
      #(sel.outputStream.r) = #((sel.chosenPositions <: sel.inputStream).r)
    all disj o1, o2: SeqIdx |
      (some sel.outputStream[o1] and some sel.outputStream[o2] and IdxOrd/lt[o1, o2])
        implies (some i1, i2: sel.chosenPositions |
          IdxOrd/lt[i1, i2] and
          sel.inputStream[i1] = sel.outputStream[o1] and
          sel.inputStream[i2] = sel.outputStream[o2])
    (no sel.chosenPositions) implies (no sel.outputStream and no sel.emittedEffects)
  })
  and
  interactivePortSignalInK3[Operator, Tier1Tool]
  and
  not interactivePortSignalInK3[Operator - OpGaugePortsJsonl, Tier1Tool]
}

// Assertion 4 (Race-Free Multi-Shot 4-Step `ProcessRef(pid, start_ticks)` `pidfd` Signaling):
// Across all multi-shot OS PID-recycling interleavings (including exit/recycle between
// `read_live_stat` and `read_fdinfo`), `verify_signal_target` never authorizes a reaped
// handle and `pidfd_send_signal` never delivers to an unauthorized or recycled impostor.
assert RaceFreePidfdNeverSignalsRecycledProcess {
  always (
    World.signaledProcs in World.authorizedTargets
    and
    (all p: World.signaledProcs' - World.signaledProcs |
      p = World.intendedTarget and
      p.assignedPid = World.reqPid and
      p.birthTicks = World.reqTicks)
    and
    (World.sigPhase = SigVerifiedReady implies
      World.pinnedPidfdProc = World.intendedTarget)
    and
    ((World.sigPhase != SigVerifiedReady and World.sigPhase' = SigVerifiedReady) implies
      World.pinnedPidfdProc' not in World.deadProcs')
  )
}

// Assertion 5 (`|Tier 1| = 4` Structural Minimality with Borrowed `__collet_edit_loc`):
pred fullB2Capabilities[tools: set Tier1Tool] {
  canPhysicallyObservePriorSiblingPts[tools.positions]
  BashAddressSpace in accessibleSubstrates[tools.positions]
  reachableInK3[ShellHistoryCarrier, CommandTextCarrier, Operator, tools]
  interactivePortSignalInK3[Operator, tools]
  reachableInK3[SessionTranscriptCarrier, EditorOpenedAtLoc, Operator, tools]
  reachableInK3[GitWorktreeCarrier, StagedIndexReceipt, Operator, tools]
  reachableInK3[RustCrateCarrier, EditorOpenedAtLoc, Operator, tools]
  reachableInK3[ManStreamCarrier, CoherentPagerView, Operator, tools]
  reachableInK3[SessionTranscriptCarrier, ViewedDiff, Operator, tools]
}

assert Tier1FourInstrumentsMinimalAndIrredundant {
  fullB2Capabilities[Tier1Tool]
  and
  (all dropped: Tier1Tool | not fullB2Capabilities[Tier1Tool - dropped])
}

check ThreePlaneFdPhysicsAndReelIsolation for 4 but 1 SelectionRun, 2 steps expect 0
check C5_InteractiveReducersNeverMutateDirectly for 3 but 1 SelectionRun, 6 steps expect 0
check LIVa_ProjectedSelectionSoundnessAndK3Closure for 3 but 1 SelectionRun, 2 steps expect 0
check RaceFreePidfdNeverSignalsRecycledProcess for 3 but 1 SelectionRun, 8 steps expect 0
check Tier1FourInstrumentsMinimalAndIrredundant for 4 but 1 SelectionRun, 2 steps expect 0

// ============================================================================
// 5. Non-Vacuity `HappyPath` Reachability Witnesses (`expect 1`, MUST Be SAT)
// ============================================================================

run HappyPath_ReifiedEffectAndVerifiedPidfdSignal {
  eventually (
    some p: World.signaledProcs | p = World.intendedTarget
  )
  and
  eventually (
    some World.stagedPatches
  )
} for 3 but 1 SelectionRun, 9 steps expect 1

run HappyPath_AdversaryRecycleBetweenStatAndFdinfoAbortsCleanly {
  eventually (
    World.sigPhase = SigStatRead and
    World.pinnedPidfdProc not in World.deadProcs and
    after (
      World.sigPhase = SigStatRead and
      World.pinnedPidfdProc in World.deadProcs and
      after (World.sigPhase = SigFinished and no World.signaledProcs)
    )
  )
} for 3 but 1 SelectionRun, 8 steps expect 1

run HappyPath_ProjectedPickAndReelRecall {
  some sel: SelectionRun, disj i1, i2, i3: SeqIdx, span: ReelRing.sealedSpans |
    some sel.inputStream[i1] and some sel.inputStream[i2] and some sel.inputStream[i3] and
    sel.inputStream[i1] != sel.inputStream[i3] and
    sel.chosenPositions = i1 + i3 and
    some span.markNonce
} for 3 but 1 SelectionRun, 2 steps expect 1
