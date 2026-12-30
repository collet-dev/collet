/-!
# `Collet.Tui`: Display Cut, Table Column Apportionment, Viewport Scroll & Wide-Char Grid Laws
(RFC-0001 §4.4)

Proves:
1. Positive viewport height clamping (`1 ≤ clampViewportHeight raw`).
2. `cutWidths`: rendered width sum never exceeds `maxCols`, and fitting inputs return
   unchanged (`cutWidths_sum_le_maxCols`, `cutWidths_identity_of_fits`).
3. `apportionTable`: exact column count, allocated width sum never exceeds available
   budget (`viewport - gutters`), and every column keeps its minimum width whenever
   `sumMins specs ≤ avail`.
4. `clampScroll`: valid cursor (`cursor < total`), cursor inclusion in viewport window
   (`offset ≤ cursor < offset + height`), and idempotence (`clampScroll` twice = once).
5. `writeCell`: preserves row length and the wide-character continuation invariant
   (`WellFormedRow` — no orphan `wideLead` or `wideCont` cells).
-/

namespace Collet.Tui

/-- Clamp raw viewport height to at least 1 row. -/
def clampViewportHeight (raw : Nat) : Nat :=
  if raw < 1 then 1 else raw

theorem clampViewportHeight_pos (raw : Nat) :
    1 ≤ clampViewportHeight raw := by
  unfold clampViewportHeight
  split <;> omega

/-! ### Helper relations & list sums -/

/-- Element-wise binary relation over two lists of equal length (pure Lean 4, zero Mathlib). -/
inductive Forall2 (R : α → β → Prop) : List α → List β → Prop where
  | nil : Forall2 R [] []
  | cons {a b as bs} : R a b → Forall2 R as bs → Forall2 R (a :: as) (b :: bs)

theorem Forall2.trans {R : α → β → Prop} {S : β → γ → Prop} {T : α → γ → Prop}
    {xs : List α} {ys : List β} {zs : List γ}
    (h1 : Forall2 R xs ys) (h2 : Forall2 S ys zs)
    (hcomp : ∀ a b c, R a b → S b c → T a c) :
    Forall2 T xs zs := by
  induction h1 generalizing zs with
  | nil =>
    cases h2
    exact .nil
  | cons hr hrs ih =>
    cases h2 with
    | cons hs hss => exact .cons (hcomp _ _ _ hr hs) (ih hss)

def listSum : List Nat → Nat
  | [] => 0
  | x :: xs => x + listSum xs

theorem listSum_append (a b : List Nat) :
    listSum (a ++ b) = listSum a + listSum b := by
  induction a with
  | nil => simp [listSum]
  | cons x xs ih => simp [listSum, ih, Nat.add_assoc]

theorem listSum_reverse (xs : List Nat) :
    listSum xs.reverse = listSum xs := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    simp [List.reverse_cons, listSum_append, listSum, ih, Nat.add_comm]

theorem listSum_map_zero (xs : List α) :
    listSum (xs.map fun _ => 0) = 0 := by
  induction xs with
  | nil => rfl
  | cons _ ts ih => simp [listSum, ih]

/-! ### 1. Display-Width Truncation (`cutWidths`) -/

inductive CutMode where
  | front
  | middle
  | back
  deriving Repr, DecidableEq

/-- Greedily take prefix widths whose sum does not exceed `budget`. -/
def takePrefixBudget (budget : Nat) : List Nat → List Nat
  | [] => []
  | w :: ws =>
    if w ≤ budget then
      w :: takePrefixBudget (budget - w) ws
    else
      []

/-- Greedily take suffix widths whose sum does not exceed `budget`. -/
def takeSuffixBudget (budget : Nat) (ws : List Nat) : List Nat :=
  (takePrefixBudget budget ws.reverse).reverse

/-- Pure width-selection algorithm matching `collet_tui::layout::cut::cut_widths`.
Returns the list of kept cell widths (with `1` representing the 1-cell `…` ellipsis). -/
def cutWidths (mode : CutMode) (maxCols : Nat) (ws : List Nat) : List Nat :=
  if listSum ws ≤ maxCols then
    ws
  else if maxCols == 0 then
    []
  else
    let budget := maxCols - 1
    match mode with
    | .back => takePrefixBudget budget ws ++ [1]
    | .front => 1 :: takeSuffixBudget budget ws
    | .middle =>
      let leftBudget := budget / 2
      let rightBudget := budget - leftBudget
      let left := takePrefixBudget leftBudget ws
      let tail := ws.drop left.length
      let right := takeSuffixBudget rightBudget tail
      left ++ [1] ++ right

private theorem takePrefixBudget_sum_le (budget : Nat) (ws : List Nat) :
    listSum (takePrefixBudget budget ws) ≤ budget := by
  induction ws generalizing budget with
  | nil => simp [takePrefixBudget, listSum]
  | cons w rest ih =>
    unfold takePrefixBudget
    split
    · simp only [listSum]
      have h := ih (budget - w)
      omega
    · simp [listSum]

private theorem takeSuffixBudget_sum_le (budget : Nat) (ws : List Nat) :
    listSum (takeSuffixBudget budget ws) ≤ budget := by
  unfold takeSuffixBudget
  rw [listSum_reverse]
  exact takePrefixBudget_sum_le budget ws.reverse

/-- Cut Width Soundness: rendered widths never exceed `maxCols`. -/
theorem cutWidths_sum_le_maxCols (mode : CutMode) (maxCols : Nat) (ws : List Nat) :
    listSum (cutWidths mode maxCols ws) ≤ maxCols := by
  unfold cutWidths
  split
  · assumption
  · split
    · simp [listSum]
    · rename_i _ hne
      have hpos : 1 ≤ maxCols := by
        cases maxCols with
        | zero => simp at hne
        | succ _ => omega
      cases mode
      · simp only [listSum]
        have h := takeSuffixBudget_sum_le (maxCols - 1) ws
        omega
      · simp only [listSum_append, listSum]
        have hl := takePrefixBudget_sum_le ((maxCols - 1) / 2) ws
        have hr := takeSuffixBudget_sum_le ((maxCols - 1) - (maxCols - 1) / 2)
          (ws.drop (takePrefixBudget ((maxCols - 1) / 2) ws).length)
        omega
      · simp only [listSum_append, listSum]
        have h := takePrefixBudget_sum_le (maxCols - 1) ws
        omega

/-- Cut Fidelity: when the input already fits within `maxCols`, it is returned unchanged. -/
theorem cutWidths_identity_of_fits (mode : CutMode) (maxCols : Nat) (ws : List Nat)
    (h : listSum ws ≤ maxCols) :
    cutWidths mode maxCols ws = ws := by
  unfold cutWidths
  simp [h]

/-! ### 2. Table Column Apportionment (`apportionTable`) -/

structure ColumnSpec where
  minWidth : Nat
  maxWidth : Nat
  weight : Nat
  deriving Repr, DecidableEq

def totalGutters (numCols gutter : Nat) : Nat :=
  (numCols - 1) * gutter

def sumMins (specs : List ColumnSpec) : Nat :=
  listSum (specs.map fun s => s.minWidth)

def totalWeight (specs : List ColumnSpec) : Nat :=
  listSum (specs.map fun s => s.weight)

def effectiveCap (s : ColumnSpec) (avail : Nat) : Nat :=
  if s.maxWidth == 0 then avail else min (max s.maxWidth s.minWidth) avail

/-- One pass of `+1` round-robin distribution bounded by `caps` and `rem`. -/
def roundRobinPass : List (Nat × Nat) → Nat → List (Nat × Nat) × Nat
  | [], rem => ([], rem)
  | (alloc, cap) :: rest, rem =>
    if rem > 0 && alloc < cap then
      let (rest', rem') := roundRobinPass rest (rem - 1)
      ((alloc + 1, cap) :: rest', rem')
    else
      let (rest', rem') := roundRobinPass rest rem
      ((alloc, cap) :: rest', rem')

/-- Bounded multi-pass round-robin distribution (fuel = `rem`, terminates in ≤ `rem` passes). -/
def distributeRoundRobin : Nat → List (Nat × Nat) → Nat → List Nat
  | 0, pairs, _ => pairs.map Prod.fst
  | fuel + 1, pairs, rem =>
    if rem == 0 then
      pairs.map Prod.fst
    else
      let (pairs', rem') := roundRobinPass pairs rem
      if rem' == rem then
        pairs'.map Prod.fst
      else
        distributeRoundRobin fuel pairs' rem'

def expandAdd (baseRem totW rem : Nat) (spec : ColumnSpec) (cap : Nat) : Nat :=
  if spec.weight == 0 || totW == 0 then 0
  else min (min ((baseRem * spec.weight) / totW) (cap - spec.minWidth)) rem

/-- Proportional expansion pass adding `min(share, cap - min, rem)` to each weighted column. -/
def expandPass (baseRem totW : Nat) : List (ColumnSpec × Nat) → Nat → List (Nat × Nat) × Nat
  | [], rem => ([], rem)
  | (spec, cap) :: rest, rem =>
    let add := expandAdd baseRem totW rem spec cap
    let (rest', rem') := expandPass baseRem totW rest (rem - add)
    ((spec.minWidth + add, cap) :: rest', rem')

def apportionExpand (specs : List ColumnSpec) (avail : Nat) : List Nat :=
  let rem0 := avail - sumMins specs
  let totW := totalWeight specs
  if rem0 == 0 || totW == 0 then
    specs.map fun s => s.minWidth
  else
    let withCaps := specs.map fun s =>
      (s, if s.weight > 0 then effectiveCap s avail else s.minWidth)
    let (pairs, rem1) := expandPass rem0 totW withCaps rem0
    distributeRoundRobin rem1 pairs rem1

def apportionShrink (specs : List ColumnSpec) (avail sm : Nat) : List Nat :=
  if sm == 0 || avail == 0 then
    specs.map fun _ => 0
  else
    let base := specs.map fun s => (s.minWidth * avail) / sm
    let used := listSum base
    let rem := avail - used
    let pairs := specs.map fun s => ((s.minWidth * avail) / sm, s.minWidth)
    distributeRoundRobin rem pairs rem

/-- Deterministic table column solver matching `collet_tui::layout::columns::apportion_table`. -/
def apportionTable (specs : List ColumnSpec) (viewportCols gutter : Nat) : List Nat :=
  if specs.isEmpty then
    []
  else
    let avail := viewportCols - totalGutters specs.length gutter
    let sm := sumMins specs
    if sm ≤ avail then
      apportionExpand specs avail
    else
      apportionShrink specs avail sm

/-! #### Proofs for `apportionTable` -/

private theorem expandAdd_le_rem (baseRem totW rem : Nat) (spec : ColumnSpec) (cap : Nat) :
    expandAdd baseRem totW rem spec cap ≤ rem := by
  unfold expandAdd
  split
  · omega
  · exact Nat.min_le_right _ rem

private theorem roundRobinPass_length (pairs : List (Nat × Nat)) (rem : Nat) :
    (roundRobinPass pairs rem).1.length = pairs.length := by
  induction pairs generalizing rem with
  | nil => rfl
  | cons p ps ih =>
    rcases p with ⟨a, c⟩
    unfold roundRobinPass
    split <;> simp [ih]

private theorem roundRobinPass_sum_conserved (pairs : List (Nat × Nat)) (rem : Nat) :
    listSum ((roundRobinPass pairs rem).1.map Prod.fst) + (roundRobinPass pairs rem).2 =
    listSum (pairs.map Prod.fst) + rem := by
  induction pairs generalizing rem with
  | nil => simp [roundRobinPass, listSum]
  | cons p ps ih =>
    rcases p with ⟨a, c⟩
    unfold roundRobinPass
    split
    · rename_i hcond
      have hpos : rem > 0 := by
        simp only [Bool.and_eq_true, decide_eq_true_eq] at hcond
        exact hcond.1
      have h := ih (rem - 1)
      simp only [List.map_cons, listSum] at h ⊢
      omega
    · have h := ih rem
      simp only [List.map_cons, listSum] at h ⊢
      omega

private theorem roundRobinPass_ge (pairs : List (Nat × Nat)) (rem : Nat) :
    Forall2 (fun p q => p.1 ≤ q.1) pairs (roundRobinPass pairs rem).1 := by
  induction pairs generalizing rem with
  | nil => exact .nil
  | cons p ps ih =>
    rcases p with ⟨a, c⟩
    unfold roundRobinPass
    split
    · exact .cons (by omega) (ih (rem - 1))
    · exact .cons (Nat.le_refl a) (ih rem)

private theorem roundRobinPass_ge_fst (pairs : List (Nat × Nat)) (rem : Nat) :
    Forall2 (fun p w => p.1 ≤ w) pairs ((roundRobinPass pairs rem).1.map Prod.fst) := by
  induction pairs generalizing rem with
  | nil => exact .nil
  | cons p ps ih =>
    rcases p with ⟨a, c⟩
    unfold roundRobinPass
    split
    · exact .cons (by omega) (ih (rem - 1))
    · exact .cons (Nat.le_refl a) (ih rem)

private theorem distributeRoundRobin_length (fuel : Nat) (pairs : List (Nat × Nat)) (rem : Nat) :
    (distributeRoundRobin fuel pairs rem).length = pairs.length := by
  induction fuel generalizing pairs rem with
  | zero => simp [distributeRoundRobin]
  | succ f ih =>
    unfold distributeRoundRobin
    split
    · simp
    · dsimp only
      split
      · simp [roundRobinPass_length]
      · rw [ih, roundRobinPass_length]

private theorem distributeRoundRobin_sum_le (fuel : Nat) (pairs : List (Nat × Nat)) (rem : Nat) :
    listSum (distributeRoundRobin fuel pairs rem) ≤ listSum (pairs.map Prod.fst) + rem := by
  induction fuel generalizing pairs rem with
  | zero =>
    simp [distributeRoundRobin]
  | succ f ih =>
    unfold distributeRoundRobin
    split
    · simp
    · dsimp only
      have hcons := roundRobinPass_sum_conserved pairs rem
      split
      · omega
      · have h := ih (roundRobinPass pairs rem).1 (roundRobinPass pairs rem).2
        omega

private theorem forall2_map_fst_refl (pairs : List (Nat × Nat)) :
    Forall2 (fun p w => p.1 ≤ w) pairs (pairs.map Prod.fst) := by
  induction pairs with
  | nil => exact .nil
  | cons p ps ih => exact .cons (Nat.le_refl p.1) ih

private theorem distributeRoundRobin_ge (fuel : Nat) (pairs : List (Nat × Nat)) (rem : Nat) :
    Forall2 (fun p w => p.1 ≤ w) pairs (distributeRoundRobin fuel pairs rem) := by
  induction fuel generalizing pairs rem with
  | zero =>
    unfold distributeRoundRobin
    exact forall2_map_fst_refl pairs
  | succ f ih =>
    unfold distributeRoundRobin
    split
    · exact forall2_map_fst_refl pairs
    · dsimp only
      split
      · exact roundRobinPass_ge_fst pairs rem
      · exact Forall2.trans (roundRobinPass_ge pairs rem)
          (ih (roundRobinPass pairs rem).1 (roundRobinPass pairs rem).2)
          (fun _ _ _ h1 h2 => Nat.le_trans h1 h2)

private theorem expandPass_length (baseRem totW : Nat) (xs : List (ColumnSpec × Nat)) (rem : Nat) :
    (expandPass baseRem totW xs rem).1.length = xs.length := by
  induction xs generalizing rem with
  | nil => rfl
  | cons x rest ih =>
    rcases x with ⟨spec, cap⟩
    unfold expandPass
    dsimp only
    simp [ih]

private theorem expandPass_sum_conserved (baseRem totW : Nat) (xs : List (ColumnSpec × Nat)) (rem : Nat) :
    listSum ((expandPass baseRem totW xs rem).1.map Prod.fst) + (expandPass baseRem totW xs rem).2 =
    listSum (xs.map fun p => p.1.minWidth) + rem := by
  induction xs generalizing rem with
  | nil => simp [expandPass, listSum]
  | cons x rest ih =>
    rcases x with ⟨spec, cap⟩
    unfold expandPass
    dsimp only
    have hadd_le : expandAdd baseRem totW rem spec cap ≤ rem :=
      expandAdd_le_rem baseRem totW rem spec cap
    have h := ih (rem - expandAdd baseRem totW rem spec cap)
    simp only [List.map_cons, listSum] at h ⊢
    omega

private theorem expandPass_ge_mins (baseRem totW : Nat) (xs : List (ColumnSpec × Nat)) (rem : Nat) :
    Forall2 (fun x p => x.1.minWidth ≤ p.1) xs (expandPass baseRem totW xs rem).1 := by
  induction xs generalizing rem with
  | nil => exact .nil
  | cons x rest ih =>
    rcases x with ⟨spec, cap⟩
    unfold expandPass
    dsimp only
    exact .cons (Nat.le_add_right _ _) (ih _)

private theorem sum_div_le (xs : List Nat) (avail d : Nat) (hd : 0 < d) :
    listSum (xs.map fun m => (m * avail) / d) ≤ (listSum xs * avail) / d := by
  induction xs with
  | nil => simp [listSum]
  | cons m ms ih =>
    simp only [List.map_cons, listSum]
    have hmul : (m + listSum ms) * avail = m * avail + listSum ms * avail :=
      Nat.add_mul m (listSum ms) avail
    rw [hmul]
    have hstep : m * avail / d + listSum ms * avail / d ≤ (m * avail + listSum ms * avail) / d := by
      have h1 := Nat.div_add_mod (m * avail) d
      have h2 := Nat.div_add_mod (listSum ms * avail) d
      have hle : d * (m * avail / d + listSum ms * avail / d) ≤ m * avail + listSum ms * avail := by
        rw [Nat.mul_add]
        omega
      exact (Nat.le_div_iff_mul_le hd).mpr (by rw [Nat.mul_comm]; exact hle)
    omega

private theorem apportionExpand_sum_le (specs : List ColumnSpec) (avail : Nat)
    (hle : sumMins specs ≤ avail) :
    listSum (apportionExpand specs avail) ≤ avail := by
  unfold apportionExpand
  dsimp only
  split
  · exact hle
  · generalize hwc : (specs.map fun s => (s, if s.weight > 0 then effectiveCap s avail else s.minWidth)) = withCaps
    have hrr := distributeRoundRobin_sum_le
      (expandPass (avail - sumMins specs) (totalWeight specs) withCaps (avail - sumMins specs)).2
      (expandPass (avail - sumMins specs) (totalWeight specs) withCaps (avail - sumMins specs)).1
      (expandPass (avail - sumMins specs) (totalWeight specs) withCaps (avail - sumMins specs)).2
    have hexp := expandPass_sum_conserved
      (avail - sumMins specs) (totalWeight specs) withCaps (avail - sumMins specs)
    have hmap : listSum (withCaps.map fun p => p.1.minWidth) = sumMins specs := by
      rw [← hwc]
      unfold sumMins
      simp [Function.comp_def]
    rw [hmap] at hexp
    omega

private theorem apportionShrink_sum_le (specs : List ColumnSpec) (avail : Nat) :
    listSum (apportionShrink specs avail (sumMins specs)) ≤ avail := by
  unfold apportionShrink
  split
  · rw [listSum_map_zero]
    exact Nat.zero_le _
  · rename_i hnz
    have hsm_pos : 0 < sumMins specs := by
      cases hsm : sumMins specs with
      | zero => simp [hsm] at hnz
      | succ _ => omega
    have hrr := distributeRoundRobin_sum_le
      (avail - listSum (specs.map fun s => (s.minWidth * avail) / sumMins specs))
      (specs.map fun s => ((s.minWidth * avail) / sumMins specs, s.minWidth))
      (avail - listSum (specs.map fun s => (s.minWidth * avail) / sumMins specs))
    have hfst : (specs.map fun s => ((s.minWidth * avail) / sumMins specs, s.minWidth)).map Prod.fst =
        specs.map fun s => (s.minWidth * avail) / sumMins specs := by
      simp [Function.comp_def]
    rw [hfst] at hrr
    have hbase_le : listSum (specs.map fun s => (s.minWidth * avail) / sumMins specs) ≤ avail := by
      have h1 := sum_div_le (specs.map fun s => s.minWidth) avail (sumMins specs) hsm_pos
      have hcomp : (specs.map fun s => s.minWidth).map (fun m => (m * avail) / sumMins specs) =
          specs.map (fun s => (s.minWidth * avail) / sumMins specs) := by
        simp [Function.comp_def]
      rw [hcomp] at h1
      have hcancel : (listSum (specs.map fun s => s.minWidth) * avail) / sumMins specs = avail := by
        change (sumMins specs * avail) / sumMins specs = avail
        exact Nat.mul_div_cancel_left avail hsm_pos
      rw [hcancel] at h1
      exact h1
    dsimp only
    omega

theorem apportionTable_length (specs : List ColumnSpec) (viewportCols gutter : Nat) :
    (apportionTable specs viewportCols gutter).length = specs.length := by
  unfold apportionTable
  split
  · rename_i he
    cases specs with
    | nil => rfl
    | cons _ _ => simp at he
  · dsimp only
    split
    · unfold apportionExpand
      dsimp only
      split
      · simp
      · rw [distributeRoundRobin_length, expandPass_length]
        simp
    · unfold apportionShrink
      split
      · simp
      · rw [distributeRoundRobin_length]
        simp

/-- Column Apportionment Conservation: allocated column widths never exceed `viewportCols - gutters`. -/
theorem apportionTable_sum_le_avail (specs : List ColumnSpec) (viewportCols gutter : Nat) :
    listSum (apportionTable specs viewportCols gutter) ≤
    viewportCols - totalGutters specs.length gutter := by
  unfold apportionTable
  split
  · simp [listSum]
  · dsimp only
    split
    · rename_i hle
      exact apportionExpand_sum_le specs (viewportCols - totalGutters specs.length gutter) hle
    · exact apportionShrink_sum_le specs (viewportCols - totalGutters specs.length gutter)

private theorem forall2_minWidth_refl (specs : List ColumnSpec) :
    Forall2 (fun s w => s.minWidth ≤ w) specs (specs.map fun s => s.minWidth) := by
  induction specs with
  | nil => exact .nil
  | cons s ss ih => exact .cons (Nat.le_refl s.minWidth) ih

private theorem forall2_withCaps_refl (specs : List ColumnSpec) (avail : Nat) :
    Forall2 (fun s x => s.minWidth ≤ x.1.minWidth) specs
      (specs.map fun s => (s, if s.weight > 0 then effectiveCap s avail else s.minWidth)) := by
  induction specs with
  | nil => exact .nil
  | cons s ss ih => exact .cons (Nat.le_refl s.minWidth) ih

private theorem apportionExpand_preserves_mins (specs : List ColumnSpec) (avail : Nat) :
    Forall2 (fun s w => s.minWidth ≤ w) specs (apportionExpand specs avail) := by
  unfold apportionExpand
  dsimp only
  split
  · exact forall2_minWidth_refl specs
  · generalize hwc : (specs.map fun s => (s, if s.weight > 0 then effectiveCap s avail else s.minWidth)) = withCaps
    have h1 : Forall2 (fun s x => s.minWidth ≤ x.1.minWidth) specs withCaps := by
      rw [← hwc]
      exact forall2_withCaps_refl specs avail
    have h2 := expandPass_ge_mins (avail - sumMins specs) (totalWeight specs) withCaps (avail - sumMins specs)
    have h3 := distributeRoundRobin_ge
      (expandPass (avail - sumMins specs) (totalWeight specs) withCaps (avail - sumMins specs)).2
      (expandPass (avail - sumMins specs) (totalWeight specs) withCaps (avail - sumMins specs)).1
      (expandPass (avail - sumMins specs) (totalWeight specs) withCaps (avail - sumMins specs)).2
    exact Forall2.trans
      (Forall2.trans h1 h2 (fun _ _ _ a b => Nat.le_trans a b))
      h3 (fun _ _ _ a b => Nat.le_trans a b)

/-- Minimum-Width Preservation: whenever all column minimums fit in `avail`, every column
receives at least its declared `minWidth`. -/
theorem apportionTable_preserves_mins (specs : List ColumnSpec) (viewportCols gutter : Nat)
    (hfit : sumMins specs ≤ viewportCols - totalGutters specs.length gutter) :
    Forall2 (fun s w => s.minWidth ≤ w) specs (apportionTable specs viewportCols gutter) := by
  unfold apportionTable
  split
  · rename_i he
    cases specs with
    | nil => exact .nil
    | cons _ _ => simp at he
  · dsimp only
    simp only [hfit, ↓reduceIte]
    exact apportionExpand_preserves_mins specs (viewportCols - totalGutters specs.length gutter)

/-! ### 3. Viewport Scroll & Cursor Clamping (`clampScroll`) -/

structure ScrollState where
  offset : Nat
  cursor : Nat
  deriving Repr, DecidableEq

/-- Clamp scroll offset and cursor to `[0, totalRows)` keeping `cursor` in `[offset, offset + h)`. -/
def clampScroll (s : ScrollState) (totalRows height : Nat) : ScrollState :=
  if totalRows == 0 then
    { offset := 0, cursor := 0 }
  else
    let h := clampViewportHeight height
    let cursor := min s.cursor (totalRows - 1)
    let maxOffset := totalRows - h
    let off0 := min s.offset maxOffset
    let offset :=
      if cursor < off0 then cursor
      else if off0 + h ≤ cursor then cursor + 1 - h
      else off0
    { offset := offset, cursor := cursor }

theorem clampScroll_cursor_lt (s : ScrollState) (totalRows height : Nat) (ht : 0 < totalRows) :
    (clampScroll s totalRows height).cursor < totalRows := by
  unfold clampScroll
  have hne : (totalRows == 0) = false := by
    cases totalRows with
    | zero => omega
    | succ _ => rfl
  simp only [hne, Bool.false_eq_true, ↓reduceIte]
  omega

/-- Viewport Scroll Inclusion: for any non-empty list, `cursor ∈ [offset, offset + clampViewportHeight height)`. -/
theorem clampScroll_in_window (s : ScrollState) (totalRows height : Nat) (ht : 0 < totalRows) :
    (clampScroll s totalRows height).offset ≤ (clampScroll s totalRows height).cursor ∧
    (clampScroll s totalRows height).cursor <
      (clampScroll s totalRows height).offset + clampViewportHeight height := by
  unfold clampScroll
  have hne : (totalRows == 0) = false := by
    cases totalRows with
    | zero => omega
    | succ _ => rfl
  have hh : 1 ≤ clampViewportHeight height := clampViewportHeight_pos height
  simp only [hne, Bool.false_eq_true, ↓reduceIte]
  split
  · omega
  · split <;> omega

/-- Idempotence: clamping an already-clamped scroll state is a no-op. -/
theorem clampScroll_idempotent (s : ScrollState) (totalRows height : Nat) :
    clampScroll (clampScroll s totalRows height) totalRows height =
    clampScroll s totalRows height := by
  cases totalRows with
  | zero =>
    simp [clampScroll]
  | succ n =>
    have hh : 1 ≤ clampViewportHeight height := clampViewportHeight_pos height
    unfold clampScroll
    simp only [Nat.succ_ne_zero, beq_iff_eq, ↓reduceIte]
    split <;> (try split) <;> (try split) <;> (try split) <;> congr 1 <;> omega

/-! ### 4. `CellRow` Wide-Character Continuation Invariant (`writeCell`) -/

inductive CellKind where
  | narrow
  | wideLead
  | wideCont
  deriving Repr, DecidableEq

/-- A row satisfies the wide-char continuation invariant iff every `wideLead` is followed
immediately by `wideCont` and every `wideCont` is preceded immediately by `wideLead`. -/
def WellFormedRow (row : List CellKind) : Prop :=
  (∀ i, row[i]? = some .wideLead → row[i + 1]? = some .wideCont) ∧
  (∀ i, row[i]? = some .wideCont → 0 < i ∧ row[i - 1]? = some .wideLead)

/-- Clear any wide pair touching `col` back to `narrow`. -/
def clearWidePair (row : List CellKind) (col : Nat) : List CellKind :=
  match row[col]? with
  | some .wideLead => (row.set col .narrow).set (col + 1) .narrow
  | some .wideCont =>
    if col > 0 then (row.set col .narrow).set (col - 1) .narrow
    else row.set col .narrow
  | _ => row

/-- Write a narrow (`isWide = false`) or wide (`isWide = true`) glyph at `col`, preserving
the wide-character continuation invariant (matching `collet_tui::CellGrid::set`). -/
def writeCell (row : List CellKind) (col : Nat) (isWide : Bool) : List CellKind :=
  if col ≥ row.length then
    row
  else
    let r1 := clearWidePair row col
    if isWide then
      if col + 1 < r1.length then
        let r2 := clearWidePair r1 (col + 1)
        (r2.set col .wideLead).set (col + 1) .wideCont
      else
        r1.set col .narrow
    else
      r1.set col .narrow

private theorem clearWidePair_length (row : List CellKind) (col : Nat) :
    (clearWidePair row col).length = row.length := by
  unfold clearWidePair
  cases hcur : row[col]? with
  | none => rfl
  | some k =>
    cases k with
    | narrow => rfl
    | wideLead => simp
    | wideCont =>
      by_cases hpos : col > 0 <;> simp [hpos]

theorem writeCell_length (row : List CellKind) (col : Nat) (isWide : Bool) :
    (writeCell row col isWide).length = row.length := by
  unfold writeCell
  split
  · rfl
  · dsimp only
    split
    · split
      · simp [clearWidePair_length]
      · simp [clearWidePair_length]
    · simp [clearWidePair_length]

private theorem getElem?_set_eq (xs : List α) (k j : Nat) (v : α) :
    (xs.set k v)[j]? = if j = k ∧ k < xs.length then some v else xs[j]? := by
  by_cases hjk : j = k
  · subst hjk
    by_cases hlt : j < xs.length
    · simp [hlt]
    · simp [hlt]
  · simp [hjk, List.getElem?_set_ne (Ne.symm hjk)]

private theorem clearWidePair_wellFormed (row : List CellKind) (col : Nat)
    (hwf : WellFormedRow row) :
    WellFormedRow (clearWidePair row col) := by
  rcases hwf with ⟨hlead, hcont⟩
  unfold clearWidePair
  cases hcur : row[col]? with
  | none => exact ⟨hlead, hcont⟩
  | some k =>
    have hcol_lt : col < row.length := (List.getElem?_eq_some_iff.mp hcur).1
    cases k with
    | narrow => exact ⟨hlead, hcont⟩
    | wideLead =>
      have hnext_cont : row[col + 1]? = some .wideCont := hlead col hcur
      have hnext_lt : col + 1 < row.length := (List.getElem?_eq_some_iff.mp hnext_cont).1
      constructor
      · intro i hi
        rw [getElem?_set_eq, getElem?_set_eq] at hi ⊢
        simp only [List.length_set] at hi ⊢
        split at hi
        · cases hi
        · split at hi
          · cases hi
          · have hnext := hlead i hi
            have hne1 : i + 1 ≠ col + 1 := by omega
            have hne2 : i + 1 ≠ col := by
              intro heq
              have : row[col]? = some .wideCont := by rw [← heq]; exact hnext
              rw [hcur] at this
              cases this
            simp [hne2, hnext]
            omega
      · intro i hi
        rw [getElem?_set_eq, getElem?_set_eq] at hi ⊢
        simp only [List.length_set] at hi ⊢
        split at hi
        · cases hi
        · split at hi
          · cases hi
          · have ⟨hpos, hprev⟩ := hcont i hi
            have hne1 : i - 1 ≠ col := by omega
            have hne2 : i - 1 ≠ col + 1 := by
              intro heq
              have : row[col + 1]? = some .wideLead := by rw [← heq]; exact hprev
              rw [hnext_cont] at this
              cases this
            refine ⟨hpos, ?_⟩
            simp [hne1, hne2, hprev]
    | wideCont =>
      have ⟨hcol_pos, hprev_lead⟩ := hcont col hcur
      have hprev_lt : col - 1 < row.length := (List.getElem?_eq_some_iff.mp hprev_lead).1
      simp only [hcol_pos, ↓reduceIte]
      constructor
      · intro i hi
        rw [getElem?_set_eq, getElem?_set_eq] at hi ⊢
        simp only [List.length_set] at hi ⊢
        split at hi
        · cases hi
        · split at hi
          · cases hi
          · have hnext := hlead i hi
            have hne1 : i + 1 ≠ col - 1 := by
              intro heq
              have : row[col - 1]? = some .wideCont := by rw [← heq]; exact hnext
              rw [hprev_lead] at this
              cases this
            have hne2 : i + 1 ≠ col := by omega
            simp [hne1, hne2, hnext]
      · intro i hi
        rw [getElem?_set_eq, getElem?_set_eq] at hi ⊢
        simp only [List.length_set] at hi ⊢
        split at hi
        · cases hi
        · split at hi
          · cases hi
          · have ⟨hpos, hprev⟩ := hcont i hi
            have hne1 : i - 1 ≠ col - 1 := by omega
            have hne2 : i - 1 ≠ col := by
              intro heq
              have : row[col]? = some .wideLead := by rw [← heq]; exact hprev
              rw [hcur] at this
              cases this
            refine ⟨hpos, ?_⟩
            simp [hne1, hne2, hprev]

private theorem clearWidePair_at_narrow (row : List CellKind) (col : Nat)
    (hlt : col < row.length) :
    (clearWidePair row col)[col]? = some .narrow := by
  unfold clearWidePair
  cases hcur : row[col]? with
  | none =>
    exact absurd hcur (by simp [List.getElem?_eq_some_iff.mpr ⟨hlt, rfl⟩])
  | some k =>
    cases k with
    | narrow => exact hcur
    | wideLead =>
      rw [getElem?_set_eq, getElem?_set_eq]
      simp [hlt]
    | wideCont =>
      by_cases hpos : col > 0
      · simp only [hpos, ↓reduceIte]
        rw [getElem?_set_eq, getElem?_set_eq]
        have hne : col ≠ col - 1 := by omega
        simp [hlt, hne]
      · simp only [hpos, ↓reduceIte]
        rw [getElem?_set_eq]
        simp [hlt]

private theorem set_narrow_of_narrow (row : List CellKind) (col : Nat)
    (hwf : WellFormedRow row) (hn : row[col]? = some .narrow) :
    WellFormedRow (row.set col .narrow) := by
  rcases hwf with ⟨hlead, hcont⟩
  constructor
  · intro i hi
    rw [getElem?_set_eq] at hi ⊢
    split at hi
    · cases hi
    · have hnext := hlead i hi
      have hne : i + 1 ≠ col := by
        intro heq; rw [heq, hn] at hnext; cases hnext
      simp [hne, hnext]
  · intro i hi
    rw [getElem?_set_eq] at hi ⊢
    split at hi
    · cases hi
    · have ⟨hpos, hprev⟩ := hcont i hi
      have hne : i - 1 ≠ col := by
        intro heq; rw [heq, hn] at hprev; cases hprev
      refine ⟨hpos, ?_⟩
      simp [hne, hprev]

private theorem set_wide_pair_wellFormed (r2 : List CellKind) (col : Nat)
    (hwf2 : WellFormedRow r2)
    (hcol_lt : col < r2.length) (hnext_lt : col + 1 < r2.length)
    (hn_col : r2[col]? = some .narrow) (hn_next : r2[col + 1]? = some .narrow) :
    WellFormedRow ((r2.set col .wideLead).set (col + 1) .wideCont) := by
  rcases hwf2 with ⟨hlead2, hcont2⟩
  constructor
  · intro i hi
    rw [getElem?_set_eq, getElem?_set_eq] at hi ⊢
    simp only [List.length_set] at hi ⊢
    split at hi
    · cases hi
    · split at hi
      · rename_i heq
        have hic : i = col := heq.1
        subst hic
        simp [hnext_lt]
      · have hnext := hlead2 i hi
        have hne2 : i + 1 ≠ col := by
          intro heq; rw [heq, hn_col] at hnext; cases hnext
        simp [hne2, hnext]
  · intro i hi
    rw [getElem?_set_eq, getElem?_set_eq] at hi ⊢
    simp only [List.length_set] at hi ⊢
    split at hi
    · rename_i heq
      have hic : i = col + 1 := heq.1
      subst hic
      refine ⟨by omega, ?_⟩
      simp [hcol_lt]
    · split at hi
      · cases hi
      · have ⟨hpos, hprev⟩ := hcont2 i hi
        have hne1 : i - 1 ≠ col := by omega
        have hne2 : i - 1 ≠ col + 1 := by
          intro heq; rw [heq, hn_next] at hprev; cases hprev
        refine ⟨hpos, ?_⟩
        simp [hne1, hne2, hprev]

private theorem clearWidePair_preserves_prev_narrow (r1 : List CellKind) (col : Nat)
    (hwf1 : WellFormedRow r1) (hn1 : r1[col]? = some .narrow) :
    (clearWidePair r1 (col + 1))[col]? = some .narrow := by
  unfold clearWidePair
  cases hcur : r1[col + 1]? with
  | none => exact hn1
  | some k =>
    cases k with
    | narrow => exact hn1
    | wideLead =>
      rw [getElem?_set_eq, getElem?_set_eq]
      have hne1 : col ≠ col + 1 + 1 := by omega
      simp [hne1, hn1]
    | wideCont =>
      have ⟨_, hprev⟩ := hwf1.2 (col + 1) hcur
      simp only [Nat.add_sub_cancel] at hprev
      rw [hn1] at hprev
      cases hprev

/-- Wide-Character Continuation Invariant: writing any narrow or wide glyph at any
column preserves `WellFormedRow` (no orphan `wideLead` or `wideCont` cells). -/
theorem writeCell_preserves_wellFormed (row : List CellKind) (col : Nat) (isWide : Bool)
    (hwf : WellFormedRow row) :
    WellFormedRow (writeCell row col isWide) := by
  unfold writeCell
  split
  · exact hwf
  · rename_i hge
    have hlt : col < row.length := Nat.lt_of_not_le hge
    dsimp only
    have hwf1 : WellFormedRow (clearWidePair row col) := clearWidePair_wellFormed row col hwf
    have hn1 : (clearWidePair row col)[col]? = some .narrow := clearWidePair_at_narrow row col hlt
    have hlen1 : (clearWidePair row col).length = row.length := clearWidePair_length row col
    split
    · split
      · rename_i hnext_lt
        have hwf2 := clearWidePair_wellFormed (clearWidePair row col) (col + 1) hwf1
        have hn2_next := clearWidePair_at_narrow (clearWidePair row col) (col + 1) hnext_lt
        have hlen2 := clearWidePair_length (clearWidePair row col) (col + 1)
        have hn2_col := clearWidePair_preserves_prev_narrow (clearWidePair row col) col hwf1 hn1
        exact set_wide_pair_wellFormed
          (clearWidePair (clearWidePair row col) (col + 1)) col
          hwf2 (by omega) (by omega) hn2_col hn2_next
      · exact set_narrow_of_narrow (clearWidePair row col) col hwf1 hn1
    · exact set_narrow_of_narrow (clearWidePair row col) col hwf1 hn1

end Collet.Tui
