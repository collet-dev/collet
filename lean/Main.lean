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

/-- Rows of a motion document, one CSV per argument (`-` = empty row). -/
def parseMotionDoc (rows : List String) : List (List Nat) :=
  rows.map parseNatCsv

def formatSpanOpt : Option (Nat × Nat) → String
  | none => "-"
  | some (s, e) => s!"{s}:{e}"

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

def parseRgb (s : String) : Option Collet.Term.Rgb :=
  match s.splitOn "," with
  | [r, g, b] => some { r := parseNat r, g := parseNat g, b := parseNat b }
  | _ => none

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

def parseCoreTicks (s : String) : Option Collet.Proc.CoreTicks :=
  match s.splitOn ":" with
  | [u, sy, io, id] =>
    some { user := parseNat u, sys := parseNat sy, iowait := parseNat io, idle := parseNat id }
  | _ => none

def parseProcRef (s : String) : Option Collet.Proc.ProcessRef :=
  match s.splitOn ":" with
  | [p, st] => some { pid := parseNat p, startTicks := parseNat st }
  | _ => none

def parseTickEntry (s : String) : Option Collet.Proc.ProcTickEntry :=
  match s.splitOn ":" with
  | [p, st, tk] => some { ref := { pid := parseNat p, startTicks := parseNat st }, cpuTicks := parseNat tk }
  | _ => none

def parseTickList (s : String) : List Collet.Proc.ProcTickEntry :=
  if s.isEmpty || s == "-" then [] else (s.splitOn ",").filterMap parseTickEntry

def parseSegments (s : String) : List String :=
  if s.isEmpty || s == "/" || s == "-" then
    []
  else
    (s.splitOn "/").filter fun seg => !seg.isEmpty

def parseGroupKey (s : String) : Collet.Proc.GroupKey :=
  match s.splitOn ":" with
  | ["grove", n] => .grove n
  | ["podman", id] => .container .podman id
  | ["docker", id] => .container .docker id
  | ["lxc", id] => .container .lxc id
  | ["app", n] => .app n
  | ["unit", n] => .unit n
  | _ => .host

def formatGroupKey : Collet.Proc.GroupKey → String
  | .grove n => s!"grove:{n}"
  | .container .podman id => s!"podman:{id}"
  | .container .docker id => s!"docker:{id}"
  | .container .lxc id => s!"lxc:{id}"
  | .app n => s!"app:{n}"
  | .unit n => s!"unit:{n}"
  | .host => "host"

def parseHint (s : String) : Option Collet.Proc.GroveHint :=
  match s.splitOn "=" with
  | [path, key] => some { path := parseSegments path, key := parseGroupKey key }
  | _ => none

def parseAttrProc (s : String) : Option Collet.Proc.AttrProc :=
  match s.splitOn "|" with
  | [pidS, stS, cgS, rssS] =>
    some {
      ref := { pid := parseNat pidS, startTicks := parseNat stS },
      cgroup := parseSegments cgS,
      rssBytes := parseNat rssS,
    }
  | _ => none

def parseTreeNode (s : String) : Option Collet.Proc.TreeNode :=
  match s.splitOn ":" with
  | [p, st, pp] =>
    let ppid := if pp == "-" then none else some (parseNat pp)
    some { ref := { pid := parseNat p, startTicks := parseNat st }, ppid := ppid }
  | _ => none

def formatRateRow : Collet.Proc.ProcessRef × Option Nat → String
  | (r, none) => s!"{r.pid}:{r.startTicks}:-"
  | (r, some v) => s!"{r.pid}:{r.startTicks}:{v}"

def formatGroupRollup (g : Collet.Proc.GroupRollup) : String :=
  let refs := String.intercalate "," (g.members.map fun r => s!"{r.pid}:{r.startTicks}")
  s!"{formatGroupKey g.key}|{g.members.length}|{g.rssSum}|{refs}"

def formatTreeRow (r : Collet.Proc.TreeRow) : String :=
  let par := match r.parent with
    | none => "-"
    | some p => s!"{p.pid}:{p.startTicks}"
  s!"{r.ref.pid}:{r.ref.startTicks}:{par}:{r.depth}"

def parseBool01 (s : String) : Bool :=
  s == "1" || s == "true"

def formatHunkSpan (h : Collet.Diff.HunkSpan) : String :=
  let oCount := h.oldHi - h.oldLo
  let nCount := h.newHi - h.newLo
  let oStart := Collet.Diff.gitHunkStart h.oldLo oCount
  let nStart := Collet.Diff.gitHunkStart h.newLo nCount
  s!"{oStart}:{oCount}:{nStart}:{nCount}:{h.adds}:{h.dels}"

def parseEditOp (s : String) : Option Collet.Diff.EditOp :=
  match s.splitOn ":" with
  | ["K", v] => some (.keep (parseNat v))
  | ["D", v] => some (.del (parseNat v))
  | ["I", v] => some (.ins (parseNat v))
  | _ => none

def parseEditOps (s : String) : List Collet.Diff.EditOp :=
  if s.isEmpty || s == "-" then [] else (s.splitOn ",").filterMap parseEditOp

def parseRawDiffLine (s : String) : Option Collet.Diff.RawDiffLine :=
  match s.splitOn ":" with
  | ["C", v] => some (.ctx (parseNat v))
  | ["D", v] => some (.del (parseNat v))
  | ["A", v] => some (.add (parseNat v))
  | _ => none

def formatSplitRow (r : Collet.Diff.SplitRow) : String :=
  let l := match r.left with | some v => toString v | none => "-"
  let ri := match r.right with | some v => toString v | none => "-"
  s!"{l}:{ri}"

def parseBlockInfo (s : String) : Option Collet.Diff.BlockInfo :=
  match s.splitOn ":" with
  | [u, sp, gap, isG, exp] =>
    some {
      unifiedRows := parseNat u,
      splitRows := parseNat sp,
      gapLines := parseNat gap,
      isGap := parseBool01 isG,
      expanded := parseBool01 exp,
      adds := 0,
      dels := 0,
      isHunk := false,
    }
  | _ => none

def formatBashCompleteness : Collet.Index.BashCompleteness → String
  | .complete => "complete"
  | .unrecoverableClose => "unrecoverable"
  | .incomplete .backslashContinuation => "inc:backslash"
  | .incomplete .unclosedSingleQuote => "inc:squote"
  | .incomplete .unclosedDoubleQuote => "inc:dquote"
  | .incomplete .trailingOperator => "inc:trailing_op"
  | .incomplete .unclosedGroup => "inc:group"
  | .incomplete .unclosedCompoundBlock => "inc:compound"

def parseEditorAction (s : String) : Option Collet.Index.EditorAction :=
  if s.startsWith "I:" then
    let cp := parseNat (s.drop 2).toString
    some (.insertChar (Char.ofNat cp))
  else
    match s with
    | "BS" => some .backspace
    | "NL" => some .newline
    | "L" => some .moveLeft
    | "R" => some .moveRight
    | "U" => some .moveUp
    | "D" => some .moveDown
    | "ESC" => some .enterNormal
    | "INS" => some .enterInsert
    | "UNDO" => some .undo
    | _ => none

def joinEditorLines (lines : List (List Char)) : List Char :=
  match lines with
  | [] => []
  | [l] => l
  | l :: ls => l ++ ('\n' :: joinEditorLines ls)

def parseKeyChord (s : String) : Option Collet.Draw.KeyChord :=
  match s.splitOn ":" with
  | [kw, lw, sw, rk] =>
    let shortOpt := if sw == "-" then none else some (parseNat sw)
    some { keyWidth := parseNat kw, labelWidth := parseNat lw, shortLabelWidth := shortOpt, rank := parseNat rk }
  | _ => none

def formatKeptChord (kc : Collet.Draw.KeptChord) : String :=
  let sh := if kc.useShort then "1" else "0"
  s!"{kc.index}:{sh}:{kc.width}"

def formatColSpan (sp : Collet.Draw.ColSpan) : String :=
  s!"{sp.start}:{sp.len}"

def parseOverlayStep (s : String) : Option Collet.Draw.OverlayEditStep :=
  match s.splitOn ":" with
  | [rlCsv, ghCsv, curS] =>
    some { rlBuf := parseCodepoints rlCsv, ghost := parseCodepoints ghCsv, cursorCol := parseNat curS }
  | _ => none

def parseWadaPalette (args : List String) : Option Collet.Draw.WadaPalette :=
  let rgbs := args.filterMap parseRgb
  match rgbs with
  | [ground, surface, cursorline, raised, selection, pair, flash,
     ink, secondary, muted, focus, ok, info, warn, danger,
     onFocus, onDanger, modeInsert, modeVisual, modePending,
     synKeyword, synString, synType, synFunc, synConst, synComment, synOp] =>
    some {
      ground, surface, cursorline, raised, selection, pair, flash,
      ink, secondary, muted, focus, ok, info, warn, danger,
      onFocus, onDanger, modeInsert, modeVisual, modePending,
      synKeyword, synString, synType, synFunc, synConst, synComment, synOp,
    }
  | _ => none

def parseKeyPress (s : String) : Option Collet.Canon.KeyPress :=
  match s.splitOn ":" with
  | [c, m] => some { code := parseNat c, mods := parseNat m }
  | _ => none

def parseCanonBinding (s : String) : Option Collet.Canon.Binding :=
  match s.splitOn "|" with
  | [modeS, k1S, k2S, intS, isCanS, hintS] =>
    match parseKeyPress k1S with
    | none => none
    | some k1 =>
      let k2 := if k2S == "-" then none else parseKeyPress k2S
      let hint :=
        if hintS == "-" then none
        else match hintS.splitOn ":" with
          | [kw, lw, sw, rk] =>
            let swOpt := if sw == "-" then none else some (parseNat sw)
            some { keyWidth := parseNat kw, labelWidth := parseNat lw, shortLabelWidth := swOpt, rank := parseNat rk }
          | _ => none
      some {
        mode := parseNat modeS,
        chord := { first := k1, second := k2 },
        intent := parseNat intS,
        isCanon := parseBool01 isCanS,
        hint := hint,
      }
  | _ => none

def parseCanonBindings (s : String) : List Collet.Canon.Binding :=
  if s.isEmpty || s == "-" then [] else (s.splitOn ";").filterMap parseCanonBinding

def parseFieldOp (s : String) : Option Collet.Canon.FieldOp :=
  if s.startsWith "I:" then
    some (.insert (parseNat (s.drop 2).toString))
  else
    match s with
    | "BS" => some .backspace
    | "L" => some .moveLeft
    | "R" => some .moveRight
    | "H" => some .home
    | "E" => some .endPos
    | "CLR" => some .clear
    | _ => none

def formatSgrColor : Collet.Lens.SgrColor → String
  | .default => "d"
  | .ansi16 idx => s!"a{idx}"
  | .ansi256 idx => s!"x{idx}"
  | .rgb r g b => s!"r{r}.{g}.{b}"

def formatStyleRun (r : Collet.Lens.StyleRun) : String :=
  let b := if r.style.bold then "1" else "0"
  let d := if r.style.dim then "1" else "0"
  let i := if r.style.italic then "1" else "0"
  let u := if r.style.underline then "1" else "0"
  let rv := if r.style.reverse then "1" else "0"
  s!"{r.start}:{r.stop}:{formatSgrColor r.style.fg}:{formatSgrColor r.style.bg}:{b}{d}{i}{u}{rv}"

def formatStyleRuns (runs : List Collet.Lens.StyleRun) : String :=
  if runs.isEmpty then "-" else String.intercalate ";" (runs.map formatStyleRun)

def formatLensKind : Collet.Lens.LensKind → String
  | .binary => "binary"
  | .rgJson => "rg-json"
  | .cargoJson => "cargo-json"
  | .colletLoc => "collet-loc"
  | .json => "json"
  | .unifiedDiff => "unified-diff"
  | .styled => "styled"
  | .plain => "plain"

def formatReelSpan (sp : Collet.Reel.SealedSpan) : String :=
  let tr := if sp.truncated then "1" else "0"
  let al := if sp.altScreenSkipped then "1" else "0"
  s!"{formatCodepoints sp.cmd.toList}:{formatCodepoints sp.cwd.toList}:{sp.exitCode}:{tr}:{al}:{formatNatCsv sp.bytes}"

def parseReelSpanSpec (s : String) : Option Collet.Reel.SealedSpan :=
  match s.splitOn "|" with
  | [cmdCsv, cwdCsv, exitS, truncS, altS, bytesCsv] =>
    some {
      cmd := String.ofList (parseCodepoints cmdCsv),
      cwd := String.ofList (parseCodepoints cwdCsv),
      exitCode := parseNat exitS,
      bytes := parseNatCsv bytesCsv,
      truncated := parseBool01 truncS,
      altScreenSkipped := parseBool01 altS,
    }
  | _ => none

def formatRingBlock (b : Collet.Reel.RingBlock) : String :=
  let tr := if b.truncated then "1" else "0"
  let al := if b.altScreenSkipped then "1" else "0"
  s!"{b.seq}:{formatCodepoints b.cmd.toList}:{b.exitCode}:{tr}:{al}:{formatNatCsv b.bytes}"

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
  | ["term", "contrast", aS, bS] =>
    let a := (parseRgb aS).getD { r := 0, g := 0, b := 0 }
    let b := (parseRgb bS).getD { r := 0, g := 0, b := 0 }
    let la := Collet.Term.relativeLuminanceMillionths a
    let lb := Collet.Term.relativeLuminanceMillionths b
    let c := Collet.Term.wcagContrastX100 a b
    IO.println s!"{la}|{lb}|{c}"
    return 0
  | "term" :: "ansi16" :: bgS :: slotArgs =>
    let bg := (parseRgb bgS).getD { r := 0, g := 0, b := 0 }
    let slots := slotArgs.filterMap parseRgb
    let ok := if Collet.Term.ansi16PaletteContrastOk Collet.Term.relativeLuminanceMillionths bg slots then "1" else "0"
    IO.println ok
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
  | ["proc", "rates", prevCoreS, nextCoreS, prevProcsS, nextProcsS, hzS, dtS, coresS] =>
    let prevCore := (parseCoreTicks prevCoreS).getD { user := 0, sys := 0, iowait := 0, idle := 0 }
    let nextCore := (parseCoreTicks nextCoreS).getD { user := 0, sys := 0, iowait := 0, idle := 0 }
    let unit := Collet.Proc.cpuUnitBps prevCore nextCore
    let (u, s, io) := Collet.Proc.triSegmentBps prevCore nextCore
    let rates := Collet.Proc.processRates (parseTickList prevProcsS) (parseTickList nextProcsS)
      (parseNat hzS) (parseNat dtS) (parseNat coresS)
    let ratesStr := if rates.isEmpty then "-" else String.intercalate ";" (rates.map formatRateRow)
    IO.println s!"{unit}|{u},{s},{io}|{ratesStr}"
    return 0
  | "proc" :: "attribute" :: hintsCsv :: procArgs =>
    let hints := if hintsCsv == "-" then [] else (hintsCsv.splitOn ";").filterMap parseHint
    let procs := procArgs.filterMap parseAttrProc
    let groups := Collet.Proc.attributeSnapshot procs hints
    IO.println (if groups.isEmpty then "-" else String.intercalate ";" (groups.map formatGroupRollup))
    return 0
  | "proc" :: "tree" :: nodeArgs =>
    let nodes := nodeArgs.filterMap parseTreeNode
    let rows := Collet.Proc.flattenForest (Collet.Proc.buildForest nodes)
    IO.println (if rows.isEmpty then "-" else String.intercalate ";" (rows.map formatTreeRow))
    return 0
  | ["proc", "signal-check", targetS, liveS, fdOkS, cgS] =>
    let target := (parseProcRef targetS).getD { pid := 1, startTicks := 0 }
    let liveOpt := if liveS == "-" then none else parseProcRef liveS
    let fdOk := fdOkS == "true"
    let dec := match Collet.Proc.verifySignal target liveOpt fdOk with
      | .deliver => "deliver"
      | .gone => "gone"
    let cgOk := if Collet.Proc.validateCgroupKill (parseSegments cgS) then "true" else "false"
    IO.println s!"{dec}|{cgOk}"
    return 0
  | ["diff", "script", ctxS, oldEofS, newEofS, oldCsv, newCsv] =>
    let ctx := Collet.Diff.clampContextRadius (parseNat ctxS)
    let oldBuf : Collet.Diff.FileBuf := {
      lines := parseNatCsv oldCsv,
      eofNewline := parseBool01 oldEofS,
    }
    let newBuf : Collet.Diff.FileBuf := {
      lines := parseNatCsv newCsv,
      eofNewline := parseBool01 newEofS,
    }
    let es := Collet.Diff.diff oldBuf newBuf
    let fwdOk := if Collet.Diff.applyScript es oldBuf == some newBuf then "1" else "0"
    let invOk := if Collet.Diff.applyScript (Collet.Diff.invertScript es) newBuf == some oldBuf then "1" else "0"
    let keeps := Collet.Diff.countKeeps es.ops
    let dels := Collet.Diff.countDels es.ops
    let adds := Collet.Diff.countAdds es.ops
    let hunks := Collet.Diff.coalesceHunks ctx es.ops
    let hunksStr := if hunks.isEmpty then "-" else String.intercalate ";" (hunks.map formatHunkSpan)
    IO.println s!"{fwdOk}:{invOk}|{keeps}:{dels}:{adds}|{hunksStr}"
    return 0
  | ["diff", "coalesce", ctxS, opsCsv] =>
    let ctx := Collet.Diff.clampContextRadius (parseNat ctxS)
    let ops := parseEditOps opsCsv
    let hunks := Collet.Diff.coalesceHunks ctx ops
    let coh := if Collet.Diff.hunksCoherent hunks then "1" else "0"
    let hunksStr := if hunks.isEmpty then "-" else String.intercalate ";" (hunks.map formatHunkSpan)
    IO.println s!"{coh}|{hunksStr}"
    return 0
  | ["diff", "intraline", aCsv, bCsv] =>
    let a := parseNatCsv aCsv
    let b := parseNatCsv bCsv
    let (ds, as_) := Collet.Diff.trimPrefixSuffix a b
    IO.println s!"{ds.lo}:{ds.hi}|{as_.lo}:{as_.hi}"
    return 0
  | ["diff", "split", colsS, maxLnS, linesCsv] =>
    let cols := parseNat colsS
    let maxLn := parseNat maxLnS
    let geomStr := match Collet.Diff.splitGeom cols maxLn with
      | none => "-"
      | some g => s!"{g.leftGutter}:{g.leftCode}:{g.rightGutter}:{g.rightCode}"
    let lines := if linesCsv == "-" then [] else (linesCsv.splitOn ",").filterMap parseRawDiffLine
    let rows := Collet.Diff.splitPair lines
    let rowsStr := if rows.isEmpty then "-" else String.intercalate ";" (rows.map formatSplitRow)
    IO.println s!"{geomStr}|{rowsStr}"
    return 0
  | ["diff", "virtual-nav", modeS, blocksCsv, vRowS, totalHS, curHS, hS, focusS, scrollS] =>
    let mode := if modeS == "split" then Collet.Diff.ViewMode.split else Collet.Diff.ViewMode.unified
    let blocks := if blocksCsv == "-" then [] else (blocksCsv.splitOn ";").filterMap parseBlockInfo
    let tot := Collet.Diff.totalVirtualRows mode blocks
    let lookStr := match Collet.Diff.lookupVirtualRow mode blocks (parseNat vRowS) with
      | none => "-"
      | some (idx, inner) => s!"{idx}:{inner}"
    let totalH := parseNat totalHS
    let curH := parseNat curHS
    let nxtStr := match Collet.Diff.nextHunk totalH curH with | some v => toString v | none => "-"
    let prvStr := match Collet.Diff.prevHunk totalH curH with | some v => toString v | none => "-"
    let cl := Collet.Diff.clampScroll tot (parseNat hS) (parseNat focusS) (parseNat scrollS)
    IO.println s!"{tot}|{lookStr}|{nxtStr}:{prvStr}|{cl}"
    return 0
  | ["diff", "hex", offS] =>
    let off := parseNat offS
    let (r, c) := Collet.Diff.hexOffsetToRowCol off
    let back := Collet.Diff.hexRowColToOffset r c
    IO.println s!"{r}:{c}:{back}"
    return 0
  | ["diff", "json-fold", c0S, c1S] =>
    let tree : Collet.Diff.JsonTree :=
      .node 0 (parseBool01 c0S)
        (.node 1 (parseBool01 c1S)
          (.node 2 false .nil (.node 3 false .nil .nil))
          (.node 4 false .nil .nil))
        .nil
    let all := Collet.Diff.preorderAll tree
    let vis := Collet.Diff.visiblePreorder tree
    let sub := if Collet.Diff.isSubseq vis all then "1" else "0"
    IO.println s!"{sub}|{formatNatCsv vis}|{formatNatCsv all}"
    return 0
  | ["index", "redact", envSkipS, cmdCsv] =>
    let rawCmd := String.ofList (parseCodepoints cmdCsv)
    match Collet.Index.decidePersist rawCmd (parseBool01 envSkipS) with
    | .drop => IO.println "drop"
    | .store sanitized cnt =>
      IO.println s!"store|{cnt}|{formatCodepoints sanitized.toList}"
    return 0
  | ["index", "frecency", fOldS, dtMsS] =>
    let fOld := parseNat fOldS
    let dt := parseNat dtMsS
    let d := Collet.Index.decayQ16 dt
    let df := Collet.Index.decayFrecency fOld dt
    let sf := Collet.Index.stepFrecency fOld dt
    IO.println s!"{d}|{df}|{sf}"
    return 0
  | ["index", "fuzzy", qCsv, candCsv] =>
    let q := parseCodepoints qCsv
    let cand := parseCodepoints candCsv
    match Collet.Index.fuzzyScore q cand with
    | none => IO.println "none"
    | some sc => IO.println s!"some|{sc}"
    return 0
  | ["index", "prompt-fit", budgetS, exitS, cwdCsv, branchCsv, badgesCsv, rightCsv] =>
    let spec : Collet.Index.PromptSpec := {
      exitCode := parseNat exitS,
      cwd := parseCodepoints cwdCsv,
      branch := parseCodepoints branchCsv,
      badges := parseCodepoints badgesCsv,
      rightMeta := parseCodepoints rightCsv,
    }
    let (raw, width) := Collet.Index.fitPromptLine1 oracleCharWidth (parseNat budgetS) spec
    let framedOk := if (Collet.Term.stripIgnored raw).isSome then "1" else "0"
    IO.println s!"{framedOk}|{width}|{Collet.Index.clampPromptBudgetCols (parseNat budgetS)}"
    return 0
  | ["index", "bash-complete", cmdCsv] =>
    let cs := parseCodepoints cmdCsv
    IO.println (formatBashCompleteness (Collet.Index.checkBashCompleteness cs))
    return 0
  | "index" :: "editor-trace" :: actArgs =>
    let init : Collet.Index.EditorState2D := {
      lines := [[]],
      row := 0,
      col := 0,
      prefCol := 0,
      viNormal := false,
      undoStack := [],
      undoCap := 128,
    }
    let acts := actArgs.filterMap parseEditorAction
    let final := acts.foldl Collet.Index.editorStep init
    let bufCsv := formatCodepoints (joinEditorLines final.lines)
    let mode := if final.viNormal then "N" else "I"
    IO.println s!"{bufCsv}|{final.row}|{final.col}|{mode}"
    return 0
  | "draw" :: "frac-bar" :: [wS, bpsS] =>
    let w := parseNat wS
    let bps := parseNat bpsS
    let tot := Collet.Draw.totalEighths w bps
    let cells := Collet.Draw.fractionalBar w bps
    IO.println s!"{tot}|{formatNatCsv cells}"
    return 0
  | "draw" :: "stacked-bar" :: [wS, bpsCsv] =>
    let w := parseNat wS
    let segs := parseNatCsv bpsCsv
    let ws := Collet.Draw.stackedBar w segs
    let tr := Collet.Draw.stackedBarTrack w segs
    IO.println s!"{formatNatCsv ws}|{tr}"
    return 0
  | "draw" :: "spark" :: [bpsS] =>
    IO.println s!"{Collet.Draw.sparkLevel (parseNat bpsS)}"
    return 0
  | "draw" :: "keycap" :: colsS :: stampS :: rightS :: chordArgs =>
    let cols := parseNat colsS
    let stampW := parseNat stampS
    let rightW := parseNat rightS
    let chords := chordArgs.filterMap parseKeyChord
    let plan := Collet.Draw.fitKeycapRail cols stampW chords rightW
    let rw := Collet.Draw.renderedRailWidth stampW rightW plan
    let ss := if plan.showStamp then "1" else "0"
    let sr := if plan.showRight then "1" else "0"
    let keptStr := if plan.kept.isEmpty then "-" else String.intercalate "," (plan.kept.map formatKeptChord)
    IO.println s!"{rw}|{ss}:{sr}|{keptStr}"
    return 0
  | "draw" :: "columns" :: colsS :: padS :: gutterS :: specArgs =>
    let specs := specArgs.filterMap parseColumnSpec
    let spans := Collet.Draw.layoutAlignedColumns specs (parseNat colsS) (parseNat padS) (parseNat gutterS)
    let spansStr := if spans.isEmpty then "-" else String.intercalate "," (spans.map formatColSpan)
    IO.println spansStr
    return 0
  | "draw" :: "place-cell" :: [startS, lenS, alignS, wS] =>
    let align := if alignS == "right" then Collet.Draw.ColumnAlign.right else Collet.Draw.ColumnAlign.left
    let p := Collet.Draw.placeAlignedCell { start := parseNat startS, len := parseNat lenS } align (parseNat wS)
    IO.println s!"{p.start}:{p.len}"
    return 0
  | "draw" :: "split-dock" :: [colsS, minS, dockS, sideS] =>
    let side := if sideS == "left" then Collet.Draw.DockSide.left else Collet.Draw.DockSide.right
    match Collet.Draw.resolveSplitDock (parseNat colsS) (parseNat minS) (parseNat dockS) side with
    | .collapsed p => IO.println s!"collapsed|{p.start}:{p.len}"
    | .split p div d => IO.println s!"split|{p.start}:{p.len}|{div}|{d.start}:{d.len}"
    return 0
  | "draw" :: "overlay" :: stepArgs =>
    let steps := stepArgs.filterMap parseOverlayStep
    let res := Collet.Draw.runOverlayTrace steps
    IO.println s!"{formatCodepoints res.screen}|{res.cursorCol}|{res.prevTotal}"
    return 0
  | "draw" :: "palette-audit" :: rgbArgs =>
    match parseWadaPalette rgbArgs with
    | none =>
      IO.eprintln "palette-audit requires 27 r,g,b arguments"
      return 2
    | some pal =>
      let ok := if Collet.Draw.wadaPaletteAudit Collet.Term.relativeLuminanceMillionths pal then "1" else "0"
      IO.println ok
      return 0
  | "canon" :: "check" :: [canonS, localS] =>
    let km : Collet.Canon.KeyMap := {
      canon := parseCanonBindings canonS,
      localBindings := parseCanonBindings localS,
    }
    IO.println (if Collet.Canon.checkKeyMap km then "1" else "0")
    return 0
  | "canon" :: "resolve" :: [modeS, pendS, keyS, canonS, localS] =>
    let km : Collet.Canon.KeyMap := {
      canon := parseCanonBindings canonS,
      localBindings := parseCanonBindings localS,
    }
    let pend := if pendS == "-" then none else parseKeyPress pendS
    let key := (parseKeyPress keyS).getD { code := 0, mods := 0 }
    match Collet.Canon.resolveKey km (parseNat modeS) pend key with
    | .intent i => IO.println s!"intent:{i}"
    | .pending => IO.println "pending"
    | .unbound => IO.println "unbound"
    return 0
  | "canon" :: "footer" :: [modeS, colsS, stampS, rightS, canonS, localS] =>
    let km : Collet.Canon.KeyMap := {
      canon := parseCanonBindings canonS,
      localBindings := parseCanonBindings localS,
    }
    let stampW := parseNat stampS
    let rightW := parseNat rightS
    let plan := Collet.Canon.deriveKeycapRail km (parseNat modeS) (parseNat colsS) stampW rightW
    let rw := Collet.Draw.renderedRailWidth stampW rightW plan
    let ss := if plan.showStamp then "1" else "0"
    let sr := if plan.showRight then "1" else "0"
    let keptStr := if plan.kept.isEmpty then "-" else String.intercalate "," (plan.kept.map formatKeptChord)
    IO.println s!"{rw}|{ss}:{sr}|{keptStr}"
    return 0
  | "canon" :: "unwind" :: [depthS, stepsS] =>
    let d := parseNat depthS
    let n := parseNat stepsS
    let st := match Collet.Canon.backStep d with
      | .unwound nd => s!"unwound:{nd}"
      | .atBase => "base"
    let after := Collet.Canon.backRepeat n d
    IO.println s!"{st}|{after}"
    return 0
  | "canon" :: "field" :: opArgs =>
    let init : Collet.Canon.LineField := { chars := [], cursor := 0 }
    let ops := opArgs.filterMap parseFieldOp
    let final := ops.foldl Collet.Canon.fieldStep init
    IO.println s!"{formatNatCsv final.chars}|{final.cursor}"
    return 0
  | "lens" :: "safe-sgr" :: [rawCsv] =>
    let (plain, runs) := Collet.Lens.parseSafeSgr (parseCodepoints rawCsv)
    IO.println s!"{formatCodepoints plain}|{formatStyleRuns runs}"
    return 0
  | "lens" :: "man-overstrike" :: [rawCsv] =>
    let (plain, runs) := Collet.Lens.parseManOverstrike (parseCodepoints rawCsv)
    IO.println s!"{formatCodepoints plain}|{formatStyleRuns runs}"
    return 0
  | "lens" :: "sniff" :: [bS, rgS, cgS, locS, jsS, udS, stS] =>
    let sig : Collet.Lens.SniffSignals := {
      isBinary := parseBool01 bS,
      isRgJson := parseBool01 rgS,
      isCargoJson := parseBool01 cgS,
      isColletLoc := parseBool01 locS,
      isJson := parseBool01 jsS,
      isUnifiedDiffStripped := parseBool01 udS,
      isStyled := parseBool01 stS,
    }
    IO.println (formatLensKind (Collet.Lens.sniffLens sig))
    return 0
  | "lens" :: "select-records" :: chosenCsv :: inputArgs =>
    let inputs := inputArgs.map fun s => String.ofList (parseCodepoints s)
    let chosen := parseNatCsv chosenCsv
    let out := Collet.Lens.selectRecords inputs chosen
    let encoded := out.map fun s => formatCodepoints s.toList
    IO.println (if encoded.isEmpty then "-" else String.intercalate ";" encoded)
    return 0
  | "lens" :: "select-projected" :: delimCsv :: colsCsv :: chosenCsv :: inputArgs =>
    let delim := String.ofList (parseCodepoints delimCsv)
    let cols := parseNatCsv colsCsv
    let chosen := parseNatCsv chosenCsv
    let inputs := inputArgs.map fun s => String.ofList (parseCodepoints s)
    let out := Collet.Lens.selectProjected inputs delim cols chosen
    let encoded := out.map fun s => formatCodepoints s.toList
    IO.println (if encoded.isEmpty then "-" else String.intercalate ";" encoded)
    return 0
  | ["reel", "segment", nonceCsv, maxEscS, maxBlockS, bytesCsv] =>
    let st0 := Collet.Reel.SegmenterState.init (parseNatCsv nonceCsv) (parseNat maxEscS) (parseNat maxBlockS)
    let st1 := Collet.Reel.feedBytes (parseNatCsv bytesCsv) st0
    let alt := if st1.altScreen then "1" else "0"
    let spans := Collet.Reel.sealedSpans st1
    let spansStr := if spans.isEmpty then "-" else String.intercalate ";" (spans.map formatReelSpan)
    IO.println s!"{alt}|{st1.escBufRev.length}|{spansStr}"
    return 0
  | "reel" :: "ring" :: maxBlockS :: maxTotalS :: maxBlocksS :: degradedS :: spanArgs =>
    let r0 : Collet.Reel.RingState := {
      Collet.Reel.RingState.init (parseNat maxBlockS) (parseNat maxTotalS) (parseNat maxBlocksS) with
      degraded := parseBool01 degradedS
    }
    let spans := spanArgs.filterMap parseReelSpanSpec
    let (rEnd, evSeqsRev) := spans.foldl (fun (r, evAcc) sp =>
      let (r', ev) := Collet.Reel.pushRing r sp
      (r', (ev.map (·.seq)).reverse ++ evAcc)) (r0, [])
    let evCsv := formatNatCsv evSeqsRev.reverse
    let blksStr := if rEnd.blocks.isEmpty then "-"
      else String.intercalate ";" (rEnd.blocks.map formatRingBlock)
    IO.println s!"{rEnd.totalBytes}|{rEnd.nextSeq}|{evCsv}|{blksStr}"
    return 0
  | "motion" :: "digits" :: ds =>
    IO.println (toString (ds.foldl (fun n d => Collet.Motion.pushDigit n (parseNat d)) 0))
    return 0
  | "motion" :: "anchor" :: [aS, topS, hS, totalS, countS] =>
    IO.println (toString (Collet.Motion.screenAnchorRow (parseNat aS) (parseNat topS) (parseNat hS)
      (parseNat totalS) (parseNat countS)))
    return 0
  | "motion" :: "align" :: [aS, totalS, hS, curS] =>
    IO.println (toString (Collet.Motion.alignScroll (parseNat aS) (parseNat totalS) (parseNat hS)
      (parseNat curS)))
    return 0
  | "motion" :: "vertical" :: desiredS :: pathS :: rows =>
    let doc := parseMotionDoc rows
    let init : Collet.Motion.Cursor := { pos := { row := 0, col := 0 }, desired := parseNat desiredS }
    let fin := (parseNatCsv pathS).foldl (Collet.Motion.verticalTo doc) init
    IO.println s!"{fin.pos.row}:{fin.pos.col}"
    return 0
  | "motion" :: "word" :: kindS :: countS :: rowS :: colS :: rows =>
    let p := Collet.Motion.wordMotion (parseMotionDoc rows) (parseNat kindS) (parseNat countS)
      { row := parseNat rowS, col := parseNat colS }
    IO.println s!"{p.row}:{p.col}"
    return 0
  | "motion" :: "find" :: [fwdS, tillS, repS, chS, countS, colS, lineS] =>
    match Collet.Motion.charFind (parseNatCsv lineS) (parseNat colS) (fwdS == "1") (tillS == "1")
      (repS == "1") (parseNat chS) (parseNat countS) with
    | none => IO.println "-"
    | some c => IO.println (toString c)
    return 0
  | "motion" :: "normalize" :: [arS, acS, brS, bcS] =>
    let (s, e) := Collet.Motion.normalize { row := parseNat arS, col := parseNat acS }
      { row := parseNat brS, col := parseNat bcS }
    IO.println s!"{s.row}:{s.col}|{e.row}:{e.col}"
    return 0
  | "motion" :: "word-object" :: [aroundS, colS, lineS] =>
    IO.println (formatSpanOpt
      (Collet.Motion.wordObject (parseNatCsv lineS) (parseNat colS) (aroundS == "1")))
    return 0
  | "motion" :: "quote-object" :: [aroundS, colS, qS, lineS] =>
    IO.println (formatSpanOpt
      (Collet.Motion.quoteObject (parseNatCsv lineS) (parseNat colS) (parseNat qS) (aroundS == "1")))
    return 0
  | _ =>
    IO.eprintln "usage: collet-calc <ping|term|tui|draw|canon|proc|diff|index|lens|reel|motion> ..."
    return 2
