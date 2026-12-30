/-!
# `Collet.Proc`: Monotonic Rate Calculus, Grove Attribution & Acyclic Process Tree Laws

Formal verification of all four domain law groups for `gauge` (`crates/collet-proc`,
RFC-0002 §7.2):
- Law Group I: Monotonic clamped integer rate calculus (`cpuUnitBps`, `triSegmentBps`, `procCpuBps`)
- Law Group II: `(Pid, StartTicks)` identity & signal / `cgroup.kill` safety (`verifySignal`,
  `processRates`, `validateCgroupKill`)
- Law Group III: Deepest-prefix grove/cgroup attribution & conservation (`attributeSnapshot`)
- Law Group IV: Temporal-causality & 3-color cycle-free process forest (`buildForest`, `flattenForest`)
-/

namespace Collet.Proc

-- ============================================================================
-- Clamping helpers for Sovel refinement bridges
-- ============================================================================

/-- Clamp a basis-point ratio into `[0, 10000]`. -/
def clampBasisPoints (raw : Nat) : Nat :=
  if raw > 10000 then 10000 else raw

theorem clampBasisPoints_le_10000 (raw : Nat) :
    clampBasisPoints raw ≤ 10000 := by
  unfold clampBasisPoints
  split <;> omega

/-- Clamp a logical CPU core count into `[1, 65536]`. -/
def clampCoreCount (raw : Nat) : Nat :=
  if raw < 1 then 1 else if raw > 65536 then 65536 else raw

theorem clampCoreCount_bounds (raw : Nat) :
    1 ≤ clampCoreCount raw ∧ clampCoreCount raw ≤ 65536 := by
  unfold clampCoreCount
  split
  · omega
  · split <;> omega

/-- Clamp an elapsed sample window in microseconds into `[1, ∞)`. -/
def clampPositiveMicros (raw : Nat) : Nat :=
  if raw < 1 then 1 else raw

theorem clampPositiveMicros_pos (raw : Nat) :
    1 ≤ clampPositiveMicros raw := by
  unfold clampPositiveMicros
  split <;> omega

/-- Clamp a Linux PID into `[1, 4194304]`. -/
def clampValidPid (raw : Nat) : Nat :=
  if raw < 1 then 1 else if raw > 4194304 then 4194304 else raw

theorem clampValidPid_bounds (raw : Nat) :
    1 ≤ clampValidPid raw ∧ clampValidPid raw ≤ 4194304 := by
  unfold clampValidPid
  split
  · omega
  · split <;> omega

-- ============================================================================
-- Law Group I — Monotonic Clamped Rate Calculus
-- ============================================================================

/-- Decomposed kernel CPU tick counters (`/proc/stat`, guest excluded). -/
structure CoreTicks where
  user : Nat
  sys : Nat
  iowait : Nat
  idle : Nat
  deriving Repr, DecidableEq

def CoreTicks.busy (t : CoreTicks) : Nat :=
  t.user + t.sys

def CoreTicks.total (t : CoreTicks) : Nat :=
  t.user + t.sys + t.iowait + t.idle

/-- Clamped integer basis-point ratio `floor(min(num, den) * 10000 / den)` (`0` when `den == 0`). -/
def ratioBps (num den : Nat) : Nat :=
  if den = 0 then
    0
  else
    let capped := if num > den then den else num
    (capped * 10000) / den

theorem ratioBps_le_10000 (num den : Nat) : ratioBps num den ≤ 10000 := by
  unfold ratioBps
  split
  · omega
  · rename_i hden
    have hpos : 0 < den := Nat.pos_of_ne_zero hden
    have hcap : (if num > den then den else num) ≤ den := by split <;> omega
    have hmul : (if num > den then den else num) * 10000 ≤ den * 10000 :=
      Nat.mul_le_mul_right 10000 hcap
    have hdiv : (if num > den then den else num) * 10000 / den ≤ (den * 10000) / den :=
      Nat.div_le_div_right hmul
    rw [Nat.mul_div_cancel_left 10000 hpos] at hdiv
    exact hdiv

/-- Machine or per-core CPU utilization in basis points (`0..=10000`). -/
def cpuUnitBps (prev next : CoreTicks) : Nat :=
  if next.total ≤ prev.total ∨ next.busy ≤ prev.busy then
    0
  else
    ratioBps (next.busy - prev.busy) (next.total - prev.total)

/-- Theorem 1: `cpuUnitBps` is unconditionally bounded by `10000` bps (`100.00%`). -/
theorem cpuUnitBps_le_10000 (prev next : CoreTicks) :
    cpuUnitBps prev next ≤ 10000 := by
  unfold cpuUnitBps
  split
  · omega
  · exact ratioBps_le_10000 _ _

/-- Theorem 2: Counter regression or zero delta returns `0` bps (never underflows or spikes). -/
theorem cpuUnitBps_zero_of_regressed (prev next : CoreTicks)
    (h : next.total ≤ prev.total ∨ next.busy ≤ prev.busy) :
    cpuUnitBps prev next = 0 := by
  unfold cpuUnitBps
  simp [h]

/-- Theorem 3: `ratioBps` is monotone in the busy numerator for any positive tick delta. -/
theorem cpuUnitBps_monotone_busy (b1 b2 dt : Nat) (hdt : dt > 0) (hle : b1 ≤ b2) :
    ratioBps b1 dt ≤ ratioBps b2 dt := by
  unfold ratioBps
  have hne : dt ≠ 0 := Nat.ne_of_gt hdt
  simp only [hne, ↓reduceIte]
  apply Nat.div_le_div_right
  apply Nat.mul_le_mul_right
  split <;> split <;> omega

/-- Tri-segment `(user_bps, sys_bps, iowait_bps)` breakdown clamped so `u + s + io ≤ 10000`. -/
def triSegmentBps (prev next : CoreTicks) : Nat × Nat × Nat :=
  if next.total ≤ prev.total then
    (0, 0, 0)
  else
    let dt := next.total - prev.total
    let du := if next.user > prev.user then next.user - prev.user else 0
    let ds := if next.sys > prev.sys then next.sys - prev.sys else 0
    let dio := if next.iowait > prev.iowait then next.iowait - prev.iowait else 0
    let u := ratioBps du dt
    let sRem := 10000 - u
    let sRaw := ratioBps ds dt
    let s := if sRaw > sRem then sRem else sRaw
    let ioRem := 10000 - u - s
    let ioRaw := ratioBps dio dt
    let io := if ioRaw > ioRem then ioRem else ioRaw
    (u, s, io)

/-- Theorem 4: Stacked tri-segment CPU meter shares never exceed `10000` bps (`100%`). -/
theorem triSegment_sum_le_10000 (prev next : CoreTicks) :
    let (u, s, io) := triSegmentBps prev next
    u + s + io ≤ 10000 := by
  dsimp only
  unfold triSegmentBps
  split
  · decide
  · dsimp only
    have hu : ratioBps (if next.user > prev.user then next.user - prev.user else 0)
        (next.total - prev.total) ≤ 10000 := ratioBps_le_10000 _ _
    generalize ratioBps (if next.user > prev.user then next.user - prev.user else 0)
        (next.total - prev.total) = u at hu ⊢
    generalize ratioBps (if next.sys > prev.sys then next.sys - prev.sys else 0)
        (next.total - prev.total) = sRaw
    generalize ratioBps (if next.iowait > prev.iowait then next.iowait - prev.iowait else 0)
        (next.total - prev.total) = ioRaw
    split <;> split <;> omega

/-- Per-process Irix-mode CPU load in basis points, clamped at `10000 * cores`. -/
def procCpuBps (prevTicks nextTicks userHz dtUs cores : Nat) : Nat :=
  if userHz = 0 ∨ dtUs = 0 ∨ cores = 0 ∨ nextTicks ≤ prevTicks then
    0
  else
    let dTicks := nextTicks - prevTicks
    let cpuUs := (dTicks * 1000000) / userHz
    let raw := (cpuUs * 10000) / dtUs
    let cap := 10000 * cores
    if raw > cap then cap else raw

/-- Integer byte throughput per second (`0` on zero `dtUs` or regressed counter). -/
def byteRatePerSec (prevBytes nextBytes dtUs : Nat) : Nat :=
  if dtUs = 0 ∨ nextBytes ≤ prevBytes then
    0
  else
    ((nextBytes - prevBytes) * 1000000) / dtUs

/-- Theorem 5: Per-process CPU bps is bounded by `10000 * cores` and antitone in `dtUs`. -/
theorem procCpuBps_bounded_and_antitone_dt (p n hz dt1 dt2 cores : Nat) :
    procCpuBps p n hz dt1 cores ≤ 10000 * cores ∧
    (0 < dt1 → dt1 ≤ dt2 → procCpuBps p n hz dt2 cores ≤ procCpuBps p n hz dt1 cores) := by
  constructor
  · unfold procCpuBps
    split
    · exact Nat.zero_le _
    · dsimp only
      split <;> omega
  · intro hdt1 hle
    unfold procCpuBps
    have hdt1_ne : dt1 ≠ 0 := Nat.ne_of_gt hdt1
    have hdt2_ne : dt2 ≠ 0 := Nat.ne_of_gt (Nat.lt_of_lt_of_le hdt1 hle)
    by_cases hguard : hz = 0 ∨ cores = 0 ∨ n ≤ p
    · rcases hguard with hhz | hc | hnp
      · simp [hhz]
      · simp [hc]
      · simp [hnp]
    · have h1 : ¬(hz = 0 ∨ dt1 = 0 ∨ cores = 0 ∨ n ≤ p) := by omega
      have h2 : ¬(hz = 0 ∨ dt2 = 0 ∨ cores = 0 ∨ n ≤ p) := by omega
      simp only [h1, h2, ↓reduceIte]
      have hdiv : ((n - p) * 1000000 / hz * 10000) / dt2 ≤
                  ((n - p) * 1000000 / hz * 10000) / dt1 :=
        Nat.div_le_div_left hle hdt1
      split <;> split <;> omega

-- ============================================================================
-- Law Group II — `(Pid, StartTicks)` Identity & Signal Safety
-- ============================================================================

/-- Globally unique lifetime process reference `(pid, startTicks)`. -/
structure ProcessRef where
  pid : Nat
  startTicks : Nat
  deriving Repr, DecidableEq

def ProcessRef.lt (a b : ProcessRef) : Bool :=
  a.pid < b.pid || (a.pid == b.pid && a.startTicks < b.startTicks)

/-- Signal delivery verdict from the pure 3-step verification predicate. -/
inductive SignalDecision where
  | deliver
  | gone
  deriving Repr, DecidableEq

/-- Pure 3-step `(Pid, StartTicks, fdinfo)` signal verification predicate. -/
def verifySignal (target : ProcessRef) (liveOpt : Option ProcessRef) (fdOk : Bool) : SignalDecision :=
  match liveOpt with
  | some live =>
    if live == target && fdOk then SignalDecision.deliver else SignalDecision.gone
  | none => SignalDecision.gone

/-- Theorem 6: A recycled PID (same `pid`, different `startTicks`) is never signaled. -/
theorem signal_rejected_on_pid_reuse (target live : ProcessRef) (fdOk : Bool)
    (_hpid : target.pid = live.pid) (hstart : target.startTicks ≠ live.startTicks) :
    verifySignal target (some live) fdOk = SignalDecision.gone := by
  unfold verifySignal
  have hne : live ≠ target := fun h => hstart (congrArg ProcessRef.startTicks h).symm
  have hbeq : (live == target) = false := beq_false_of_ne hne
  simp [hbeq]

/-- Theorem 7: Delivery occurs iff `liveOpt = some target` and `fdOk = true`. -/
theorem signal_deliver_iff_exact_match (target : ProcessRef) (liveOpt : Option ProcessRef)
    (fdOk : Bool) :
    verifySignal target liveOpt fdOk = SignalDecision.deliver ↔
      (liveOpt = some target ∧ fdOk = true) := by
  cases liveOpt with
  | none =>
    simp [verifySignal]
  | some live =>
    unfold verifySignal
    cases fdOk
    · simp
    · by_cases heq : live = target
      · subst heq; simp
      · have hbeq : (live == target) = false := beq_false_of_ne heq
        simp [hbeq, heq]

/-- Snapshot tick entry for identity-safe process rate join. -/
structure ProcTickEntry where
  ref : ProcessRef
  cpuTicks : Nat
  deriving Repr, DecidableEq

def findTickByRef (target : ProcessRef) : List ProcTickEntry → Option ProcTickEntry
  | [] => none
  | x :: xs => if x.ref == target then some x else findTickByRef target xs

/-- Identity-safe rate join keyed strictly by `ProcessRef = (pid, startTicks)`. -/
def processRates (prev next : List ProcTickEntry) (userHz dtUs cores : Nat) :
    List (ProcessRef × Option Nat) :=
  next.map fun e =>
    match findTickByRef e.ref prev with
    | none => (e.ref, none)
    | some p => (e.ref, some (procCpuBps p.cpuTicks e.cpuTicks userHz dtUs cores))

def lookupRate (target : ProcessRef) : List (ProcessRef × Option Nat) → Option Nat
  | [] => none
  | (r, v) :: xs => if r == target then v else lookupRate target xs

private theorem findTickByRef_none_of_not_mem (target : ProcessRef) (prev : List ProcTickEntry)
    (hnot : target ∉ prev.map (·.ref)) :
    findTickByRef target prev = none := by
  induction prev with
  | nil => rfl
  | cons x xs ih =>
    simp only [List.map_cons, List.mem_cons, not_or] at hnot
    unfold findTickByRef
    have hne : x.ref ≠ target := fun h => hnot.1 h.symm
    simp [beq_false_of_ne hne, ih hnot.2]

private theorem lookupRate_none_of_findNone (target : ProcessRef) (prev next : List ProcTickEntry)
    (hz dt cores : Nat) (hnone : findTickByRef target prev = none) :
    lookupRate target (processRates prev next hz dt cores) = none := by
  induction next with
  | nil => rfl
  | cons e es ih =>
    unfold processRates
    simp only [List.map_cons, lookupRate]
    by_cases heq : e.ref = target
    · subst heq
      simp [hnone]
    · cases findTickByRef e.ref prev <;> simp [heq]
      · exact ih
      · exact ih

/-- Theorem 8: A newborn process on a recycled PID never inherits its predecessor's tick rate. -/
theorem rateJoin_disjoint_across_startTicks (pid s1 s2 : Nat) (_hne : s1 ≠ s2)
    (prev next : List ProcTickEntry) (hz dt cores : Nat)
    (hnot : ProcessRef.mk pid s2 ∉ prev.map (·.ref)) :
    lookupRate (ProcessRef.mk pid s2) (processRates prev next hz dt cores) = none := by
  exact lookupRate_none_of_findNone _ prev next hz dt cores
    (findTickByRef_none_of_not_mem _ prev hnot)

/-- Pure safety guard governing Linux 5.14+ `cgroup.kill` writes. -/
def isContainerScopeLeaf (seg : String) : Bool :=
  seg.startsWith "libpod-" || seg.startsWith "docker-" || seg.startsWith "grove-"

def isProtectedLeaf (seg : String) : Bool :=
  seg.endsWith ".slice" || seg.startsWith "user@" || seg == "init.scope"

def validateCgroupKill (segments : List String) : Bool :=
  match segments.reverse with
  | [] => false
  | leaf :: _ =>
    if segments.length < 2 then
      false
    else if segments.length == 2 then
      isContainerScopeLeaf leaf
    else
      !isProtectedLeaf leaf

/-- Theorem 9: Protected root, init, system, and user slices are statically blocked from `cgroup.kill`. -/
theorem cgroupKill_rejects_protected_slices :
    validateCgroupKill [] = false ∧
    validateCgroupKill ["init.scope"] = false ∧
    validateCgroupKill ["system.slice"] = false ∧
    validateCgroupKill ["user.slice"] = false := by
  decide

-- ============================================================================
-- Law Group III — Deepest-Prefix Grove & Cgroup Attribution
-- ============================================================================

inductive ContainerRuntime where
  | podman
  | docker
  | lxc
  deriving Repr, DecidableEq

inductive GroupKey where
  | grove (name : String)
  | container (rt : ContainerRuntime) (id : String)
  | app (name : String)
  | unit (name : String)
  | host
  deriving Repr, DecidableEq

structure GroveHint where
  path : List String
  key : GroupKey
  deriving Repr, DecidableEq

structure AttrProc where
  ref : ProcessRef
  cgroup : List String
  rssBytes : Nat
  deriving Repr, DecidableEq

structure GroupRollup where
  key : GroupKey
  members : List ProcessRef
  rssSum : Nat
  deriving Repr, DecidableEq

def isPathPrefix : List String → List String → Bool
  | [], _ => true
  | _ :: _, [] => false
  | a :: as, b :: bs => (a == b) && isPathPrefix as bs

def shortId (s : String) : String :=
  if s.length > 8 then (s.take 8).toString else s

def stripSuffixStr (s suf : String) : String :=
  if s.endsWith suf then (s.dropEnd suf.length).toString else s

def stripPrefixStr (s pre : String) : String :=
  if s.startsWith pre then (s.drop pre.length).toString else s

def classifyContainerSeg (seg : String) : Option GroupKey :=
  if seg.startsWith "libpod-" then
    let body := stripSuffixStr (stripPrefixStr seg "libpod-") ".scope"
    some (.container .podman (shortId body))
  else if seg.startsWith "docker-" then
    let body := stripSuffixStr (stripPrefixStr seg "docker-") ".scope"
    some (.container .docker (shortId body))
  else if seg.startsWith "grove-" then
    let body := stripSuffixStr (stripPrefixStr seg "grove-") ".scope"
    some (.grove body)
  else if seg.startsWith "lxc.payload." then
    some (.container .lxc (stripPrefixStr seg "lxc.payload."))
  else
    none

def findContainerInSegs : List String → Option GroupKey
  | [] => none
  | s :: rest =>
    match classifyContainerSeg s with
    | some k => some k
    | none => findContainerInSegs rest

def classifyCgroupFallback (segs : List String) : GroupKey :=
  match findContainerInSegs segs.reverse with
  | some k => k
  | none =>
    match segs.reverse with
    | [] => .host
    | leaf :: _ =>
      if leaf.startsWith "app-" then
        .app (stripSuffixStr (stripPrefixStr leaf "app-") ".scope")
      else if (leaf.endsWith ".service" || leaf.endsWith ".scope") &&
              leaf != "init.scope" && !leaf.startsWith "user@" then
        .unit leaf
      else
        .host

def pickDeeperHint (segs : List String) (best : Option GroveHint) (h : GroveHint) : Option GroveHint :=
  if isPathPrefix h.path segs then
    match best with
    | none => some h
    | some cur => if h.path.length > cur.path.length then some h else some cur
  else
    best

def bestHint (segs : List String) (hints : List GroveHint) : Option GroveHint :=
  hints.foldl (pickDeeperHint segs) none

/-- Assign a single process's cgroup path to its unique `GroupKey`. -/
def assignGroup (segs : List String) (hints : List GroveHint) : GroupKey :=
  match bestHint segs hints with
  | some h => h.key
  | none => classifyCgroupFallback segs

def insertIntoGroups (k : GroupKey) (ref : ProcessRef) (rss : Nat) :
    List GroupRollup → List GroupRollup
  | [] => [{ key := k, members := [ref], rssSum := rss }]
  | g :: gs =>
    if g.key == k then
      { g with members := g.members ++ [ref], rssSum := g.rssSum + rss } :: gs
    else
      g :: insertIntoGroups k ref rss gs

/-- Partition a snapshot into mutually exclusive `GroupRollup` buckets. -/
def attributeSnapshot (snapshot : List AttrProc) (hints : List GroveHint) : List GroupRollup :=
  snapshot.foldl
    (fun acc r => insertIntoGroups (assignGroup r.cgroup hints) r.ref r.rssBytes acc)
    []

def countRefInList (target : ProcessRef) : List ProcessRef → Nat
  | [] => 0
  | x :: xs => (if x == target then 1 else 0) + countRefInList target xs

def countMembership (target : ProcessRef) : List GroupRollup → Nat
  | [] => 0
  | g :: gs => countRefInList target g.members + countMembership target gs

private theorem countRefInList_append (target : ProcessRef) (xs ys : List ProcessRef) :
    countRefInList target (xs ++ ys) = countRefInList target xs + countRefInList target ys := by
  induction xs with
  | nil => simp [countRefInList]
  | cons x xs ih =>
    simp [countRefInList, ih, Nat.add_assoc]

private theorem countMembership_insert (target : ProcessRef) (k : GroupKey) (ref : ProcessRef)
    (rss : Nat) (gs : List GroupRollup) :
    countMembership target (insertIntoGroups k ref rss gs) =
      countMembership target gs + (if ref == target then 1 else 0) := by
  induction gs with
  | nil =>
    simp [insertIntoGroups, countMembership, countRefInList]
  | cons g rest ih =>
    unfold insertIntoGroups
    split
    · simp only [countMembership, countRefInList_append, countRefInList, Nat.add_zero]
      omega
    · simp only [countMembership, ih]
      omega

private theorem countMembership_foldl (target : ProcessRef) (hints : List GroveHint)
    (xs : List AttrProc) (acc : List GroupRollup) :
    countMembership target
      (xs.foldl (fun a r => insertIntoGroups (assignGroup r.cgroup hints) r.ref r.rssBytes a) acc) =
      countMembership target acc + countRefInList target (xs.map (·.ref)) := by
  induction xs generalizing acc with
  | nil => simp [countRefInList]
  | cons r rs ih =>
    simp only [List.foldl_cons, List.map_cons, countRefInList]
    rw [ih, countMembership_insert]
    omega

private theorem countRefInList_zero_of_not_mem (target : ProcessRef) (xs : List ProcessRef)
    (hnot : target ∉ xs) : countRefInList target xs = 0 := by
  induction xs with
  | nil => rfl
  | cons y ys ih =>
    simp only [List.mem_cons, not_or] at hnot
    simp only [countRefInList]
    have hne : y ≠ target := fun h => hnot.1 h.symm
    simp [beq_false_of_ne hne, ih hnot.2]

private theorem countRefInList_eq_one_of_nodup {target : ProcessRef} {xs : List ProcessRef}
    (hnodup : xs.Nodup) (hmem : target ∈ xs) :
    countRefInList target xs = 1 := by
  induction xs with
  | nil => cases hmem
  | cons x rest ih =>
    rw [List.nodup_cons] at hnodup
    simp only [countRefInList]
    rcases List.mem_cons.mp hmem with rfl | hrest
    · simp [countRefInList_zero_of_not_mem target rest hnodup.1]
    · have hne : x ≠ target := fun h => hnodup.1 (h ▸ hrest)
      simp [beq_false_of_ne hne, ih hnodup.2 hrest]

/-- Theorem 10: Every live process in a duplicate-free snapshot belongs to exactly one group. -/
theorem attribute_exact_partition (snapshot : List AttrProc) (hints : List GroveHint)
    (hnodup : (snapshot.map (·.ref)).Nodup) (r : AttrProc) (hmem : r ∈ snapshot) :
    countMembership r.ref (attributeSnapshot snapshot hints) = 1 := by
  unfold attributeSnapshot
  rw [countMembership_foldl]
  simp only [countMembership, Nat.zero_add]
  exact countRefInList_eq_one_of_nodup hnodup (List.mem_map_of_mem hmem)

private theorem pickDeeperHint_ge (segs : List String) (h0 x : GroveHint) :
    ∃ h1, pickDeeperHint segs (some h0) x = some h1 ∧ h0.path.length ≤ h1.path.length := by
  unfold pickDeeperHint
  by_cases hp : isPathPrefix x.path segs = true
  · simp only [hp, ↓reduceIte]
    by_cases hgt : x.path.length > h0.path.length
    · simp only [hgt, ↓reduceIte]; exact ⟨x, rfl, by omega⟩
    · simp only [hgt, ↓reduceIte]; exact ⟨h0, rfl, Nat.le_refl _⟩
  · simp only [hp, Bool.false_eq_true, ↓reduceIte]; exact ⟨h0, rfl, Nat.le_refl _⟩

private theorem foldl_pickDeeper_ge (segs : List String) (hs : List GroveHint)
    (init : Option GroveHint) :
    (∀ h0, init = some h0 →
      ∃ hBest, hs.foldl (pickDeeperHint segs) init = some hBest ∧ h0.path.length ≤ hBest.path.length) ∧
    (∀ h ∈ hs, isPathPrefix h.path segs = true →
      ∃ hBest, hs.foldl (pickDeeperHint segs) init = some hBest ∧ h.path.length ≤ hBest.path.length) := by
  induction hs generalizing init with
  | nil =>
    constructor
    · intro h0 hinit; exact ⟨h0, hinit, Nat.le_refl _⟩
    · intro h hmem; cases hmem
  | cons x xs ih =>
    simp only [List.foldl_cons]
    constructor
    · intro h0 hinit
      subst hinit
      obtain ⟨h1, heq1, hle1⟩ := pickDeeperHint_ge segs h0 x
      rw [heq1]
      obtain ⟨hb, heqb, hleb⟩ := (ih (some h1)).1 h1 rfl
      exact ⟨hb, heqb, Nat.le_trans hle1 hleb⟩
    · intro h hmem hpre
      rcases List.mem_cons.mp hmem with rfl | hxs
      · cases init with
        | none =>
          have hstep : pickDeeperHint segs none h = some h := by
            simp [pickDeeperHint, hpre]
          rw [hstep]
          exact (ih (some h)).1 h rfl
        | some cur =>
          by_cases hgt : h.path.length > cur.path.length
          · have hstep : pickDeeperHint segs (some cur) h = some h := by
              simp [pickDeeperHint, hpre, hgt]
            rw [hstep]
            exact (ih (some h)).1 h rfl
          · have hstep : pickDeeperHint segs (some cur) h = some cur := by
              simp [pickDeeperHint, hpre, hgt]
            rw [hstep]
            obtain ⟨hb, heqb, hleb⟩ := (ih (some cur)).1 cur rfl
            exact ⟨hb, heqb, by omega⟩
      · exact (ih (pickDeeperHint segs init x)).2 h hxs hpre

/-- Theorem 11: Deepest matching prefix hint always wins (no shorter prefix can displace a deeper one). -/
theorem attribute_deepest_prefix_wins (segs : List String) (hints : List GroveHint)
    (h1 h2 : GroveHint) (_hm1 : h1 ∈ hints) (hm2 : h2 ∈ hints)
    (_hp1 : isPathPrefix h1.path segs = true) (hp2 : isPathPrefix h2.path segs = true)
    (hlt : h1.path.length < h2.path.length) :
    ∃ hBest, bestHint segs hints = some hBest ∧
      h2.path.length ≤ hBest.path.length ∧ h1.path.length < hBest.path.length := by
  obtain ⟨hb, heq, hle⟩ := (foldl_pickDeeper_ge segs hints none).2 h2 hm2 hp2
  exact ⟨hb, heq, hle, Nat.lt_of_lt_of_le hlt hle⟩

def totalMembers (gs : List GroupRollup) : Nat :=
  gs.foldl (fun acc g => acc + g.members.length) 0

def totalRss (gs : List GroupRollup) : Nat :=
  gs.foldl (fun acc g => acc + g.rssSum) 0

def snapshotRss (s : List AttrProc) : Nat :=
  s.foldl (fun acc r => acc + r.rssBytes) 0

private theorem foldl_add_shift {α : Type} (f : α → Nat) (xs : List α) (init : Nat) :
    xs.foldl (fun a x => a + f x) init = init + xs.foldl (fun a x => a + f x) 0 := by
  induction xs generalizing init with
  | nil => simp
  | cons x rest ih =>
    simp only [List.foldl_cons, Nat.zero_add]
    rw [ih (init + f x), ih (f x)]
    omega

private theorem totalMembers_insert (k : GroupKey) (ref : ProcessRef) (rss : Nat)
    (gs : List GroupRollup) :
    totalMembers (insertIntoGroups k ref rss gs) = totalMembers gs + 1 := by
  unfold totalMembers
  induction gs with
  | nil => simp [insertIntoGroups]
  | cons g rest ih =>
    unfold insertIntoGroups
    split
    · simp only [List.foldl_cons, Nat.zero_add, List.length_append, List.length_singleton]
      rw [foldl_add_shift (fun x : GroupRollup => x.members.length) rest (g.members.length + 1)]
      rw [foldl_add_shift (fun x : GroupRollup => x.members.length) rest g.members.length]
      omega
    · simp only [List.foldl_cons, Nat.zero_add]
      rw [foldl_add_shift (fun x : GroupRollup => x.members.length) (insertIntoGroups k ref rss rest) g.members.length]
      rw [foldl_add_shift (fun x : GroupRollup => x.members.length) rest g.members.length]
      omega

private theorem totalRss_insert (k : GroupKey) (ref : ProcessRef) (rss : Nat)
    (gs : List GroupRollup) :
    totalRss (insertIntoGroups k ref rss gs) = totalRss gs + rss := by
  unfold totalRss
  induction gs with
  | nil => simp [insertIntoGroups]
  | cons g rest ih =>
    unfold insertIntoGroups
    split
    · simp only [List.foldl_cons, Nat.zero_add]
      rw [foldl_add_shift (fun x : GroupRollup => x.rssSum) rest (g.rssSum + rss)]
      rw [foldl_add_shift (fun x : GroupRollup => x.rssSum) rest g.rssSum]
      omega
    · simp only [List.foldl_cons, Nat.zero_add]
      rw [foldl_add_shift (fun x : GroupRollup => x.rssSum) (insertIntoGroups k ref rss rest) g.rssSum]
      rw [foldl_add_shift (fun x : GroupRollup => x.rssSum) rest g.rssSum]
      omega

/-- Theorem 12: Process count and RSS bytes are strictly conserved across group attribution. -/
theorem attribute_rss_and_count_conserved (snapshot : List AttrProc) (hints : List GroveHint) :
    totalMembers (attributeSnapshot snapshot hints) = snapshot.length ∧
    totalRss (attributeSnapshot snapshot hints) = snapshotRss snapshot := by
  unfold attributeSnapshot snapshotRss
  suffices ∀ (xs : List AttrProc) (acc : List GroupRollup),
      totalMembers (xs.foldl (fun a r => insertIntoGroups (assignGroup r.cgroup hints) r.ref r.rssBytes a) acc) =
        totalMembers acc + xs.length ∧
      totalRss (xs.foldl (fun a r => insertIntoGroups (assignGroup r.cgroup hints) r.ref r.rssBytes a) acc) =
        totalRss acc + xs.foldl (fun a r => a + r.rssBytes) 0 by
    simpa [totalMembers, totalRss] using this snapshot []
  intro xs
  induction xs with
  | nil =>
    intro acc; simp
  | cons r rs ih =>
    intro acc
    simp only [List.foldl_cons, List.length_cons, Nat.zero_add]
    have hnext := ih (insertIntoGroups (assignGroup r.cgroup hints) r.ref r.rssBytes acc)
    rw [totalMembers_insert, totalRss_insert] at hnext
    rw [foldl_add_shift (fun x : AttrProc => x.rssBytes) rs r.rssBytes]
    omega

-- ============================================================================
-- Law Group IV — Temporal-Causality & Cycle-Safe Process Forest
-- ============================================================================

structure TreeNode where
  ref : ProcessRef
  ppid : Option Nat
  deriving Repr, DecidableEq

structure ForestEdge where
  child : ProcessRef
  parent : Option ProcessRef
  deriving Repr, DecidableEq

structure TreeRow where
  ref : ProcessRef
  parent : Option ProcessRef
  depth : Nat
  deriving Repr, DecidableEq

def findNodeByPid (pid : Nat) : List TreeNode → Option TreeNode
  | [] => none
  | n :: ns => if n.ref.pid == pid then some n else findNodeByPid pid ns

/-- Temporal-causality parent check: parent must exist, differ in PID, and be born `≤` child. -/
def causalParent (nodes : List TreeNode) (child : TreeNode) : Option ProcessRef :=
  match child.ppid with
  | none => none
  | some pp =>
    match findNodeByPid pp nodes with
    | none => none
    | some par =>
      if par.ref.pid != child.ref.pid && par.ref.startTicks ≤ child.ref.startTicks then
        some par.ref
      else
        none

def lookupParent (target : ProcessRef) : List ForestEdge → Option ProcessRef
  | [] => none
  | e :: es => if e.child == target then e.parent else lookupParent target es

def setParentNone (target : ProcessRef) : List ForestEdge → List ForestEdge
  | [] => []
  | e :: es =>
    if e.child == target then { e with parent := none } :: es
    else e :: setParentNone target es

/-- Trace parent pointers from `cur` until `none`, an already-visited node, or a cycle in `path`. -/
def traceChain (fuel : Nat) (edges : List ForestEdge) (visited : List ProcessRef)
    (path : List ProcessRef) (cur : ProcessRef) : Option ProcessRef × List ProcessRef :=
  match fuel with
  | 0 => (some cur, cur :: path)
  | fuel' + 1 =>
    let path' := cur :: path
    match lookupParent cur edges with
    | none => (none, path')
    | some par =>
      if visited.contains par then
        (none, path')
      else if path'.contains par then
        (some cur, path')
      else
        traceChain fuel' edges visited path' par

/-- 3-color cycle-breaking pass in input order (mirrors Rust `tree.rs` exactly). -/
def breakCyclesAux (fuel : Nat) (refs : List ProcessRef) (visited : List ProcessRef)
    (edges : List ForestEdge) : List ForestEdge :=
  match refs with
  | [] => edges
  | r :: rs =>
    if visited.contains r then
      breakCyclesAux fuel rs visited edges
    else
      let (severOpt, path) := traceChain fuel edges visited [] r
      let edges' := match severOpt with
        | some nodeToSever => setParentNone nodeToSever edges
        | none => edges
      breakCyclesAux fuel rs (path ++ visited) edges'

/-- Build the cycle-free, temporally causal parent table for `nodes`. -/
def buildForest (nodes : List TreeNode) : List ForestEdge :=
  let initial := nodes.map fun n => { child := n.ref, parent := causalParent nodes n }
  breakCyclesAux (nodes.length + 1) (nodes.map (·.ref)) [] initial

def childrenOf (parent : ProcessRef) (edges : List ForestEdge) : List ProcessRef :=
  (edges.filter fun e => e.parent == some parent).map (·.child)

def rootsOf (edges : List ForestEdge) : List ProcessRef :=
  (edges.filter fun e => e.parent.isNone).map (·.child)

/-- Bounded iterative-equivalent preorder flatten emitting `(ref, parent, depth)`. -/
def flattenSubtree (fuel : Nat) (edges : List ForestEdge) (depth : Nat)
    (parent : Option ProcessRef) (node : ProcessRef) (emitted : List ProcessRef) :
    List TreeRow × List ProcessRef :=
  if emitted.contains node then
    ([], emitted)
  else
    let row : TreeRow := { ref := node, parent := parent, depth := depth }
    let emitted1 := node :: emitted
    match fuel with
    | 0 => ([row], emitted1)
    | fuel' + 1 =>
      let kids := childrenOf node edges
      let (kidRows, emitted2) := kids.foldl
        (fun (accRows, accEm) kid =>
          let (rs, em') := flattenSubtree fuel' edges (depth + 1) (some node) kid accEm
          (accRows ++ rs, em'))
        ([], emitted1)
      (row :: kidRows, emitted2)

/-- Flatten a forest into preorder `TreeRow`s, guaranteeing every node in `edges` appears once. -/
def flattenForest (edges : List ForestEdge) : List TreeRow :=
  let fuel := edges.length + 1
  let roots := rootsOf edges
  let (rows1, em1) := roots.foldl
    (fun (accRows, accEm) root =>
      let (rs, em') := flattenSubtree fuel edges 0 none root accEm
      (accRows ++ rs, em'))
    ([], [])
  let (rows2, _) := edges.foldl
    (fun (accRows, accEm) e =>
      if accEm.contains e.child then
        (accRows, accEm)
      else
        let (rs, em') := flattenSubtree fuel edges 0 none e.child accEm
        (accRows ++ rs, em'))
    (rows1, em1)
  rows2

private theorem causalParent_sound {nodes : List TreeNode} {child : TreeNode} {parRef : ProcessRef}
    (h : causalParent nodes child = some parRef) :
    parRef ≠ child.ref ∧ parRef.startTicks ≤ child.ref.startTicks := by
  unfold causalParent at h
  cases hpp : child.ppid with
  | none => simp [hpp] at h
  | some pp =>
    simp only [hpp] at h
    cases hf : findNodeByPid pp nodes with
    | none => simp [hf] at h
    | some par =>
      simp only [hf] at h
      split at h
      · rename_i hcond
        injection h with hEq
        subst hEq
        simp only [Bool.and_eq_true, bne_iff_ne, decide_eq_true_eq] at hcond
        constructor
        · intro heq
          apply hcond.1
          exact congrArg ProcessRef.pid heq
        · exact hcond.2
      · simp at h

private theorem setParentNone_preserves_edges {target : ProcessRef} {edges : List ForestEdge}
    {P : ForestEdge → Prop}
    (hnone : ∀ e, e.parent = none → P e)
    (hall : ∀ e ∈ edges, P e) :
    ∀ e ∈ setParentNone target edges, P e := by
  induction edges with
  | nil => intro e he; cases he
  | cons x xs ih =>
    intro e he
    unfold setParentNone at he
    split at he
    · rcases List.mem_cons.mp he with rfl | hxs
      · exact hnone _ rfl
      · exact hall e (List.mem_cons_of_mem _ hxs)
    · rcases List.mem_cons.mp he with rfl | hxs
      · exact hall e List.mem_cons_self
      · exact ih (fun y hy => hall y (List.mem_cons_of_mem _ hy)) e hxs

private theorem breakCyclesAux_preserves_edges {fuel : Nat} {refs visited : List ProcessRef}
    {edges : List ForestEdge} {P : ForestEdge → Prop}
    (hnone : ∀ e, e.parent = none → P e)
    (hall : ∀ e ∈ edges, P e) :
    ∀ e ∈ breakCyclesAux fuel refs visited edges, P e := by
  induction refs generalizing visited edges with
  | nil => exact hall
  | cons r rs ih =>
    unfold breakCyclesAux
    split
    · exact ih hall
    · dsimp only
      apply ih
      split
      · exact setParentNone_preserves_edges hnone hall
      · exact hall

/-- Theorem 13: Every parent-child edge in `buildForest` satisfies `parent ≠ child ∧ parent.startTicks ≤ child.startTicks`. -/
theorem forest_respects_temporal_causality (nodes : List TreeNode) (e : ForestEdge)
    (he : e ∈ buildForest nodes) (parRef : ProcessRef) (hpar : e.parent = some parRef) :
    parRef ≠ e.child ∧ parRef.startTicks ≤ e.child.startTicks := by
  let P : ForestEdge → Prop := fun edge =>
    ∀ p, edge.parent = some p → p ≠ edge.child ∧ p.startTicks ≤ edge.child.startTicks
  have hinit : ∀ edge ∈ nodes.map (fun n => ForestEdge.mk n.ref (causalParent nodes n)), P edge := by
    intro edge hedge p hp
    rw [List.mem_map] at hedge
    obtain ⟨n, _, rfl⟩ := hedge
    exact causalParent_sound hp
  have hnone : ∀ edge : ForestEdge, edge.parent = none → P edge := by
    intro edge h0 p hp; rw [h0] at hp; cases hp
  exact breakCyclesAux_preserves_edges hnone hinit e he parRef hpar

private theorem setParentNone_map_child (target : ProcessRef) (edges : List ForestEdge) :
    (setParentNone target edges).map (·.child) = edges.map (·.child) := by
  induction edges with
  | nil => rfl
  | cons e es ih =>
    unfold setParentNone
    split
    · simp
    · simp [ih]

private theorem breakCyclesAux_map_child (fuel : Nat) (refs visited : List ProcessRef)
    (edges : List ForestEdge) :
    (breakCyclesAux fuel refs visited edges).map (·.child) = edges.map (·.child) := by
  induction refs generalizing visited edges with
  | nil => rfl
  | cons r rs ih =>
    unfold breakCyclesAux
    split
    · exact ih visited edges
    · dsimp only
      rw [ih]
      split
      · exact setParentNone_map_child _ _
      · rfl

theorem buildForest_map_child (nodes : List TreeNode) :
    (buildForest nodes).map (·.child) = nodes.map (·.ref) := by
  unfold buildForest
  rw [breakCyclesAux_map_child, List.map_map]
  rfl

private theorem childrenOf_mem_edges {parent kid : ProcessRef} {edges : List ForestEdge}
    (hk : kid ∈ childrenOf parent edges) : kid ∈ edges.map (·.child) := by
  unfold childrenOf at hk
  rw [List.mem_map] at hk
  obtain ⟨e, he, rfl⟩ := hk
  rw [List.mem_filter] at he
  exact List.mem_map_of_mem he.1

private theorem rootsOf_mem_edges {root : ProcessRef} {edges : List ForestEdge}
    (hr : root ∈ rootsOf edges) : root ∈ edges.map (·.child) := by
  unfold rootsOf at hr
  rw [List.mem_map] at hr
  obtain ⟨e, he, rfl⟩ := hr
  rw [List.mem_filter] at he
  exact List.mem_map_of_mem he.1

private theorem flattenSubtree_spec (fuel : Nat) (edges : List ForestEdge) :
    ∀ (depth : Nat) (parent : Option ProcessRef) (node : ProcessRef)
      (prevRows : List TreeRow) (emitted : List ProcessRef),
      node ∈ edges.map (·.child) →
      (match parent with
        | none => depth = 0
        | some p => ∃ pr ∈ prevRows, pr.ref = p ∧ pr.depth + 1 = depth) →
      (∀ r, r ∈ emitted ↔ r ∈ prevRows.map (·.ref)) →
      (prevRows.map (·.ref)).Nodup →
      (∀ r ∈ prevRows.map (·.ref), r ∈ edges.map (·.child)) →
      (∀ row ∈ prevRows,
        (row.parent = none ∧ row.depth = 0) ∨
        (∃ p, row.parent = some p ∧ ∃ pr ∈ prevRows, pr.ref = p ∧ pr.depth + 1 = row.depth)) →
      let res := flattenSubtree fuel edges depth parent node emitted
      let allRows := prevRows ++ res.1
      (∀ r, r ∈ res.2 ↔ r ∈ allRows.map (·.ref)) ∧
      (allRows.map (·.ref)).Nodup ∧
      (∀ r ∈ allRows.map (·.ref), r ∈ edges.map (·.child)) ∧
      (∀ row ∈ allRows,
        (row.parent = none ∧ row.depth = 0) ∨
        (∃ p, row.parent = some p ∧ ∃ pr ∈ allRows, pr.ref = p ∧ pr.depth + 1 = row.depth)) ∧
      node ∈ res.2 := by
  induction fuel with
  | zero =>
    intro depth parent node prevRows emitted hnode hpar hem hnodup hsub htopo
    dsimp only
    by_cases hcont : emitted.contains node = true
    · have hflat : flattenSubtree 0 edges depth parent node emitted = ([], emitted) := by
        rw [flattenSubtree]; simp only [hcont, ↓reduceIte]
      rw [hflat]
      simp only [List.append_nil]
      exact ⟨hem, hnodup, hsub, htopo, List.contains_iff_mem.mp hcont⟩
    · have hflat : flattenSubtree 0 edges depth parent node emitted =
          ([{ ref := node, parent := parent, depth := depth }], node :: emitted) := by
        rw [flattenSubtree]; simp only [hcont, Bool.false_eq_true, ↓reduceIte]
      rw [hflat]
      have hnotEm : node ∉ emitted := fun hm => hcont (List.contains_iff_mem.mpr hm)
      have hnotPrev : node ∉ prevRows.map (·.ref) := fun hm => hnotEm ((hem node).mpr hm)
      refine ⟨?_, ?_, ?_, ?_, List.mem_cons_self⟩
      · intro r
        simp only [List.mem_cons, List.map_append, List.map_cons, List.map_nil, List.mem_append,
          List.not_mem_nil, or_false]
        rw [hem r]
        constructor
        · rintro (rfl | h); exact Or.inr rfl; exact Or.inl h
        · rintro (h | rfl); exact Or.inr h; exact Or.inl rfl
      · rw [List.map_append, List.map_cons, List.map_nil, List.nodup_append]
        refine ⟨hnodup, by simp, ?_⟩
        intro a ha b hb heq
        simp only [List.mem_singleton] at hb
        subst hb; subst heq
        exact hnotPrev ha
      · intro r hr
        rw [List.map_append, List.map_cons, List.map_nil, List.mem_append, List.mem_singleton] at hr
        rcases hr with hr | rfl
        · exact hsub r hr
        · exact hnode
      · intro row hrow
        rw [List.mem_append, List.mem_singleton] at hrow
        rcases hrow with hrow | rfl
        · rcases htopo row hrow with h0 | ⟨p, hp, pr, hpr, hpr1, hpr2⟩
          · exact Or.inl h0
          · exact Or.inr ⟨p, hp, pr, List.mem_append_left _ hpr, hpr1, hpr2⟩
        · cases parent with
          | none => exact Or.inl ⟨rfl, hpar⟩
          | some p =>
            obtain ⟨pr, hpr, hpr1, hpr2⟩ := hpar
            exact Or.inr ⟨p, rfl, pr, List.mem_append_left _ hpr, hpr1, hpr2⟩
  | succ fuel' ih =>
    intro depth parent node prevRows emitted hnode hpar hem hnodup hsub htopo
    dsimp only
    by_cases hcont : emitted.contains node = true
    · have hflat : flattenSubtree (fuel' + 1) edges depth parent node emitted = ([], emitted) := by
        rw [flattenSubtree]; simp only [hcont, ↓reduceIte]
      rw [hflat]
      simp only [List.append_nil]
      exact ⟨hem, hnodup, hsub, htopo, List.contains_iff_mem.mp hcont⟩
    · have hnotEm : node ∉ emitted := fun hm => hcont (List.contains_iff_mem.mpr hm)
      have hnotPrev : node ∉ prevRows.map (·.ref) := fun hm => hnotEm ((hem node).mpr hm)
      let row : TreeRow := { ref := node, parent := parent, depth := depth }
      let rows1 := prevRows ++ [row]
      let em1 := node :: emitted
      have hem1 : ∀ r, r ∈ em1 ↔ r ∈ rows1.map (·.ref) := by
        intro r
        simp only [em1, rows1, row, List.mem_cons, List.map_append, List.map_cons, List.map_nil,
          List.mem_append, List.not_mem_nil, or_false]
        rw [hem r]
        constructor
        · rintro (rfl | h); exact Or.inr rfl; exact Or.inl h
        · rintro (h | rfl); exact Or.inr h; exact Or.inl rfl
      have hnodup1 : (rows1.map (·.ref)).Nodup := by
        simp only [rows1, row, List.map_append, List.map_cons, List.map_nil, List.nodup_append]
        refine ⟨hnodup, by simp, ?_⟩
        intro a ha b hb heq
        simp only [List.mem_singleton] at hb
        subst hb; subst heq; exact hnotPrev ha
      have hsub1 : ∀ r ∈ rows1.map (·.ref), r ∈ edges.map (·.child) := by
        intro r hr
        simp only [rows1, row, List.map_append, List.map_cons, List.map_nil, List.mem_append,
          List.mem_singleton] at hr
        rcases hr with hr | rfl
        · exact hsub r hr
        · exact hnode
      have htopo1 : ∀ x ∈ rows1,
          (x.parent = none ∧ x.depth = 0) ∨
          (∃ p, x.parent = some p ∧ ∃ pr ∈ rows1, pr.ref = p ∧ pr.depth + 1 = x.depth) := by
        intro x hx
        simp only [rows1, List.mem_append, List.mem_singleton] at hx
        rcases hx with hx | rfl
        · rcases htopo x hx with h0 | ⟨p, hp, pr, hpr, h1, h2⟩
          · exact Or.inl h0
          · exact Or.inr ⟨p, hp, pr, List.mem_append_left _ hpr, h1, h2⟩
        · cases parent with
          | none => exact Or.inl ⟨rfl, hpar⟩
          | some p =>
            obtain ⟨pr, hpr, h1, h2⟩ := hpar
            exact Or.inr ⟨p, rfl, pr, List.mem_append_left _ hpr, h1, h2⟩
      have hrow_mem : row ∈ rows1 := List.mem_append_right _ List.mem_cons_self
      let stepFn := fun (p : List TreeRow × List ProcessRef) (kid : ProcessRef) =>
        let (rs, em') := flattenSubtree fuel' edges (depth + 1) (some node) kid p.2
        (p.1 ++ rs, em')
      have hflat : flattenSubtree (fuel' + 1) edges depth parent node emitted =
          let folded := (childrenOf node edges).foldl stepFn ([], em1)
          (row :: folded.1, folded.2) := by
        rw [flattenSubtree]
        simp only [hcont, Bool.false_eq_true, ↓reduceIte, row, em1, stepFn]
      rw [hflat]
      dsimp only
      suffices hfold : ∀ (kids : List ProcessRef) (accRows : List TreeRow) (accEm : List ProcessRef),
          (∀ k ∈ kids, k ∈ edges.map (·.child)) →
          (∀ r, r ∈ accEm ↔ r ∈ (rows1 ++ accRows).map (·.ref)) →
          ((rows1 ++ accRows).map (·.ref)).Nodup →
          (∀ r ∈ (rows1 ++ accRows).map (·.ref), r ∈ edges.map (·.child)) →
          (∀ x ∈ (rows1 ++ accRows),
            (x.parent = none ∧ x.depth = 0) ∨
            (∃ p, x.parent = some p ∧ ∃ pr ∈ (rows1 ++ accRows), pr.ref = p ∧ pr.depth + 1 = x.depth)) →
          node ∈ accEm →
          let folded := kids.foldl stepFn (accRows, accEm)
          (∀ r, r ∈ folded.2 ↔ r ∈ (rows1 ++ folded.1).map (·.ref)) ∧
          ((rows1 ++ folded.1).map (·.ref)).Nodup ∧
          (∀ r ∈ (rows1 ++ folded.1).map (·.ref), r ∈ edges.map (·.child)) ∧
          (∀ x ∈ (rows1 ++ folded.1),
            (x.parent = none ∧ x.depth = 0) ∨
            (∃ p, x.parent = some p ∧ ∃ pr ∈ (rows1 ++ folded.1), pr.ref = p ∧ pr.depth + 1 = x.depth)) ∧
          node ∈ folded.2 by
        have hspec := hfold (childrenOf node edges) [] em1
          (fun k hk => childrenOf_mem_edges hk)
          (by simpa using hem1) (by simpa using hnodup1)
          (by simpa using hsub1) (by simpa using htopo1) List.mem_cons_self
        have happ : prevRows ++ (row :: ((childrenOf node edges).foldl stepFn ([], em1)).1) =
            rows1 ++ ((childrenOf node edges).foldl stepFn ([], em1)).1 := by
          simp [rows1, List.append_assoc]
        dsimp only at hspec
        rw [happ]
        exact hspec
      intro kids
      induction kids with
      | nil =>
        intro accRows accEm _ h1 h2 h3 h4 h5
        exact ⟨h1, h2, h3, h4, h5⟩
      | cons k ks ihk =>
        intro accRows accEm hkids h1 h2 h3 h4 h5
        simp only [List.foldl_cons]
        have hk_mem : k ∈ edges.map (·.child) := hkids k List.mem_cons_self
        have hpar_k : ∃ pr ∈ rows1 ++ accRows, pr.ref = node ∧ pr.depth + 1 = depth + 1 :=
          ⟨row, List.mem_append_left _ hrow_mem, rfl, rfl⟩
        have hstep := ih (depth + 1) (some node) k (rows1 ++ accRows) accEm hk_mem hpar_k h1 h2 h3 h4
        dsimp only at hstep
        have hassoc : (rows1 ++ accRows) ++ (flattenSubtree fuel' edges (depth + 1) (some node) k accEm).1 =
            rows1 ++ (accRows ++ (flattenSubtree fuel' edges (depth + 1) (some node) k accEm).1) :=
          List.append_assoc _ _ _
        rw [hassoc] at hstep
        have hnode_still : node ∈ (flattenSubtree fuel' edges (depth + 1) (some node) k accEm).2 := by
          rw [hstep.1, List.map_append, List.mem_append]
          exact Or.inl (List.mem_map_of_mem hrow_mem)
        exact ihk _ _ (fun x hx => hkids x (List.mem_cons_of_mem _ hx))
          hstep.1 hstep.2.1 hstep.2.2.1 hstep.2.2.2.1 hnode_still

private theorem foldl_roots_spec (fuel : Nat) (edges : List ForestEdge)
    (roots : List ProcessRef) (accRows : List TreeRow) (accEm : List ProcessRef)
    (hroots : ∀ r ∈ roots, r ∈ edges.map (·.child))
    (hem : ∀ r, r ∈ accEm ↔ r ∈ accRows.map (·.ref))
    (hnodup : (accRows.map (·.ref)).Nodup)
    (hsub : ∀ r ∈ accRows.map (·.ref), r ∈ edges.map (·.child))
    (htopo : ∀ row ∈ accRows,
      (row.parent = none ∧ row.depth = 0) ∨
      (∃ p, row.parent = some p ∧ ∃ pr ∈ accRows, pr.ref = p ∧ pr.depth + 1 = row.depth)) :
    let res := roots.foldl
      (fun (ar, ae) root =>
        let (rs, em') := flattenSubtree fuel edges 0 none root ae
        (ar ++ rs, em'))
      (accRows, accEm)
    (∀ r, r ∈ res.2 ↔ r ∈ res.1.map (·.ref)) ∧
    (res.1.map (·.ref)).Nodup ∧
    (∀ r ∈ res.1.map (·.ref), r ∈ edges.map (·.child)) ∧
    (∀ row ∈ res.1,
      (row.parent = none ∧ row.depth = 0) ∨
      (∃ p, row.parent = some p ∧ ∃ pr ∈ res.1, pr.ref = p ∧ pr.depth + 1 = row.depth)) := by
  induction roots generalizing accRows accEm with
  | nil => exact ⟨hem, hnodup, hsub, htopo⟩
  | cons r rs ih =>
    simp only [List.foldl_cons]
    have hstep := flattenSubtree_spec fuel edges 0 none r accRows accEm
      (hroots r List.mem_cons_self) rfl hem hnodup hsub htopo
    dsimp only at hstep
    exact ih _ _ (fun x hx => hroots x (List.mem_cons_of_mem _ hx))
      hstep.1 hstep.2.1 hstep.2.2.1 hstep.2.2.2.1

private theorem foldl_sweep_spec (fuel : Nat) (edges : List ForestEdge)
    (rem : List ForestEdge) (accRows : List TreeRow) (accEm : List ProcessRef)
    (hrem : ∀ e ∈ rem, e.child ∈ edges.map (·.child))
    (hem : ∀ r, r ∈ accEm ↔ r ∈ accRows.map (·.ref))
    (hnodup : (accRows.map (·.ref)).Nodup)
    (hsub : ∀ r ∈ accRows.map (·.ref), r ∈ edges.map (·.child))
    (htopo : ∀ row ∈ accRows,
      (row.parent = none ∧ row.depth = 0) ∨
      (∃ p, row.parent = some p ∧ ∃ pr ∈ accRows, pr.ref = p ∧ pr.depth + 1 = row.depth)) :
    let res := rem.foldl
      (fun (ar, ae) e =>
        if ae.contains e.child then (ar, ae)
        else
          let (rs, em') := flattenSubtree fuel edges 0 none e.child ae
          (ar ++ rs, em'))
      (accRows, accEm)
    (∀ r, r ∈ res.2 ↔ r ∈ res.1.map (·.ref)) ∧
    (res.1.map (·.ref)).Nodup ∧
    (∀ r ∈ res.1.map (·.ref), r ∈ edges.map (·.child)) ∧
    (∀ row ∈ res.1,
      (row.parent = none ∧ row.depth = 0) ∨
      (∃ p, row.parent = some p ∧ ∃ pr ∈ res.1, pr.ref = p ∧ pr.depth + 1 = row.depth)) ∧
    (∀ r ∈ accEm, r ∈ res.2) ∧
    (∀ e ∈ rem, e.child ∈ res.2) := by
  induction rem generalizing accRows accEm with
  | nil =>
    refine ⟨hem, hnodup, hsub, htopo, fun _ h => h, fun _ h => by cases h⟩
  | cons e es ih =>
    simp only [List.foldl_cons]
    by_cases hcont : accEm.contains e.child = true
    · simp only [hcont, ↓reduceIte]
      have hspec := ih accRows accEm (fun x hx => hrem x (List.mem_cons_of_mem _ hx))
        hem hnodup hsub htopo
      dsimp only at hspec ⊢
      refine ⟨hspec.1, hspec.2.1, hspec.2.2.1, hspec.2.2.2.1, hspec.2.2.2.2.1, ?_⟩
      intro x hx
      rcases List.mem_cons.mp hx with rfl | hxs
      · exact hspec.2.2.2.2.1 _ (List.contains_iff_mem.mp hcont)
      · exact hspec.2.2.2.2.2 x hxs
    · simp only [hcont, Bool.false_eq_true, ↓reduceIte]
      have hstep := flattenSubtree_spec fuel edges 0 none e.child accRows accEm
        (hrem e List.mem_cons_self) rfl hem hnodup hsub htopo
      dsimp only at hstep
      have hspec := ih _ _ (fun x hx => hrem x (List.mem_cons_of_mem _ hx))
        hstep.1 hstep.2.1 hstep.2.2.1 hstep.2.2.2.1
      dsimp only at hspec ⊢
      have hmono : ∀ r ∈ accEm, r ∈ (flattenSubtree fuel edges 0 none e.child accEm).2 := by
        intro r hr
        rw [hstep.1, List.map_append, List.mem_append]
        exact Or.inl ((hem r).mp hr)
      refine ⟨hspec.1, hspec.2.1, hspec.2.2.1, hspec.2.2.2.1,
        fun r hr => hspec.2.2.2.2.1 r (hmono r hr), ?_⟩
      intro x hx
      rcases List.mem_cons.mp hx with rfl | hxs
      · exact hspec.2.2.2.2.1 _ hstep.2.2.2.2
      · exact hspec.2.2.2.2.2 x hxs

private theorem nodup_length_le_of_subset {α : Type} {l1 l2 : List α}
    (hn : l1.Nodup) (hsub : ∀ a, a ∈ l1 → a ∈ l2) : l1.length ≤ l2.length := by
  induction l1 generalizing l2 with
  | nil => simp
  | cons a as ih =>
    rw [List.nodup_cons] at hn
    have ha : a ∈ l2 := hsub a List.mem_cons_self
    obtain ⟨l2_1, l2_2, rfl⟩ := List.append_of_mem ha
    have hsub' : ∀ x, x ∈ as → x ∈ l2_1 ++ l2_2 := by
      intro x hx
      have hx2 := hsub x (List.mem_cons_of_mem _ hx)
      simp only [List.mem_append, List.mem_cons] at hx2 ⊢
      rcases hx2 with h | rfl | h
      · exact Or.inl h
      · exact False.elim (hn.1 hx)
      · exact Or.inr h
    have hle := ih hn.2 hsub'
    simp only [List.length_append, List.length_cons] at hle ⊢
    omega

private theorem length_eq_of_nodup_equiv {α : Type} {xs ys : List α}
    (hx : xs.Nodup) (hy : ys.Nodup) (hequiv : ∀ a, a ∈ xs ↔ a ∈ ys) :
    xs.length = ys.length := by
  have h1 := nodup_length_le_of_subset hx (fun a ha => (hequiv a).mp ha)
  have h2 := nodup_length_le_of_subset hy (fun a ha => (hequiv a).mpr ha)
  omega

/-- Theorem 14: For any arbitrary snapshot (including self-loops & cycles), `flattenForest (buildForest nodes)`
    is an exact duplicate-free permutation of `nodes` with sound parent-depth lineage. -/
theorem flattenForest_exact_permutation_and_parent_precedes_child
    (nodes : List TreeNode) (hnodup : (nodes.map (·.ref)).Nodup) :
    let flat := flattenForest (buildForest nodes)
    (flat.map (·.ref)).Nodup ∧
    flat.length = nodes.length ∧
    (∀ ref, ref ∈ flat.map (·.ref) ↔ ref ∈ nodes.map (·.ref)) ∧
    (∀ row ∈ flat,
      (row.parent = none ∧ row.depth = 0) ∨
      (∃ p, row.parent = some p ∧ ∃ pr ∈ flat, pr.ref = p ∧ pr.depth + 1 = row.depth)) := by
  dsimp only
  let edges := buildForest nodes
  have h1 := foldl_roots_spec (edges.length + 1) edges (rootsOf edges) [] []
    (fun r hr => rootsOf_mem_edges hr)
    (by simp) List.nodup_nil (by simp) (by simp)
  dsimp only at h1
  have h2 := foldl_sweep_spec (edges.length + 1) edges edges _ _
    (fun e he => List.mem_map_of_mem he) h1.1 h1.2.1 h1.2.2.1 h1.2.2.2
  dsimp only at h2
  have hflat_eq : flattenForest edges = (edges.foldl
      (fun (ar, ae) e =>
        if ae.contains e.child then (ar, ae)
        else
          let (rs, em') := flattenSubtree (edges.length + 1) edges 0 none e.child ae
          (ar ++ rs, em'))
      ((rootsOf edges).foldl
        (fun (ar, ae) root =>
          let (rs, em') := flattenSubtree (edges.length + 1) edges 0 none root ae
          (ar ++ rs, em'))
        ([], []))).1 := rfl
  rw [← hflat_eq] at h2
  have hmap : edges.map (·.child) = nodes.map (·.ref) := buildForest_map_child nodes
  have hequiv : ∀ ref, ref ∈ (flattenForest edges).map (·.ref) ↔ ref ∈ nodes.map (·.ref) := by
    intro ref
    constructor
    · intro hr; rw [← hmap]; exact h2.2.2.1 ref hr
    · intro hr
      rw [← hmap, List.mem_map] at hr
      obtain ⟨e, he, rfl⟩ := hr
      exact (h2.1 e.child).mp (h2.2.2.2.2.2 e he)
  have hlen : (flattenForest edges).length = nodes.length := by
    have hml := length_eq_of_nodup_equiv h2.2.1 hnodup hequiv
    simp only [List.length_map] at hml
    exact hml
  exact ⟨h2.2.1, hlen, hequiv, h2.2.2.2.1⟩

end Collet.Proc
