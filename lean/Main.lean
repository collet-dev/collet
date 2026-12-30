import Collet

/-!
# `collet-calc`: Executable Lean 4 Differential Oracle

Exposes Collet's proved Lean 4 definitions via a zero-dependency CLI so
`tests/lean_differential.rs` runs Rust pure crates directly against the
exact proved Lean 4 oracle.
-/

def parseNat (s : String) : Nat :=
  s.toNat?.getD 0

def parseNatCsv (s : String) : List Nat :=
  if s.isEmpty || s == "-" then
    []
  else
    (s.splitOn ",").map parseNat

def formatNatCsv (xs : List Nat) : String :=
  if xs.isEmpty then "-" else String.intercalate "," (xs.map toString)

def parseCodepoints (s : String) : List Char :=
  (parseNatCsv s).map Char.ofNat

def formatCodepoints (cs : List Char) : String :=
  formatNatCsv (cs.map fun c => c.toNat)

def parsePromptOp (s : String) : Option Collet.Term.PromptOp :=
  if s.startsWith "T:" then
    some (.text (parseCodepoints (s.drop 2).toString))
  else if s.startsWith "E:" then
    some (.escape (parseCodepoints (s.drop 2).toString))
  else
    none

/-- Simple deterministic character width for differential prompt-framing checks. -/
def oracleCharWidth (c : Char) : Nat :=
  let cp := c.toNat
  if Collet.Term.isForbiddenControl c then 0
  else if 0x0300 ≤ cp && cp ≤ 0x036F then 0
  else if (0x4E00 ≤ cp && cp ≤ 0x9FFF) || (0x3000 ≤ cp && cp ≤ 0x303F) || (0xFF01 ≤ cp && cp ≤ 0xFF60) then 2
  else 1

def parseCutMode (s : String) : Collet.Tui.CutMode :=
  match s with
  | "front" => .front
  | "middle" => .middle
  | _ => .back

def parseColumnSpec (s : String) : Option Collet.Tui.ColumnSpec :=
  match s.splitOn ":" with
  | [mn, mx, w] => some { minWidth := parseNat mn, maxWidth := parseNat mx, weight := parseNat w }
  | _ => none

def parseCellOp (s : String) : Option (Nat × Bool) :=
  match s.splitOn ":" with
  | [col, "W"] => some (parseNat col, true)
  | [col, "N"] => some (parseNat col, false)
  | _ => none

def formatCellKind : Collet.Tui.CellKind → String
  | .narrow => "N"
  | .wideLead => "L"
  | .wideCont => "C"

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
  | ["tui", "cut", mode, maxCols, wsCsv] =>
    let kept := Collet.Tui.cutWidths (parseCutMode mode) (parseNat maxCols) (parseNatCsv wsCsv)
    IO.println (formatNatCsv kept)
    return 0
  | "tui" :: "apportion" :: vp :: gutter :: specArgs =>
    let specs := specArgs.filterMap parseColumnSpec
    let allocs := Collet.Tui.apportionTable specs (parseNat vp) (parseNat gutter)
    IO.println (formatNatCsv allocs)
    return 0
  | ["tui", "scroll", off, cur, total, h] =>
    let next := Collet.Tui.clampScroll { offset := parseNat off, cursor := parseNat cur }
      (parseNat total) (parseNat h)
    IO.println s!"{next.offset} {next.cursor}"
    return 0
  | "tui" :: "grid" :: cols :: opArgs =>
    let init := List.replicate (parseNat cols) Collet.Tui.CellKind.narrow
    let ops := opArgs.filterMap parseCellOp
    let final := ops.foldl (fun row (c, isW) => Collet.Tui.writeCell row c isW) init
    IO.println (String.intercalate "," (final.map formatCellKind))
    return 0
  | _ =>
    IO.eprintln "usage: collet-calc <ping|term|tui> ..."
    return 2
