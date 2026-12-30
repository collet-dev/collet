/-!
# `Collet.Diff`: Edit-Script Patch Round-Trip, Conservation & Hunk Coherence Laws
(RFC-0003 §6.1, Laws I–II; Laws III–VI added in subsequent M2 milestones)

Proves:
- Sovel clamp: `clampContextRadius_le_10000`
- Law I (Patch Round-Trip & Inverse Soundness):
  `apply_diff_sound`, `apply_invert_diff_sound`
- Law II (Identity, Conservation & Hunk Coherence):
  `diff_self_no_changes`, `script_length_conservation`, `coalesceHunks_coherent`
-/

namespace Collet.Diff

/-! ### Sovel Refinement Clamps -/

/-- Clamp raw hunk context radius into `0..=10_000`. -/
def clampContextRadius (raw : Nat) : Nat :=
  if raw > 10000 then 10000 else raw

theorem clampContextRadius_le_10000 (raw : Nat) :
    clampContextRadius raw ≤ 10000 := by
  unfold clampContextRadius
  split <;> omega

/-- Clamp raw similarity ratio in basis points into `0..=10_000`. -/
def clampSimilarityBps (raw : Nat) : Nat :=
  if raw > 10000 then 10000 else raw

theorem clampSimilarityBps_le_10000 (raw : Nat) :
    clampSimilarityBps raw ≤ 10000 := by
  unfold clampSimilarityBps
  split <;> omega

/-- Clamp raw terminal pane width into `4..=4096`. -/
def clampPaneCols (raw : Nat) : Nat :=
  if raw < 4 then 4 else if raw > 4096 then 4096 else raw

theorem clampPaneCols_bounds (raw : Nat) :
    4 ≤ clampPaneCols raw ∧ clampPaneCols raw ≤ 4096 := by
  unfold clampPaneCols
  split
  · omega
  · split <;> omega

/-! ### Core Diff Data Types -/

/-- Line-token file buffer with explicit EOF trailing-newline bit. -/
structure FileBuf where
  lines : List Nat
  eofNewline : Bool
  deriving Repr, DecidableEq

/-- Single atomic edit-script operation. -/
inductive EditOp where
  | keep (tok : Nat)
  | del (tok : Nat)
  | ins (tok : Nat)
  deriving Repr, DecidableEq

/-- Complete edit script carrying explicit EOF newline transition. -/
structure EditScript where
  ops : List EditOp
  oldEofNewline : Bool
  newEofNewline : Bool
  deriving Repr, DecidableEq

/-! ### Edit-Script Application, Inversion & Counting -/

/-- Apply operations to a prefix of `xs`, returning `(emitted, remainingOld)`. -/
def applyOpsStep : List EditOp → List Nat → Option (List Nat × List Nat)
  | [], xs => some ([], xs)
  | .keep t :: rest, x :: xs =>
    if t == x then
      match applyOpsStep rest xs with
      | some (ys, rem) => some (t :: ys, rem)
      | none => none
    else
      none
  | .del t :: rest, x :: xs =>
    if t == x then
      applyOpsStep rest xs
    else
      none
  | .ins t :: rest, xs =>
    match applyOpsStep rest xs with
    | some (ys, rem) => some (t :: ys, rem)
    | none => none
  | .keep _ :: _, [] => none
  | .del _ :: _, [] => none

/-- Apply an edit operation list to a complete old line list. -/
def applyOps (ops : List EditOp) (old : List Nat) : Option (List Nat) :=
  match applyOpsStep ops old with
  | some (ys, []) => some ys
  | _ => none

/-- Apply an edit script to a complete `FileBuf`, validating `eofNewline`. -/
def applyScript (es : EditScript) (old : FileBuf) : Option FileBuf :=
  if old.eofNewline == es.oldEofNewline then
    match applyOps es.ops old.lines with
    | some ys => some { lines := ys, eofNewline := es.newEofNewline }
    | none => none
  else
    none

/-- Invert a single edit operation (`del ↔ ins`, `keep` invariant). -/
def invertOp : EditOp → EditOp
  | .keep t => .keep t
  | .del t => .ins t
  | .ins t => .del t

/-- Invert an edit operation sequence. -/
def invertOps : List EditOp → List EditOp
  | [] => []
  | op :: rest => invertOp op :: invertOps rest

/-- Invert an edit script (swapping `oldEofNewline` and `newEofNewline`). -/
def invertScript (es : EditScript) : EditScript :=
  { ops := invertOps es.ops,
    oldEofNewline := es.newEofNewline,
    newEofNewline := es.oldEofNewline }

def countKeeps : List EditOp → Nat
  | [] => 0
  | .keep _ :: rest => 1 + countKeeps rest
  | _ :: rest => countKeeps rest

def countDels : List EditOp → Nat
  | [] => 0
  | .del _ :: rest => 1 + countDels rest
  | _ :: rest => countDels rest

def countAdds : List EditOp → Nat
  | [] => 0
  | .ins _ :: rest => 1 + countAdds rest
  | _ :: rest => countAdds rest

/-! ### Common Prefix / Suffix & Histogram Anchor Solver -/

/-- Split the longest common prefix `(pre, oldRem, newRem)`. -/
def splitCommonPrefix : List Nat → List Nat → List Nat × List Nat × List Nat
  | x :: xs, y :: ys =>
    if x == y then
      let (pre, ox, ny) := splitCommonPrefix xs ys
      (x :: pre, ox, ny)
    else
      ([], x :: xs, y :: ys)
  | xs, ys => ([], xs, ys)

/-- Split the longest common suffix `(oldMid, newMid, suf)`. -/
def splitCommonSuffix (old new : List Nat) : List Nat × List Nat × List Nat :=
  let (revSuf, revOldMid, revNewMid) := splitCommonPrefix old.reverse new.reverse
  (revOldMid.reverse, revNewMid.reverse, revSuf.reverse)

/-- Count occurrences of `tok` in `xs`. -/
def countOcc (tok : Nat) : List Nat → Nat
  | [] => 0
  | x :: xs => (if x == tok then 1 else 0) + countOcc tok xs

/-- Candidate Histogram anchor `(oldStart, newStart, runLen, peakFreq)`. -/
structure Anchor where
  oStart : Nat
  nStart : Nat
  len : Nat
  peakFreq : Nat
  deriving Repr, DecidableEq

/-- Compute maximal contiguous matching length and peak frequency starting at `(oi, ni)`. -/
def measureRunAux : Nat → List Nat → List Nat → List Nat → Nat → Nat → Nat × Nat
  | 0, _, _, _, accLen, accPeak => (accLen, accPeak)
  | fuel + 1, fullOld, o :: os, n :: ns, accLen, accPeak =>
    if o == n then
      let f := countOcc o fullOld
      let peak := if f > accPeak then f else accPeak
      measureRunAux fuel fullOld os ns (accLen + 1) peak
    else
      (accLen, accPeak)
  | _ + 1, _, _, _, accLen, accPeak => (accLen, accPeak)

def measureRun (fullOld : List Nat) (oi ni : Nat) (oSlice nSlice : List Nat) : Anchor :=
  let (len, peak) := measureRunAux (min oSlice.length nSlice.length) fullOld oSlice nSlice 0 1
  { oStart := oi, nStart := ni, len := len, peakFreq := peak }

def isBetterAnchor (cand : Anchor) (best : Option Anchor) : Bool :=
  if cand.len == 0 then
    false
  else
    match best with
    | none => true
    | some b =>
      cand.peakFreq < b.peakFreq || (cand.peakFreq == b.peakFreq && cand.len > b.len)

/-- Scan all occurrences of `tok` in `old` against `new` starting at `ni`. -/
def scanOldForAnchor (fullOld : List Nat) (ni : Nat) (nSlice : List Nat) :
    Nat → List Nat → Option Anchor → Option Anchor
  | _, [], best => best
  | oi, o :: os, best =>
    let best' :=
      match nSlice with
      | n :: _ =>
        if o == n then
          let cand := measureRun fullOld oi ni (o :: os) nSlice
          if isBetterAnchor cand best then some cand else best
        else
          best
      | [] => best
    scanOldForAnchor fullOld ni nSlice (oi + 1) os best'

/-- Histogram anchor search across `(old, new)` capped at `maxChain = 64`. -/
def findHistogramAnchorAux (fullOld : List Nat) (maxChain : Nat) :
    Nat → List Nat → Option Anchor → Option Anchor
  | _, [], best => best
  | ni, n :: ns, best =>
    let f := countOcc n fullOld
    let best' :=
      if f > 0 && f ≤ maxChain then
        scanOldForAnchor fullOld ni (n :: ns) 0 fullOld best
      else
        best
    findHistogramAnchorAux fullOld maxChain (ni + 1) ns best'

def findHistogramAnchor (old new : List Nat) : Option Anchor :=
  findHistogramAnchorAux old 64 0 new none

/-- Core Histogram + anchor-split diff operation generator (fuel-bounded). -/
def diffOpsFuel : Nat → List Nat → List Nat → List EditOp
  | 0, old, new => old.map EditOp.del ++ new.map EditOp.ins
  | fuel + 1, old, new =>
    let (pre, o1, n1) := splitCommonPrefix old new
    let (oMid, nMid, suf) := splitCommonSuffix o1 n1
    let midOps :=
      if oMid.isEmpty then
        nMid.map EditOp.ins
      else if nMid.isEmpty then
        oMid.map EditOp.del
      else
        match findHistogramAnchor oMid nMid with
        | some a =>
          if a.len > 0
              && a.oStart + a.len ≤ oMid.length
              && a.nStart + a.len ≤ nMid.length
              && (oMid.drop a.oStart).take a.len == (nMid.drop a.nStart).take a.len then
            let oLeft := oMid.take a.oStart
            let nLeft := nMid.take a.nStart
            let anchor := (oMid.drop a.oStart).take a.len
            let oRight := oMid.drop (a.oStart + a.len)
            let nRight := nMid.drop (a.nStart + a.len)
            diffOpsFuel fuel oLeft nLeft
              ++ anchor.map EditOp.keep
              ++ diffOpsFuel fuel oRight nRight
          else
            oMid.map EditOp.del ++ nMid.map EditOp.ins
        | none =>
          oMid.map EditOp.del ++ nMid.map EditOp.ins
    pre.map EditOp.keep ++ midOps ++ suf.map EditOp.keep

/-- Compute a canonical edit script transforming `old` into `new`. -/
def diff (old new : FileBuf) : EditScript :=
  { ops := diffOpsFuel (old.lines.length + new.lines.length + 1) old.lines new.lines,
    oldEofNewline := old.eofNewline,
    newEofNewline := new.eofNewline }

/-! ### Law I & Law II Proofs -/

private theorem applyOpsStep_append (es1 es2 : List EditOp) (xs ys rem1 : List Nat)
    (h1 : applyOpsStep es1 xs = some (ys, rem1)) :
    applyOpsStep (es1 ++ es2) xs =
      match applyOpsStep es2 rem1 with
      | some (zs, rem2) => some (ys ++ zs, rem2)
      | none => none := by
  induction es1 generalizing xs ys rem1 with
  | nil =>
    simp only [applyOpsStep, Option.some.injEq, Prod.mk.injEq] at h1
    rcases h1 with ⟨rfl, rfl⟩
    simp only [List.nil_append]
    cases applyOpsStep es2 xs with
    | none => rfl
    | some p => rfl
  | cons op rest ih =>
    cases op with
    | keep t =>
      cases xs with
      | nil => simp [applyOpsStep] at h1
      | cons x xs' =>
        simp only [applyOpsStep] at h1
        split at h1
        · cases hstep : applyOpsStep rest xs' with
          | none => simp [hstep] at h1
          | some p =>
            rcases p with ⟨ys', rem1'⟩
            simp only [hstep, Option.some.injEq, Prod.mk.injEq] at h1
            rcases h1 with ⟨rfl, rfl⟩
            rename_i hteq
            simp only [List.cons_append, applyOpsStep, hteq, ↓reduceIte]
            rw [ih xs' ys' rem1' hstep]
            cases applyOpsStep es2 rem1' with
            | none => rfl
            | some q => rfl
        · simp at h1
    | del t =>
      cases xs with
      | nil => simp [applyOpsStep] at h1
      | cons x xs' =>
        simp only [applyOpsStep] at h1
        split at h1
        · rename_i hteq
          simp only [List.cons_append, applyOpsStep, hteq, ↓reduceIte]
          exact ih xs' ys rem1 h1
        · simp at h1
    | ins t =>
      simp only [applyOpsStep] at h1
      cases hstep : applyOpsStep rest xs with
      | none => simp [hstep] at h1
      | some p =>
        rcases p with ⟨ys', rem1'⟩
        simp only [hstep, Option.some.injEq, Prod.mk.injEq] at h1
        rcases h1 with ⟨rfl, rfl⟩
        simp only [List.cons_append, applyOpsStep]
        rw [ih xs ys' rem1' hstep]
        cases applyOpsStep es2 rem1' with
        | none => rfl
        | some q => rfl

private theorem applyOpsStep_keep (xs rem : List Nat) :
    applyOpsStep (xs.map EditOp.keep) (xs ++ rem) = some (xs, rem) := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    simp [applyOpsStep, ih]

private theorem applyOpsStep_del (xs rem : List Nat) :
    applyOpsStep (xs.map EditOp.del) (xs ++ rem) = some ([], rem) := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    simp [applyOpsStep, ih]

private theorem applyOpsStep_ins (ys rem : List Nat) :
    applyOpsStep (ys.map EditOp.ins) rem = some (ys, rem) := by
  induction ys with
  | nil => rfl
  | cons y ys ih =>
    simp [applyOpsStep, ih]

private theorem applyOpsStep_mono_suffix (es : List EditOp) (xs ys rem suf : List Nat)
    (h : applyOpsStep es xs = some (ys, rem)) :
    applyOpsStep es (xs ++ suf) = some (ys, rem ++ suf) := by
  induction es generalizing xs ys rem with
  | nil =>
    simp only [applyOpsStep, Option.some.injEq, Prod.mk.injEq] at h
    rcases h with ⟨rfl, rfl⟩
    rfl
  | cons op rest ih =>
    cases op with
    | keep t =>
      cases xs with
      | nil => simp [applyOpsStep] at h
      | cons x xs' =>
        simp only [applyOpsStep] at h
        split at h
        · cases hstep : applyOpsStep rest xs' with
          | none => simp [hstep] at h
          | some p =>
            rcases p with ⟨ys', rem'⟩
            simp only [hstep, Option.some.injEq, Prod.mk.injEq] at h
            rcases h with ⟨rfl, rfl⟩
            rename_i hteq
            simp only [List.cons_append, applyOpsStep, hteq, ↓reduceIte]
            rw [ih xs' ys' rem' hstep]
        · simp at h
    | del t =>
      cases xs with
      | nil => simp [applyOpsStep] at h
      | cons x xs' =>
        simp only [applyOpsStep] at h
        split at h
        · rename_i hteq
          simp only [List.cons_append, applyOpsStep, hteq, ↓reduceIte]
          exact ih xs' ys rem h
        · simp at h
    | ins t =>
      simp only [applyOpsStep] at h
      cases hstep : applyOpsStep rest xs with
      | none => simp [hstep] at h
      | some p =>
        rcases p with ⟨ys', rem'⟩
        simp only [hstep, Option.some.injEq, Prod.mk.injEq] at h
        rcases h with ⟨rfl, rfl⟩
        simp only [applyOpsStep]
        rw [ih xs ys' rem' hstep]

private theorem splitCommonPrefix_eq (old new : List Nat) :
    let (pre, ox, ny) := splitCommonPrefix old new
    old = pre ++ ox ∧ new = pre ++ ny := by
  induction old generalizing new with
  | nil =>
    cases new <;> simp [splitCommonPrefix]
  | cons x xs ih =>
    cases new with
    | nil => simp [splitCommonPrefix]
    | cons y ys =>
      unfold splitCommonPrefix
      by_cases hxy : (x == y) = true
      · have hval : x = y := beq_iff_eq.mp hxy
        subst hval
        simp only [hxy, ↓reduceIte]
        have hrec := ih ys
        cases hsp : splitCommonPrefix xs ys with
        | mk pre rest =>
          rcases rest with ⟨ox, ny⟩
          rw [hsp] at hrec
          simp only [List.cons_append] at hrec ⊢
          exact ⟨congrArg (x :: ·) hrec.1, congrArg (x :: ·) hrec.2⟩
      · simp [hxy]

private theorem splitCommonPrefix_self (xs : List Nat) :
    splitCommonPrefix xs xs = (xs, [], []) := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    simp [splitCommonPrefix, ih]

private theorem splitCommonSuffix_eq (old new : List Nat) :
    let (oMid, nMid, suf) := splitCommonSuffix old new
    old = oMid ++ suf ∧ new = nMid ++ suf := by
  unfold splitCommonSuffix
  have h := splitCommonPrefix_eq old.reverse new.reverse
  cases hsp : splitCommonPrefix old.reverse new.reverse with
  | mk revSuf rest =>
    rcases rest with ⟨revOMid, revNMid⟩
    rw [hsp] at h
    dsimp only at h ⊢
    constructor
    · have hrev := congrArg List.reverse h.1
      simpa [List.reverse_append] using hrev
    · have hrev := congrArg List.reverse h.2
      simpa [List.reverse_append] using hrev

private theorem list_split_three (xs : List Nat) (s l : Nat) :
    xs = xs.take s ++ (xs.drop s).take l ++ xs.drop (s + l) := by
  have h1 : xs = xs.take s ++ xs.drop s := (List.take_append_drop s xs).symm
  have h2 : xs.drop s = (xs.drop s).take l ++ (xs.drop s).drop l :=
    (List.take_append_drop l (xs.drop s)).symm
  have h3 : (xs.drop s).drop l = xs.drop (s + l) := by
    rw [List.drop_drop, Nat.add_comm]
  rw [h3] at h2
  rw [List.append_assoc, ← h2]
  exact h1

private theorem applyOpsStep_diffOpsFuel (fuel : Nat) (old new : List Nat) :
    applyOpsStep (diffOpsFuel fuel old new) old = some (new, []) := by
  induction fuel generalizing old new with
  | zero =>
    unfold diffOpsFuel
    have hdel : applyOpsStep (old.map EditOp.del) (old ++ []) = some ([], []) :=
      applyOpsStep_del old []
    rw [List.append_nil] at hdel
    rw [applyOpsStep_append (old.map EditOp.del) (new.map EditOp.ins) old [] [] hdel]
    rw [applyOpsStep_ins new []]
    rfl
  | succ f ih =>
    unfold diffOpsFuel
    have hpre := splitCommonPrefix_eq old new
    cases hsp : splitCommonPrefix old new with
    | mk pre rest1 =>
      rcases rest1 with ⟨o1, n1⟩
      rw [hsp] at hpre
      dsimp only at hpre ⊢
      have hsuf := splitCommonSuffix_eq o1 n1
      cases hss : splitCommonSuffix o1 n1 with
      | mk oMid rest2 =>
        rcases rest2 with ⟨nMid, suf⟩
        rw [hss] at hsuf
        dsimp only at hsuf ⊢
        have hold : old = pre ++ (oMid ++ suf) := by rw [hpre.1, hsuf.1]
        have hnew : new = pre ++ (nMid ++ suf) := by rw [hpre.2, hsuf.2]
        have hmid :
            applyOpsStep
              (if oMid.isEmpty then nMid.map EditOp.ins
               else if nMid.isEmpty then oMid.map EditOp.del
               else match findHistogramAnchor oMid nMid with
                 | some a =>
                   if a.len > 0
                       && a.oStart + a.len ≤ oMid.length
                       && a.nStart + a.len ≤ nMid.length
                       && (oMid.drop a.oStart).take a.len == (nMid.drop a.nStart).take a.len then
                     diffOpsFuel f (oMid.take a.oStart) (nMid.take a.nStart)
                       ++ ((oMid.drop a.oStart).take a.len).map EditOp.keep
                       ++ diffOpsFuel f (oMid.drop (a.oStart + a.len)) (nMid.drop (a.nStart + a.len))
                   else
                     oMid.map EditOp.del ++ nMid.map EditOp.ins
                 | none => oMid.map EditOp.del ++ nMid.map EditOp.ins)
              oMid = some (nMid, []) := by
          by_cases hoEmpty : oMid.isEmpty = true
          · cases oMid with
            | nil =>
              simp only [List.isEmpty_nil, ↓reduceIte]
              exact applyOpsStep_ins nMid []
            | cons _ _ => simp at hoEmpty
          · simp only [hoEmpty, Bool.false_eq_true, ↓reduceIte]
            by_cases hnEmpty : nMid.isEmpty = true
            · cases nMid with
              | nil =>
                simp only [List.isEmpty_nil, ↓reduceIte]
                have h := applyOpsStep_del oMid []
                rwa [List.append_nil] at h
              | cons _ _ => simp at hnEmpty
            · simp only [hnEmpty, Bool.false_eq_true, ↓reduceIte]
              cases hanc : findHistogramAnchor oMid nMid with
              | none =>
                have hdel : applyOpsStep (oMid.map EditOp.del) (oMid ++ []) = some ([], []) :=
                  applyOpsStep_del oMid []
                rw [List.append_nil] at hdel
                rw [applyOpsStep_append _ _ _ _ _ hdel, applyOpsStep_ins]
                rfl
              | some a =>
                dsimp only
                split
                · rename_i hcond
                  have hancEq : (oMid.drop a.oStart).take a.len = (nMid.drop a.nStart).take a.len := by
                    simp only [Bool.and_eq_true, beq_iff_eq] at hcond
                    exact hcond.2
                  have hoSplit := list_split_three oMid a.oStart a.len
                  have hnSplit := list_split_three nMid a.nStart a.len
                  let oL := oMid.take a.oStart
                  let anc := (oMid.drop a.oStart).take a.len
                  let oR := oMid.drop (a.oStart + a.len)
                  let nL := nMid.take a.nStart
                  let nR := nMid.drop (a.nStart + a.len)
                  have hL := applyOpsStep_mono_suffix (diffOpsFuel f oL nL) oL nL [] (anc ++ oR) (ih oL nL)
                  simp only [List.nil_append] at hL
                  have hK := applyOpsStep_keep anc oR
                  have hR := ih oR nR
                  have hLK := applyOpsStep_append (diffOpsFuel f oL nL) (anc.map EditOp.keep) (oL ++ (anc ++ oR)) nL (anc ++ oR) hL
                  rw [hK] at hLK
                  have hAll := applyOpsStep_append (diffOpsFuel f oL nL ++ anc.map EditOp.keep)
                    (diffOpsFuel f oR nR) (oL ++ (anc ++ oR)) (nL ++ anc) oR hLK
                  rw [hR] at hAll
                  rw [List.append_assoc] at hoSplit
                  rw [← hoSplit] at hAll
                  rw [hAll]
                  congr 1
                  rw [hnSplit, ← hancEq]
                · have hdel : applyOpsStep (oMid.map EditOp.del) (oMid ++ []) = some ([], []) :=
                    applyOpsStep_del oMid []
                  rw [List.append_nil] at hdel
                  rw [applyOpsStep_append _ _ _ _ _ hdel, applyOpsStep_ins]
                  rfl
        have h1 := applyOpsStep_keep pre (oMid ++ suf)
        have h2 := applyOpsStep_mono_suffix _ oMid nMid [] suf hmid
        simp only [List.nil_append] at h2
        have h3 := applyOpsStep_keep suf []
        rw [List.append_nil] at h3
        rw [hold]
        rw [List.append_assoc]
        rw [applyOpsStep_append (pre.map EditOp.keep) _ (pre ++ (oMid ++ suf)) pre (oMid ++ suf) h1]
        rw [applyOpsStep_append _ (suf.map EditOp.keep) (oMid ++ suf) nMid suf h2]
        rw [h3]
        rw [hnew]

/-- Law I (Patch Round-Trip Soundness): applying `diff old new` to `old` always
reconstructs `new` byte-for-byte including `eofNewline`. -/
theorem apply_diff_sound (old new : FileBuf) :
    applyScript (diff old new) old = some new := by
  unfold applyScript diff applyOps
  simp only [beq_self_eq_true, ↓reduceIte]
  rw [applyOpsStep_diffOpsFuel]

private theorem applyOpsStep_invert (ops : List EditOp) (xs ys rem : List Nat)
    (h : applyOpsStep ops xs = some (ys, rem)) :
    applyOpsStep (invertOps ops) ys = some (xs.take (xs.length - rem.length), []) ∧
    xs = xs.take (xs.length - rem.length) ++ rem := by
  induction ops generalizing xs ys rem with
  | nil =>
    simp only [applyOpsStep, Option.some.injEq, Prod.mk.injEq] at h
    rcases h with ⟨rfl, rfl⟩
    simp [invertOps, applyOpsStep]
  | cons op rest ih =>
    cases op with
    | keep t =>
      cases xs with
      | nil => simp [applyOpsStep] at h
      | cons x xs' =>
        simp only [applyOpsStep] at h
        split at h
        · rename_i hteq
          have hval : t = x := beq_iff_eq.mp hteq
          subst hval
          cases hstep : applyOpsStep rest xs' with
          | none => simp [hstep] at h
          | some p =>
            rcases p with ⟨ys', rem'⟩
            simp only [hstep, Option.some.injEq, Prod.mk.injEq] at h
            rcases h with ⟨rfl, rfl⟩
            have ⟨hinv, hsplit⟩ := ih xs' ys' rem' hstep
            have hle : rem'.length ≤ xs'.length := by
              have hlen := congrArg List.length hsplit
              simp only [List.length_append] at hlen
              omega
            have hsub : (t :: xs').length - rem'.length = (xs'.length - rem'.length) + 1 := by
              simp only [List.length_cons]
              omega
            constructor
            · simp only [invertOps, invertOp, applyOpsStep, beq_self_eq_true, ↓reduceIte]
              rw [hinv, hsub]
              rfl
            · rw [hsub]
              simp only [List.take_succ_cons, List.cons_append]
              exact congrArg (t :: ·) hsplit
        · simp at h
    | del t =>
      cases xs with
      | nil => simp [applyOpsStep] at h
      | cons x xs' =>
        simp only [applyOpsStep] at h
        split at h
        · rename_i hteq
          have hval : t = x := beq_iff_eq.mp hteq
          subst hval
          have ⟨hinv, hsplit⟩ := ih xs' ys rem h
          have hle : rem.length ≤ xs'.length := by
            have hlen := congrArg List.length hsplit
            simp only [List.length_append] at hlen
            omega
          have hsub : (t :: xs').length - rem.length = (xs'.length - rem.length) + 1 := by
            simp only [List.length_cons]
            omega
          constructor
          · simp only [invertOps, invertOp, applyOpsStep]
            rw [hinv, hsub]
            rfl
          · rw [hsub]
            simp only [List.take_succ_cons, List.cons_append]
            exact congrArg (t :: ·) hsplit
        · simp at h
    | ins t =>
      simp only [applyOpsStep] at h
      cases hstep : applyOpsStep rest xs with
      | none => simp [hstep] at h
      | some p =>
        rcases p with ⟨ys', rem'⟩
        simp only [hstep, Option.some.injEq, Prod.mk.injEq] at h
        rcases h with ⟨rfl, rfl⟩
        have ⟨hinv, hsplit⟩ := ih xs ys' rem' hstep
        constructor
        · simp only [invertOps, invertOp, applyOpsStep, beq_self_eq_true, ↓reduceIte]
          exact hinv
        · exact hsplit

/-- Law I (Inverse Patch Soundness): applying `invertScript (diff old new)` to `new`
always reconstructs `old` byte-for-byte including `eofNewline`. -/
theorem apply_invert_diff_sound (old new : FileBuf) :
    applyScript (invertScript (diff old new)) new = some old := by
  unfold applyScript invertScript diff applyOps
  simp only [beq_self_eq_true, ↓reduceIte]
  have hfwd := applyOpsStep_diffOpsFuel (old.lines.length + new.lines.length + 1) old.lines new.lines
  have ⟨hinv, _⟩ := applyOpsStep_invert _ old.lines new.lines [] hfwd
  simp only [List.length_nil, Nat.sub_zero, List.take_length] at hinv
  rw [hinv]

private theorem countAdds_keep (xs : List Nat) :
    countAdds (xs.map EditOp.keep) = 0 := by
  induction xs with
  | nil => rfl
  | cons _ xs ih => simp [countAdds, ih]

private theorem countDels_keep (xs : List Nat) :
    countDels (xs.map EditOp.keep) = 0 := by
  induction xs with
  | nil => rfl
  | cons _ xs ih => simp [countDels, ih]

/-- Law II (Identity): diffing identical buffers emits zero additions and zero deletions. -/
theorem diff_self_no_changes (buf : FileBuf) :
    countAdds (diff buf buf).ops = 0 ∧ countDels (diff buf buf).ops = 0 := by
  unfold diff diffOpsFuel
  rw [splitCommonPrefix_self buf.lines]
  simp only [splitCommonSuffix, List.reverse_nil, splitCommonPrefix_self, List.isEmpty_nil,
    ↓reduceIte, List.map_nil, List.append_nil]
  exact ⟨countAdds_keep buf.lines, countDels_keep buf.lines⟩

private theorem applyOpsStep_length_conservation (ops : List EditOp) (xs ys rem : List Nat)
    (h : applyOpsStep ops xs = some (ys, rem)) :
    countKeeps ops + countDels ops + rem.length = xs.length ∧
    countKeeps ops + countAdds ops = ys.length := by
  induction ops generalizing xs ys rem with
  | nil =>
    simp only [applyOpsStep, Option.some.injEq, Prod.mk.injEq] at h
    rcases h with ⟨rfl, rfl⟩
    simp [countKeeps, countDels, countAdds]
  | cons op rest ih =>
    cases op with
    | keep t =>
      cases xs with
      | nil => simp [applyOpsStep] at h
      | cons x xs' =>
        simp only [applyOpsStep] at h
        split at h
        · cases hstep : applyOpsStep rest xs' with
          | none => simp [hstep] at h
          | some p =>
            rcases p with ⟨ys', rem'⟩
            simp only [hstep, Option.some.injEq, Prod.mk.injEq] at h
            rcases h with ⟨rfl, rfl⟩
            have hrec := ih xs' ys' rem' hstep
            simp only [countKeeps, countDels, countAdds, List.length_cons] at hrec ⊢
            omega
        · simp at h
    | del t =>
      cases xs with
      | nil => simp [applyOpsStep] at h
      | cons x xs' =>
        simp only [applyOpsStep] at h
        split at h
        · have hrec := ih xs' ys rem h
          simp only [countKeeps, countDels, countAdds, List.length_cons] at hrec ⊢
          omega
        · simp at h
    | ins t =>
      simp only [applyOpsStep] at h
      cases hstep : applyOpsStep rest xs with
      | none => simp [hstep] at h
      | some p =>
        rcases p with ⟨ys', rem'⟩
        simp only [hstep, Option.some.injEq, Prod.mk.injEq] at h
        rcases h with ⟨rfl, rfl⟩
        have hrec := ih xs ys' rem' hstep
        simp only [countKeeps, countDels, countAdds, List.length_cons] at hrec ⊢
        omega

/-- Law II (Line-Count Conservation): every sound edit script strictly conserves
both `old` and `new` line counts. -/
theorem script_length_conservation (es : EditScript) (old new : FileBuf)
    (h : applyScript es old = some new) :
    countKeeps es.ops + countDels es.ops = old.lines.length ∧
    countKeeps es.ops + countAdds es.ops = new.lines.length := by
  unfold applyScript applyOps at h
  split at h
  · cases hstep : applyOpsStep es.ops old.lines with
    | none => simp [hstep] at h
    | some p =>
      rcases p with ⟨ys, rem⟩
      cases rem with
      | nil =>
        simp only [hstep, Option.some.injEq] at h
        have hcons := applyOpsStep_length_conservation es.ops old.lines ys [] hstep
        simp only [List.length_nil, Nat.add_zero] at hcons
        have hlines : new.lines = ys := by rw [← h]
        rw [hlines]
        exact hcons
      | cons _ _ => simp [hstep] at h
  · simp at h

/-! ### Hunk Coalescing & Coherence (Law II) -/

/-- 0-based half-open hunk interval plus change counts. -/
structure HunkSpan where
  oldLo : Nat
  oldHi : Nat
  newLo : Nat
  newHi : Nat
  adds : Nat
  dels : Nat
  deriving Repr, DecidableEq

/-- Git's 1-based hunk start coordinate (`0` when `count == 0` at start, else `lo + 1`). -/
def gitHunkStart (lo count : Nat) : Nat :=
  if count == 0 then lo else lo + 1

/-- Raw maximal contiguous change run extracted from `List EditOp`. -/
structure ChangeRun where
  oldLo : Nat
  oldHi : Nat
  newLo : Nat
  newHi : Nat
  adds : Nat
  dels : Nat
  deriving Repr, DecidableEq

/-- Extract raw maximal non-keep change runs from an edit-op list. -/
def extractChangeRunsAux :
    List EditOp → Nat → Nat → Option ChangeRun → List ChangeRun
  | [], _, _, none => []
  | [], _, _, some c => [c]
  | .keep _ :: rest, oi, ni, none =>
    extractChangeRunsAux rest (oi + 1) (ni + 1) none
  | .keep _ :: rest, oi, ni, some c =>
    c :: extractChangeRunsAux rest (oi + 1) (ni + 1) none
  | .del _ :: rest, oi, ni, none =>
    let c : ChangeRun :=
      { oldLo := oi, oldHi := oi + 1, newLo := ni, newHi := ni, adds := 0, dels := 1 }
    extractChangeRunsAux rest (oi + 1) ni (some c)
  | .del _ :: rest, oi, ni, some c =>
    let c' := { c with oldHi := oi + 1, dels := c.dels + 1 }
    extractChangeRunsAux rest (oi + 1) ni (some c')
  | .ins _ :: rest, oi, ni, none =>
    let c : ChangeRun :=
      { oldLo := oi, oldHi := oi, newLo := ni, newHi := ni + 1, adds := 1, dels := 0 }
    extractChangeRunsAux rest oi (ni + 1) (some c)
  | .ins _ :: rest, oi, ni, some c =>
    let c' := { c with newHi := ni + 1, adds := c.adds + 1 }
    extractChangeRunsAux rest oi (ni + 1) (some c')

def extractChangeRuns (ops : List EditOp) : List ChangeRun :=
  extractChangeRunsAux ops 0 0 none

/-- Merge adjacent change runs separated by `≤ 2 * ctx` unchanged lines. -/
def mergeRuns (ctx : Nat) (rs : List ChangeRun) : List ChangeRun :=
  match rs with
  | [] => []
  | [c] => [c]
  | c1 :: c2 :: rest =>
    if c2.oldLo - c1.oldHi ≤ 2 * ctx || c2.newLo - c1.newHi ≤ 2 * ctx then
      let merged : ChangeRun := {
        oldLo := c1.oldLo,
        oldHi := c2.oldHi,
        newLo := c1.newLo,
        newHi := c2.newHi,
        adds := c1.adds + c2.adds,
        dels := c1.dels + c2.dels,
      }
      mergeRuns ctx (merged :: rest)
    else
      c1 :: mergeRuns ctx (c2 :: rest)
termination_by rs.length

def expandRun (ctx oldLen newLen : Nat) (c : ChangeRun) : HunkSpan :=
  { oldLo := c.oldLo - ctx,
    oldHi := min (c.oldHi + ctx) oldLen,
    newLo := c.newLo - ctx,
    newHi := min (c.newHi + ctx) newLen,
    adds := c.adds,
    dels := c.dels }

/-- Coalesce an edit operation list into non-overlapping hunks with `ctx` context lines. -/
def coalesceHunks (ctx : Nat) (ops : List EditOp) : List HunkSpan :=
  let oldLen := countKeeps ops + countDels ops
  let newLen := countKeeps ops + countAdds ops
  (mergeRuns ctx (extractChangeRuns ops)).map (expandRun ctx oldLen newLen)

/-- Pairwise coherence check: every hunk has changes, valid intervals, and consecutive
hunks are strictly separated on both old and new coordinates (at least 1 elided line). -/
def hunksCoherent : List HunkSpan → Bool
  | [] => true
  | [h] =>
    h.oldLo ≤ h.oldHi && h.newLo ≤ h.newHi && (h.adds + h.dels > 0)
  | h1 :: h2 :: rest =>
    h1.oldLo ≤ h1.oldHi && h1.newLo ≤ h1.newHi && (h1.adds + h1.dels > 0)
      && h1.oldHi < h2.oldLo && h1.newHi < h2.newLo
      && hunksCoherent (h2 :: rest)

/-- Well-formedness invariant on extracted change runs within `[minO..maxO] x [minN..maxN]`. -/
private def RunsBounded (minO maxO minN maxN : Nat) : List ChangeRun → Prop
  | [] => True
  | c :: rest =>
    minO ≤ c.oldLo ∧ c.oldLo ≤ c.oldHi ∧ c.oldHi ≤ maxO ∧
    minN ≤ c.newLo ∧ c.newLo ≤ c.newHi ∧ c.newHi ≤ maxN ∧
    c.adds + c.dels > 0 ∧
    RunsBounded (c.oldHi + 1) maxO (c.newHi + 1) maxN rest

private theorem runsBounded_weaken_min {minO minO' maxO minN minN' maxN : Nat}
    {rs : List ChangeRun} (ho : minO' ≤ minO) (hn : minN' ≤ minN)
    (h : RunsBounded minO maxO minN maxN rs) :
    RunsBounded minO' maxO minN' maxN rs := by
  cases rs with
  | nil => trivial
  | cons c rest =>
    rcases h with ⟨h1, h2, h3, h4, h5, h6, h7, h8⟩
    exact ⟨Nat.le_trans ho h1, h2, h3, Nat.le_trans hn h4, h5, h6, h7, h8⟩

private theorem extractChangeRunsAux_bounded (ops : List EditOp) (oi ni : Nat)
    (cur : Option ChangeRun)
    (hcur : match cur with
      | none => True
      | some c => c.oldLo ≤ c.oldHi ∧ c.oldHi = oi ∧ c.newLo ≤ c.newHi ∧ c.newHi = ni ∧
                  c.adds + c.dels > 0) :
    let maxO := oi + countKeeps ops + countDels ops
    let maxN := ni + countKeeps ops + countAdds ops
    match cur with
    | none => RunsBounded oi maxO ni maxN (extractChangeRunsAux ops oi ni none)
    | some c => RunsBounded c.oldLo maxO c.newLo maxN (extractChangeRunsAux ops oi ni (some c)) := by
  induction ops generalizing oi ni cur with
  | nil =>
    cases cur with
    | none => simp [extractChangeRunsAux, RunsBounded]
    | some c =>
      rcases hcur with ⟨ho, hoEq, hn, hnEq, hpos⟩
      simp only [extractChangeRunsAux, countKeeps, countDels, countAdds, RunsBounded]
      refine ⟨Nat.le_refl _, ho, by omega, Nat.le_refl _, hn, by omega, hpos, trivial⟩
  | cons op rest ih =>
    cases op with
    | keep _ =>
      cases cur with
      | none =>
        have h := ih (oi + 1) (ni + 1) none trivial
        simp only [countKeeps, countDels, countAdds] at h ⊢
        have heqO : oi + 1 + countKeeps rest + countDels rest =
            oi + (1 + countKeeps rest) + countDels rest := by omega
        have heqN : ni + 1 + countKeeps rest + countAdds rest =
            ni + (1 + countKeeps rest) + countAdds rest := by omega
        rw [heqO, heqN] at h
        exact runsBounded_weaken_min (by omega) (by omega) h
      | some c =>
        rcases hcur with ⟨ho, hoEq, hn, hnEq, hpos⟩
        have h := ih (oi + 1) (ni + 1) none trivial
        simp only [extractChangeRunsAux, countKeeps, countDels, countAdds, RunsBounded] at h ⊢
        have heqO : oi + 1 + countKeeps rest + countDels rest =
            oi + (1 + countKeeps rest) + countDels rest := by omega
        have heqN : ni + 1 + countKeeps rest + countAdds rest =
            ni + (1 + countKeeps rest) + countAdds rest := by omega
        rw [heqO, heqN] at h
        rw [hoEq, hnEq]
        refine ⟨Nat.le_refl _, by omega, by omega, Nat.le_refl _, by omega, by omega, hpos, h⟩
    | del _ =>
      cases cur with
      | none =>
        have h := ih (oi + 1) ni
          (some { oldLo := oi, oldHi := oi + 1, newLo := ni, newHi := ni, adds := 0, dels := 1 })
          ⟨by dsimp; omega, rfl, Nat.le_refl _, rfl, by dsimp; omega⟩
        simp only [extractChangeRunsAux, countKeeps, countDels, countAdds] at h ⊢
        have heqO : oi + 1 + countKeeps rest + countDels rest =
            oi + countKeeps rest + (1 + countDels rest) := by omega
        rw [heqO] at h
        exact h
      | some c =>
        rcases hcur with ⟨ho, hoEq, hn, hnEq, hpos⟩
        have h := ih (oi + 1) ni
          (some { c with oldHi := oi + 1, dels := c.dels + 1 })
          ⟨by dsimp; omega, rfl, hn, hnEq, by dsimp; omega⟩
        simp only [extractChangeRunsAux, countKeeps, countDels, countAdds] at h ⊢
        have heqO : oi + 1 + countKeeps rest + countDels rest =
            oi + countKeeps rest + (1 + countDels rest) := by omega
        rw [heqO] at h
        exact h
    | ins _ =>
      cases cur with
      | none =>
        have h := ih oi (ni + 1)
          (some { oldLo := oi, oldHi := oi, newLo := ni, newHi := ni + 1, adds := 1, dels := 0 })
          ⟨Nat.le_refl _, rfl, by dsimp; omega, rfl, by dsimp; omega⟩
        simp only [extractChangeRunsAux, countKeeps, countDels, countAdds] at h ⊢
        have heqN : ni + 1 + countKeeps rest + countAdds rest =
            ni + countKeeps rest + (1 + countAdds rest) := by omega
        rw [heqN] at h
        exact h
      | some c =>
        rcases hcur with ⟨ho, hoEq, hn, hnEq, hpos⟩
        have h := ih oi (ni + 1)
          (some { c with newHi := ni + 1, adds := c.adds + 1 })
          ⟨ho, hoEq, by dsimp; omega, rfl, by dsimp; omega⟩
        simp only [extractChangeRunsAux, countKeeps, countDels, countAdds] at h ⊢
        have heqN : ni + 1 + countKeeps rest + countAdds rest =
            ni + countKeeps rest + (1 + countAdds rest) := by omega
        rw [heqN] at h
        exact h

/-- Merged runs are bounded AND consecutive runs are separated by `> 2 * ctx`. -/
private def RunsSeparated (ctx minO maxO minN maxN : Nat) : List ChangeRun → Prop
  | [] => True
  | c :: rest =>
    minO ≤ c.oldLo ∧ c.oldLo ≤ c.oldHi ∧ c.oldHi ≤ maxO ∧
    minN ≤ c.newLo ∧ c.newLo ≤ c.newHi ∧ c.newHi ≤ maxN ∧
    c.adds + c.dels > 0 ∧
    RunsSeparated ctx (c.oldHi + 2 * ctx + 1) maxO (c.newHi + 2 * ctx + 1) maxN rest

private theorem mergeRuns_separated (ctx minO maxO minN maxN : Nat) :
    (rs : List ChangeRun) →
    RunsBounded minO maxO minN maxN rs →
    RunsSeparated ctx minO maxO minN maxN (mergeRuns ctx rs)
  | [], _ => by simp [mergeRuns, RunsSeparated]
  | [c], h => by
    rcases h with ⟨h1, h2, h3, h4, h5, h6, h7, _⟩
    simp only [mergeRuns, RunsSeparated]
    exact ⟨h1, h2, h3, h4, h5, h6, h7, trivial⟩
  | c1 :: c2 :: rest, h => by
    rcases h with ⟨o1, o2, o3, n1, n2, n3, p1, hrest⟩
    rcases hrest with ⟨o21, o22, o23, n21, n22, n23, p2, htail⟩
    rw [mergeRuns]
    split
    · let merged : ChangeRun := {
        oldLo := c1.oldLo, oldHi := c2.oldHi,
        newLo := c1.newLo, newHi := c2.newHi,
        adds := c1.adds + c2.adds, dels := c1.dels + c2.dels
      }
      have hmerged : RunsBounded minO maxO minN maxN (merged :: rest) :=
        ⟨o1, by dsimp [merged]; omega, o23, n1, by dsimp [merged]; omega, n23,
         by dsimp [merged]; omega, htail⟩
      exact mergeRuns_separated ctx minO maxO minN maxN (merged :: rest) hmerged
    · rename_i hnot
      have hgapO : c1.oldHi + 2 * ctx + 1 ≤ c2.oldLo := by
        simp only [Bool.or_eq_true, decide_eq_true_eq, not_or] at hnot
        omega
      have hgapN : c1.newHi + 2 * ctx + 1 ≤ c2.newLo := by
        simp only [Bool.or_eq_true, decide_eq_true_eq, not_or] at hnot
        omega
      have hsub : RunsBounded (c1.oldHi + 2 * ctx + 1) maxO (c1.newHi + 2 * ctx + 1) maxN (c2 :: rest) :=
        ⟨hgapO, o22, o23, hgapN, n22, n23, p2, htail⟩
      exact ⟨o1, o2, o3, n1, n2, n3, p1,
        mergeRuns_separated ctx (c1.oldHi + 2 * ctx + 1) maxO (c1.newHi + 2 * ctx + 1) maxN (c2 :: rest) hsub⟩
termination_by rs => rs.length

private theorem expandRun_coherent (ctx minO oldLen minN newLen : Nat) (rs : List ChangeRun)
    (h : RunsSeparated ctx minO oldLen minN newLen rs) :
    hunksCoherent (rs.map (expandRun ctx oldLen newLen)) = true := by
  induction rs generalizing minO minN with
  | nil => rfl
  | cons c rest ih =>
    rcases h with ⟨o1, o2, o3, n1, n2, n3, p1, htail⟩
    cases rest with
    | nil =>
      simp only [List.map_cons, List.map_nil, hunksCoherent, expandRun,
        Bool.and_eq_true, decide_eq_true_eq]
      omega
    | cons c2 rs' =>
      have ih_rec := ih (c.oldHi + 2 * ctx + 1) (c.newHi + 2 * ctx + 1) htail
      rcases htail with ⟨o21, o22, o23, n21, n22, n23, p2, _⟩
      simp only [List.map_cons, hunksCoherent, expandRun,
        Bool.and_eq_true, decide_eq_true_eq] at ih_rec ⊢
      refine ⟨⟨⟨⟨⟨by omega, by omega⟩, by omega⟩, by omega⟩, by omega⟩, ih_rec⟩

/-- Law II (Hunk Coherence): `coalesceHunks ctx ops` always emits valid, non-empty,
strictly separated non-overlapping hunks with `> 2 * ctx` gap before context expansion. -/
theorem coalesceHunks_coherent (ctx : Nat) (ops : List EditOp) :
    hunksCoherent (coalesceHunks ctx ops) = true := by
  unfold coalesceHunks extractChangeRuns
  have hb := extractChangeRunsAux_bounded ops 0 0 none trivial
  simp only [Nat.zero_add] at hb
  have hsep := mergeRuns_separated ctx 0 (countKeeps ops + countDels ops)
    0 (countKeeps ops + countAdds ops) (extractChangeRunsAux ops 0 0 none) hb
  exact expandRun_coherent ctx 0 (countKeeps ops + countDels ops)
    0 (countKeeps ops + countAdds ops) _ hsep

/-! ### Law IV: Minified Prefix/Suffix Fallback Non-Overlap & Reconstruction -/

/-- Half-open index span `[lo, hi)`. -/
structure Span where
  lo : Nat
  hi : Nat
  deriving Repr, DecidableEq

/-- Length of the longest common prefix of two token sequences. -/
def commonPrefixLen : List Nat → List Nat → Nat
  | x :: xs, y :: ys => if x == y then 1 + commonPrefixLen xs ys else 0
  | _, _ => 0

/-- O(min(|a|, |b|)) non-overlapping prefix/suffix trimming fallback (Law IV).
Suffix length is strictly computed over `a.drop p` and `b.drop p` so repeated tokens
(such as `"aa"` vs `"aaa"`) can never overlap or double-count. -/
def trimPrefixSuffix (a b : List Nat) : Span × Span :=
  if a == b then
    ({ lo := a.length, hi := a.length }, { lo := b.length, hi := b.length })
  else
    let p := commonPrefixLen a b
    let aRem := a.drop p
    let bRem := b.drop p
    let s := commonPrefixLen aRem.reverse bRem.reverse
    ({ lo := p, hi := a.length - s }, { lo := p, hi := b.length - s })

private theorem commonPrefixLen_le (a b : List Nat) :
    commonPrefixLen a b ≤ a.length ∧ commonPrefixLen a b ≤ b.length := by
  induction a generalizing b with
  | nil => simp [commonPrefixLen]
  | cons x xs ih =>
    cases b with
    | nil => simp [commonPrefixLen]
    | cons y ys =>
      unfold commonPrefixLen
      split
      · have h := ih ys
        simp only [List.length_cons]
        omega
      · simp

private theorem commonPrefixLen_self (a : List Nat) :
    commonPrefixLen a a = a.length := by
  induction a with
  | nil => rfl
  | cons x xs ih =>
    simp [commonPrefixLen, ih, Nat.add_comm]

private theorem commonPrefixLen_take_eq (a b : List Nat) :
    a.take (commonPrefixLen a b) = b.take (commonPrefixLen a b) := by
  induction a generalizing b with
  | nil => simp [commonPrefixLen]
  | cons x xs ih =>
    cases b with
    | nil => simp [commonPrefixLen]
    | cons y ys =>
      unfold commonPrefixLen
      split
      · rename_i heq
        have hxy : x = y := beq_iff_eq.mp heq
        subst hxy
        simp only [Nat.add_comm 1, List.take_succ_cons]
        exact congrArg (x :: ·) (ih ys)
      · rfl

private theorem reverse_take_reverse (xs : List Nat) (s : Nat) :
    (xs.reverse.take s).reverse = xs.drop (xs.length - s) := by
  have h1 : xs.reverse = xs.reverse.take s ++ xs.reverse.drop s :=
    (List.take_append_drop s xs.reverse).symm
  have h2 := congrArg List.reverse h1
  simp only [List.reverse_reverse, List.reverse_append] at h2
  have hlen : (xs.reverse.drop s).reverse.length = xs.length - s := by
    simp
  have h3 := congrArg (List.drop (xs.length - s)) h2
  rw [← hlen, List.drop_left] at h3
  rw [hlen] at h3
  exact h3.symm

/-- Law IV (Bounds & Non-Overlap): `trimPrefixSuffix a b` always produces valid
non-overlapping half-open spans sharing the same common prefix `lo`. -/
theorem trimPrefixSuffix_in_bounds (a b : List Nat) :
    let (delSpan, addSpan) := trimPrefixSuffix a b
    delSpan.lo ≤ delSpan.hi ∧ delSpan.hi ≤ a.length ∧
    addSpan.lo ≤ addSpan.hi ∧ addSpan.hi ≤ b.length ∧
    delSpan.lo = addSpan.lo := by
  unfold trimPrefixSuffix
  by_cases hab : (a == b) = true
  · have hEq : a = b := beq_iff_eq.mp hab
    subst hEq
    simp
  · simp only [hab, Bool.false_eq_true, ↓reduceIte]
    have hp := commonPrefixLen_le a b
    have hs := commonPrefixLen_le (a.drop (commonPrefixLen a b)).reverse
      (b.drop (commonPrefixLen a b)).reverse
    simp only [List.length_reverse, List.length_drop] at hs
    refine ⟨by omega, by omega, by omega, by omega, trivial⟩

/-- Law IV (Identity Minimality): identical lines produce empty intraline diff spans. -/
theorem trimPrefixSuffix_self_empty (a : List Nat) :
    let (delSpan, addSpan) := trimPrefixSuffix a a
    delSpan.lo = delSpan.hi ∧ addSpan.lo = addSpan.hi := by
  unfold trimPrefixSuffix
  simp

/-- Law IV (Exact Reconstruction): splicing `b[addSpan.lo..addSpan.hi]` into `a`
between `a[0..delSpan.lo]` and `a[delSpan.hi..]` always reconstructs `b` identically. -/
theorem trimPrefixSuffix_reconstructs (a b : List Nat) :
    let (delSpan, addSpan) := trimPrefixSuffix a b
    a.take delSpan.lo ++ (b.drop addSpan.lo).take (addSpan.hi - addSpan.lo) ++ a.drop delSpan.hi = b := by
  unfold trimPrefixSuffix
  by_cases hab : (a == b) = true
  · have hEq : a = b := beq_iff_eq.mp hab
    subst hEq
    simp
  · simp only [hab, Bool.false_eq_true, ↓reduceIte]
    have hp := commonPrefixLen_le a b
    have hpre : a.take (commonPrefixLen a b) = b.take (commonPrefixLen a b) :=
      commonPrefixLen_take_eq a b
    have hs := commonPrefixLen_le (a.drop (commonPrefixLen a b)).reverse
      (b.drop (commonPrefixLen a b)).reverse
    simp only [List.length_reverse, List.length_drop] at hs
    have hsufRev : (a.drop (commonPrefixLen a b)).reverse.take
        (commonPrefixLen (a.drop (commonPrefixLen a b)).reverse (b.drop (commonPrefixLen a b)).reverse) =
        (b.drop (commonPrefixLen a b)).reverse.take
        (commonPrefixLen (a.drop (commonPrefixLen a b)).reverse (b.drop (commonPrefixLen a b)).reverse) :=
      commonPrefixLen_take_eq (a.drop (commonPrefixLen a b)).reverse (b.drop (commonPrefixLen a b)).reverse
    have hsuf0 := congrArg List.reverse hsufRev
    rw [reverse_take_reverse, reverse_take_reverse] at hsuf0
    simp only [List.length_drop, List.drop_drop] at hsuf0
    generalize commonPrefixLen a b = p at hp hpre hs hsuf0 ⊢
    generalize commonPrefixLen (a.drop p).reverse (b.drop p).reverse = s at hs hsuf0 ⊢
    have haIdx : p + (a.length - p - s) = a.length - s := by omega
    have hbIdx : p + (b.length - p - s) = b.length - s := by omega
    rw [haIdx, hbIdx] at hsuf0
    rw [hpre, hsuf0]
    have hsplit : b = b.take p ++ (b.drop p).take (b.length - s - p) ++ b.drop (p + (b.length - s - p)) := by
      have h1 : b = b.take p ++ b.drop p := (List.take_append_drop p b).symm
      have h2 : b.drop p = (b.drop p).take (b.length - s - p) ++ (b.drop p).drop (b.length - s - p) :=
        (List.take_append_drop (b.length - s - p) (b.drop p)).symm
      have h3 : (b.drop p).drop (b.length - s - p) = b.drop (p + (b.length - s - p)) := by
        rw [List.drop_drop, Nat.add_comm]
      rw [h3] at h2
      rw [List.append_assoc, ← h2]
      exact h1
    have hsum : p + (b.length - s - p) = b.length - s := by omega
    rw [hsum] at hsplit
    exact hsplit.symm

/-! ### Law III: Split-View Pairing Conservation & Divider Geometry -/

/-- Typed diff line inside a hunk (`context`, `deletion`, or `addition`). -/
inductive RawDiffLine where
  | ctx (tok : Nat)
  | del (tok : Nat)
  | add (tok : Nat)
  deriving Repr, DecidableEq

def RawDiffLine.asOld : RawDiffLine → Option Nat
  | .ctx t => some t
  | .del t => some t
  | .add _ => none

def RawDiffLine.asNew : RawDiffLine → Option Nat
  | .ctx t => some t
  | .del _ => none
  | .add t => some t

/-- One synchronized row in Split projection (`none` renders `EmptyFiller`). -/
structure SplitRow where
  left : Option Nat
  right : Option Nat
  deriving Repr, DecidableEq

/-- Zip a deletion run against an addition run into `max(|ds|, |as|)` split rows. -/
def zipPair : List Nat → List Nat → List SplitRow
  | [], [] => []
  | d :: ds, [] => { left := some d, right := none } :: zipPair ds []
  | [], a :: as => { left := none, right := some a } :: zipPair [] as
  | d :: ds, a :: as => { left := some d, right := some a } :: zipPair ds as

def splitPairAux (dels adds : List Nat) : List RawDiffLine → List SplitRow
  | [] => zipPair dels.reverse adds.reverse
  | .ctx t :: rest =>
    zipPair dels.reverse adds.reverse
      ++ { left := some t, right := some t } :: splitPairAux [] [] rest
  | .del t :: rest => splitPairAux (t :: dels) adds rest
  | .add t :: rest => splitPairAux dels (t :: adds) rest

/-- Pair hunk lines into synchronized Split rows (matching `collet_diff::split_pair_hunk`). -/
def splitPair (hunk : List RawDiffLine) : List SplitRow :=
  splitPairAux [] [] hunk

private theorem zipPair_filterMap_left (ds as : List Nat) :
    (zipPair ds as).filterMap SplitRow.left = ds := by
  induction ds generalizing as with
  | nil =>
    induction as with
    | nil => simp [zipPair]
    | cons a as ih => simp [zipPair, ih]
  | cons d ds ih =>
    cases as with
    | nil => simp [zipPair, ih []]
    | cons a as => simp [zipPair, ih as]

private theorem zipPair_filterMap_right (ds as : List Nat) :
    (zipPair ds as).filterMap SplitRow.right = as := by
  induction ds generalizing as with
  | nil =>
    induction as with
    | nil => simp [zipPair]
    | cons a as ih => simp [zipPair, ih]
  | cons d ds ih =>
    cases as with
    | nil => simp [zipPair, ih []]
    | cons a as => simp [zipPair, ih as]

private theorem filterMap_append (f : α → Option β) (xs ys : List α) :
    (xs ++ ys).filterMap f = xs.filterMap f ++ ys.filterMap f := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    simp only [List.cons_append, List.filterMap_cons]
    cases f x <;> simp [ih]

private theorem splitPairAux_preserves_old (dels adds : List Nat) (hunk : List RawDiffLine) :
    (splitPairAux dels adds hunk).filterMap SplitRow.left =
    dels.reverse ++ hunk.filterMap RawDiffLine.asOld := by
  induction hunk generalizing dels adds with
  | nil =>
    simp [splitPairAux, zipPair_filterMap_left]
  | cons line rest ih =>
    cases line with
    | ctx t =>
      simp only [splitPairAux, filterMap_append, zipPair_filterMap_left,
        List.filterMap_cons, RawDiffLine.asOld]
      rw [ih [] []]
      simp
    | del t =>
      simp only [splitPairAux, List.filterMap_cons, RawDiffLine.asOld]
      rw [ih (t :: dels) adds]
      simp [List.reverse_cons, List.append_assoc]
    | add t =>
      simp only [splitPairAux, List.filterMap_cons, RawDiffLine.asOld]
      exact ih dels (t :: adds)

private theorem splitPairAux_preserves_new (dels adds : List Nat) (hunk : List RawDiffLine) :
    (splitPairAux dels adds hunk).filterMap SplitRow.right =
    adds.reverse ++ hunk.filterMap RawDiffLine.asNew := by
  induction hunk generalizing dels adds with
  | nil =>
    simp [splitPairAux, zipPair_filterMap_right]
  | cons line rest ih =>
    cases line with
    | ctx t =>
      simp only [splitPairAux, filterMap_append, zipPair_filterMap_right,
        List.filterMap_cons, RawDiffLine.asNew]
      rw [ih [] []]
      simp
    | del t =>
      simp only [splitPairAux, List.filterMap_cons, RawDiffLine.asNew]
      exact ih (t :: dels) adds
    | add t =>
      simp only [splitPairAux, List.filterMap_cons, RawDiffLine.asNew]
      rw [ih dels (t :: adds)]
      simp [List.reverse_cons, List.append_assoc]

/-- Law III (Split-View Old Sequence Conservation): `splitPair` preserves the exact
ordered old-side line sequence with zero dropped or duplicated lines. -/
theorem splitPair_preserves_old (hunk : List RawDiffLine) :
    (splitPair hunk).filterMap SplitRow.left = hunk.filterMap RawDiffLine.asOld := by
  unfold splitPair
  simpa using splitPairAux_preserves_old [] [] hunk

/-- Law III (Split-View New Sequence Conservation): `splitPair` preserves the exact
ordered new-side line sequence with zero dropped or duplicated lines. -/
theorem splitPair_preserves_new (hunk : List RawDiffLine) :
    (splitPair hunk).filterMap SplitRow.right = hunk.filterMap RawDiffLine.asNew := by
  unfold splitPair
  simpa using splitPairAux_preserves_new [] [] hunk

/-- Split-pane column allocation matching `collet_diff::SplitGeom`. -/
structure SplitGeom where
  leftGutter : Nat
  leftCode : Nat
  rightGutter : Nat
  rightCode : Nat
  deriving Repr, DecidableEq

def linenoGutterWidth (maxLineno : Nat) : Nat :=
  if maxLineno ≥ 1000000 then 7
  else if maxLineno ≥ 100000 then 6
  else if maxLineno ≥ 10000 then 5
  else 4

/-- Compute Split column budget (returns `none` below `minSplitCols = 80`). -/
def splitGeom (cols maxLineno : Nat) : Option SplitGeom :=
  if cols < 80 then
    none
  else
    let lnW := linenoGutterWidth maxLineno
    let overhead := 2 * lnW + 3
    let rem := cols - overhead
    let leftCode := rem / 2
    let rightCode := rem - leftCode
    some {
      leftGutter := lnW,
      leftCode := leftCode,
      rightGutter := lnW,
      rightCode := rightCode,
    }

/-- Law III (Split Divider Geometry Invariance): for all `cols ≥ 80`, the exact column
sum equals `cols` with both left and right code panes strictly non-empty (`≥ 1`). -/
theorem splitLayout_divider_exact (cols maxLineno : Nat) (hcols : 80 ≤ cols) :
    ∃ g, splitGeom cols maxLineno = some g ∧
      g.leftGutter + 1 + g.leftCode + 1 + g.rightGutter + 1 + g.rightCode = cols ∧
      1 ≤ g.leftCode ∧ 1 ≤ g.rightCode := by
  unfold splitGeom
  have hnotlt : ¬ (cols < 80) := by omega
  simp only [hnotlt, ↓reduceIte]
  have hln : 4 ≤ linenoGutterWidth maxLineno ∧ linenoGutterWidth maxLineno ≤ 7 := by
    unfold linenoGutterWidth
    split
    · omega
    · split
      · omega
      · split <;> omega
  refine ⟨_, rfl, ?_, ?_, ?_⟩ <;> dsimp only <;> omega

/-! ### Law V: Prefix-Sum Virtual Index Bijection & Fold Invariance -/

inductive ViewMode where
  | split
  | unified
  deriving Repr, DecidableEq

/-- Summary record for a virtualized block (diff block or collapsible unchanged gap). -/
structure BlockInfo where
  unifiedRows : Nat
  splitRows : Nat
  gapLines : Nat
  isGap : Bool
  expanded : Bool
  adds : Nat
  dels : Nat
  isHunk : Bool
  deriving Repr, DecidableEq

def blockRows (mode : ViewMode) (b : BlockInfo) : Nat :=
  if b.isGap then
    if b.expanded then max b.gapLines 1 else 1
  else
    match mode with
    | .split => b.splitRows
    | .unified => b.unifiedRows

def prefixRows (mode : ViewMode) : List BlockInfo → Nat
  | [] => 0
  | b :: rest => blockRows mode b + prefixRows mode rest

def totalVirtualRows (mode : ViewMode) (blocks : List BlockInfo) : Nat :=
  prefixRows mode blocks

def lookupVirtualRowAux (mode : ViewMode) (idx : Nat) :
    List BlockInfo → Nat → Option (Nat × Nat)
  | [], _ => none
  | b :: rest, rem =>
    let r := blockRows mode b
    if rem < r then
      some (idx, rem)
    else
      lookupVirtualRowAux mode (idx + 1) rest (rem - r)

/-- Resolve a virtual row coordinate into `(blockIdx, innerRowOffset)`. -/
def lookupVirtualRow (mode : ViewMode) (blocks : List BlockInfo) (vRow : Nat) :
    Option (Nat × Nat) :=
  lookupVirtualRowAux mode 0 blocks vRow

private theorem lookupVirtualRowAux_sound (mode : ViewMode) (base : Nat)
    (blocks : List BlockInfo) (rem : Nat) (h : rem < prefixRows mode blocks) :
    ∃ off inner,
      lookupVirtualRowAux mode base blocks rem = some (base + off, inner) ∧
      off < blocks.length ∧
      (match blocks[off]? with
       | some b => inner < blockRows mode b
       | none => False) ∧
      prefixRows mode (blocks.take off) + inner = rem := by
  induction blocks generalizing base rem with
  | nil =>
    simp [prefixRows] at h
  | cons b rest ih =>
    unfold lookupVirtualRowAux
    simp only [prefixRows] at h
    by_cases hlt : rem < blockRows mode b
    · simp only [hlt, ↓reduceIte]
      refine ⟨0, rem, by simp, by simp, by simpa using hlt, by simp [prefixRows]⟩
    · simp only [hlt, ↓reduceIte]
      have hrem' : rem - blockRows mode b < prefixRows mode rest := by omega
      rcases ih (base + 1) (rem - blockRows mode b) hrem' with ⟨off', inner, hlook, hoff, hinner, hsum⟩
      refine ⟨off' + 1, inner, ?_, by simp only [List.length_cons]; omega, ?_, ?_⟩
      · have hidx : base + (off' + 1) = base + 1 + off' := by omega
        rw [hidx]
        exact hlook
      · simpa using hinner
      · simp only [List.take_succ_cons, prefixRows]
        omega

/-- Law V (Virtual Row Lookup Bijection): every `vRow < totalVirtualRows mode blocks`
resolves to a valid `(idx, inner)` whose exact prefix sum plus `inner` equals `vRow`. -/
theorem lookupVirtualRow_sound (mode : ViewMode) (blocks : List BlockInfo) (vRow : Nat)
    (h : vRow < totalVirtualRows mode blocks) :
    ∃ idx inner,
      lookupVirtualRow mode blocks vRow = some (idx, inner) ∧
      idx < blocks.length ∧
      (match blocks[idx]? with
       | some b => inner < blockRows mode b
       | none => False) ∧
      prefixRows mode (blocks.take idx) + inner = vRow := by
  unfold lookupVirtualRow
  simpa using lookupVirtualRowAux_sound mode 0 blocks vRow h

/-- Toggle the `expanded` bit of block `idx` if it is a `CollapsedGap`. -/
def toggleFold : List BlockInfo → Nat → List BlockInfo
  | [], _ => []
  | b :: rest, 0 =>
    let b' := if b.isGap then { b with expanded := !b.expanded } else b
    b' :: rest
  | b :: rest, k + 1 => b :: toggleFold rest k

/-- Aggregate document `(totalAdds, totalDels, hunkCount)` across blocks. -/
def docTotals : List BlockInfo → Nat × Nat × Nat
  | [] => (0, 0, 0)
  | b :: rest =>
    let (a, d, h) := docTotals rest
    (b.adds + a, b.dels + d, (if b.isHunk then 1 else 0) + h)

/-- Law V (Fold Invariance): expanding or collapsing any `CollapsedGap` leaves document
`+adds`, `−dels`, and hunk count strictly invariant. -/
theorem toggleFold_preserves_totals (blocks : List BlockInfo) (idx : Nat) :
    docTotals (toggleFold blocks idx) = docTotals blocks := by
  induction blocks generalizing idx with
  | nil => rfl
  | cons b rest ih =>
    cases idx with
    | zero =>
      unfold toggleFold docTotals
      cases hgap : b.isGap <;> simp
    | succ k =>
      unfold toggleFold docTotals
      rw [ih k]

/-! ### Law VI: Hunk Cursor Cycle & Viewport Clamping Bounds -/

/-- Cyclic next-hunk cursor step (`none` iff `totalHunks == 0`). -/
def nextHunk (totalHunks pos : Nat) : Option Nat :=
  if totalHunks == 0 then
    none
  else
    some (((pos % totalHunks) + 1) % totalHunks)

/-- Cyclic previous-hunk cursor step (`none` iff `totalHunks == 0`). -/
def prevHunk (totalHunks pos : Nat) : Option Nat :=
  if totalHunks == 0 then
    none
  else
    let norm := pos % totalHunks
    some (if norm == 0 then totalHunks - 1 else norm - 1)

/-- Law VI (Empty Safety): hunk navigation never traps on 0-hunk documents (binary/plain). -/
theorem hunkNav_empty_safe (pos : Nat) :
    nextHunk 0 pos = none ∧ prevHunk 0 pos = none := by
  simp [nextHunk, prevHunk]

/-- Law VI (Cyclic Inverse): `prevHunk` is the exact inverse of `nextHunk` on every valid
hunk index `pos < totalHunks`. -/
theorem nextHunk_prevHunk_inverse (totalHunks pos : Nat) (h : pos < totalHunks) :
    match nextHunk totalHunks pos with
    | some nxt => nxt < totalHunks ∧ prevHunk totalHunks nxt = some pos
    | none => False := by
  have hne : (totalHunks == 0) = false := by
    cases totalHunks with
    | zero => omega
    | succ _ => rfl
  unfold nextHunk prevHunk
  simp only [hne, Bool.false_eq_true, ↓reduceIte]
  have hmod : pos % totalHunks = pos := Nat.mod_eq_of_lt h
  rw [hmod]
  by_cases hlast : pos + 1 = totalHunks
  · have hzero : (pos + 1) % totalHunks = 0 := by rw [hlast, Nat.mod_self]
    rw [hzero]
    have h0mod : 0 % totalHunks = 0 := Nat.zero_mod totalHunks
    rw [h0mod]
    refine ⟨by omega, ?_⟩
    simp only [beq_self_eq_true, ↓reduceIte, Option.some.injEq]
    omega
  · have hlt : pos + 1 < totalHunks := by omega
    have hmod1 : (pos + 1) % totalHunks = pos + 1 := Nat.mod_eq_of_lt hlt
    rw [hmod1, hmod1]
    have hne0 : ((pos + 1) == 0) = false := by simp
    refine ⟨hlt, ?_⟩
    simp only [hne0, Bool.false_eq_true, ↓reduceIte, Option.some.injEq]
    omega

/-- Clamp viewport scroll offset keeping `focus` visible inside `[scroll', scroll' + height)`. -/
def clampScroll (total height focus scroll : Nat) : Nat :=
  if total == 0 || height == 0 then
    0
  else
    let maxScroll := total - height
    let s0 := min scroll maxScroll
    let f := min focus (total - 1)
    let s1 :=
      if f < s0 then f
      else if f ≥ s0 + height then f + 1 - height
      else s0
    min s1 maxScroll

/-- Law VI (Viewport Clamping Bounds): clamped scroll never over-scrolls past `total` and
always keeps any valid `focus < total` inside `[scroll', scroll' + height)`. -/
theorem clampScroll_bounds (total height focus scroll : Nat) :
    let s' := clampScroll total height focus scroll
    s' + min height total ≤ total ∧
    (1 ≤ height → focus < total → s' ≤ focus ∧ focus < s' + height) := by
  unfold clampScroll
  by_cases hzero : (total == 0 || height == 0) = true
  · simp only [hzero, ↓reduceIte]
    have hcases : total = 0 ∨ height = 0 := by
      simp only [Bool.or_eq_true, beq_iff_eq] at hzero
      exact hzero
    constructor
    · omega
    · intro hh hf
      omega
  · simp only [hzero, Bool.false_eq_true, ↓reduceIte]
    have hpos : total ≠ 0 ∧ height ≠ 0 := by
      simp only [Bool.or_eq_true, beq_iff_eq, not_or] at hzero
      exact hzero
    constructor
    · omega
    · intro hh hf
      split
      · omega
      · split <;> omega

/-! ### Law VII — Hex Row/Offset Bijection & JSON Fold Preorder Preservation (RFC-0005, Issue #27) -/

/-- Convert a linear byte offset into `(row, col)` in a 16-byte hex grid. -/
def hexOffsetToRowCol (off : Nat) : Nat × Nat :=
  (off / 16, off % 16)

/-- Reconstruct a linear byte offset from `(row, col)` in a 16-byte hex grid. -/
def hexRowColToOffset (row col : Nat) : Nat :=
  row * 16 + col

/-- Exact bijection between byte offsets and `(row, col)` coordinates with `col < 16`. -/
theorem hex_row_offset_bijection (off row col : Nat) :
    let rc := hexOffsetToRowCol off
    hexRowColToOffset rc.1 rc.2 = off ∧ rc.2 < 16 ∧
      (col < 16 → hexOffsetToRowCol (hexRowColToOffset row col) = (row, col)) := by
  unfold hexOffsetToRowCol hexRowColToOffset
  dsimp only
  refine ⟨?_, ?_, ?_⟩
  · have h := Nat.div_add_mod off 16
    omega
  · exact Nat.mod_lt off (by decide)
  · intro hcol
    have h1 : (row * 16 + col) / 16 = row := by omega
    have h2 : (row * 16 + col) % 16 = col := by omega
    exact Prod.ext h1 h2

/-- First-child / next-sibling encoding of an arbitrary rose JSON tree. -/
inductive JsonTree where
  | nil
  | node (id : Nat) (collapsed : Bool) (child : JsonTree) (sibling : JsonTree)
  deriving Repr, DecidableEq

/-- Full preorder traversal of all node IDs in a `JsonTree`. -/
def preorderAll : JsonTree → List Nat
  | .nil => []
  | .node id _ child sib => id :: (preorderAll child ++ preorderAll sib)

/-- Visible preorder traversal respecting `collapsed` fold flags. -/
def visiblePreorder : JsonTree → List Nat
  | .nil => []
  | .node id collapsed child sib =>
    id :: ((if collapsed then [] else visiblePreorder child) ++ visiblePreorder sib)

/-- Order-preserving subsequence predicate over `List Nat`. -/
def isSubseq : List Nat → List Nat → Bool
  | [], _ => true
  | _ :: _, [] => false
  | a :: as, b :: bs =>
    if a == b then isSubseq as bs else isSubseq (a :: as) bs

private theorem isSubseq_cons_self (x : Nat) (xs ys : List Nat)
    (h : isSubseq xs ys = true) : isSubseq (x :: xs) (x :: ys) = true := by
  simp [isSubseq, h]

private theorem isSubseq_drop_and_pad (bs : List Nat) :
    (∀ a as, isSubseq (a :: as) bs = true → isSubseq as bs = true) ∧
    (∀ xs b, isSubseq xs bs = true → isSubseq xs (b :: bs) = true) := by
  induction bs with
  | nil =>
    refine ⟨fun a as h => by simp [isSubseq] at h, fun xs b h => ?_⟩
    cases xs with
    | nil => rfl
    | cons _ _ => simp [isSubseq] at h
  | cons c cs ih =>
    have hdrop : ∀ a as, isSubseq (a :: as) (c :: cs) = true → isSubseq as (c :: cs) = true := by
      intro a as h
      unfold isSubseq at h
      split at h
      · exact ih.2 as c h
      · exact ih.2 as c (ih.1 a as h)
    have hpad : ∀ xs b, isSubseq xs (c :: cs) = true → isSubseq xs (b :: c :: cs) = true := by
      intro xs b h
      cases xs with
      | nil => rfl
      | cons a as =>
        unfold isSubseq
        split
        · exact hdrop a as h
        · exact h
    exact ⟨hdrop, hpad⟩

private theorem isSubseq_cons_right (xs : List Nat) (b : Nat) (bs : List Nat)
    (h : isSubseq xs bs = true) : isSubseq xs (b :: bs) = true :=
  (isSubseq_drop_and_pad bs).2 xs b h

private theorem isSubseq_append_left (xs ys zs : List Nat)
    (h : isSubseq xs zs = true) : isSubseq xs (ys ++ zs) = true := by
  induction ys with
  | nil => simpa using h
  | cons y yt ih =>
    simpa [List.cons_append] using isSubseq_cons_right xs y (yt ++ zs) ih

private theorem isSubseq_append (x1 x2 y1 y2 : List Nat)
    (h1 : isSubseq x1 y1 = true) (h2 : isSubseq x2 y2 = true) :
    isSubseq (x1 ++ x2) (y1 ++ y2) = true := by
  induction y1 generalizing x1 with
  | nil =>
    cases x1 with
    | nil => simpa using h2
    | cons _ _ => simp [isSubseq] at h1
  | cons b bs ih =>
    cases x1 with
    | nil =>
      simpa using isSubseq_append_left x2 (b :: bs) y2 h2
    | cons a as =>
      unfold isSubseq at h1
      split at h1
      · rename_i heq
        have hab : a = b := eq_of_beq heq
        subst hab
        simpa [List.cons_append] using isSubseq_cons_self a (as ++ x2) (bs ++ y2) (ih as h1)
      · simpa [List.cons_append] using isSubseq_cons_right ((a :: as) ++ x2) b (bs ++ y2) (ih (a :: as) h1)

/-- Folding any subset of JSON subtrees preserves strict preorder subsequence order
and always retains the root node at the head of every non-empty tree. -/
theorem json_fold_preserves_preorder (t : JsonTree) :
    isSubseq (visiblePreorder t) (preorderAll t) = true ∧
      (∀ id col ch sib, t = .node id col ch sib → (visiblePreorder t).head? = some id) := by
  refine ⟨?_, ?_⟩
  · induction t with
    | nil => rfl
    | node id collapsed child sib ihc ihs =>
      unfold visiblePreorder preorderAll
      apply isSubseq_cons_self
      apply isSubseq_append
      · cases collapsed
        · simpa using ihc
        · simp [isSubseq]
      · exact ihs
  · intro id col ch sib heq
    subst heq
    rfl

end Collet.Diff
