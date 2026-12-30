import Collet

/-!
# `collet-calc`: Executable Lean 4 Differential Oracle

Exposes Collet's proved Lean 4 definitions via a zero-dependency CLI so
`tests/lean_differential.rs` runs Rust pure crates directly against the
exact proved Lean 4 oracle.
-/

def parseNat (s : String) : Nat :=
  s.toNat?.getD 0

def parseCodepoints (s : String) : List Char :=
  if s.isEmpty || s == "-" then
    []
  else
    (s.splitOn ",").map fun tok => Char.ofNat (parseNat tok)

def formatCodepoints (cs : List Char) : String :=
  if cs.isEmpty then
    "-"
  else
    String.intercalate "," (cs.map fun c => s!"{c.toNat}")

def parsePromptOp (s : String) : Option Collet.Term.PromptOp :=
  if s.startsWith "T:" then
    some (.text (parseCodepoints (s.drop 2).toString))
  else if s.startsWith "E:" then
    some (.escape (parseCodepoints (s.drop 2).toString))
  else
    none

/-- Simple deterministic character width for differential prompt-framing checks:
ASCII printable = 1, East Asian CJK range = 2, combining marks (0x0300..0x036F) = 0, others = 1. -/
def oracleCharWidth (c : Char) : Nat :=
  let cp := c.toNat
  if Collet.Term.isForbiddenControl c then 0
  else if 0x0300 ≤ cp && cp ≤ 0x036F then 0
  else if (0x4E00 ≤ cp && cp ≤ 0x9FFF) || (0x3000 ≤ cp && cp ≤ 0x303F) || (0xFF01 ≤ cp && cp ≤ 0xFF60) then 2
  else 1

def main (args : List String) : IO UInt32 := do
  match args with
  | ["ping"] =>
    IO.println "ok"
    return 0
  | ["term", "clamp-tab", raw] =>
    IO.println s!"{Collet.Term.clampTabWidth (parseNat raw)}"
    return 0
  | ["term", "next-tab", col, tw] =>
    IO.println s!"{Collet.Term.nextTabStop (parseNat col) (parseNat tw)}"
    return 0
  | ["term", "sanitize", csv] =>
    let clean := Collet.Term.sanitize (parseCodepoints csv)
    IO.println (formatCodepoints clean)
    return 0
  | "term" :: "prompt" :: opArgs =>
    let ops := opArgs.filterMap parsePromptOp
    let (raw, width) := Collet.Term.renderPrompt oracleCharWidth ops
    IO.println s!"{formatCodepoints raw}|{width}"
    return 0
  | ["tui", "clamp-height", raw] =>
    IO.println s!"{Collet.Tui.clampViewportHeight (parseNat raw)}"
    return 0
  | _ =>
    IO.eprintln "usage: collet-calc <ping|term|tui> ..."
    return 2
