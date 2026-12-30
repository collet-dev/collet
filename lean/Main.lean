import Collet

/-!
# `collet-calc`: Executable Lean 4 Differential Oracle

Exposes Collet's proved Lean 4 definitions via a zero-dependency CLI so
`tests/lean_differential.rs` runs Rust pure crates directly against the
exact proved Lean 4 oracle.
-/

def parseNat (s : String) : Nat :=
  s.toNat?.getD 0

def main (args : List String) : IO UInt32 := do
  match args with
  | ["ping"] =>
    IO.println "ok"
    return 0
  | ["term", "clamp-tab", raw] =>
    IO.println s!"{Collet.Term.clampTabWidth (parseNat raw)}"
    return 0
  | ["tui", "clamp-height", raw] =>
    IO.println s!"{Collet.Tui.clampViewportHeight (parseNat raw)}"
    return 0
  | _ =>
    IO.eprintln "usage: collet-calc <ping|term|tui> ..."
    return 2
