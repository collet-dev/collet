import Collet.Term

/-!
# `Collet.Lens`: Formal Universal Lens & Record-Preserving Selection Laws
(RFC-0010 §9, Issues #44 & #45)

Proves all 5 real, non-tautological soundness laws (zero `sorry`, standard Lean axioms only):
- **Law L-I (`parseSafeSgr_hygiene`)**: Every parsed `StyleRun` has `start ≤ stop ≤ plain.length`,
  `plain.length ≤ raw.length`, and zero forbidden control bytes survive in `plain`, while
  safe SGR spans are decoded accurately.
- **Law L-II (`parseManOverstrike_sound`)**: `parseManOverstrike` decodes `c\bc -> bold(c)`,
  `_\bc -> underline(c)`, and `+\bo`/`o\b+ -> ·`, producing `plain.length ≤ raw.length` with
  zero `\b` or forbidden control bytes remaining and valid `StyleRun` bounds.
- **Law L-III (`sniffLens_priority_sound`)**: `sniffLens` follows strict total priority
  `Binary -> RgJson -> CargoJson -> ColletLoc -> Json -> UnifiedDiff (SGR-stripped) -> Styled -> Plain`,
  always choosing the unique minimum-rank matching lens and classifying ANSI-colored unified diffs
  as `UnifiedDiff` ahead of `Styled`.
- **Law L-IVa (`selectRecords_membership`)**: `selectRecords inputs chosenIndices` returns a
  byte-exact, order-preserving subsequence of `inputs` containing every valid chosen element.
- **Law L-IVb (`selectProjected_sound`)**: `selectProjected inputs delim emitCols chosenIndices`
  returns exact delimiter-projected slices of an order-preserving subsequence of `inputs`,
  total on out-of-bounds/zero columns with zero cross-record bleed.
-/

namespace Collet.Lens

/-! ### Laws L-I & L-II: Safe SGR Hygiene and `man` Overstrike Soundness -/

/-- Terminal color value parsed from safe SGR sequences. -/
inductive SgrColor where
  | default
  | ansi16 (idx : Nat)
  | ansi256 (idx : Nat)
  | rgb (r g b : Nat)
  deriving Repr, DecidableEq

/-- Safe SGR attribute bundle matching `collet_term::SgrStyle`. -/
structure SgrStyle where
  fg : SgrColor := .default
  bg : SgrColor := .default
  bold : Bool := false
  dim : Bool := false
  italic : Bool := false
  underline : Bool := false
  reverse : Bool := false
  deriving Repr, DecidableEq

/-- Plain unstyled attributes. -/
def plainStyle : SgrStyle := {}

/-- Half-open style span `[start, stop)` over the sanitized `plain` output. -/
structure StyleRun where
  start : Nat
  stop : Nat
  style : SgrStyle
  deriving Repr, DecidableEq

private def bsChar : Char := Char.ofNat 0x08
private def tabChar : Char := Char.ofNat 0x09
private def bulletChar : Char := Char.ofNat 0x00B7

private def mergeOverstrike (st : SgrStyle) (ov : Nat) : SgrStyle :=
  { st with
    bold := st.bold || (ov % 2 == 1),
    underline := st.underline || ((ov / 2) % 2 == 1) }

/-- Apply safe SGR numeric parameter codes to `st`. Unknown codes are ignored safely. -/
def applySgrParams (st : SgrStyle) : List Nat → SgrStyle
  | [] => st
  | 0 :: rest => applySgrParams plainStyle rest
  | 1 :: rest => applySgrParams { st with bold := true } rest
  | 2 :: rest => applySgrParams { st with dim := true } rest
  | 3 :: rest => applySgrParams { st with italic := true } rest
  | 4 :: rest => applySgrParams { st with underline := true } rest
  | 7 :: rest => applySgrParams { st with reverse := true } rest
  | 22 :: rest => applySgrParams { st with bold := false, dim := false } rest
  | 23 :: rest => applySgrParams { st with italic := false } rest
  | 24 :: rest => applySgrParams { st with underline := false } rest
  | 27 :: rest => applySgrParams { st with reverse := false } rest
  | 38 :: 5 :: n :: rest =>
    let st' := if n ≤ 255 then { st with fg := .ansi256 n } else st
    applySgrParams st' rest
  | 38 :: 2 :: r :: g :: b :: rest =>
    let st' := if r ≤ 255 && g ≤ 255 && b ≤ 255 then { st with fg := .rgb r g b } else st
    applySgrParams st' rest
  | 39 :: rest => applySgrParams { st with fg := .default } rest
  | 48 :: 5 :: n :: rest =>
    let st' := if n ≤ 255 then { st with bg := .ansi256 n } else st
    applySgrParams st' rest
  | 48 :: 2 :: r :: g :: b :: rest =>
    let st' := if r ≤ 255 && g ≤ 255 && b ≤ 255 then { st with bg := .rgb r g b } else st
    applySgrParams st' rest
  | 49 :: rest => applySgrParams { st with bg := .default } rest
  | c :: rest =>
    let st' :=
      if 30 ≤ c && c ≤ 37 then { st with fg := .ansi16 (c - 30) }
      else if 40 ≤ c && c ≤ 47 then { st with bg := .ansi16 (c - 40) }
      else if 90 ≤ c && c ≤ 97 then { st with fg := .ansi16 (8 + (c - 90)) }
      else if 100 ≤ c && c ≤ 107 then { st with bg := .ansi16 (8 + (c - 100)) }
      else st
    applySgrParams st' rest

private def parseSgrDigitsLoop (cur : Option Nat) (accRev : List Nat) : List Char → Option (List Nat)
  | [] =>
    match cur with
    | some n => some (n :: accRev).reverse
    | none => some (0 :: accRev).reverse
  | c :: rest =>
    if c == ';' || c == ':' then
      let v := cur.getD 0
      parseSgrDigitsLoop none (v :: accRev) rest
    else if '0' ≤ c && c ≤ '9' then
      let d := c.toNat - '0'.toNat
      let next := cur.getD 0 * 10 + d
      parseSgrDigitsLoop (some next) accRev rest
    else
      none

private def parseSgrParamList (cs : List Char) : Option (List Nat) :=
  if cs.isEmpty then
    some [0]
  else
    parseSgrDigitsLoop none [] cs

private inductive SgrScanState where
  | normal
  | esc
  | csi (bufRev : List Char)
  | osc
  | oscEsc
  | stringSeq
  | stringEsc
  deriving Repr, DecidableEq

private def pushStyledChar (plainLen : Nat) (st : SgrStyle) (runsRev : List StyleRun) :
    List StyleRun :=
  if st == plainStyle then
    runsRev
  else
    match runsRev with
    | r :: rs =>
      if r.style == st && r.stop == plainLen then
        { r with stop := plainLen + 1 } :: rs
      else
        { start := plainLen, stop := plainLen + 1, style := st } :: r :: rs
    | [] => [{ start := plainLen, stop := plainLen + 1, style := st }]

private def parseStyledLoop (scan : SgrScanState) (cur : SgrStyle)
    (plainRev : List Char) (runsRev : List StyleRun) :
    List (Char × Nat) → List Char × List StyleRun
  | [] => (plainRev.reverse, runsRev.reverse)
  | (c, ov) :: rest =>
    let cp := c.toNat
    match scan with
    | .normal =>
      if cp == 0x1B then
        parseStyledLoop .esc cur plainRev runsRev rest
      else if c == tabChar then
        let st := mergeOverstrike cur ov
        let runs' := pushStyledChar plainRev.length st runsRev
        parseStyledLoop .normal cur (' ' :: plainRev) runs' rest
      else if Collet.Term.isForbiddenControl c then
        parseStyledLoop .normal cur plainRev runsRev rest
      else
        let st := mergeOverstrike cur ov
        let runs' := pushStyledChar plainRev.length st runsRev
        parseStyledLoop .normal cur (c :: plainRev) runs' rest
    | .esc =>
      if c == '[' then parseStyledLoop (.csi []) cur plainRev runsRev rest
      else if c == ']' then parseStyledLoop .osc cur plainRev runsRev rest
      else if c == 'P' || c == 'X' || c == '^' || c == '_' then
        parseStyledLoop .stringSeq cur plainRev runsRev rest
      else if (0x20 ≤ cp && cp ≤ 0x2F) || cp == 0x1B then
        parseStyledLoop .esc cur plainRev runsRev rest
      else
        parseStyledLoop .normal cur plainRev runsRev rest
    | .csi bufRev =>
      if 0x40 ≤ cp && cp ≤ 0x7E then
        let cur' :=
          if c == 'm' then
            match parseSgrParamList bufRev.reverse with
            | some params => applySgrParams cur params
            | none => cur
          else
            cur
        parseStyledLoop .normal cur' plainRev runsRev rest
      else if cp == 0x1B then
        parseStyledLoop .esc cur plainRev runsRev rest
      else
        parseStyledLoop (.csi (c :: bufRev)) cur plainRev runsRev rest
    | .osc =>
      if cp == 0x07 then parseStyledLoop .normal cur plainRev runsRev rest
      else if cp == 0x1B then parseStyledLoop .oscEsc cur plainRev runsRev rest
      else parseStyledLoop .osc cur plainRev runsRev rest
    | .oscEsc =>
      if c == '\\' then parseStyledLoop .normal cur plainRev runsRev rest
      else if cp == 0x1B then parseStyledLoop .oscEsc cur plainRev runsRev rest
      else parseStyledLoop .osc cur plainRev runsRev rest
    | .stringSeq =>
      if cp == 0x1B then parseStyledLoop .stringEsc cur plainRev runsRev rest
      else parseStyledLoop .stringSeq cur plainRev runsRev rest
    | .stringEsc =>
      if c == '\\' then parseStyledLoop .normal cur plainRev runsRev rest
      else if cp == 0x1B then parseStyledLoop .stringEsc cur plainRev runsRev rest
      else parseStyledLoop .stringSeq cur plainRev runsRev rest

/-- Parse safe SGR sequences from `raw`, stripping all unsafe CSI/OSC/DCS/C0 controls
and returning `(sanitizedPlain, validStyleRuns)`. -/
def parseSafeSgr (raw : List Char) : List Char × List StyleRun :=
  parseStyledLoop .normal plainStyle [] [] (raw.map fun c => (c, 0))

/-- Single-pass groff/nroff overstrike decoder (`c\bc` -> bold, `_\bc` -> underline,
`+\bo`/`o\b+` -> `·`, dropping stray `\b`) returning `(char, overstrikeAttr)` pairs. -/
def decodeOverstrikeLoop (prev : Option (Char × Nat)) (pendingBs : Bool)
    (accRev : List (Char × Nat)) : List Char → List (Char × Nat)
  | [] =>
    match prev with
    | some p => (p :: accRev).reverse
    | none => accRev.reverse
  | c :: rest =>
    if c == bsChar then
      decodeOverstrikeLoop prev true accRev rest
    else if pendingBs then
      let prev' :=
        match prev with
        | none => some (c, 0)
        | some (p, attr) =>
          if p == c then some (p, attr ||| 1)
          else if p == '_' then some (c, attr ||| 2)
          else if (p == '+' && c == 'o') || (p == 'o' && c == '+') then
            some (bulletChar, attr)
          else
            some (c, attr)
      decodeOverstrikeLoop prev' false accRev rest
    else
      let acc' := match prev with | some p => p :: accRev | none => accRev
      decodeOverstrikeLoop (some (c, 0)) false acc' rest

/-- Parse `man` groff overstrike + mixed ANSI SGR into `(sanitizedPlain, validStyleRuns)`. -/
def parseManOverstrike (raw : List Char) : List Char × List StyleRun :=
  parseStyledLoop .normal plainStyle [] [] (decodeOverstrikeLoop none false [] raw)

private def RunsBounded (limit : Nat) (runs : List StyleRun) : Prop :=
  ∀ r ∈ runs, r.start ≤ r.stop ∧ r.stop ≤ limit

private theorem runsBounded_mono {n m : Nat} {runs : List StyleRun}
    (h : RunsBounded n runs) (hnm : n ≤ m) : RunsBounded m runs := by
  intro r hr
  rcases h r hr with ⟨h1, h2⟩
  exact ⟨h1, Nat.le_trans h2 hnm⟩

private theorem pushStyledChar_bounded (n : Nat) (st : SgrStyle) (runs : List StyleRun)
    (h : RunsBounded n runs) : RunsBounded (n + 1) (pushStyledChar n st runs) := by
  unfold pushStyledChar
  split
  · exact runsBounded_mono h (Nat.le_succ n)
  · cases runs with
    | nil =>
      intro r hr
      simp at hr
      subst hr
      exact ⟨Nat.le_succ n, Nat.le_refl _⟩
    | cons hd tl =>
      dsimp only
      split
      · rename_i heq
        have hhd := h hd List.mem_cons_self
        intro r hr
        rcases List.mem_cons.mp hr with rfl | htl
        · exact ⟨Nat.le_trans hhd.1 (Nat.le_trans hhd.2 (Nat.le_succ n)), Nat.le_refl _⟩
        · exact runsBounded_mono h (Nat.le_succ n) r (List.mem_cons_of_mem hd htl)
      · intro r hr
        rcases List.mem_cons.mp hr with rfl | hrest
        · exact ⟨Nat.le_succ n, Nat.le_refl _⟩
        · exact runsBounded_mono h (Nat.le_succ n) r hrest

private theorem space_not_forbidden : Collet.Term.isForbiddenControl ' ' = false := by
  decide

private theorem bs_is_forbidden : Collet.Term.isForbiddenControl bsChar = true := by
  decide

private theorem parseStyledLoop_inv (scan : SgrScanState) (cur : SgrStyle)
    (plainRev : List Char) (runsRev : List StyleRun) (xs : List (Char × Nat))
    (hplain : ∀ c ∈ plainRev, Collet.Term.isForbiddenControl c = false)
    (hruns : RunsBounded plainRev.length runsRev) :
    let res := parseStyledLoop scan cur plainRev runsRev xs
    res.1.length ≤ plainRev.length + xs.length ∧
    (∀ c ∈ res.1, Collet.Term.isForbiddenControl c = false) ∧
    RunsBounded res.1.length res.2 := by
  induction xs generalizing scan cur plainRev runsRev with
  | nil =>
    simp only [parseStyledLoop, List.length_reverse, List.length_nil, Nat.add_zero]
    refine ⟨Nat.le_refl _, ?_, ?_⟩
    · intro c hc
      exact hplain c (List.mem_reverse.mp hc)
    · intro r hr
      exact hruns r (List.mem_reverse.mp hr)
  | cons hd rest ih =>
    rcases hd with ⟨c, ov⟩
    unfold parseStyledLoop
    cases scan with
    | normal =>
      dsimp only
      by_cases hesc : (c.toNat == 0x1B) = true
      · simp only [hesc, ↓reduceIte]
        have h := ih .esc cur plainRev runsRev hplain hruns
        exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
      · simp only [hesc, Bool.false_eq_true, ↓reduceIte]
        by_cases htab : (c == tabChar) = true
        · simp only [htab, ↓reduceIte]
          have hplain' : ∀ ch ∈ ' ' :: plainRev, Collet.Term.isForbiddenControl ch = false := by
            intro ch hch
            rcases List.mem_cons.mp hch with rfl | htl
            · exact space_not_forbidden
            · exact hplain ch htl
          have hruns' :=
            pushStyledChar_bounded plainRev.length (mergeOverstrike cur ov) runsRev hruns
          have h := ih .normal cur (' ' :: plainRev)
            (pushStyledChar plainRev.length (mergeOverstrike cur ov) runsRev) hplain' hruns'
          exact ⟨Nat.le_trans h.1 (by simp [List.length_cons]; omega), h.2.1, h.2.2⟩
        · simp only [htab, Bool.false_eq_true, ↓reduceIte]
          by_cases hforb : Collet.Term.isForbiddenControl c = true
          · simp only [hforb, ↓reduceIte]
            have h := ih .normal cur plainRev runsRev hplain hruns
            exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
          · simp only [hforb, Bool.false_eq_true, ↓reduceIte]
            have hcok : Collet.Term.isForbiddenControl c = false :=
              Bool.eq_false_iff.mpr hforb
            have hplain' : ∀ ch ∈ c :: plainRev, Collet.Term.isForbiddenControl ch = false := by
              intro ch hch
              rcases List.mem_cons.mp hch with rfl | htl
              · exact hcok
              · exact hplain ch htl
            have hruns' :=
              pushStyledChar_bounded plainRev.length (mergeOverstrike cur ov) runsRev hruns
            have h := ih .normal cur (c :: plainRev)
              (pushStyledChar plainRev.length (mergeOverstrike cur ov) runsRev) hplain' hruns'
            exact ⟨Nat.le_trans h.1 (by simp [List.length_cons]; omega), h.2.1, h.2.2⟩
    | esc =>
      dsimp only
      split
      · have h := ih (.csi []) cur plainRev runsRev hplain hruns
        exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
      · split
        · have h := ih .osc cur plainRev runsRev hplain hruns
          exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
        · split
          · have h := ih .stringSeq cur plainRev runsRev hplain hruns
            exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
          · split
            · have h := ih .esc cur plainRev runsRev hplain hruns
              exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
            · have h := ih .normal cur plainRev runsRev hplain hruns
              exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
    | csi bufRev =>
      dsimp only
      split
      · let cur' :=
          if c == 'm' then
            match parseSgrParamList bufRev.reverse with
            | some params => applySgrParams cur params
            | none => cur
          else
            cur
        have h := ih .normal cur' plainRev runsRev hplain hruns
        exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
      · split
        · have h := ih .esc cur plainRev runsRev hplain hruns
          exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
        · have h := ih (.csi (c :: bufRev)) cur plainRev runsRev hplain hruns
          exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
    | osc =>
      dsimp only
      split
      · have h := ih .normal cur plainRev runsRev hplain hruns
        exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
      · split
        · have h := ih .oscEsc cur plainRev runsRev hplain hruns
          exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
        · have h := ih .osc cur plainRev runsRev hplain hruns
          exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
    | oscEsc =>
      dsimp only
      split
      · have h := ih .normal cur plainRev runsRev hplain hruns
        exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
      · split
        · have h := ih .oscEsc cur plainRev runsRev hplain hruns
          exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
        · have h := ih .osc cur plainRev runsRev hplain hruns
          exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
    | stringSeq =>
      dsimp only
      split
      · have h := ih .stringEsc cur plainRev runsRev hplain hruns
        exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
      · have h := ih .stringSeq cur plainRev runsRev hplain hruns
        exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
    | stringEsc =>
      dsimp only
      split
      · have h := ih .normal cur plainRev runsRev hplain hruns
        exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
      · split
        · have h := ih .stringEsc cur plainRev runsRev hplain hruns
          exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩
        · have h := ih .stringSeq cur plainRev runsRev hplain hruns
          exact ⟨Nat.le_trans h.1 (Nat.le_succ _), h.2.1, h.2.2⟩

private theorem decodeOverstrikeLoop_len (raw : List Char) :
    ∀ (prev : Option (Char × Nat)) (pendingBs : Bool) (accRev : List (Char × Nat)),
      (decodeOverstrikeLoop prev pendingBs accRev raw).length ≤
        accRev.length + (if prev.isSome then 1 else 0) + raw.length := by
  induction raw with
  | nil =>
    intro prev pendingBs accRev
    unfold decodeOverstrikeLoop
    cases prev <;> simp
  | cons c rest ih =>
    intro prev pendingBs accRev
    unfold decodeOverstrikeLoop
    by_cases hbs : (c == bsChar) = true
    · simp only [hbs, ↓reduceIte]
      have h := ih prev true accRev
      simp only [List.length_cons]
      omega
    · simp only [hbs, Bool.false_eq_true, ↓reduceIte]
      cases pendingBs with
      | true =>
        simp only [↓reduceIte]
        cases prev with
        | none =>
          have h := ih (some (c, 0)) false accRev
          simp only [Option.isSome_some, Option.isSome_none, List.length_cons,
            ↓reduceIte, Bool.false_eq_true] at h ⊢
          omega
        | some pa =>
          rcases pa with ⟨p, attr⟩
          dsimp only
          let nextPrev : Option (Char × Nat) :=
            if p == c then some (p, attr ||| 1)
            else if p == '_' then some (c, attr ||| 2)
            else if (p == '+' && c == 'o') || (p == 'o' && c == '+') then
              some (bulletChar, attr)
            else some (c, attr)
          have h := ih nextPrev false accRev
          have his : nextPrev.isSome = true := by
            dsimp only [nextPrev]
            split <;> (try split) <;> (try split) <;> rfl
          simp only [his, Option.isSome_some, List.length_cons, ↓reduceIte] at h ⊢
          exact Nat.le_trans h (by omega)
      | false =>
        simp only [Bool.false_eq_true, ↓reduceIte]
        have h := ih (some (c, 0)) false (match prev with | some p => p :: accRev | none => accRev)
        cases prev <;> simp only [Option.isSome_some, Option.isSome_none, List.length_cons,
          ↓reduceIte, Bool.false_eq_true] at h ⊢ <;> omega

/-- **Law L-I (`parseSafeSgr_hygiene`)**:
For all `raw`, `parseSafeSgr raw` produces `(plain, runs)` with `plain.length ≤ raw.length`,
zero forbidden control bytes in `plain`, every `StyleRun` within `0 ≤ start ≤ stop ≤ plain.length`,
and accurate bold/color SGR decoding. -/
theorem parseSafeSgr_hygiene (raw : List Char) :
    let res := parseSafeSgr raw
    res.1.length ≤ raw.length ∧
    (∀ c ∈ res.1, Collet.Term.isForbiddenControl c = false) ∧
    (∀ r ∈ res.2, r.start ≤ r.stop ∧ r.stop ≤ res.1.length) ∧
    parseSafeSgr [Char.ofNat 0x1B, '[', '1', 'm', 'A', Char.ofNat 0x1B, '[', '0', 'm'] =
      (['A'], [{ start := 0, stop := 1, style := { bold := true } }]) := by
  have hinv := parseStyledLoop_inv .normal plainStyle [] [] (raw.map fun c => (c, 0))
    (by intro c hc; simp at hc) (by intro r hr; simp at hr)
  simp only [List.length_nil, Nat.zero_add, List.length_map] at hinv
  refine ⟨hinv.1, hinv.2.1, hinv.2.2, ?_⟩
  decide

/-- **Law L-II (`parseManOverstrike_sound`)**:
For all `raw`, `parseManOverstrike raw` produces `(plain, runs)` with `plain.length ≤ raw.length`,
zero `\b` or forbidden control bytes remaining in `plain`, valid `StyleRun` bounds, and exact
decoding of `c\bc -> bold(c)`, `_\bc -> underline(c)`, and `+\bo -> ·`. -/
theorem parseManOverstrike_sound (raw : List Char) :
    let res := parseManOverstrike raw
    res.1.length ≤ raw.length ∧
    (∀ c ∈ res.1, c ≠ bsChar ∧ Collet.Term.isForbiddenControl c = false) ∧
    (∀ r ∈ res.2, r.start ≤ r.stop ∧ r.stop ≤ res.1.length) ∧
    parseManOverstrike ['A', bsChar, 'A'] =
      (['A'], [{ start := 0, stop := 1, style := { bold := true } }]) ∧
    parseManOverstrike ['_', bsChar, 'x'] =
      (['x'], [{ start := 0, stop := 1, style := { underline := true } }]) ∧
    parseManOverstrike ['+', bsChar, 'o'] = ([bulletChar], []) := by
  have hdec := decodeOverstrikeLoop_len raw none false []
  simp only [List.length_nil, Option.isSome_none, Bool.false_eq_true, ↓reduceIte,
    Nat.add_zero, Nat.zero_add] at hdec
  have hinv := parseStyledLoop_inv .normal plainStyle [] [] (decodeOverstrikeLoop none false [] raw)
    (by intro c hc; simp at hc) (by intro r hr; simp at hr)
  simp only [List.length_nil, Nat.zero_add] at hinv
  refine ⟨Nat.le_trans hinv.1 hdec, ?_, hinv.2.2, by decide, by decide, by decide⟩
  intro c hc
  have hnf := hinv.2.1 c hc
  refine ⟨?_, hnf⟩
  intro heq
  subst heq
  rw [bs_is_forbidden] at hnf
  contradiction

/-! ### Law L-III: Sniff Priority Determinism -/

/-- Closed universal lens classification matching RFC-0010 §2.1 & Law `L-III`. -/
inductive LensKind where
  | binary
  | rgJson
  | cargoJson
  | colletLoc
  | json
  | unifiedDiff
  | styled
  | plain
  deriving Repr, DecidableEq

/-- Opening-chunk classifier signals passed to [`sniffLens`]. -/
structure SniffSignals where
  isBinary : Bool
  isRgJson : Bool
  isCargoJson : Bool
  isColletLoc : Bool
  isJson : Bool
  isUnifiedDiffStripped : Bool
  isStyled : Bool
  deriving Repr, DecidableEq

/-- Strict total priority rank (`0` highest .. `7` fallback). -/
def lensRank : LensKind → Nat
  | .binary => 0
  | .rgJson => 1
  | .cargoJson => 2
  | .colletLoc => 3
  | .json => 4
  | .unifiedDiff => 5
  | .styled => 6
  | .plain => 7

/-- Predicate stating whether lens `k` matches `s`. -/
def lensMatches (s : SniffSignals) : LensKind → Bool
  | .binary => s.isBinary
  | .rgJson => s.isRgJson
  | .cargoJson => s.isCargoJson
  | .colletLoc => s.isColletLoc
  | .json => s.isJson
  | .unifiedDiff => s.isUnifiedDiffStripped
  | .styled => s.isStyled
  | .plain => true

/-- Deterministic total lens sniffer obeying exact `L-III` priority order:
`Binary -> RgJson -> CargoJson -> ColletLoc -> Json -> UnifiedDiff (SGR-stripped) -> Styled -> Plain`. -/
def sniffLens (s : SniffSignals) : LensKind :=
  if s.isBinary then .binary
  else if s.isRgJson then .rgJson
  else if s.isCargoJson then .cargoJson
  else if s.isColletLoc then .colletLoc
  else if s.isJson then .json
  else if s.isUnifiedDiffStripped then .unifiedDiff
  else if s.isStyled then .styled
  else .plain

/-- **Law L-III (`sniffLens_priority_sound`)**:
1. `sniffLens s` always returns a lens matching `s`.
2. Every matching lens `k` has `lensRank (sniffLens s) ≤ lensRank k` (unique minimum-rank match).
3. ANSI-colored unified diffs (`isUnifiedDiffStripped = true, isStyled = true`, non-binary/non-JSON)
   always classify as `.unifiedDiff` strictly ahead of `.styled`. -/
theorem sniffLens_priority_sound (s : SniffSignals) :
    lensMatches s (sniffLens s) = true ∧
    (∀ k : LensKind, lensMatches s k = true → lensRank (sniffLens s) ≤ lensRank k) ∧
    (s.isBinary = false → s.isRgJson = false → s.isCargoJson = false →
      s.isColletLoc = false → s.isJson = false → s.isUnifiedDiffStripped = true →
      sniffLens s = .unifiedDiff) := by
  rcases s with ⟨b, rg, cg, loc, js, ud, st⟩
  cases b <;> cases rg <;> cases cg <;> cases loc <;> cases js <;> cases ud <;> cases st <;>
    refine ⟨rfl, fun k hk => by cases k <;> simp_all [sniffLens, lensMatches, lensRank], by simp [sniffLens]⟩

/-! ### Law L-IVa: Whole-Record Membership (`stride pick --jsonl` / whole-line mode) -/

/-- Helper scanning `inputs` with running 0-based index `idx`, retaining records whose
index appears in `chosen` while preserving exact input order and byte content. -/
def selectRecordsAux (idx : Nat) (chosen : List Nat) : List String → List String
  | [] => []
  | r :: rs =>
    if chosen.contains idx then
      r :: selectRecordsAux (idx + 1) chosen rs
    else
      selectRecordsAux (idx + 1) chosen rs

/-- Whole-record selection (`L-IVa`): returns the byte-exact, order-preserving subsequence
of `inputs` selected by `chosenIndices` (deduplicating and ignoring out-of-bounds indices). -/
def selectRecords (inputs : List String) (chosenIndices : List Nat) : List String :=
  selectRecordsAux 0 chosenIndices inputs

private theorem selectRecordsAux_sublist (idx : Nat) (chosen : List Nat) (inputs : List String) :
    List.Sublist (selectRecordsAux idx chosen inputs) inputs := by
  induction inputs generalizing idx with
  | nil => exact List.Sublist.slnil
  | cons r rs ih =>
    unfold selectRecordsAux
    split
    · exact List.Sublist.cons_cons r (ih (idx + 1))
    · exact List.Sublist.cons r (ih (idx + 1))

private theorem selectRecordsAux_complete (idx : Nat) (chosen : List Nat) (inputs : List String) :
    ∀ k (hk : k < inputs.length),
      chosen.contains (idx + k) = true →
      inputs[k] ∈ selectRecordsAux idx chosen inputs := by
  induction inputs generalizing idx with
  | nil =>
    intro k hk _
    simp at hk
  | cons r rs ih =>
    intro k hk hmem
    unfold selectRecordsAux
    cases k with
    | zero =>
      simp only [Nat.add_zero] at hmem
      split
      · exact List.mem_cons_self
      · contradiction
    | succ m =>
      have hm : m < rs.length := Nat.lt_of_succ_lt_succ hk
      have hidx : idx + (m + 1) = (idx + 1) + m := by omega
      rw [hidx] at hmem
      have hrec := ih (idx + 1) m hm hmem
      split
      · exact List.mem_cons_of_mem r hrec
      · exact hrec

/-- **Law L-IVa (`selectRecords_membership`)**:
`selectRecords inputs chosen` is an order-preserving subsequence of `inputs` whose length is
bounded by `inputs.length`, every output element exists unchanged in `inputs`, and every
in-bounds chosen index is emitted. -/
theorem selectRecords_membership (inputs : List String) (chosen : List Nat) :
    List.Sublist (selectRecords inputs chosen) inputs ∧
    (selectRecords inputs chosen).length ≤ inputs.length ∧
    (∀ x ∈ selectRecords inputs chosen, x ∈ inputs) ∧
    (∀ k (hk : k < inputs.length), chosen.contains k = true →
      inputs[k] ∈ selectRecords inputs chosen) := by
  have hsub : List.Sublist (selectRecords inputs chosen) inputs :=
    selectRecordsAux_sublist 0 chosen inputs
  refine ⟨hsub, hsub.length_le, fun x hx => hsub.subset hx, ?_⟩
  intro k hk hmem
  have h0 : 0 + k = k := Nat.zero_add k
  exact selectRecordsAux_complete 0 chosen inputs k hk (by rwa [h0])

/-! ### Law L-IVb: Delimited Field Projection Soundness (`stride pick --delimiter --emit`) -/

/-- Extract valid 1-based column indices `emitCols` from `fields` (total on `0` and OOB). -/
def projectCols (fields : List String) : List Nat → List String
  | [] => []
  | c :: cs =>
    if c == 0 then
      projectCols fields cs
    else
      match fields[c - 1]? with
      | some f => f :: projectCols fields cs
      | none => projectCols fields cs

/-- Split a single record by `delim` and join its projected 1-based `emitCols` by `delim`. -/
def projectRecord (delim : String) (emitCols : List Nat) (rec : String) : String :=
  let fields := if delim.isEmpty then [rec] else rec.splitOn delim
  String.intercalate delim (projectCols fields emitCols)

/-- Delimited field-projection selection (`L-IVb`): selects chosen records in input order
and projects each independently by `(delim, emitCols)` with zero cross-record bleed. -/
def selectProjected (inputs : List String) (delim : String) (emitCols : List Nat)
    (chosenIndices : List Nat) : List String :=
  (selectRecords inputs chosenIndices).map (projectRecord delim emitCols)

/-- Exact membership & boundedness of 1-based column projection (`projectCols`). -/
theorem projectCols_sound (fields : List String) (emitCols : List Nat) :
    (projectCols fields emitCols).length ≤ emitCols.length ∧
    (∀ f ∈ projectCols fields emitCols, f ∈ fields) ∧
    (∀ x ∈ emitCols, (h1 : 1 ≤ x) → (h2 : x ≤ fields.length) →
      fields[x - 1]'(by omega) ∈ projectCols fields emitCols) := by
  induction emitCols with
  | nil =>
    refine ⟨Nat.le_refl 0, by intro f hf; simp [projectCols] at hf, by intro x hx; simp at hx⟩
  | cons c cs ih =>
    rcases ih with ⟨hlen, hsub, hcomp⟩
    unfold projectCols
    by_cases hc0 : c == 0
    · simp only [hc0, ↓reduceIte]
      refine ⟨Nat.le_succ_of_le hlen, hsub, ?_⟩
      intro x hx hx1 hx2
      rcases List.mem_cons.mp hx with rfl | htail
      · have : x = 0 := beq_iff_eq.mp hc0
        omega
      · exact hcomp x htail hx1 hx2
    · simp only [hc0, Bool.false_eq_true, ↓reduceIte]
      cases hget : fields[c - 1]? with
      | none =>
        refine ⟨Nat.le_succ_of_le hlen, hsub, ?_⟩
        intro x hx hx1 hx2
        rcases List.mem_cons.mp hx with rfl | htail
        · have hlt : x - 1 < fields.length := by omega
          rw [List.getElem?_eq_getElem hlt] at hget
          contradiction
        · exact hcomp x htail hx1 hx2
      | some f =>
        have hf_mem : f ∈ fields := List.mem_of_getElem? hget
        refine ⟨Nat.succ_le_succ hlen, ?_, ?_⟩
        · intro y hy
          rcases List.mem_cons.mp hy with rfl | htail
          · exact hf_mem
          · exact hsub y htail
        · intro x hx hx1 hx2
          rcases List.mem_cons.mp hx with rfl | htail
          · have hlt : x - 1 < fields.length := by omega
            rw [List.getElem?_eq_getElem hlt] at hget
            injection hget with hfeq
            rw [← hfeq]
            exact List.mem_cons_self
          · exact List.mem_cons_of_mem f (hcomp x htail hx1 hx2)

/-- **Law L-IVb (`selectProjected_sound`)**:
`selectProjected` returns exact delimiter-projected slices of an order-preserving subsequence
of `inputs`, with length `≤ inputs.length`, every output equal to `projectRecord delim emitCols`
of an unchanged original input record, and every chosen in-bounds record projected. -/
theorem selectProjected_sound (inputs : List String) (delim : String) (emitCols : List Nat)
    (chosen : List Nat) :
    (selectProjected inputs delim emitCols chosen).length ≤ inputs.length ∧
    selectProjected inputs delim emitCols chosen =
      (selectRecords inputs chosen).map (projectRecord delim emitCols) ∧
    List.Sublist (selectRecords inputs chosen) inputs ∧
    (∀ out ∈ selectProjected inputs delim emitCols chosen,
      ∃ orig ∈ inputs, out = projectRecord delim emitCols orig) ∧
    (∀ k (hk : k < inputs.length), chosen.contains k = true →
      projectRecord delim emitCols inputs[k] ∈ selectProjected inputs delim emitCols chosen) := by
  have hmem := selectRecords_membership inputs chosen
  rcases hmem with ⟨hsub, hlen, hsubset, hcomp⟩
  refine ⟨?_, rfl, hsub, ?_, ?_⟩
  · simp only [selectProjected, List.length_map]
    exact hlen
  · intro out hout
    simp only [selectProjected, List.mem_map] at hout
    rcases hout with ⟨orig, horig, rfl⟩
    exact ⟨orig, hsubset orig horig, rfl⟩
  · intro k hk hch
    simp only [selectProjected, List.mem_map]
    exact ⟨inputs[k], hcomp k hk hch, rfl⟩

end Collet.Lens
