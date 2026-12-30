import Collet
import Audit.Refinements

/-!
The native Collet domain laws imply the checks emitted from Rust `#[tauten::refined]`
predicates, and `first_invalid_rejected` ensures no emitted predicate is trivially `true`.
-/

namespace ColletAudit
open Collet

theorem tabWidth_accepted (raw : Nat) :
    width_TabWidth_check (Term.clampTabWidth raw) = true := by
  have h := Term.clampTabWidth_bounds raw
  unfold width_TabWidth_check
  simp [h.1, h.2]

theorem basisPoints_accepted (raw : Nat) :
    BasisPoints_check (Proc.clampBasisPoints raw) = true := by
  have h := Proc.clampBasisPoints_le_10000 raw
  unfold BasisPoints_check
  simp [h]

theorem viewportHeight_accepted (raw : Nat) :
    ViewportHeight_check (Tui.clampViewportHeight raw) = true := by
  have h := Tui.clampViewportHeight_pos raw
  unfold ViewportHeight_check
  simp [h]

-- Non-vacuity check: concrete out-of-range values must be rejected (`false`).
theorem first_invalid_rejected :
    width_TabWidth_check 0 = false ∧
    width_TabWidth_check 17 = false ∧
    BasisPoints_check 10001 = false ∧
    ViewportHeight_check 0 = false := by decide

end ColletAudit
