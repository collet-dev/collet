/-!
# `Collet.Lens`: Formal Universal Lens & Record-Preserving Selection Laws
(RFC-0010 §9, Issues #44 & #45)

Proves real, non-tautological soundness laws (zero `sorry`, standard Lean axioms only):
- **Law L-IVa (`selectRecords_membership`)**: `selectRecords inputs chosenIndices` returns a
  byte-exact, order-preserving subsequence of `inputs` containing every valid chosen element.
- **Law L-IVb (`selectProjected_sound`)**: `selectProjected inputs delim emitCols chosenIndices`
  returns exact delimiter-projected slices of an order-preserving subsequence of `inputs`,
  total on out-of-bounds/zero columns with zero cross-record bleed.
-/

namespace Collet.Lens

/-! ### Law L-IVa: Whole-Record Membership (`stride pick --jsonl` / whole-line mode) -/

/-- Helper scanning `inputs` with running 0-based index `idx`, retaining records whose
index appears in `chosen` while preserving exact input order and byte content. -/
def selectRecordsAux (idx : Nat) (chosen : List Nat) : List String → List String
  | [] => []
  | r :: rs =>
    if chosen.contains idx then
      r :: selectRecordsAux (idx + 1) chosen rs
    else
      selectRecordsAux (idx + 1) chosen rs

/-- Whole-record selection (`L-IVa`): returns the byte-exact, order-preserving subsequence
of `inputs` selected by `chosenIndices` (deduplicating and ignoring out-of-bounds indices). -/
def selectRecords (inputs : List String) (chosenIndices : List Nat) : List String :=
  selectRecordsAux 0 chosenIndices inputs

private theorem selectRecordsAux_sublist (idx : Nat) (chosen : List Nat) (inputs : List String) :
    List.Sublist (selectRecordsAux idx chosen inputs) inputs := by
  induction inputs generalizing idx with
  | nil => exact List.Sublist.slnil
  | cons r rs ih =>
    unfold selectRecordsAux
    split
    · exact List.Sublist.cons_cons r (ih (idx + 1))
    · exact List.Sublist.cons r (ih (idx + 1))

private theorem selectRecordsAux_complete (idx : Nat) (chosen : List Nat) (inputs : List String) :
    ∀ k (hk : k < inputs.length),
      chosen.contains (idx + k) = true →
      inputs[k] ∈ selectRecordsAux idx chosen inputs := by
  induction inputs generalizing idx with
  | nil =>
    intro k hk _
    simp at hk
  | cons r rs ih =>
    intro k hk hmem
    unfold selectRecordsAux
    cases k with
    | zero =>
      simp only [Nat.add_zero] at hmem
      split
      · exact List.mem_cons_self
      · contradiction
    | succ m =>
      have hm : m < rs.length := Nat.lt_of_succ_lt_succ hk
      have hidx : idx + (m + 1) = (idx + 1) + m := by omega
      rw [hidx] at hmem
      have hrec := ih (idx + 1) m hm hmem
      split
      · exact List.mem_cons_of_mem r hrec
      · exact hrec

/-- **Law L-IVa (`selectRecords_membership`)**:
`selectRecords inputs chosen` is an order-preserving subsequence of `inputs` whose length is
bounded by `inputs.length`, every output element exists unchanged in `inputs`, and every
in-bounds chosen index is emitted. -/
theorem selectRecords_membership (inputs : List String) (chosen : List Nat) :
    List.Sublist (selectRecords inputs chosen) inputs ∧
    (selectRecords inputs chosen).length ≤ inputs.length ∧
    (∀ x ∈ selectRecords inputs chosen, x ∈ inputs) ∧
    (∀ k (hk : k < inputs.length), chosen.contains k = true →
      inputs[k] ∈ selectRecords inputs chosen) := by
  have hsub : List.Sublist (selectRecords inputs chosen) inputs :=
    selectRecordsAux_sublist 0 chosen inputs
  refine ⟨hsub, hsub.length_le, fun x hx => hsub.subset hx, ?_⟩
  intro k hk hmem
  have h0 : 0 + k = k := Nat.zero_add k
  exact selectRecordsAux_complete 0 chosen inputs k hk (by rwa [h0])

/-! ### Law L-IVb: Delimited Field Projection Soundness (`stride pick --delimiter --emit`) -/

/-- Extract valid 1-based column indices `emitCols` from `fields` (total on `0` and OOB). -/
def projectCols (fields : List String) : List Nat → List String
  | [] => []
  | c :: cs =>
    if c == 0 then
      projectCols fields cs
    else
      match fields[c - 1]? with
      | some f => f :: projectCols fields cs
      | none => projectCols fields cs

/-- Split a single record by `delim` and join its projected 1-based `emitCols` by `delim`. -/
def projectRecord (delim : String) (emitCols : List Nat) (rec : String) : String :=
  let fields := if delim.isEmpty then [rec] else rec.splitOn delim
  String.intercalate delim (projectCols fields emitCols)

/-- Delimited field-projection selection (`L-IVb`): selects chosen records in input order
and projects each independently by `(delim, emitCols)` with zero cross-record bleed. -/
def selectProjected (inputs : List String) (delim : String) (emitCols : List Nat)
    (chosenIndices : List Nat) : List String :=
  (selectRecords inputs chosenIndices).map (projectRecord delim emitCols)

/-- Exact membership & boundedness of 1-based column projection (`projectCols`). -/
theorem projectCols_sound (fields : List String) (emitCols : List Nat) :
    (projectCols fields emitCols).length ≤ emitCols.length ∧
    (∀ f ∈ projectCols fields emitCols, f ∈ fields) ∧
    (∀ x ∈ emitCols, (h1 : 1 ≤ x) → (h2 : x ≤ fields.length) →
      fields[x - 1]'(by omega) ∈ projectCols fields emitCols) := by
  induction emitCols with
  | nil =>
    refine ⟨Nat.le_refl 0, by intro f hf; simp [projectCols] at hf, by intro x hx; simp at hx⟩
  | cons c cs ih =>
    rcases ih with ⟨hlen, hsub, hcomp⟩
    unfold projectCols
    by_cases hc0 : c == 0
    · simp only [hc0, ↓reduceIte]
      refine ⟨Nat.le_succ_of_le hlen, hsub, ?_⟩
      intro x hx hx1 hx2
      rcases List.mem_cons.mp hx with rfl | htail
      · have : x = 0 := beq_iff_eq.mp hc0
        omega
      · exact hcomp x htail hx1 hx2
    · simp only [hc0, Bool.false_eq_true, ↓reduceIte]
      cases hget : fields[c - 1]? with
      | none =>
        refine ⟨Nat.le_succ_of_le hlen, hsub, ?_⟩
        intro x hx hx1 hx2
        rcases List.mem_cons.mp hx with rfl | htail
        · have hlt : x - 1 < fields.length := by omega
          rw [List.getElem?_eq_getElem hlt] at hget
          contradiction
        · exact hcomp x htail hx1 hx2
      | some f =>
        have hf_mem : f ∈ fields := List.mem_of_getElem? hget
        refine ⟨Nat.succ_le_succ hlen, ?_, ?_⟩
        · intro y hy
          rcases List.mem_cons.mp hy with rfl | htail
          · exact hf_mem
          · exact hsub y htail
        · intro x hx hx1 hx2
          rcases List.mem_cons.mp hx with rfl | htail
          · have hlt : x - 1 < fields.length := by omega
            rw [List.getElem?_eq_getElem hlt] at hget
            injection hget with hfeq
            rw [← hfeq]
            exact List.mem_cons_self
          · exact List.mem_cons_of_mem f (hcomp x htail hx1 hx2)

/-- **Law L-IVb (`selectProjected_sound`)**:
`selectProjected` returns exact delimiter-projected slices of an order-preserving subsequence
of `inputs`, with length `≤ inputs.length`, every output equal to `projectRecord delim emitCols`
of an unchanged original input record, and every chosen in-bounds record projected. -/
theorem selectProjected_sound (inputs : List String) (delim : String) (emitCols : List Nat)
    (chosen : List Nat) :
    (selectProjected inputs delim emitCols chosen).length ≤ inputs.length ∧
    selectProjected inputs delim emitCols chosen =
      (selectRecords inputs chosen).map (projectRecord delim emitCols) ∧
    List.Sublist (selectRecords inputs chosen) inputs ∧
    (∀ out ∈ selectProjected inputs delim emitCols chosen,
      ∃ orig ∈ inputs, out = projectRecord delim emitCols orig) ∧
    (∀ k (hk : k < inputs.length), chosen.contains k = true →
      projectRecord delim emitCols inputs[k] ∈ selectProjected inputs delim emitCols chosen) := by
  have hmem := selectRecords_membership inputs chosen
  rcases hmem with ⟨hsub, hlen, hsubset, hcomp⟩
  refine ⟨?_, rfl, hsub, ?_, ?_⟩
  · simp only [selectProjected, List.length_map]
    exact hlen
  · intro out hout
    simp only [selectProjected, List.mem_map] at hout
    rcases hout with ⟨orig, horig, rfl⟩
    exact ⟨orig, hsubset orig horig, rfl⟩
  · intro k hk hch
    simp only [selectProjected, List.mem_map]
    exact ⟨inputs[k], hcomp k hk hch, rfl⟩

end Collet.Lens
