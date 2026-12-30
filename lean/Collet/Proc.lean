/-!
# `Collet.Proc`: Monotonic Rate Calculus, Grove Attribution & Acyclic Process Tree Laws

Scheduled for Milestone M1 (`gauge`, RFC-0002).
-/

namespace Collet.Proc

/-- Clamp a basis-point ratio into `[0, 10000]`. -/
def clampBasisPoints (raw : Nat) : Nat :=
  if raw > 10000 then 10000 else raw

theorem clampBasisPoints_le_10000 (raw : Nat) :
    clampBasisPoints raw ≤ 10000 := by
  unfold clampBasisPoints
  split <;> omega

end Collet.Proc
