import Collet
import Audit.Refinements

/-!
The native Collet domain laws imply the checks emitted from Rust `#[tauten::refined]`
predicates, and `first_invalid_rejected` ensures no emitted predicate is trivially `true`.
-/

namespace ColletAudit
open Collet ColletTerm ColletSchema ColletTui ColletProc ColletDiff ColletIndex ColletReel

theorem tabWidth_accepted (raw : Nat) :
    width_TabWidth_check (Term.clampTabWidth raw) = true := by
  have h := Term.clampTabWidth_bounds raw
  unfold width_TabWidth_check
  simp [h.1, h.2]

theorem basisPoints_accepted (raw : Nat) :
    units_BasisPoints_check (Proc.clampBasisPoints raw) = true := by
  have h := Proc.clampBasisPoints_le_10000 raw
  unfold units_BasisPoints_check
  simp [h]

theorem schemaVersion_accepted (raw : Nat) :
    units_SchemaVersion_check (Tui.clampViewportHeight raw) = true := by
  have h := Tui.clampViewportHeight_pos raw
  unfold units_SchemaVersion_check
  simp [h]

theorem viewportHeight_accepted (raw : Nat) :
    surface_ViewportHeight_check (Tui.clampViewportHeight raw) = true := by
  have h := Tui.clampViewportHeight_pos raw
  unfold surface_ViewportHeight_check
  simp [h]

theorem unitBps_accepted (raw : Nat) :
    types_UnitBps_check (Proc.clampBasisPoints raw) = true := by
  have h := Proc.clampBasisPoints_le_10000 raw
  unfold types_UnitBps_check
  simp [h]

theorem cpuUnitBps_accepted (prev next : Proc.CoreTicks) :
    types_UnitBps_check (Proc.cpuUnitBps prev next) = true := by
  have h := Proc.cpuUnitBps_le_10000 prev next
  unfold types_UnitBps_check
  simp [h]

theorem coreCount_accepted (raw : Nat) :
    types_CoreCount_check (Proc.clampCoreCount raw) = true := by
  have h := Proc.clampCoreCount_bounds raw
  unfold types_CoreCount_check
  simp [h.1, h.2]

theorem positiveMicros_accepted (raw : Nat) :
    types_PositiveMicros_check (Proc.clampPositiveMicros raw) = true := by
  have h := Proc.clampPositiveMicros_pos raw
  unfold types_PositiveMicros_check
  simp [h]

theorem validPid_accepted (raw : Nat) :
    types_ValidPid_check (Proc.clampValidPid raw) = true := by
  have h := Proc.clampValidPid_bounds raw
  unfold types_ValidPid_check
  simp [h.1, h.2]

theorem contextRadius_accepted (raw : Nat) :
    model_ContextRadius_check (Diff.clampContextRadius raw) = true := by
  have h := Diff.clampContextRadius_le_10000 raw
  unfold model_ContextRadius_check
  simp [h]

theorem similarityBps_accepted (raw : Nat) :
    model_SimilarityBps_check (Diff.clampSimilarityBps raw) = true := by
  have h := Diff.clampSimilarityBps_le_10000 raw
  unfold model_SimilarityBps_check
  simp [h]

theorem paneCols_accepted (raw : Nat) :
    model_PaneCols_check (Diff.clampPaneCols raw) = true := by
  have h := Diff.clampPaneCols_bounds raw
  unfold model_PaneCols_check
  simp [h.1, h.2]

theorem decayShiftBits_accepted (raw : Nat) :
    types_DecayShiftBits_check (Index.clampDecayShiftBits raw) = true := by
  have h := Index.clampDecayShiftBits_le_31 raw
  unfold types_DecayShiftBits_check
  simp [h]

theorem decayLutFactor_accepted (raw : Nat) :
    types_DecayLutFactorQ16_check (Index.clampDecayLutFactor raw) = true := by
  have h := Index.clampDecayLutFactor_bounds raw
  unfold types_DecayLutFactorQ16_check
  simp [h.1, h.2]

theorem promptBudgetCols_accepted (raw : Nat) :
    types_PromptBudgetCols_check (Index.clampPromptBudgetCols raw) = true := by
  have h := Index.clampPromptBudgetCols_bounds raw
  unfold types_PromptBudgetCols_check
  simp [h.1, h.2]

theorem nestingDepth_accepted (raw : Nat) :
    types_NestingDepth_check (Index.clampNestingDepth raw) = true := by
  have h := Index.clampNestingDepth_le_64 raw
  unfold types_NestingDepth_check
  simp [h]

theorem undoCapacity_accepted (raw : Nat) :
    types_UndoCapacity_check (Index.clampUndoCapacity raw) = true := by
  have h := Index.clampUndoCapacity_bounds raw
  unfold types_UndoCapacity_check
  simp [h.1, h.2]

theorem blockQueryNth_accepted (raw : Nat) :
    schema_BlockQueryNth_check (Reel.clampBlockQueryNth raw) = true := by
  have h := Reel.clampBlockQueryNth_bounds raw
  unfold schema_BlockQueryNth_check
  simp [h.1, h.2]

-- Non-vacuity check: concrete out-of-range values must be rejected (`false`).
theorem first_invalid_rejected :
    width_TabWidth_check 0 = false ∧
    width_TabWidth_check 17 = false ∧
    units_BasisPoints_check 10001 = false ∧
    units_SchemaVersion_check 0 = false ∧
    surface_ViewportHeight_check 0 = false ∧
    types_UnitBps_check 10001 = false ∧
    types_CoreCount_check 0 = false ∧
    types_CoreCount_check 65537 = false ∧
    types_PositiveMicros_check 0 = false ∧
    types_ValidPid_check 0 = false ∧
    types_ValidPid_check 4194305 = false ∧
    model_ContextRadius_check 10001 = false ∧
    model_SimilarityBps_check 10001 = false ∧
    model_PaneCols_check 3 = false ∧
    model_PaneCols_check 4097 = false ∧
    types_DecayShiftBits_check 32 = false ∧
    types_DecayLutFactorQ16_check 32767 = false ∧
    types_DecayLutFactorQ16_check 65537 = false ∧
    types_PromptBudgetCols_check 15 = false ∧
    types_PromptBudgetCols_check 2049 = false ∧
    types_NestingDepth_check 65 = false ∧
    types_UndoCapacity_check 0 = false ∧
    types_UndoCapacity_check 129 = false ∧
    schema_BlockQueryNth_check 0 = false ∧
    schema_BlockQueryNth_check 257 = false := by decide

end ColletAudit
