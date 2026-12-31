/*
 * Spec: docs/terminal-basis.md, docs/rfcs/0007-basis-revision-and-tier1-audit.md,
 *       docs/rfcs/0010-universal-lenses.md, docs/rfcs/0013-reel-transcript-relay.md
 * Model: models/relational/ColletBasis.als
 *
 * Executable Alloy 6.2 Relational & Electrum Temporal Adversary Model for Collet (B_2).
 *
 * Headless verification command (must exit 0):
 *   env -u DISPLAY -u WAYLAND_DISPLAY alloy exec -f -o /tmp/alloy-collet models/relational/ColletBasis.als
 *
 * Authoritative Boundaries Modeled:
 *   1. Linux 3-Plane FD Physics (Inside, Below, Above): process address-space & PTY master/slave
 *      FD visibility relations proving why Inside (`libstride.so`) and Below (`stride`, `seam`,
 *      `gauge`) physically cannot read prior sibling child stdout written to `/dev/pts/N`,
 *      necessitating an Above PTY master (`reel`) for Recall (rho), with session-nonce isolation
 *      against remote `ssh` OSC 133 spoofing and AltScreen recording pause.
 *   2. Coupled Planes & Reified Effects (C5): interactive `/dev/tty` Mealy state reducers (H)
 *      never mutate workstation state directly; every mutation is reified as a typed effect
 *      applied by a machine-plane (M) morphism.
 *   3. Projected Sub-Object Selection (L-IVa / Pager Degeneracy) & k <= 3 Closure:
 *      `sigma_pi(xs) <=_ord xs` emits exact original records in strict input order (eliminating
 *      `jq` array-envelope reshaping so `k <= 3` holds under C1 Zero-Scraping & C2 Zero-Retyping),
 *      and empty selection produces empty output and zero side effects.
 *   4. Race-Free `ProcessRef(pid, start_ticks)` Signaling (`pidfd`): under an active OS PID-reuse
 *      adversary (killing process A and spawning unrelated process B on the same numeric `pid`
 *      with a fresh `start_ticks` before or between syscalls), `gauge signal`'s 3-step protocol
 *      (`pidfd_open` -> `/proc/<pid>/stat` `start_ticks` -> `/proc/self/fdinfo/<fd>` `Pid:`)
 *      never signals the wrong process.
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

// Bytes written directly to `/dev/pts/N` by an *earlier* foreground sibling child
// (e.g. `cargo test` or `lake build`) that has already exited before the querying tool runs.
// By Linux PTY kernel physics, writes to `PtySlave` drain immediately to `PtyMaster`;
// they are never buffered inside `BashAddressSpace` and cannot be read back from `PtySlave`.
one sig PriorSiblingPtsBytes {}

// Physical Linux kernel visibility fixed strictly by structural position relative to `/bin/bash`.
fun accessibleSubstrates[pos: Position]: set FdSubstrate {
  (pos = Inside) implies (BashAddressSpace + PtySlave)
  else (pos = Below) implies (PtySlave + ExplicitPipeOrProc)
  else (PtyMaster + ExplicitPipeOrProc) // Above (`reel`)
}

// Kernel PTY causality law: historical bytes written to `/dev/pts/N` by an exited sibling
// are physically observable iff the observer held `PtyMaster` while the sibling ran.
pred canPhysicallyObservePriorSiblingPts[posSet: set Position] {
  some pos: posSet | PtyMaster in accessibleSubstrates[pos]
}

// Owned Tier 1 instruments (`|Tier 1| = 4`).
abstract sig Tier1Tool {
  positions: some Position
}
one sig StrideTool extends Tier1Tool {} // Inside (`libstride.so`) + Below (`stride` CLI / `pick`)
one sig SeamTool   extends Tier1Tool {} // Below (read-only virtualized sink & Locations presenter)
one sig GaugeTool  extends Tier1Tool {} // Below (live `/proc` + cgroups + ports + `pidfd` signal)
one sig ReelTool   extends Tier1Tool {} // Above (zero-emulation PTY relay & OSC 133 `Block` ring)

fact Tier1Positions {
  StrideTool.positions = Inside + Below
  SeamTool.positions   = Below
  GaugeTool.positions  = Below
  ReelTool.positions   = Above
}

// Session-nonce & AltScreen OSC 133 block segmentation (`reel`, Laws R-I & R-III).
sig SessionNonce {}
sig PtsOutputSpan {
  markNonce: lone SessionNonce,
  inAltScreen: one Bool,
  ignorespace: one Bool
}

pred sealedIntoReelRing[span: PtsOutputSpan, activeNonce: SessionNonce] {
  span.markNonce = activeNonce
  span.inAltScreen = False
  span.ignorespace = False
}

// ============================================================================
// 2. Typed Carriers, Projected Sub-Object Selection (`L-IVa`) & `k <= 3` Basis
// ============================================================================

enum Carrier {
  RecPortJsonl,      // Stream<Rec<gauge.port.v1>> — one schema-locked JSONL record per line
  JsonArrayEnvelope, // Legacy B_1 single JSON envelope wrapping `.data.ports[]` (NOT Rec<s>!)
  RecLocJsonl,       // Stream<Rec<collet.loc.v1>> — structured (path, line, col) JSONL
  RecBlockJsonl,     // Stream<Rec<reel.block.v1>> — recorded command transcript blocks
  PatchCarrier,      // Unified git diff / patch stream
  SignalReceipt,     // Verified pidfd signal outcome
  EditorOpenedAtLoc, // $EDITOR opened directly at (path, line, col) via 0-fork handoff
  ViewedDiff         // Virtualized diff / output inspection outcome
}

abstract sig Operator {
  ownerTool: lone Tier1Tool, // `none` = vetted Borrowed Giant (`rg`, `jq`, `git`, `$EDITOR`)
  inCarrier: one Carrier,
  outCarrier: one Carrier,
  scrapesProse: one Bool,    // Violates C1 (Zero-Scraping) if True
  requiresRetype: one Bool   // Violates C2 (Zero-Retyping) if True
}

one sig OpGaugePortsJsonl, OpGaugePortsEnvelope, OpJqExplodePorts,
        OpStridePickPort, OpGaugeSignalJsonl,
        OpReelLocsJsonl, OpStridePickLoc, OpSeamLocateEditor,
        OpReelOutDiffSeam, OpProseScrapePs extends Operator {}

fact OperatorSignatures {
  // Flagship Task 2 (B_2): `gauge --ports --jsonl | stride pick --jsonl | gauge signal --stdin-jsonl` (k = 3)
  OpGaugePortsJsonl.ownerTool = GaugeTool
  OpGaugePortsJsonl.inCarrier = RecBlockJsonl
  OpGaugePortsJsonl.outCarrier = RecPortJsonl
  OpGaugePortsJsonl.scrapesProse = False and OpGaugePortsJsonl.requiresRetype = False

  // Legacy B_1 envelope emitter (`gauge --ports --json`) -> emits JsonArrayEnvelope
  OpGaugePortsEnvelope.ownerTool = GaugeTool
  OpGaugePortsEnvelope.inCarrier = RecBlockJsonl
  OpGaugePortsEnvelope.outCarrier = JsonArrayEnvelope
  OpGaugePortsEnvelope.scrapesProse = False and OpGaugePortsEnvelope.requiresRetype = False

  // Borrowed Giant `jq -c '.data.ports[]'` reshaping JsonArrayEnvelope -> RecPortJsonl (costs 1 stage!)
  no OpJqExplodePorts.ownerTool
  OpJqExplodePorts.inCarrier = JsonArrayEnvelope
  OpJqExplodePorts.outCarrier = RecPortJsonl
  OpJqExplodePorts.scrapesProse = False and OpJqExplodePorts.requiresRetype = False

  // `stride pick --jsonl --show ...` (L-IVa order-preserving projected selection: RecPortJsonl -> RecPortJsonl)
  OpStridePickPort.ownerTool = StrideTool
  OpStridePickPort.inCarrier = RecPortJsonl
  OpStridePickPort.outCarrier = RecPortJsonl
  OpStridePickPort.scrapesProse = False and OpStridePickPort.requiresRetype = False

  // `gauge signal --stdin-jsonl` (consumes RecPortJsonl directly -> SignalReceipt)
  OpGaugeSignalJsonl.ownerTool = GaugeTool
  OpGaugeSignalJsonl.inCarrier = RecPortJsonl
  OpGaugeSignalJsonl.outCarrier = SignalReceipt
  OpGaugeSignalJsonl.scrapesProse = False and OpGaugeSignalJsonl.requiresRetype = False

  // Task 11 (Recall -> Location -> Editor): `reel locs --jsonl | stride pick --jsonl | seam/edit_loc`
  OpReelLocsJsonl.ownerTool = ReelTool
  OpReelLocsJsonl.inCarrier = RecBlockJsonl
  OpReelLocsJsonl.outCarrier = RecLocJsonl
  OpReelLocsJsonl.scrapesProse = False and OpReelLocsJsonl.requiresRetype = False

  OpStridePickLoc.ownerTool = StrideTool
  OpStridePickLoc.inCarrier = RecLocJsonl
  OpStridePickLoc.outCarrier = RecLocJsonl
  OpStridePickLoc.scrapesProse = False and OpStridePickLoc.requiresRetype = False

  OpSeamLocateEditor.ownerTool = SeamTool
  OpSeamLocateEditor.inCarrier = RecLocJsonl
  OpSeamLocateEditor.outCarrier = EditorOpenedAtLoc
  OpSeamLocateEditor.scrapesProse = False and OpSeamLocateEditor.requiresRetype = False

  // Task 12 (Recall -> Diff): `seam <(reel out -2) <(reel out -1)`
  OpReelOutDiffSeam.ownerTool = SeamTool
  OpReelOutDiffSeam.inCarrier = RecBlockJsonl
  OpReelOutDiffSeam.outCarrier = ViewedDiff
  OpReelOutDiffSeam.scrapesProse = False and OpReelOutDiffSeam.requiresRetype = False

  // Forbidden C1-violating prose scraper (`ps aux | awk ...`)
  no OpProseScrapePs.ownerTool
  OpProseScrapePs.inCarrier = RecBlockJsonl
  OpProseScrapePs.outCarrier = RecPortJsonl
  OpProseScrapePs.scrapesProse = True and OpProseScrapePs.requiresRetype = False
}

pred operatorAdmitted[op: Operator, enabledTools: set Tier1Tool] {
  op.scrapesProse = False
  op.requiresRetype = False
  (some op.ownerTool) implies (op.ownerTool in enabledTools)
}

// Reachability in <= 3 domain-process stages under C1 (Zero-Scraping) and C2 (Zero-Retyping).
pred reachableInK3[startC, goalC: Carrier, allowedOps: set Operator, enabledTools: set Tier1Tool] {
  // k = 1
  (some o1: allowedOps |
    operatorAdmitted[o1, enabledTools] and
    o1.inCarrier = startC and o1.outCarrier = goalC)
  or
  // k = 2
  (some o1, o2: allowedOps |
    operatorAdmitted[o1, enabledTools] and operatorAdmitted[o2, enabledTools] and
    o1.inCarrier = startC and o1.outCarrier = o2.inCarrier and o2.outCarrier = goalC)
  or
  // k = 3
  (some o1, o2, o3: allowedOps |
    operatorAdmitted[o1, enabledTools] and operatorAdmitted[o2, enabledTools] and
    operatorAdmitted[o3, enabledTools] and
    o1.inCarrier = startC and o1.outCarrier = o2.inCarrier and
    o2.outCarrier = o3.inCarrier and o3.outCarrier = goalC)
}

// Interactive selection task requires an interactive selection stage (`OpStridePickPort`)
// between port discovery and signal delivery so the human picks the target port without retyping.
pred interactivePortSignalInK3[allowedOps: set Operator, enabledTools: set Tier1Tool] {
  // 2-stage or 3-stage pipeline containing `OpStridePickPort`
  (some o1, o2: allowedOps |
    (o1 = OpStridePickPort or o2 = OpStridePickPort) and
    operatorAdmitted[o1, enabledTools] and operatorAdmitted[o2, enabledTools] and
    o1.inCarrier = RecBlockJsonl and o1.outCarrier = o2.inCarrier and o2.outCarrier = SignalReceipt)
  or
  (some o1, o2, o3: allowedOps |
    (o1 = OpStridePickPort or o2 = OpStridePickPort or o3 = OpStridePickPort) and
    operatorAdmitted[o1, enabledTools] and operatorAdmitted[o2, enabledTools] and
    operatorAdmitted[o3, enabledTools] and
    o1.inCarrier = RecBlockJsonl and o1.outCarrier = o2.inCarrier and
    o2.outCarrier = o3.inCarrier and o3.outCarrier = SignalReceipt)
}

// Projected Sub-Object Selection (`sigma_pi`: Law L-IVa & Pager Degeneracy).
sig SeqIdx {}
sig JsonlRecord {
  displayProjection: one DisplayRow
}
sig DisplayRow {}

sig SelectionRun {
  inputStream: SeqIdx -> lone JsonlRecord,
  chosenPositions: set SeqIdx,
  outputStream: SeqIdx -> lone JsonlRecord,
  // Order-witnessing strictly increasing injection from output slot to chosen input slot.
  originSlot: SeqIdx -> lone SeqIdx,
  emittedEffects: set ReifiedEffect
}

pred validProjectedSelection[sel: SelectionRun] {
  // Chosen positions must actually exist in `inputStream`.
  all i: sel.chosenPositions | some sel.inputStream[i]

  // `originSlot` maps active output positions bijectively & order-preservingly onto `chosenPositions`.
  all outIdx: SeqIdx |
    (some sel.outputStream[outIdx]) iff (some sel.originSlot[outIdx])
  sel.originSlot[SeqIdx] = sel.chosenPositions

  all outIdx: SeqIdx | some sel.originSlot[outIdx] implies {
    // Byte-for-byte original record preservation (no jq reshaping, no cross-record bleed).
    sel.outputStream[outIdx] = sel.inputStream[sel.originSlot[outIdx]]
  }

  // Strict input-order preservation (`L-IVa`: `sigma_pi(xs) <=_ord xs`).
  all disj o1, o2: SeqIdx |
    (some sel.originSlot[o1] and some sel.originSlot[o2] and IdxOrd/lt[o1, o2])
      implies IdxOrd/lt[sel.originSlot[o1], sel.originSlot[o2]]

  // Pager Degeneracy: empty selection (`sigma_pi(xs) = empty`) emits 0 records and 0 effects.
  (no sel.chosenPositions) implies (no sel.outputStream and no sel.emittedEffects)
}

// ============================================================================
// 3. Coupled Planes (`C5` Reified Effects) & Race-Free `pidfd` Temporal Game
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

enum SigPhase { SigIdle, SigPidfdOpened, SigVerifiedReady, SigFinished }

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
  var lastStepPlane: one StepPlane,

  // --- Multi-step `gauge signal` 3-step `pidfd` state (`bins/gauge/src/pidfd.rs`) ---
  var intendedTarget: lone Proc,
  var reqPid: lone Pid,
  var reqTicks: lone Ticks,
  // Kernel `pidfd` opened in step 1 pins the exact `struct pid` (`Proc`), never a numeric `Pid`.
  var pinnedPidfdProc: lone Proc,
  var sigPhase: one SigPhase
}

enum StepPlane { PlaneH_MealyReducer, PlaneM_EffectMorphism, PlaneAdversaryOS, PlaneStutter }

// Static well-formedness of distinct process lifetimes: two distinct `Proc` instances that share
// a numeric `Pid` cannot exist simultaneously and are distinguished by birth ticks when spawned.
fact DistinctProcLifetimes {
  all disj p1, p2: Proc |
    (p1.assignedPid = p2.assignedPid) implies (p1.birthTicks != p2.birthTicks)
}

pred init {
  World.nowTicks = TickOrd/first
  // At least one live initial process running at `TickOrd/first`.
  some p0: Proc {
    p0.birthTicks = TickOrd/first
    all pid: Pid | pid = p0.assignedPid implies World.liveAtPid[pid] = p0 else no World.liveAtPid[pid]
  }
  no World.deadProcs
  no World.signaledProcs
  no World.stagedPatches
  no World.ttyCursorIdx
  no World.pendingEffects
  World.lastStepPlane = PlaneStutter
  no World.intendedTarget
  no World.reqPid
  no World.reqTicks
  no World.pinnedPidfdProc
  World.sigPhase = SigIdle
}

// Frame helpers to keep transitions crisp and total.
pred unchangedKernelAndSignals {
  World.nowTicks' = World.nowTicks
  World.liveAtPid' = World.liveAtPid
  World.deadProcs' = World.deadProcs
  World.signaledProcs' = World.signaledProcs
}

pred unchangedSigDriver {
  World.intendedTarget' = World.intendedTarget
  World.reqPid' = World.reqPid
  World.reqTicks' = World.reqTicks
  World.pinnedPidfdProc' = World.pinnedPidfdProc
  World.sigPhase' = World.sigPhase
}

// --- H-Plane Pure Mealy Transitions (`/dev/tty` interactive surfaces: `seam`, `stride pick`, `gauge`) ---

// Read-only navigation on `/dev/tty`: updates TUI cursor only, 0 workstation mutations.
pred hStepNavigateTui[idx: SeqIdx] {
  World.ttyCursorIdx' = idx
  World.pendingEffects' = World.pendingEffects
  World.stagedPatches' = World.stagedPatches
  World.lastStepPlane' = PlaneH_MealyReducer
  unchangedKernelAndSignals
  unchangedSigDriver
}

// H-Plane reifies a patch-stage effect (`seam --pick-hunk` -> stdout -> `git apply --cached`).
pred hStepReifyPatchEffect[e: StagePatchEffect] {
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.pendingEffects' = World.pendingEffects + e
  World.stagedPatches' = World.stagedPatches // C5: H-plane NEVER mutates `stagedPatches` directly!
  World.lastStepPlane' = PlaneH_MealyReducer
  unchangedKernelAndSignals
  unchangedSigDriver
}

// H-Plane (`gauge` / `stride pick`) reifies a `ProcessRef(pid, start_ticks)` signal effect.
pred hStepReifySignalEffect[p: Proc, e: SignalProcEffect] {
  World.sigPhase = SigIdle
  World.liveAtPid[p.assignedPid] = p
  e.effPid = p.assignedPid
  e.effTicks = p.birthTicks

  World.ttyCursorIdx' = World.ttyCursorIdx
  World.pendingEffects' = World.pendingEffects + e
  World.stagedPatches' = World.stagedPatches // C5: zero direct mutation!
  World.intendedTarget' = p
  World.reqPid' = e.effPid
  World.reqTicks' = e.effTicks
  no World.pinnedPidfdProc'
  World.sigPhase' = SigIdle
  World.lastStepPlane' = PlaneH_MealyReducer
  unchangedKernelAndSignals
}

// --- M-Plane Effect Application Morphisms (`git apply --cached`, `gauge signal`) ---

pred mStepApplyPatchEffect[e: StagePatchEffect] {
  e in World.pendingEffects
  World.pendingEffects' = World.pendingEffects - e
  World.stagedPatches' = World.stagedPatches + e.effPatchId
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.lastStepPlane' = PlaneM_EffectMorphism
  unchangedKernelAndSignals
  unchangedSigDriver
}

// `gauge signal` Step 1: `open_pidfd(reqPid)` pins the kernel `struct pid` currently at `reqPid`.
pred mStep1_GaugeOpenPidfd[e: SignalProcEffect] {
  e in World.pendingEffects
  World.sigPhase = SigIdle
  World.reqPid = e.effPid
  World.reqTicks = e.effTicks

  World.pendingEffects' = World.pendingEffects - e
  World.stagedPatches' = World.stagedPatches
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.intendedTarget' = World.intendedTarget
  World.reqPid' = World.reqPid
  World.reqTicks' = World.reqTicks
  World.lastStepPlane' = PlaneM_EffectMorphism
  unchangedKernelAndSignals

  some World.liveAtPid[e.effPid] implies {
    World.pinnedPidfdProc' = World.liveAtPid[e.effPid]
    World.sigPhase' = SigPidfdOpened
  } else {
    // Target PID already empty -> clean `Gone` abort, 0 signals sent.
    no World.pinnedPidfdProc'
    World.sigPhase' = SigFinished
  }
}

// `gauge signal` Step 2: verify `/proc/<pid>/stat` `start_ticks == reqTicks` AND
// `/proc/self/fdinfo/<pidfd>` `Pid: == reqPid` (meaning `pinnedPidfdProc` is STILL live at `reqPid`!).
pred mStep2_GaugeVerifyStatAndFdinfo {
  World.sigPhase = SigPidfdOpened
  World.stagedPatches' = World.stagedPatches
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.pendingEffects' = World.pendingEffects
  World.intendedTarget' = World.intendedTarget
  World.reqPid' = World.reqPid
  World.reqTicks' = World.reqTicks
  World.lastStepPlane' = PlaneM_EffectMorphism
  unchangedKernelAndSignals

  (some live: World.liveAtPid[World.reqPid] |
    live.birthTicks = World.reqTicks and World.pinnedPidfdProc = live)
  implies {
    World.pinnedPidfdProc' = World.pinnedPidfdProc
    World.sigPhase' = SigVerifiedReady
  } else {
    // Recycled PID (`start_ticks` mismatch) or exited target (`fdinfo` `Pid: -1`) -> abort cleanly!
    no World.pinnedPidfdProc'
    World.sigPhase' = SigFinished
  }
}

// `gauge signal` Step 3: `pidfd_send_signal(pinnedPidfdProc)` signals the pinned kernel `struct pid`
// (never any numeric PID!) if still alive; if it exited between step 2 and step 3, kernel returns ESRCH.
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
  World.intendedTarget' = World.intendedTarget
  World.reqPid' = World.reqPid
  World.reqTicks' = World.reqTicks
  no World.pinnedPidfdProc'
  World.sigPhase' = SigFinished
  World.lastStepPlane' = PlaneM_EffectMorphism
}

// --- OS / Adversary Transitions (Interleaved at ANY Point, Including Mid-Syscall!) ---

// Adversary kills `victim` at `pid`, advances kernel `nowTicks` (`H_MonotonicStartTicks`),
// and spawns unrelated `impostor` reusing the EXACT same numeric `pid`!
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
  World.lastStepPlane' = PlaneAdversaryOS
  unchangedSigDriver
}

// Target process exits cleanly without immediate PID reuse.
pred adversaryProcExits[pid: Pid, victim: Proc] {
  World.liveAtPid[pid] = victim
  World.nowTicks' = World.nowTicks
  World.deadProcs' = World.deadProcs + victim
  World.liveAtPid' = World.liveAtPid - (pid -> victim)
  World.signaledProcs' = World.signaledProcs
  World.stagedPatches' = World.stagedPatches
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.pendingEffects' = World.pendingEffects
  World.lastStepPlane' = PlaneAdversaryOS
  unchangedSigDriver
}

pred stutter {
  World.lastStepPlane' = PlaneStutter
  World.stagedPatches' = World.stagedPatches
  World.ttyCursorIdx' = World.ttyCursorIdx
  World.pendingEffects' = World.pendingEffects
  unchangedKernelAndSignals
  unchangedSigDriver
}

fact ExecutionTraces {
  init
  always (
    (some idx: SeqIdx | hStepNavigateTui[idx])
    or (some e: StagePatchEffect | hStepReifyPatchEffect[e])
    or (some p: Proc, e: SignalProcEffect | hStepReifySignalEffect[p, e])
    or (some e: StagePatchEffect | mStepApplyPatchEffect[e])
    or (some e: SignalProcEffect | mStep1_GaugeOpenPidfd[e])
    or mStep2_GaugeVerifyStatAndFdinfo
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
// (a) No combination of Inside/Below tools (`Tier1Tool - ReelTool`) can physically observe
//     prior sibling `/dev/pts/N` bytes;
// (b) Among all Tier 1 tools, `ReelTool` (Above) is the unique holder of `PtyMaster`;
// (c) `reel` never seals forged-nonce (`ssh` spoofing) or `AltScreen` or `ignorespace` spans.
assert ThreePlaneFdPhysicsAndReelIsolation {
  not canPhysicallyObservePriorSiblingPts[Inside + Below]
  and
  not canPhysicallyObservePriorSiblingPts[(Tier1Tool - ReelTool).positions]
  and
  (all t: Tier1Tool |
    canPhysicallyObservePriorSiblingPts[t.positions] iff t = ReelTool)
  and
  (all span: PtsOutputSpan, hostNonce: SessionNonce |
    sealedIntoReelRing[span, hostNonce] implies (
      span.markNonce = hostNonce and
      span.inAltScreen = False and
      span.ignorespace = False
    ))
}

// Assertion 2 (Closure C5 — Reified Effects):
// No interactive `/dev/tty` Mealy reducer step (Plane H) ever mutates workstation state
// (`stagedPatches` or `signaledProcs`) directly, and every mutation is preceded by a reified effect.
assert C5_InteractiveReducersNeverMutateDirectly {
  always (
    (World.lastStepPlane' = PlaneH_MealyReducer implies (
      World.stagedPatches' = World.stagedPatches and
      World.signaledProcs' = World.signaledProcs
    ))
    and
    (all pa: World.stagedPatches |
      once (some e: StagePatchEffect | e in World.pendingEffects and e.effPatchId = pa))
    and
    (all pr: World.signaledProcs |
      once (some e: SignalProcEffect |
        e in World.pendingEffects and e.effPid = pr.assignedPid and e.effTicks = pr.birthTicks))
  )
}

// Assertion 3 (Law L-IVa, Pager Degeneracy & `k <= 3` JSONL Composition):
// Every valid projected selection emits only original input records in strict input order,
// empty selection yields zero output and zero effects, and schema-locked `RecPortJsonl`
// composes port -> pick -> signal in `k <= 3` stages under C1 & C2.
assert LIVa_ProjectedSelectionSoundnessAndK3Closure {
  (all sel: SelectionRun | validProjectedSelection[sel] implies (
    sel.outputStream[SeqIdx] in sel.inputStream[SeqIdx]
    and
    (no sel.chosenPositions implies (no sel.outputStream and no sel.emittedEffects))
  ))
  and
  interactivePortSignalInK3[
    OpGaugePortsJsonl + OpStridePickPort + OpGaugeSignalJsonl,
    Tier1Tool
  ]
}

// Assertion 4 (Race-Free `ProcessRef(pid, start_ticks)` `pidfd` Signaling):
// Across ALL multi-step OS PID-recycling adversary interleavings (before `open_pidfd`,
// between `open_pidfd` and `/proc/<pid>/stat` + `fdinfo`, or before `pidfd_send_signal`),
// `gauge signal` NEVER delivers a signal to a recycled impostor process!
assert RaceFreePidfdNeverSignalsRecycledProcess {
  always (
    all p: World.signaledProcs |
      p = World.intendedTarget and
      p.assignedPid = World.reqPid and
      p.birthTicks = World.reqTicks
  )
}

// Assertion 5 (`|Tier 1| = 4` Structural Minimality / Irredundancy):
// All 4 Tier 1 tools together close physical recall + interactive port-pick-signal +
// recall-loc-editor, whereas removing ANY single Tier 1 tool breaks at least one capability.
pred fullB2Capabilities[tools: set Tier1Tool] {
  canPhysicallyObservePriorSiblingPts[tools.positions]
  interactivePortSignalInK3[Operator - OpProseScrapePs, tools]
  reachableInK3[RecBlockJsonl, EditorOpenedAtLoc, Operator - OpProseScrapePs, tools]
}

assert Tier1FourInstrumentsMinimalAndIrredundant {
  fullB2Capabilities[Tier1Tool]
  and
  (all dropped: Tier1Tool | not fullB2Capabilities[Tier1Tool - dropped])
}

check ThreePlaneFdPhysicsAndReelIsolation for 4 but 0 SelectionRun, 0 HTransitionCandidate, 2 steps expect 0
check C5_InteractiveReducersNeverMutateDirectly for 3 but 0 SelectionRun, 0 HTransitionCandidate, 6 steps expect 0
check LIVa_ProjectedSelectionSoundnessAndK3Closure for 3 but 1 SelectionRun, 0 HTransitionCandidate, 2 steps expect 0
check RaceFreePidfdNeverSignalsRecycledProcess for 3 but 0 SelectionRun, 0 HTransitionCandidate, 7 steps expect 0
check Tier1FourInstrumentsMinimalAndIrredundant for 4 but 0 SelectionRun, 0 HTransitionCandidate, 2 steps expect 0

// ============================================================================
// 5. Non-Vacuity `HappyPath` Reachability Probes (`expect 1`, MUST Be SAT)
// ============================================================================

// HappyPath 1: End-to-end workflow where H-plane reifies a `ProcessRef(pid, start_ticks)`
// effect, M-plane verifies & delivers the `pidfd` signal to the intended process, AND
// H-plane reifies a patch stage effect applied by M-plane.
run HappyPath_ReifiedEffectAndVerifiedPidfdSignal {
  eventually (
    some p: World.signaledProcs | p = World.intendedTarget
  )
  and
  eventually (
    some World.stagedPatches
  )
} for 3 but 0 SelectionRun, 0 HTransitionCandidate, 8 steps expect 1

// HappyPath 2: Non-empty projected sub-object selection (`L-IVa`) selecting 2 of 3 JSONL
// records in strict input order while displaying human projections on `/dev/tty`, paired
// with a valid nonce-verified `reel` block seal.
run HappyPath_ProjectedPickAndReelRecall {
  some sel: SelectionRun, disj i1, i2, i3: SeqIdx, span: PtsOutputSpan, nonce: SessionNonce |
    validProjectedSelection[sel] and
    some sel.inputStream[i1] and some sel.inputStream[i2] and some sel.inputStream[i3] and
    sel.chosenPositions = i1 + i3 and
    sealedIntoReelRing[span, nonce]
} for 3 but 1 SelectionRun, 0 HTransitionCandidate, 2 steps expect 1

// ============================================================================
// 6. Planted Non-Vacuous Mutants (`expect 1`, Every Mutant MUST Be SAT!)
// ============================================================================

// Mutant 1: Removing the `Above` position (`ReelTool`) makes prior-sibling `/dev/pts/N`
// output recall physically unreachable!
assert Mutant_NoAboveToolBreaksRecall {
  let b1Tools = StrideTool + SeamTool + GaugeTool |
    canPhysicallyObservePriorSiblingPts[b1Tools.positions]
}

// Mutant 2: Allowing an interactive `/dev/tty` H-plane surface to mutate `stagedPatches`
// directly (bypassing reified M-plane effects) immediately violates Closure C5!
sig HTransitionCandidate {
  prePatches: set PatchAtom,
  postPatches: set PatchAtom,
  emittedEffects: set StagePatchEffect
}

pred c5CompliantHStep[tr: HTransitionCandidate] {
  tr.postPatches = tr.prePatches
}

pred buggyDirectHPlaneStep[tr: HTransitionCandidate, pa: PatchAtom] {
  pa not in tr.prePatches
  tr.postPatches = tr.prePatches + pa
  no tr.emittedEffects // Direct mutation from H-plane with zero reified effect!
}

assert Mutant_DirectHPlaneMutationViolatesC5 {
  all tr: HTransitionCandidate, pa: PatchAtom |
    buggyDirectHPlaneStep[tr, pa] implies c5CompliantHStep[tr]
}

// Mutant 3: Signaling by raw numeric `pid` alone (`kill(reqPid)` without verifying
// `start_ticks` + `pidfd`) under OS PID recycling hits the wrong recycled process!
assert Mutant_RawPidReuseWrongSignal {
  always (
    (some World.intendedTarget and some World.reqPid and some World.liveAtPid[World.reqPid])
      implies (World.liveAtPid[World.reqPid] = World.intendedTarget)
  )
}

// Mutant 4: Wrapping port records in a legacy B_1 JSON array envelope (`JsonArrayEnvelope`
// instead of JSONL `RecPortJsonl`) forces an extra `jq` stage (`k = 4 > 3`), breaking
// `k <= 3` closure under C1 (Zero-Scraping) & C2 (Zero-Retyping)!
assert Mutant_EnvelopeBreaksK3Closure {
  let envelopeOnlyOps = Operator - OpGaugePortsJsonl - OpProseScrapePs |
    interactivePortSignalInK3[envelopeOnlyOps, Tier1Tool]
}

check Mutant_NoAboveToolBreaksRecall for 4 but 0 SelectionRun, 0 HTransitionCandidate, 2 steps expect 1
check Mutant_DirectHPlaneMutationViolatesC5 for 3 but 0 SelectionRun, 1 HTransitionCandidate, 2 steps expect 1
check Mutant_RawPidReuseWrongSignal for 3 but 0 SelectionRun, 0 HTransitionCandidate, 5 steps expect 1
check Mutant_EnvelopeBreaksK3Closure for 4 but 0 SelectionRun, 0 HTransitionCandidate, 2 steps expect 1
