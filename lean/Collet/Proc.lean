/-!
# `Collet.Proc`: Monotonic Rate Calculus, Grove Attribution & Acyclic Process Tree Laws

Milestone M1 (`gauge`, RFC-0002).
-/

namespace Collet.Proc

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

end Collet.Proc
