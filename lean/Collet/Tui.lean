/-!
# `Collet.Tui`: Display Cut, Table Column Apportionment & Viewport Scroll Laws (RFC-0001 §4.4)

Initial M0 bootstrap predicate; full layout & CellGrid proofs land in Issue #4.
-/

namespace Collet.Tui

/-- Clamp raw viewport height to at least 1 row. -/
def clampViewportHeight (raw : Nat) : Nat :=
  if raw < 1 then 1 else raw

theorem clampViewportHeight_pos (raw : Nat) :
    1 ≤ clampViewportHeight raw := by
  unfold clampViewportHeight
  split <;> omega

end Collet.Tui
