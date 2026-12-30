/-!
# `Collet.Term`: Terminal Sanitization, Tab-Stop & Readline Framing Laws (RFC-0001 §4.4)

Initial M0 bootstrap predicate; full sanitization & Readline framing proofs land in Issue #2.
-/

namespace Collet.Term

/-- Clamp raw tab width into `[1, 16]`. -/
def clampTabWidth (raw : Nat) : Nat :=
  if raw < 1 then 1 else if raw > 16 then 16 else raw

theorem clampTabWidth_bounds (raw : Nat) :
    1 ≤ clampTabWidth raw ∧ clampTabWidth raw ≤ 16 := by
  unfold clampTabWidth
  split
  · omega
  · split <;> omega

end Collet.Term
