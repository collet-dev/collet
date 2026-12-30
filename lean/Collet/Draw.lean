import Collet.Term
import Collet.Tui

/-!
# `Collet.Draw`: Formal Drawing, Layout, Inline-Overlay & Wada Palette Laws (RFC-0006 §5)

Proves all 7 Law Groups (18 domain theorems, zero `sorry`, standard Lean axioms only):
1. Law I — 8-Level `FractionalBar` exactness, monotonicity & endpoints.
2. Law II — Cumulative-edge `StackedBar` width conservation & saturation, plus `Sparkline` quantization.
3. Law III — Whole-chord `KeycapRail` rank budgeter (fits within `cols`, whole chords only, preserves `rank == 0`).
4. Law IV — `AlignedColumns` disjointness, `>= 2`-cell gutter separation, and shared numeric right-edge invariant.
5. Law V — Responsive `SplitDock` exact partition, disjointness, and minimum preservation.
6. Law VI — `InlineOverlay` stale-tail elimination (`#31` `'gaugeog'`), cursor restoration, and trace soundness.
7. Law VII — Sanzo Wada palette integer WCAG contrast and `synType ≠ focus` soundness.
-/

namespace Collet.Draw

open Collet.Tui (listSum listSum_append ColumnSpec apportionTable apportionTable_length
  apportionTable_sum_le_avail totalGutters)

/-! ### Law I — 8-Level Fractional Bar (`fractionalBar`) -/

/-- Total filled eighths (`0..=width * 8`) for `bps` (`0..=10000`) across `width` cells. -/
def totalEighths (width bps : Nat) : Nat :=
  ((min bps 10000) * (width * 8) + 5000) / 10000

/-- Partition `rem` total eighths left-to-right into `w` cell fill values in `0..=8`. -/
def fractionalBarFill : Nat → Nat → List Nat
  | 0, _ => []
  | w + 1, rem =>
    let cell := min rem 8
    cell :: fractionalBarFill w (rem - cell)

/-- Per-cell eighth counts (`0..=8`) matching `collet_tui::bars::fractional_bar_cells`. -/
def fractionalBar (width bps : Nat) : List Nat :=
  fractionalBarFill width (totalEighths width bps)

private theorem fractionalBarFill_length (w rem : Nat) :
    (fractionalBarFill w rem).length = w := by
  induction w generalizing rem with
  | zero => rfl
  | succ n ih => simp [fractionalBarFill, ih]

private theorem fractionalBarFill_sum (w rem : Nat) :
    listSum (fractionalBarFill w rem) = min rem (w * 8) := by
  induction w generalizing rem with
  | zero => simp [fractionalBarFill, listSum]
  | succ n ih =>
    unfold fractionalBarFill
    simp only [listSum, ih]
    omega

private theorem totalEighths_le_max (width bps : Nat) :
    totalEighths width bps ≤ width * 8 := by
  unfold totalEighths
  have hm : min bps 10000 ≤ 10000 := Nat.min_le_right bps 10000
  have hmul : min bps 10000 * (width * 8) ≤ 10000 * (width * 8) :=
    Nat.mul_le_mul_right (width * 8) hm
  omega

private theorem totalEighths_monotone (width bps₁ bps₂ : Nat) (hle : bps₁ ≤ bps₂) :
    totalEighths width bps₁ ≤ totalEighths width bps₂ := by
  unfold totalEighths
  have hm : min bps₁ 10000 ≤ min bps₂ 10000 := by omega
  have hmul : min bps₁ 10000 * (width * 8) ≤ min bps₂ 10000 * (width * 8) :=
    Nat.mul_le_mul_right (width * 8) hm
  exact Nat.div_le_div_right (Nat.add_le_add_right hmul 5000)

/-- Law I.1: `fractionalBar` always produces exactly `width` cells. -/
theorem fractionalBar_width_exact (width bps : Nat) :
    (fractionalBar width bps).length = width :=
  fractionalBarFill_length width (totalEighths width bps)

/-- Law I.2: Total eighths are conserved, monotone in `bps`, and bounded by `width * 8`. -/
theorem fractionalBar_eighths_bounded_and_monotone (width bps₁ bps₂ : Nat)
    (hle : bps₁ ≤ bps₂) :
    listSum (fractionalBar width bps₁) = totalEighths width bps₁ ∧
    totalEighths width bps₁ ≤ totalEighths width bps₂ ∧
    totalEighths width bps₂ ≤ width * 8 := by
  refine ⟨?_, totalEighths_monotone width bps₁ bps₂ hle, totalEighths_le_max width bps₂⟩
  unfold fractionalBar
  rw [fractionalBarFill_sum]
  have hle8 := totalEighths_le_max width bps₁
  omega

/-- Law I.3: Zero bps yields 0 filled eighths and 10,000 bps saturates all `width * 8` eighths. -/
theorem fractionalBar_endpoints (width : Nat) :
    listSum (fractionalBar width 0) = 0 ∧
    listSum (fractionalBar width 10000) = width * 8 ∧
    totalEighths width 0 = 0 ∧
    totalEighths width 10000 = width * 8 := by
  have h0 : totalEighths width 0 = 0 := by
    unfold totalEighths
    simp
  have h1 : totalEighths width 10000 = width * 8 := by
    unfold totalEighths
    simp only [Nat.min_self]
    omega
  refine ⟨?_, ?_, h0, h1⟩
  · unfold fractionalBar
    rw [fractionalBarFill_sum, h0]
    simp
  · unfold fractionalBar
    rw [fractionalBarFill_sum, h1]
    simp

/-! ### Law II — Cumulative-Edge Stacked Bar (`stackedBar`) & `sparkLevel` -/

/-- Cumulative cell boundary edge for `cumBps` (`0..=10000`) over `width` cells. -/
def stackedEdge (width cumBps : Nat) : Nat :=
  ((min cumBps 10000) * width + 5000) / 10000

private theorem stackedEdge_le_width (width cumBps : Nat) :
    stackedEdge width cumBps ≤ width := by
  unfold stackedEdge
  have hm : min cumBps 10000 ≤ 10000 := Nat.min_le_right cumBps 10000
  have hmul : min cumBps 10000 * width ≤ 10000 * width := Nat.mul_le_mul_right width hm
  omega

private theorem stackedEdge_monotone (width c₁ c₂ : Nat) (hle : c₁ ≤ c₂) :
    stackedEdge width c₁ ≤ stackedEdge width c₂ := by
  unfold stackedEdge
  have hm : min c₁ 10000 ≤ min c₂ 10000 := by omega
  have hmul : min c₁ 10000 * width ≤ min c₂ 10000 * width := Nat.mul_le_mul_right width hm
  exact Nat.div_le_div_right (Nat.add_le_add_right hmul 5000)

private theorem stackedEdge_full (width : Nat) :
    stackedEdge width 10000 = width := by
  unfold stackedEdge
  simp only [Nat.min_self]
  omega

/-- Auxiliary cumulative-edge fold returning `(segmentWidths, finalEdge)`. -/
def stackedBarAux (width cumBps prevEdge : Nat) : List Nat → List Nat × Nat
  | [] => ([], prevEdge)
  | seg :: rest =>
    let nextCum := min (cumBps + seg) 10000
    let edge := stackedEdge width nextCum
    let delta := edge - prevEdge
    let (tail, finalEdge) := stackedBarAux width nextCum edge rest
    (delta :: tail, finalEdge)

/-- Per-segment cell widths matching `collet_tui::bars::stacked_bar_segments`. -/
def stackedBar (width : Nat) (segs : List Nat) : List Nat :=
  (stackedBarAux width 0 0 segs).1

/-- Unfilled hairline track cell count after all stacked segments. -/
def stackedBarTrack (width : Nat) (segs : List Nat) : Nat :=
  width - (stackedBarAux width 0 0 segs).2

private theorem stackedBarAux_spec (width cumBps : Nat) (segs : List Nat)
    (hcum : cumBps ≤ 10000) :
    let res := stackedBarAux width cumBps (stackedEdge width cumBps) segs
    res.1.length = segs.length ∧
    stackedEdge width cumBps + listSum res.1 = res.2 ∧
    res.2 = stackedEdge width (min (cumBps + listSum segs) 10000) := by
  induction segs generalizing cumBps with
  | nil =>
    simp [stackedBarAux, listSum, hcum]
  | cons seg rest ih =>
    unfold stackedBarAux
    dsimp only
    have hnext_le : min (cumBps + seg) 10000 ≤ 10000 := Nat.min_le_right _ _
    have hgrow : cumBps ≤ min (cumBps + seg) 10000 := by omega
    have hedge_mono : stackedEdge width cumBps ≤ stackedEdge width (min (cumBps + seg) 10000) :=
      stackedEdge_monotone width cumBps (min (cumBps + seg) 10000) hgrow
    have hih := ih (min (cumBps + seg) 10000) hnext_le
    rcases hih with ⟨hlen, hsum, hfinal⟩
    have hmin_assoc :
        min (min (cumBps + seg) 10000 + listSum rest) 10000 =
        min (cumBps + (seg + listSum rest)) 10000 := by
      omega
    refine ⟨by simp [hlen], ?_, ?_⟩
    · simp only [listSum]
      omega
    · rw [hfinal, hmin_assoc]
      rfl

/-- Law II.1: Stacked bar preserves segment count, exact width sum with track, and eighth bound. -/
theorem stackedBar_width_conservation (width : Nat) (segs : List Nat) :
    (stackedBar width segs).length = segs.length ∧
    listSum (stackedBar width segs) + stackedBarTrack width segs = width ∧
    8 * listSum (stackedBar width segs) ≤ width * 8 := by
  have hspec := stackedBarAux_spec width 0 segs (Nat.zero_le 10000)
  have h0 : stackedEdge width 0 = 0 := by unfold stackedEdge; simp
  rw [h0] at hspec
  rcases hspec with ⟨hlen, hsum, hfinal⟩
  have hle_w : (stackedBarAux width 0 0 segs).2 ≤ width := by
    rw [hfinal]
    exact stackedEdge_le_width width _
  unfold stackedBar stackedBarTrack
  refine ⟨hlen, ?_, ?_⟩ <;> omega

/-- Law II.2: Whenever segment basis points sum to at least 10,000, track is 0 (zero rounding drift). -/
theorem stackedBar_full_saturation (width : Nat) (segs : List Nat)
    (hfull : 10000 ≤ listSum segs) :
    listSum (stackedBar width segs) = width ∧ stackedBarTrack width segs = 0 := by
  have hspec := stackedBarAux_spec width 0 segs (Nat.zero_le 10000)
  have h0 : stackedEdge width 0 = 0 := by unfold stackedEdge; simp
  rw [h0] at hspec
  rcases hspec with ⟨_, hsum, hfinal⟩
  have hmin : min (0 + listSum segs) 10000 = 10000 := by omega
  rw [hmin, stackedEdge_full] at hfinal
  unfold stackedBar stackedBarTrack
  omega

/-- Quantize `bps` (`0..=10000`) to an 8-level sparkline height (`0..=7`). -/
def sparkLevel (bps : Nat) : Nat :=
  ((min bps 10000) * 7 + 5000) / 10000

/-- Law II.3: `sparkLevel` is monotone, bounded by `7`, and exact at `0` and `10000`. -/
theorem sparkLevel_bounded_and_monotone (bps₁ bps₂ : Nat) (hle : bps₁ ≤ bps₂) :
    sparkLevel bps₁ ≤ sparkLevel bps₂ ∧ sparkLevel bps₂ ≤ 7 ∧
    sparkLevel 0 = 0 ∧ sparkLevel 10000 = 7 := by
  unfold sparkLevel
  have hmono : ((min bps₁ 10000) * 7 + 5000) / 10000 ≤ ((min bps₂ 10000) * 7 + 5000) / 10000 := by
    apply Nat.div_le_div_right
    omega
  have hbound : ((min bps₂ 10000) * 7 + 5000) / 10000 ≤ 7 := by omega
  refine ⟨hmono, hbound, by decide, by decide⟩

/-! ### Law III — Whole-Chord Keycap Rail Budgeter (`fitKeycapRail`) -/

structure KeyChord where
  keyWidth : Nat
  labelWidth : Nat
  shortLabelWidth : Option Nat
  rank : Nat
  deriving Repr, DecidableEq

def KeyChord.fullChordWidth (c : KeyChord) : Nat :=
  c.keyWidth + 3 + c.labelWidth

def KeyChord.shortChordWidth (c : KeyChord) : Nat :=
  match c.shortLabelWidth with
  | some sw => c.keyWidth + 3 + sw
  | none => c.fullChordWidth

structure KeptChord where
  index : Nat
  useShort : Bool
  width : Nat
  deriving Repr, DecidableEq

structure KeycapPlan where
  kept : List KeptChord
  showRight : Bool
  showStamp : Bool
  deriving Repr, DecidableEq

def KeycapPlan.keptIndices (p : KeycapPlan) : List Nat :=
  p.kept.map KeptChord.index

def chordsTotalWidth (kept : List KeptChord) : Nat :=
  if kept.isEmpty then 0
  else listSum (kept.map KeptChord.width) + (kept.length - 1) * 2

def renderedRailWidth (stampW rightW : Nat) (plan : KeycapPlan) : Nat :=
  let cw := chordsTotalWidth plan.kept
  let leftW :=
    if plan.showStamp && stampW > 0 then
      stampW + (if plan.kept.isEmpty then 0 else 2) + cw
    else
      cw
  let rightBlock :=
    if plan.showRight && rightW > 0 then
      if leftW == 0 then rightW else rightW + 2
    else
      0
  leftW + rightBlock

def chordMatchesRank (maxRank : Option Nat) (r : Nat) : Bool :=
  match maxRank with
  | none => true
  | some limit => decide (r ≤ limit)

def collectChordsFrom (idx : Nat) (maxRank : Option Nat) (preferShort : Bool) :
    List KeyChord → List KeptChord
  | [] => []
  | c :: cs =>
    let rest := collectChordsFrom (idx + 1) maxRank preferShort cs
    if chordMatchesRank maxRank c.rank then
      let useShort := preferShort && c.shortLabelWidth.isSome
      let w := if useShort then c.shortChordWidth else c.fullChordWidth
      { index := idx, useShort := useShort, width := w } :: rest
    else
      rest

def maxRankOf : List KeyChord → Nat
  | [] => 0
  | c :: cs => max c.rank (maxRankOf cs)

def tryRankDrop (cols stampW rightW : Nat) (chords : List KeyChord) : Nat → Option KeycapPlan
  | 0 => none
  | r + 1 =>
    let cand : KeycapPlan := {
      kept := collectChordsFrom 0 (some r) true chords,
      showRight := rightW > 0,
      showStamp := stampW > 0,
    }
    if renderedRailWidth stampW rightW cand ≤ cols then
      some cand
    else
      tryRankDrop cols stampW rightW chords r

def greedyRank0PrefixAux (cols stampW : Nat) (idx : Nat) (acc : List KeptChord) :
    List KeyChord → List KeptChord
  | [] => acc
  | c :: cs =>
    if c.rank == 0 then
      let next := acc ++ [{ index := idx, useShort := c.shortLabelWidth.isSome, width := c.shortChordWidth }]
      let cand : KeycapPlan := { kept := next, showRight := false, showStamp := stampW > 0 }
      if renderedRailWidth stampW 0 cand ≤ cols then
        greedyRank0PrefixAux cols stampW (idx + 1) next cs
      else
        acc
    else
      greedyRank0PrefixAux cols stampW (idx + 1) acc cs

/-- Minimum columns required to display `stampW` plus all `rank == 0` chords in short form. -/
def rank0MinRequired (stampW : Nat) (chords : List KeyChord) : Nat :=
  renderedRailWidth stampW 0 {
    kept := collectChordsFrom 0 (some 0) true chords,
    showRight := false,
    showStamp := stampW > 0,
  }

/-- Whole-chord 5-rung keycap budgeter matching `collet_tui::chrome::fit_keycap_specs`. -/
def fitKeycapRail (cols stampW : Nat) (chords : List KeyChord) (rightW : Nat) : KeycapPlan :=
  let showStamp := stampW > 0
  let showRight := rightW > 0
  if stampW > cols then
    { kept := [], showRight := false, showStamp := false }
  else
    let r1 : KeycapPlan := { kept := collectChordsFrom 0 none false chords, showRight, showStamp }
    if renderedRailWidth stampW rightW r1 ≤ cols then
      r1
    else
      let r2 : KeycapPlan := { kept := collectChordsFrom 0 none true chords, showRight, showStamp }
      if renderedRailWidth stampW rightW r2 ≤ cols then
        r2
      else
        match tryRankDrop cols stampW rightW chords (maxRankOf chords) with
        | some p => p
        | none =>
          let r4 : KeycapPlan := {
            kept := collectChordsFrom 0 (some 0) true chords,
            showRight := false,
            showStamp,
          }
          if renderedRailWidth stampW rightW r4 ≤ cols then
            r4
          else
            {
              kept := greedyRank0PrefixAux cols stampW 0 [] chords,
              showRight := false,
              showStamp,
            }

private theorem renderedRailWidth_showRight_false (stampW rightW : Nat)
    (kept : List KeptChord) (showStamp : Bool) :
    renderedRailWidth stampW rightW { kept, showRight := false, showStamp } =
    renderedRailWidth stampW 0 { kept, showRight := false, showStamp } := by
  simp [renderedRailWidth]

private theorem tryRankDrop_fits (cols stampW rightW : Nat) (chords : List KeyChord)
    (r : Nat) (p : KeycapPlan) (h : tryRankDrop cols stampW rightW chords r = some p) :
    renderedRailWidth stampW rightW p ≤ cols := by
  induction r with
  | zero => simp [tryRankDrop] at h
  | succ k ih =>
    unfold tryRankDrop at h
    dsimp only at h
    split at h
    · simp only [Option.some.injEq] at h
      subst h
      assumption
    · exact ih h

private theorem greedyRank0PrefixAux_fits (cols stampW idx : Nat)
    (acc : List KeptChord) (chords : List KeyChord)
    (hacc : renderedRailWidth stampW 0 { kept := acc, showRight := false, showStamp := stampW > 0 } ≤ cols) :
    renderedRailWidth stampW 0
      { kept := greedyRank0PrefixAux cols stampW idx acc chords,
        showRight := false,
        showStamp := stampW > 0 } ≤ cols := by
  induction chords generalizing idx acc with
  | nil => exact hacc
  | cons c cs ih =>
    unfold greedyRank0PrefixAux
    split
    · dsimp only
      split
      · exact ih (idx + 1) _ ‹_›
      · exact hacc
    · exact ih (idx + 1) acc hacc

/-- Law III.1: Rendered keycap rail width never exceeds `cols`. -/
theorem keycapRail_fits_within_cols (cols stampW rightW : Nat) (chords : List KeyChord) :
    renderedRailWidth stampW rightW (fitKeycapRail cols stampW chords rightW) ≤ cols := by
  unfold fitKeycapRail
  dsimp only
  split
  · simp [renderedRailWidth, chordsTotalWidth]
  · rename_i hst
    have hst_le : stampW ≤ cols := by omega
    split
    · assumption
    · split
      · assumption
      · cases hdrop : tryRankDrop cols stampW rightW chords (maxRankOf chords) with
        | some p =>
          simp only
          exact tryRankDrop_fits cols stampW rightW chords (maxRankOf chords) p hdrop
        | none =>
          simp only
          split
          · assumption
          · rw [renderedRailWidth_showRight_false]
            apply greedyRank0PrefixAux_fits cols stampW 0 [] chords
            simp only [renderedRailWidth, chordsTotalWidth, List.isEmpty_nil, ↓reduceIte,
              Bool.false_and, Bool.false_eq_true, Nat.add_zero]
            split <;> omega

private def WholeChordFrom (chords : List KeyChord) (kc : KeptChord) : Prop :=
  ∃ src ∈ chords,
    kc.width = src.fullChordWidth ∨
    (∃ sw, src.shortLabelWidth = some sw ∧ kc.width = src.keyWidth + 3 + sw)

private theorem chord_width_whole (c : KeyChord) (useShort : Bool)
    (hshort : useShort = true → c.shortLabelWidth.isSome = true) :
    let w := if useShort then c.shortChordWidth else c.fullChordWidth
    w = c.fullChordWidth ∨ (∃ sw, c.shortLabelWidth = some sw ∧ w = c.keyWidth + 3 + sw) := by
  cases useShort with
  | false => exact Or.inl rfl
  | true =>
    have hs := hshort rfl
    cases hopt : c.shortLabelWidth with
    | none => simp [hopt] at hs
    | some sw =>
      right
      refine ⟨sw, rfl, ?_⟩
      simp [KeyChord.shortChordWidth, hopt]

private theorem collectChordsFrom_whole (idx : Nat) (maxRank : Option Nat) (preferShort : Bool)
    (chords : List KeyChord) :
    ∀ kc ∈ collectChordsFrom idx maxRank preferShort chords, WholeChordFrom chords kc := by
  induction chords generalizing idx with
  | nil =>
    intro kc hmem
    simp [collectChordsFrom] at hmem
  | cons c cs ih =>
    intro kc hmem
    unfold collectChordsFrom at hmem
    dsimp only at hmem
    split at hmem
    · simp only [List.mem_cons] at hmem
      cases hmem with
      | inl heq =>
        subst heq
        refine ⟨c, List.mem_cons_self .., ?_⟩
        apply chord_width_whole c (preferShort && c.shortLabelWidth.isSome)
        intro h
        simp only [Bool.and_eq_true] at h
        exact h.2
      | inr htail =>
        rcases ih (idx + 1) kc htail with ⟨src, hsrc, hw⟩
        exact ⟨src, List.mem_cons_of_mem c hsrc, hw⟩
    · rcases ih (idx + 1) kc hmem with ⟨src, hsrc, hw⟩
      exact ⟨src, List.mem_cons_of_mem c hsrc, hw⟩

private theorem tryRankDrop_whole (cols stampW rightW : Nat) (chords : List KeyChord)
    (r : Nat) (p : KeycapPlan) (h : tryRankDrop cols stampW rightW chords r = some p) :
    ∀ kc ∈ p.kept, WholeChordFrom chords kc := by
  induction r with
  | zero => simp [tryRankDrop] at h
  | succ k ih =>
    unfold tryRankDrop at h
    dsimp only at h
    split at h
    · simp only [Option.some.injEq] at h
      subst h
      exact collectChordsFrom_whole 0 (some k) true chords
    · exact ih h

private theorem greedyRank0Prefix_whole (cols stampW idx : Nat) (allChords : List KeyChord)
    (acc : List KeptChord) (rest : List KeyChord)
    (hsub : ∀ x ∈ rest, x ∈ allChords)
    (hacc : ∀ kc ∈ acc, WholeChordFrom allChords kc) :
    ∀ kc ∈ greedyRank0PrefixAux cols stampW idx acc rest, WholeChordFrom allChords kc := by
  induction rest generalizing idx acc with
  | nil => exact hacc
  | cons c cs ih =>
    unfold greedyRank0PrefixAux
    have hc_in : c ∈ allChords := hsub c (List.mem_cons_self ..)
    have hcs_sub : ∀ x ∈ cs, x ∈ allChords := fun x hx => hsub x (List.mem_cons_of_mem c hx)
    split
    · dsimp only
      split
      · apply ih (idx + 1) _ hcs_sub
        intro kc hkc
        rw [List.mem_append] at hkc
        cases hkc with
        | inl hl => exact hacc kc hl
        | inr hr =>
          simp only [List.mem_singleton] at hr
          subst hr
          refine ⟨c, hc_in, ?_⟩
          cases hopt : c.shortLabelWidth with
          | none =>
            left
            simp [KeyChord.shortChordWidth, hopt]
          | some sw =>
            right
            refine ⟨sw, rfl, ?_⟩
            simp [KeyChord.shortChordWidth, hopt]
      · exact hacc
    · exact ih (idx + 1) acc hcs_sub hacc

/-- Law III.2: Every kept chord is retained whole (either full label or declared short label). -/
theorem keycapRail_whole_chords_only (cols stampW rightW : Nat) (chords : List KeyChord) :
    ∀ c ∈ (fitKeycapRail cols stampW chords rightW).kept,
      ∃ src ∈ chords,
        c.width = src.fullChordWidth ∨
        (∃ sw, src.shortLabelWidth = some sw ∧ c.width = src.keyWidth + 3 + sw) := by
  unfold fitKeycapRail
  dsimp only
  split
  · intro c hc; simp at hc
  · split
    · exact collectChordsFrom_whole 0 none false chords
    · split
      · exact collectChordsFrom_whole 0 none true chords
      · cases hdrop : tryRankDrop cols stampW rightW chords (maxRankOf chords) with
        | some p =>
          simp only
          exact tryRankDrop_whole cols stampW rightW chords (maxRankOf chords) p hdrop
        | none =>
          simp only
          split
          · exact collectChordsFrom_whole 0 (some 0) true chords
          · exact greedyRank0Prefix_whole cols stampW 0 chords [] chords
              (fun _ h => h) (fun _ h => by simp at h)

private theorem chordMatchesRank_zero (maxRank : Option Nat) :
    chordMatchesRank maxRank 0 = true := by
  cases maxRank with
  | none => rfl
  | some limit => simp [chordMatchesRank]

private theorem collectChordsFrom_preserves_rank0 (idx : Nat) (maxRank : Option Nat)
    (preferShort : Bool) (chords : List KeyChord) :
    ∀ i (hi : i < chords.length), chords[i].rank = 0 →
      (idx + i) ∈ (collectChordsFrom idx maxRank preferShort chords).map KeptChord.index := by
  induction chords generalizing idx with
  | nil =>
    intro i hi
    cases hi
  | cons c cs ih =>
    intro i hi hrank
    unfold collectChordsFrom
    dsimp only
    cases i with
    | zero =>
      simp only [List.getElem_cons_zero] at hrank
      rw [hrank, chordMatchesRank_zero]
      simp
    | succ k =>
      have hk : k < cs.length := Nat.lt_of_succ_lt_succ hi
      simp only [List.getElem_cons_succ] at hrank
      have hrec := ih (idx + 1) k hk hrank
      have heq : idx + (k + 1) = idx + 1 + k := by omega
      rw [heq]
      split
      · simp [hrec]
      · exact hrec

private theorem tryRankDrop_preserves_rank0 (cols stampW rightW : Nat) (chords : List KeyChord)
    (r : Nat) (p : KeycapPlan) (h : tryRankDrop cols stampW rightW chords r = some p) :
    ∀ i (hi : i < chords.length), chords[i].rank = 0 → i ∈ p.keptIndices := by
  induction r with
  | zero => simp [tryRankDrop] at h
  | succ k ih =>
    unfold tryRankDrop at h
    dsimp only at h
    split at h
    · simp only [Option.some.injEq] at h
      subst h
      intro i hi hrank
      have := collectChordsFrom_preserves_rank0 0 (some k) true chords i hi hrank
      simpa [KeycapPlan.keptIndices] using this
    · exact ih h

private theorem stampW_le_rank0MinRequired (stampW : Nat) (chords : List KeyChord) :
    stampW ≤ rank0MinRequired stampW chords := by
  unfold rank0MinRequired renderedRailWidth
  dsimp only
  by_cases hs : stampW > 0
  · simp only [decide_eq_true hs, Bool.and_self, ↓reduceIte]
    omega
  · omega

/-- Law III.3: Whenever `rank0MinRequired stampW chords ≤ cols`, every `rank == 0` chord survives. -/
theorem keycapRail_preserves_rank0 (cols stampW rightW : Nat) (chords : List KeyChord)
    (hfit : rank0MinRequired stampW chords ≤ cols) :
    ∀ i (hi : i < chords.length), chords[i].rank = 0 →
      i ∈ (fitKeycapRail cols stampW chords rightW).keptIndices := by
  have hst : stampW ≤ cols := Nat.le_trans (stampW_le_rank0MinRequired stampW chords) hfit
  have hnotgt : ¬ (stampW > cols) := by omega
  unfold fitKeycapRail
  dsimp only
  simp only [hnotgt, ↓reduceIte]
  split
  · intro i hi hrank
    simpa [KeycapPlan.keptIndices] using collectChordsFrom_preserves_rank0 0 none false chords i hi hrank
  · split
    · intro i hi hrank
      simpa [KeycapPlan.keptIndices] using collectChordsFrom_preserves_rank0 0 none true chords i hi hrank
    · cases hdrop : tryRankDrop cols stampW rightW chords (maxRankOf chords) with
      | some p => exact tryRankDrop_preserves_rank0 cols stampW rightW chords (maxRankOf chords) p hdrop
      | none =>
        dsimp only
        have hr4 : renderedRailWidth stampW rightW
            { kept := collectChordsFrom 0 (some 0) true chords,
              showRight := false,
              showStamp := stampW > 0 } ≤ cols := by
          rw [renderedRailWidth_showRight_false]
          exact hfit
        simp only [hr4, ↓reduceIte]
        intro i hi hrank
        simpa [KeycapPlan.keptIndices] using collectChordsFrom_preserves_rank0 0 (some 0) true chords i hi hrank

/-! ### Law IV — Aligned Table Columns (`layoutAlignedColumns` & `placeAlignedCell`) -/

structure ColSpan where
  start : Nat
  len : Nat
  deriving Repr, DecidableEq

inductive ColumnAlign where
  | left
  | right
  deriving Repr, DecidableEq

def spansFromWidths (x gutter : Nat) : List Nat → List ColSpan
  | [] => []
  | w :: ws => { start := x, len := w } :: spansFromWidths (x + w + gutter) gutter ws

/-- Disjoint column spans with mandatory `>= 2`-cell gutter matching `collet_tui::table::layout_aligned_columns`. -/
def layoutAlignedColumns (specs : List ColumnSpec) (cols leftPad rawGutter : Nat) : List ColSpan :=
  if specs.isEmpty then []
  else
    let gutter := max rawGutter 2
    let widths := apportionTable specs (cols - leftPad) gutter
    spansFromWidths leftPad gutter widths

/-- Place a cell of width `contentW` inside `span` matching `collet_tui::table::place_aligned_cell`. -/
def placeAlignedCell (span : ColSpan) (align : ColumnAlign) (contentW : Nat) : ColSpan :=
  let w := min contentW span.len
  if align == .left then
    { start := span.start, len := w }
  else
    { start := span.start + (span.len - w), len := w }

private theorem spansFromWidths_length (x gutter : Nat) (ws : List Nat) :
    (spansFromWidths x gutter ws).length = ws.length := by
  induction ws generalizing x with
  | nil => rfl
  | cons w rest ih => simp [spansFromWidths, ih]

private theorem spansFromWidths_start_ge (x gutter : Nat) (ws : List Nat) :
    ∀ i (hi : i < (spansFromWidths x gutter ws).length),
      x ≤ (spansFromWidths x gutter ws)[i].start := by
  induction ws generalizing x with
  | nil =>
    intro i hi; cases hi
  | cons w rest ih =>
    intro i hi
    cases i with
    | zero => simp [spansFromWidths]
    | succ k =>
      have hk : k < (spansFromWidths (x + w + gutter) gutter rest).length := by
        simp only [spansFromWidths, List.length_cons] at hi
        omega
      have hrec := ih (x + w + gutter) k hk
      simp only [spansFromWidths, List.getElem_cons_succ]
      omega

private theorem spansFromWidths_end_le (x gutter : Nat) (ws : List Nat) :
    ∀ i (hi : i < (spansFromWidths x gutter ws).length),
      (spansFromWidths x gutter ws)[i].start + (spansFromWidths x gutter ws)[i].len ≤
      x + listSum ws + totalGutters ws.length gutter := by
  induction ws generalizing x with
  | nil =>
    intro i hi; cases hi
  | cons w rest ih =>
    intro i hi
    cases i with
    | zero =>
      simp only [spansFromWidths, List.getElem_cons_zero, listSum, totalGutters]
      omega
    | succ k =>
      have hk : k < (spansFromWidths (x + w + gutter) gutter rest).length := by
        simp only [spansFromWidths, List.length_cons] at hi
        omega
      have hrec := ih (x + w + gutter) k hk
      have hrest_pos : 1 ≤ rest.length := by
        rw [spansFromWidths_length] at hk
        omega
      have htg : gutter + totalGutters rest.length gutter = totalGutters (rest.length + 1) gutter := by
        unfold totalGutters
        have h1 : rest.length + 1 - 1 = rest.length := by omega
        have h2 : 1 + (rest.length - 1) = rest.length := by omega
        rw [h1]
        calc
          gutter + (rest.length - 1) * gutter = 1 * gutter + (rest.length - 1) * gutter := by rw [Nat.one_mul]
          _ = (1 + (rest.length - 1)) * gutter := (Nat.add_mul 1 (rest.length - 1) gutter).symm
          _ = rest.length * gutter := by rw [h2]
      simp only [spansFromWidths, List.getElem_cons_succ, listSum, List.length_cons]
      omega

private theorem spansFromWidths_adjacent_gap (x gutter : Nat) (ws : List Nat) :
    ∀ i (hi : i + 1 < (spansFromWidths x gutter ws).length),
      (spansFromWidths x gutter ws)[i].start + (spansFromWidths x gutter ws)[i].len + gutter =
      (spansFromWidths x gutter ws)[i + 1].start := by
  induction ws generalizing x with
  | nil =>
    intro i hi; cases hi
  | cons w rest ih =>
    intro i hi
    cases i with
    | zero =>
      cases rest with
      | nil => simp [spansFromWidths] at hi
      | cons w2 rest2 => simp [spansFromWidths]
    | succ k =>
      have hk : k + 1 < (spansFromWidths (x + w + gutter) gutter rest).length := by
        simp only [spansFromWidths, List.length_cons] at hi
        omega
      simpa [spansFromWidths] using ih (x + w + gutter) k hk

private theorem spansFromWidths_ordered_gap (x gutter : Nat) (ws : List Nat) :
    ∀ i j (hi : i < (spansFromWidths x gutter ws).length)
          (hj : j < (spansFromWidths x gutter ws).length),
      i < j →
      (spansFromWidths x gutter ws)[i].start + (spansFromWidths x gutter ws)[i].len + gutter ≤
      (spansFromWidths x gutter ws)[j].start := by
  induction ws generalizing x with
  | nil =>
    intro i j hi; cases hi
  | cons w rest ih =>
    intro i j hi hj hlt
    cases j with
    | zero => omega
    | succ j' =>
      have hj' : j' < (spansFromWidths (x + w + gutter) gutter rest).length := by
        simp only [spansFromWidths, List.length_cons] at hj
        omega
      cases i with
      | zero =>
        have hge := spansFromWidths_start_ge (x + w + gutter) gutter rest j' hj'
        simp only [spansFromWidths, List.getElem_cons_zero, List.getElem_cons_succ]
        exact hge
      | succ i' =>
        have hi' : i' < (spansFromWidths (x + w + gutter) gutter rest).length := by
          simp only [spansFromWidths, List.length_cons] at hi
          omega
        simpa [spansFromWidths] using ih (x + w + gutter) i' j' hi' hj' (by omega)

/-- Law IV.1: Every column span stays in bounds `[leftPad, cols]` and pairwise disjoint by `>= 2` cols. -/
theorem alignedColumns_disjoint_and_in_bounds (specs : List ColumnSpec)
    (cols leftPad rawGutter : Nat)
    (hpad : leftPad + totalGutters specs.length (max rawGutter 2) ≤ cols) :
    let spans := layoutAlignedColumns specs cols leftPad rawGutter
    spans.length = specs.length ∧
    (∀ i (hi : i < spans.length), spans[i].start + spans[i].len ≤ cols) ∧
    (∀ i j (hi : i < spans.length) (hj : j < spans.length), i < j →
      spans[i].start + spans[i].len + 2 ≤ spans[j].start) := by
  dsimp only
  unfold layoutAlignedColumns
  split
  · rename_i he
    cases specs with
    | nil =>
      refine ⟨rfl, ?_, ?_⟩
      · intro _ hi; cases hi
      · intro _ _ hi; cases hi
    | cons _ _ => simp at he
  · dsimp only
    have hlen_ws : (apportionTable specs (cols - leftPad) (max rawGutter 2)).length = specs.length :=
      apportionTable_length specs (cols - leftPad) (max rawGutter 2)
    have hsum_ws : listSum (apportionTable specs (cols - leftPad) (max rawGutter 2)) ≤
        (cols - leftPad) - totalGutters specs.length (max rawGutter 2) :=
      apportionTable_sum_le_avail specs (cols - leftPad) (max rawGutter 2)
    refine ⟨?_, ?_, ?_⟩
    · exact (spansFromWidths_length leftPad (max rawGutter 2)
        (apportionTable specs (cols - leftPad) (max rawGutter 2))).trans hlen_ws
    · intro i hi
      have hend := spansFromWidths_end_le leftPad (max rawGutter 2)
        (apportionTable specs (cols - leftPad) (max rawGutter 2)) i hi
      rw [hlen_ws] at hend
      omega
    · intro i j hi hj hlt
      have hgap := spansFromWidths_ordered_gap leftPad (max rawGutter 2)
        (apportionTable specs (cols - leftPad) (max rawGutter 2)) i j hi hj hlt
      have hg2 : 2 ≤ max rawGutter 2 := Nat.le_max_right rawGutter 2
      omega

/-- Law IV.2: Adjacent columns are separated by exactly `max rawGutter 2` blank gutter cells. -/
theorem alignedColumns_gutter_separation (specs : List ColumnSpec)
    (cols leftPad rawGutter : Nat) :
    let spans := layoutAlignedColumns specs cols leftPad rawGutter
    ∀ i (hi : i + 1 < spans.length),
      spans[i].start + spans[i].len + max rawGutter 2 = spans[i + 1].start := by
  dsimp only
  unfold layoutAlignedColumns
  split
  · intro _ hi; cases hi
  · dsimp only
    exact spansFromWidths_adjacent_gap leftPad (max rawGutter 2)
      (apportionTable specs (cols - leftPad) (max rawGutter 2))

/-- Law IV.3: Right-aligned headers and values terminate on the identical right-edge column. -/
theorem alignedColumns_right_edge_invariant (span : ColSpan) (hdrW valW : Nat)
    (_hspan : 0 < span.len) (_hhdr : 1 ≤ hdrW) (_hval : 1 ≤ valW) :
    let hdrPlace := placeAlignedCell span .right hdrW
    let valPlace := placeAlignedCell span .right valW
    hdrPlace.start + hdrPlace.len = span.start + span.len ∧
    valPlace.start + valPlace.len = span.start + span.len := by
  unfold placeAlignedCell
  simp only [reduceCtorEq, beq_iff_eq, ↓reduceIte]
  omega

/-! ### Law V — Responsive Split Dock Partition (`resolveSplitDock`) -/

inductive DockSide where
  | left
  | right
  deriving Repr, DecidableEq

inductive DockLayout where
  | collapsed (primary : ColSpan)
  | split (primary : ColSpan) (dividerCol : Nat) (dock : ColSpan)
  deriving Repr, DecidableEq

/-- Responsive split dock solver matching `collet_tui::dock::resolve_split_dock`. -/
def resolveSplitDock (cols minTotal dockCols : Nat) (side : DockSide) : DockLayout :=
  if cols < minTotal || dockCols == 0 || dockCols + 2 > cols then
    .collapsed { start := 0, len := cols }
  else
    let primaryLen := cols - dockCols - 1
    match side with
    | .right =>
      .split { start := 0, len := primaryLen } primaryLen { start := primaryLen + 1, len := dockCols }
    | .left =>
      .split { start := dockCols + 1, len := primaryLen } dockCols { start := 0, len := dockCols }

/-- Law V.1: `resolveSplitDock` partitions `cols` exactly with 1-cell divider or collapses to full width. -/
theorem splitDock_partition_exact (cols minTotal dockCols : Nat) (side : DockSide) :
    match resolveSplitDock cols minTotal dockCols side with
    | .collapsed p => p.start = 0 ∧ p.len = cols
    | .split p div d =>
      p.len + 1 + d.len = cols ∧
      d.len = dockCols ∧
      minTotal ≤ cols ∧
      (side = .right → p.start = 0 ∧ div = p.len ∧ d.start = p.len + 1) ∧
      (side = .left  → d.start = 0 ∧ div = d.len ∧ p.start = d.len + 1) := by
  unfold resolveSplitDock
  by_cases hcond : (cols < minTotal || dockCols == 0 || dockCols + 2 > cols) = true
  · simp [hcond]
  · simp only [hcond]
    have hnot : ¬ (cols < minTotal) ∧ dockCols ≠ 0 ∧ ¬ (dockCols + 2 > cols) := by
      simp only [Bool.or_eq_true, decide_eq_true_eq, beq_iff_eq] at hcond
      omega
    cases side <;> simp <;> omega

/-- Law V.2: Whenever split, both panes are non-empty, in bounds, and strictly disjoint across `div`. -/
theorem splitDock_disjoint_and_min_preserved (cols minTotal dockCols : Nat) (side : DockSide) :
    match resolveSplitDock cols minTotal dockCols side with
    | .collapsed p => p.start + p.len = cols
    | .split p div d =>
      1 ≤ p.len ∧ 1 ≤ d.len ∧
      p.start + p.len ≤ cols ∧ d.start + d.len ≤ cols ∧ div < cols ∧
      (p.start + p.len ≤ div ∨ div + 1 ≤ p.start) ∧
      (d.start + d.len ≤ div ∨ div + 1 ≤ d.start) := by
  unfold resolveSplitDock
  by_cases hcond : (cols < minTotal || dockCols == 0 || dockCols + 2 > cols) = true
  · simp [hcond]
  · simp only [hcond]
    have hnot : ¬ (cols < minTotal) ∧ dockCols ≠ 0 ∧ ¬ (dockCols + 2 > cols) := by
      simp only [Bool.or_eq_true, decide_eq_true_eq, beq_iff_eq] at hcond
      omega
    cases side <;> simp <;> omega

/-! ### Law VI — Inline Overlay Stale-Tail Elimination & Cursor Restoration (`#31`) -/

structure OverlayState where
  screen : List Char
  cursorCol : Nat
  prevTotal : Nat
  deriving Repr, DecidableEq

structure OverlayEditStep where
  rlBuf : List Char
  ghost : List Char
  cursorCol : Nat
  deriving Repr, DecidableEq

/-- Canonical visible characters after the prompt caret (`rlBuf ++ ghost`). -/
def paintExpected (rlBuf ghost : List Char) : List Char :=
  rlBuf ++ ghost

/-- Readline's partial incremental redraw (overwrites `[0, nextRl.length)`, leaving trailing
ghost cells beyond `nextRl.length` stranded when `nextRl` grows shorter than `prevTotal`). -/
def readlineRedraw (_prevRl nextRl screen : List Char) : List Char :=
  nextRl ++ screen.drop nextRl.length

/-- Synchronized `InlineOverlay` delta step matching `collet_tui::overlay::InlineOverlayState`. -/
def applyInlineOverlay (screen : List Char) (prevTotal : Nat)
    (nextRl nextGhost : List Char) (cursorCol : Nat) : OverlayState :=
  let nextTotal := nextRl.length + nextGhost.length
  let overwritten := nextRl ++ nextGhost ++ screen.drop nextTotal
  let finalScreen :=
    if nextTotal < prevTotal || !nextGhost.isEmpty then
      overwritten.take nextTotal
    else
      overwritten
  let clampedCur := if cursorCol ≤ nextRl.length then cursorCol else nextRl.length
  { screen := finalScreen, cursorCol := clampedCur, prevTotal := nextTotal }

structure OverlayTraceResult where
  screen : List Char
  cursorCol : Nat
  prevTotal : Nat
  lastRl : List Char
  lastGhost : List Char
  lastCursor : Nat
  deriving Repr, DecidableEq

def stepOverlayTrace (acc : OverlayTraceResult) (s : OverlayEditStep) : OverlayTraceResult :=
  let screen₁ := readlineRedraw acc.lastRl s.rlBuf acc.screen
  let st' := applyInlineOverlay screen₁ acc.prevTotal s.rlBuf s.ghost s.cursorCol
  {
    screen := st'.screen,
    cursorCol := st'.cursorCol,
    prevTotal := st'.prevTotal,
    lastRl := s.rlBuf,
    lastGhost := s.ghost,
    lastCursor := s.cursorCol,
  }

def runOverlayTrace (steps : List OverlayEditStep) : OverlayTraceResult :=
  steps.foldl stepOverlayTrace {
    screen := [],
    cursorCol := 0,
    prevTotal := 0,
    lastRl := [],
    lastGhost := [],
    lastCursor := 0,
  }

/-- Law VI.1: `applyInlineOverlay` eliminates all stale Readline/ghost tail glyphs (`#31`). -/
theorem overlayDiff_clears_stale_tail
    (prevRl prevGhost nextRl nextGhost : List Char) (cursorCol : Nat)
    (hcur : cursorCol ≤ nextRl.length) :
    let screen₀ := paintExpected prevRl prevGhost
    let prevTotal := prevRl.length + prevGhost.length
    let screen₁ := readlineRedraw prevRl nextRl screen₀
    let st' := applyInlineOverlay screen₁ prevTotal nextRl nextGhost cursorCol
    st'.screen = paintExpected nextRl nextGhost ∧
    st'.cursorCol = cursorCol ∧
    st'.prevTotal = nextRl.length + nextGhost.length := by
  dsimp only [paintExpected, readlineRedraw, applyInlineOverlay]
  refine ⟨?_, ?_, rfl⟩
  · split
    · rw [List.take_left' (by simp)]
    · rename_i hnot
      simp only [Bool.or_eq_true, decide_eq_true_eq, Bool.not_eq_true',
        List.isEmpty_eq_false_iff, not_or] at hnot
      have hge : prevRl.length + prevGhost.length ≤ nextRl.length + nextGhost.length := by omega
      have hng : nextGhost = [] := by
        cases nextGhost with
        | nil => rfl
        | cons _ _ => exact absurd (by simp) hnot.2
      subst hng
      simp only [List.length_nil] at hge ⊢
      have hlen : (nextRl ++ (prevRl ++ prevGhost).drop nextRl.length).length ≤ nextRl.length + 0 := by
        simp only [List.length_append, List.length_drop]
        omega
      rw [List.drop_eq_nil_of_le hlen, List.append_nil]
  · split <;> omega

/-- Law VI.2: Cursor restoration recovers exact `cursorCol` whenever `cursorCol ≤ nextRl.length`. -/
theorem overlayDiff_cursor_exact
    (screen : List Char) (prevTotal : Nat)
    (nextRl nextGhost : List Char) (cursorCol : Nat)
    (hcur : cursorCol ≤ nextRl.length) :
    (applyInlineOverlay screen prevTotal nextRl nextGhost cursorCol).cursorCol = cursorCol := by
  unfold applyInlineOverlay
  dsimp only
  simp [hcur]

private theorem foldl_stepOverlayTrace_sound (steps : List OverlayEditStep)
    (init : OverlayTraceResult)
    (hinit_scr : init.screen = paintExpected init.lastRl init.lastGhost)
    (hinit_prev : init.prevTotal = init.lastRl.length + init.lastGhost.length)
    (hinit_cur : init.cursorCol = init.lastCursor)
    (hvalid : ∀ s ∈ steps, s.cursorCol ≤ s.rlBuf.length) :
    let final := steps.foldl stepOverlayTrace init
    final.screen = paintExpected final.lastRl final.lastGhost ∧
    final.cursorCol = final.lastCursor ∧
    final.prevTotal = final.lastRl.length + final.lastGhost.length := by
  induction steps generalizing init with
  | nil => exact ⟨hinit_scr, hinit_cur, hinit_prev⟩
  | cons s rest ih =>
    have hs : s.cursorCol ≤ s.rlBuf.length := hvalid s (List.mem_cons_self ..)
    have hrest : ∀ x ∈ rest, x.cursorCol ≤ x.rlBuf.length :=
      fun x hx => hvalid x (List.mem_cons_of_mem s hx)
    have hstep := overlayDiff_clears_stale_tail init.lastRl init.lastGhost s.rlBuf s.ghost s.cursorCol hs
    rw [← hinit_scr, ← hinit_prev] at hstep
    apply ih (stepOverlayTrace init s)
    · exact hstep.1
    · exact hstep.2.2
    · exact hstep.2.1
    · exact hrest

/-- Law VI.3: Arbitrary multi-step edit traces leave zero stale glyphs and exact cursor position. -/
theorem overlayDiff_trace_sound (steps : List OverlayEditStep)
    (hvalid : ∀ s ∈ steps, s.cursorCol ≤ s.rlBuf.length) :
    let final := runOverlayTrace steps
    final.screen = paintExpected final.lastRl final.lastGhost ∧
    final.cursorCol = final.lastCursor := by
  have h := foldl_stepOverlayTrace_sound steps
    { screen := [], cursorCol := 0, prevTotal := 0, lastRl := [], lastGhost := [], lastCursor := 0 }
    rfl rfl rfl hvalid
  exact ⟨h.1, h.2.1⟩

/-! ### Law VII — Sanzo Wada Palette Integer WCAG & `type_name ≠ focus` Soundness -/

structure WadaPalette where
  ground : Collet.Term.Rgb
  surface : Collet.Term.Rgb
  cursorline : Collet.Term.Rgb
  raised : Collet.Term.Rgb
  selection : Collet.Term.Rgb
  pair : Collet.Term.Rgb
  flash : Collet.Term.Rgb
  ink : Collet.Term.Rgb
  secondary : Collet.Term.Rgb
  muted : Collet.Term.Rgb
  focus : Collet.Term.Rgb
  ok : Collet.Term.Rgb
  info : Collet.Term.Rgb
  warn : Collet.Term.Rgb
  danger : Collet.Term.Rgb
  onFocus : Collet.Term.Rgb
  onDanger : Collet.Term.Rgb
  modeInsert : Collet.Term.Rgb
  modeVisual : Collet.Term.Rgb
  modePending : Collet.Term.Rgb
  synKeyword : Collet.Term.Rgb
  synString : Collet.Term.Rgb
  synType : Collet.Term.Rgb
  synFunc : Collet.Term.Rgb
  synConst : Collet.Term.Rgb
  synComment : Collet.Term.Rgb
  synOp : Collet.Term.Rgb
  deriving Repr, DecidableEq

def WadaPalette.primaryAndSyntaxInks (p : WadaPalette) : List Collet.Term.Rgb :=
  [p.ink, p.secondary, p.focus, p.ok, p.info, p.warn, p.danger,
   p.synKeyword, p.synString, p.synType, p.synFunc, p.synConst, p.synOp]

def allContrastAtLeast (lum : Collet.Term.Rgb → Nat) (bg : Collet.Term.Rgb)
    (minX100 : Nat) (fgs : List Collet.Term.Rgb) : Bool :=
  fgs.all fun fg => decide (minX100 ≤ Collet.Term.wcagContrastFromLum (lum bg) (lum fg))

def surfaceChecksOk (lum : Collet.Term.Rgb → Nat) (p : WadaPalette) (bg : Collet.Term.Rgb) : Bool :=
  allContrastAtLeast lum bg 450 p.primaryAndSyntaxInks &&
  decide (300 ≤ Collet.Term.wcagContrastFromLum (lum bg) (lum p.muted)) &&
  decide (300 ≤ Collet.Term.wcagContrastFromLum (lum bg) (lum p.synComment))

/-- Integer WCAG palette auditor matching `collet_term::contrast::wada_palette_audit`. -/
def wadaPaletteAudit (lum : Collet.Term.Rgb → Nat) (p : WadaPalette) : Bool :=
  decide (p.synType ≠ p.focus) &&
  [p.ground, p.surface, p.cursorline].all (surfaceChecksOk lum p) &&
  decide (450 ≤ Collet.Term.wcagContrastFromLum (lum p.raised) (lum p.focus)) &&
  [p.focus, p.modeInsert, p.modeVisual, p.modePending].all
    (fun chipBg => decide (450 ≤ Collet.Term.wcagContrastFromLum (lum chipBg) (lum p.onFocus))) &&
  decide (450 ≤ Collet.Term.wcagContrastFromLum (lum p.danger) (lum p.onDanger)) &&
  [p.selection, p.pair, p.flash].all
    (fun washBg => decide (450 ≤ Collet.Term.wcagContrastFromLum (lum washBg) (lum p.ink)))

/-- Law VII: Acceptance by `wadaPaletteAudit` guarantees `synType ≠ focus` and every
WCAG 2.1 contrast obligation across planes, accents, syntax, mode chips, and washes. -/
theorem wadaPaletteAudit_sound (lum : Collet.Term.Rgb → Nat) (p : WadaPalette)
    (haudit : wadaPaletteAudit lum p = true) :
    p.synType ≠ p.focus ∧
    (∀ bg ∈ [p.ground, p.surface, p.cursorline],
      (∀ fg ∈ p.primaryAndSyntaxInks, 450 ≤ Collet.Term.wcagContrastFromLum (lum bg) (lum fg)) ∧
      300 ≤ Collet.Term.wcagContrastFromLum (lum bg) (lum p.muted) ∧
      300 ≤ Collet.Term.wcagContrastFromLum (lum bg) (lum p.synComment)) ∧
    450 ≤ Collet.Term.wcagContrastFromLum (lum p.raised) (lum p.focus) ∧
    (∀ chipBg ∈ [p.focus, p.modeInsert, p.modeVisual, p.modePending],
      450 ≤ Collet.Term.wcagContrastFromLum (lum chipBg) (lum p.onFocus)) ∧
    450 ≤ Collet.Term.wcagContrastFromLum (lum p.danger) (lum p.onDanger) ∧
    (∀ washBg ∈ [p.selection, p.pair, p.flash],
      450 ≤ Collet.Term.wcagContrastFromLum (lum washBg) (lum p.ink)) := by
  unfold wadaPaletteAudit at haudit
  simp only [Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true] at haudit
  rcases haudit with ⟨⟨⟨⟨⟨hne, hsurfs⟩, hraised⟩, hchips⟩, hdanger⟩, hwashes⟩
  refine ⟨hne, ?_, hraised, ?_, hdanger, ?_⟩
  · intro bg hbg
    have hs := hsurfs bg hbg
    unfold surfaceChecksOk allContrastAtLeast at hs
    simp only [Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true] at hs
    exact ⟨hs.1.1, hs.1.2, hs.2⟩
  · intro chipBg hchip
    exact hchips chipBg hchip
  · intro washBg hwash
    exact hwashes washBg hwash

end Collet.Draw
