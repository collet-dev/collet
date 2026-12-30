/-!
# `Collet.Term`: Terminal Sanitization, Tab-Stop & Readline Framing Laws (RFC-0001 §4.4)

Proves:
1. Bounded tab-stop clamping (`1 ≤ clampTabWidth raw ≤ 16`) and deterministic tab-stop
   advance (`col < nextTabStop col tw ≤ col + tw` and `nextTabStop col tw % tw = 0`).
2. Escape Non-Injection: `sanitize cs` contains zero C0/C1/ESC/DEL/bidi-override
   codepoints, is the identity on safe input, and is idempotent (`sanitize (sanitize cs) = sanitize cs`).
3. Prompt Visible-Width Invariance & Balanced Readline Framing: `renderPrompt` wraps
   every escape sequence strictly inside balanced, non-nested `[\x01, \x02]` spans with
   zero unframed `ESC` bytes, and stripping ignored spans recovers the exact tracked
   visible column width and zero forbidden control characters.
-/

namespace Collet.Term

/-- Readline `RL_PROMPT_START_IGNORE` (`\x01`). -/
def rlStart : Char := Char.ofNat 0x01

/-- Readline `RL_PROMPT_END_IGNORE` (`\x02`). -/
def rlEnd : Char := Char.ofNat 0x02

/-- ASCII `ESC` (`\x1b`). -/
def escChar : Char := Char.ofNat 0x1B

/-- Clamp raw tab width into `[1, 16]`. -/
def clampTabWidth (raw : Nat) : Nat :=
  if raw < 1 then 1 else if raw > 16 then 16 else raw

/-- Next tab-stop column strictly greater than `col` for a tab width `tw`. -/
def nextTabStop (col tw : Nat) : Nat :=
  let step := clampTabWidth tw
  col + (step - col % step)

/-- Returns `true` iff `c` is a C0/C1 control, DEL, or Unicode bidi control/override. -/
def isForbiddenControl (c : Char) : Bool :=
  let cp := c.toNat
  cp ≤ 0x1F ||
  cp == 0x7F ||
  (0x80 ≤ cp && cp ≤ 0x9F) ||
  (0x202A ≤ cp && cp ≤ 0x202E) ||
  (0x2066 ≤ cp && cp ≤ 0x2069) ||
  cp == 0x200E ||
  cp == 0x200F ||
  cp == 0x061C

inductive SanitizeState where
  | normal
  | esc
  | csi
  | osc
  | oscEsc
  | stringSeq
  | stringEsc
  deriving Repr, DecidableEq

def sanitizeStep (st : SanitizeState) (c : Char) : SanitizeState × Option Char :=
  let cp := c.toNat
  match st with
  | .normal =>
    if cp == 0x1B then (.esc, none)
    else if isForbiddenControl c then (.normal, none)
    else (.normal, some c)
  | .esc =>
    if c == '[' then (.csi, none)
    else if c == ']' then (.osc, none)
    else if c == 'P' || c == 'X' || c == '^' || c == '_' then (.stringSeq, none)
    else if (0x20 ≤ cp && cp ≤ 0x2F) || cp == 0x1B then (.esc, none)
    else (.normal, none)
  | .csi =>
    if 0x40 ≤ cp && cp ≤ 0x7E then (.normal, none)
    else if cp == 0x1B then (.esc, none)
    else (.csi, none)
  | .osc =>
    if cp == 0x07 then (.normal, none)
    else if cp == 0x1B then (.oscEsc, none)
    else (.osc, none)
  | .oscEsc =>
    if c == '\\' then (.normal, none)
    else if cp == 0x1B then (.oscEsc, none)
    else (.osc, none)
  | .stringSeq =>
    if cp == 0x1B then (.stringEsc, none)
    else (.stringSeq, none)
  | .stringEsc =>
    if c == '\\' then (.normal, none)
    else if cp == 0x1B then (.stringEsc, none)
    else (.stringSeq, none)

def sanitizeFrom (st : SanitizeState) : List Char → List Char
  | [] => []
  | c :: cs =>
    match sanitizeStep st c with
    | (st', none) => sanitizeFrom st' cs
    | (st', some out) => out :: sanitizeFrom st' cs

/-- Strip all escape sequences, C0/C1 controls, DEL, and Unicode bidi overrides. -/
def sanitize (cs : List Char) : List Char :=
  sanitizeFrom .normal cs

/-! ### Readline `\x01...\x02` Prompt Framing -/

inductive PromptOp where
  | text (cs : List Char)
  | escape (cs : List Char)
  deriving Repr, DecidableEq

def filterPromptEscape (cs : List Char) : List Char :=
  cs.filter fun c => c != rlStart && c != rlEnd

def visibleWidth (charWidth : Char → Nat) : List Char → Nat
  | [] => 0
  | c :: cs => charWidth c + visibleWidth charWidth cs

/-- Render a list of prompt operations into `(framedChars, trackedVisibleWidth)`. -/
def renderPrompt (charWidth : Char → Nat) : List PromptOp → List Char × Nat
  | [] => ([], 0)
  | .text cs :: ops =>
    let clean := sanitize cs
    let (rest, rw) := renderPrompt charWidth ops
    (clean ++ rest, visibleWidth charWidth clean + rw)
  | .escape seq :: ops =>
    let filtered := filterPromptEscape seq
    let (rest, rw) := renderPrompt charWidth ops
    if filtered.isEmpty then
      (rest, rw)
    else
      (rlStart :: (filtered ++ rlEnd :: rest), rw)

/-- Validate and strip balanced, non-nested `[\x01, \x02]` Readline ignore spans.
Returns `none` if markers are nested/unbalanced or if an `ESC` appears outside a span. -/
def stripIgnoredLoop (inIgnore : Bool) : List Char → Option (List Char)
  | [] => if inIgnore then none else some []
  | c :: cs =>
    if c == rlStart then
      if inIgnore then none else stripIgnoredLoop true cs
    else if c == rlEnd then
      if inIgnore then stripIgnoredLoop false cs else none
    else if inIgnore then
      stripIgnoredLoop true cs
    else if c == escChar then
      none
    else
      (stripIgnoredLoop false cs).map (c :: ·)

def stripIgnored (cs : List Char) : Option (List Char) :=
  stripIgnoredLoop false cs

/-! ### Proofs for `Collet.Term` -/

theorem clampTabWidth_bounds (raw : Nat) :
    1 ≤ clampTabWidth raw ∧ clampTabWidth raw ≤ 16 := by
  unfold clampTabWidth
  split
  · omega
  · split <;> omega

theorem nextTabStop_gt (col tw : Nat) :
    col < nextTabStop col tw := by
  unfold nextTabStop
  dsimp only
  have h := clampTabWidth_bounds tw
  have hmod : col % clampTabWidth tw < clampTabWidth tw := Nat.mod_lt col (by omega)
  omega

theorem nextTabStop_le_add (col tw : Nat) :
    nextTabStop col tw ≤ col + clampTabWidth tw := by
  unfold nextTabStop
  dsimp only
  omega

theorem nextTabStop_multiple (col tw : Nat) :
    nextTabStop col tw % clampTabWidth tw = 0 := by
  unfold nextTabStop
  dsimp only
  have hpos : 0 < clampTabWidth tw := (clampTabWidth_bounds tw).1
  have hmod : col % clampTabWidth tw < clampTabWidth tw := Nat.mod_lt col hpos
  have hdiv : col = clampTabWidth tw * (col / clampTabWidth tw) + col % clampTabWidth tw :=
    (Nat.div_add_mod col (clampTabWidth tw)).symm
  have heq :
      col + (clampTabWidth tw - col % clampTabWidth tw) =
      clampTabWidth tw * (col / clampTabWidth tw + 1) := by
    rw [Nat.mul_add, Nat.mul_one]
    omega
  rw [heq]
  exact Nat.mul_mod_right (clampTabWidth tw) (col / clampTabWidth tw + 1)

private theorem sanitizeStep_emits_safe (st : SanitizeState) (c out : Char)
    (h : (sanitizeStep st c).2 = some out) :
    isForbiddenControl out = false := by
  cases st <;> simp [sanitizeStep] at h
  · split at h
    · simp at h
    · split at h
      · simp at h
      · simp only [Option.some.injEq] at h
        subst h
        rename_i _ hnf
        exact Bool.eq_false_iff.mpr hnf
  · split at h <;> try simp at h
    split at h <;> try simp at h
    split at h <;> try simp at h
    split at h <;> simp at h
  · split at h <;> try simp at h
    split at h <;> simp at h
  · split at h <;> try simp at h
    split at h <;> simp at h
  · split at h <;> try simp at h
    split at h <;> simp at h
  · split at h <;> simp at h
  · split at h <;> try simp at h
    split at h <;> simp at h

private theorem sanitizeFrom_no_forbidden (st : SanitizeState) (cs : List Char) :
    ∀ c ∈ sanitizeFrom st cs, isForbiddenControl c = false := by
  induction cs generalizing st with
  | nil =>
    intro c hc
    simp [sanitizeFrom] at hc
  | cons x xs ih =>
    intro c hc
    unfold sanitizeFrom at hc
    cases hstep : sanitizeStep st x with
    | mk st' emit =>
      rw [hstep] at hc
      cases emit with
      | none =>
        exact ih st' c hc
      | some out =>
        simp only [List.mem_cons] at hc
        cases hc with
        | inl heq =>
          subst heq
          exact sanitizeStep_emits_safe st x c (by rw [hstep])
        | inr hmem =>
          exact ih st' c hmem

/-- Escape Non-Injection: `sanitize` emits zero C0/C1/ESC/DEL/bidi-override codepoints. -/
theorem sanitize_no_forbidden (cs : List Char) :
    ∀ c ∈ sanitize cs, isForbiddenControl c = false :=
  sanitizeFrom_no_forbidden .normal cs

private theorem esc_is_forbidden : isForbiddenControl escChar = true := by decide
private theorem rlStart_is_forbidden : isForbiddenControl rlStart = true := by decide
private theorem rlEnd_is_forbidden : isForbiddenControl rlEnd = true := by decide

private theorem safe_ne_esc (c : Char) (h : isForbiddenControl c = false) :
    (c.toNat == 0x1B) = false := by
  by_cases he : c.toNat = 0x1B
  · have : isForbiddenControl c = true := by
      unfold isForbiddenControl
      simp [he]
    rw [this] at h
    contradiction
  · simp [he]

/-- Safe input passes through `sanitize` unchanged. -/
theorem sanitize_safe_identity (cs : List Char)
    (hsafe : ∀ c ∈ cs, isForbiddenControl c = false) :
    sanitize cs = cs := by
  unfold sanitize
  induction cs with
  | nil => rfl
  | cons x xs ih =>
    have hx : isForbiddenControl x = false := hsafe x (List.mem_cons_self ..)
    have hne : (x.toNat == 0x1B) = false := safe_ne_esc x hx
    have hxs : ∀ c ∈ xs, isForbiddenControl c = false :=
      fun c hc => hsafe c (List.mem_cons_of_mem x hc)
    simp [sanitizeFrom, sanitizeStep, hx, hne, ih hxs]

/-- Idempotence: sanitizing an already-sanitized string is a no-op. -/
theorem sanitize_idempotent (cs : List Char) :
    sanitize (sanitize cs) = sanitize cs :=
  sanitize_safe_identity (sanitize cs) (sanitize_no_forbidden cs)

private theorem visibleWidth_append (charWidth : Char → Nat) (a b : List Char) :
    visibleWidth charWidth (a ++ b) = visibleWidth charWidth a + visibleWidth charWidth b := by
  induction a with
  | nil => simp [visibleWidth]
  | cons x xs ih =>
    simp [visibleWidth, ih, Nat.add_assoc]

private theorem safe_ne_markers (c : Char) (h : isForbiddenControl c = false) :
    c ≠ rlStart ∧ c ≠ rlEnd ∧ c ≠ escChar := by
  refine ⟨?_, ?_, ?_⟩
  · intro heq; subst heq; rw [rlStart_is_forbidden] at h; contradiction
  · intro heq; subst heq; rw [rlEnd_is_forbidden] at h; contradiction
  · intro heq; subst heq; rw [esc_is_forbidden] at h; contradiction

private theorem stripIgnored_safe_append (a b : List Char)
    (hsafe : ∀ c ∈ a, isForbiddenControl c = false) :
    stripIgnoredLoop false (a ++ b) = (stripIgnoredLoop false b).map (a ++ ·) := by
  induction a with
  | nil =>
    cases h : stripIgnoredLoop false b <;> simp [h]
  | cons x xs ih =>
    have hx := hsafe x (List.mem_cons_self ..)
    have ⟨h1, h2, h3⟩ := safe_ne_markers x hx
    have hxs : ∀ c ∈ xs, isForbiddenControl c = false :=
      fun c hc => hsafe c (List.mem_cons_of_mem x hc)
    simp only [List.cons_append, stripIgnoredLoop, beq_iff_eq, h1, h2, h3, ↓reduceIte,
      Bool.false_eq_true, ih hxs]
    cases stripIgnoredLoop false b <;> rfl

private theorem stripIgnored_inIgnore_append (seq rest : List Char)
    (hclean : ∀ c ∈ seq, c ≠ rlStart ∧ c ≠ rlEnd) :
    stripIgnoredLoop true (seq ++ rlEnd :: rest) = stripIgnoredLoop false rest := by
  induction seq with
  | nil =>
    have hne : rlEnd ≠ rlStart := by decide
    simp [stripIgnoredLoop, hne]
  | cons x xs ih =>
    have ⟨h1, h2⟩ := hclean x (List.mem_cons_self ..)
    have hxs : ∀ c ∈ xs, c ≠ rlStart ∧ c ≠ rlEnd :=
      fun c hc => hclean c (List.mem_cons_of_mem x hc)
    simp [stripIgnoredLoop, h1, h2, ih hxs]

private theorem filterPromptEscape_clean (seq : List Char) :
    ∀ c ∈ filterPromptEscape seq, c ≠ rlStart ∧ c ≠ rlEnd := by
  intro c hc
  unfold filterPromptEscape at hc
  rw [List.mem_filter] at hc
  have hb := hc.2
  simp only [Bool.and_eq_true, bne_iff_ne] at hb
  exact hb

/-- Prompt Visible-Width Invariance & Balanced Readline Framing:
Every output of `renderPrompt` passes `stripIgnored` (balanced, non-nested `[\x01, \x02]`
with zero unframed `ESC`), yields the exact tracked visible column width, and contains
zero forbidden control characters in its visible portion. -/
theorem renderPrompt_balanced_and_width (charWidth : Char → Nat) (ops : List PromptOp) :
    ∃ vis, stripIgnored (renderPrompt charWidth ops).1 = some vis ∧
           visibleWidth charWidth vis = (renderPrompt charWidth ops).2 ∧
           (∀ c ∈ vis, isForbiddenControl c = false) := by
  induction ops with
  | nil =>
    refine ⟨[], rfl, rfl, ?_⟩
    intro c hc
    cases hc
  | cons op rest ih =>
    rcases ih with ⟨visRest, hstripRest, hwidthRest, hsafeRest⟩
    cases op with
    | text cs =>
      simp only [renderPrompt]
      have hclean := sanitize_no_forbidden cs
      refine ⟨sanitize cs ++ visRest, ?_, ?_, ?_⟩
      · unfold stripIgnored
        rw [stripIgnored_safe_append (sanitize cs) (renderPrompt charWidth rest).1 hclean]
        unfold stripIgnored at hstripRest
        rw [hstripRest]
        rfl
      · rw [visibleWidth_append, hwidthRest]
      · intro c hc
        rw [List.mem_append] at hc
        cases hc with
        | inl hl => exact hclean c hl
        | inr hr => exact hsafeRest c hr
    | escape seq =>
      simp only [renderPrompt]
      split
      · exact ⟨visRest, hstripRest, hwidthRest, hsafeRest⟩
      · refine ⟨visRest, ?_, hwidthRest, hsafeRest⟩
        unfold stripIgnored
        simp only [stripIgnoredLoop, beq_self_eq_true, ↓reduceIte, Bool.false_eq_true]
        rw [stripIgnored_inIgnore_append (filterPromptEscape seq) (renderPrompt charWidth rest).1
            (filterPromptEscape_clean seq)]
        exact hstripRest

/-! ### Integer WCAG 2.1 Contrast & ANSI-16 Palette Laws (RFC-0005 Law 3) -/

/-- 8-bit sRGB color triple matching `collet_term::Rgb`. -/
structure Rgb where
  r : Nat
  g : Nat
  b : Nat
  deriving Repr, DecidableEq

/-- Fixed-fuel integer Newton iteration for fifth root used in sRGB linearization. -/
def newtonFifthRoot (target : Nat) : Nat → Nat → Nat
  | 0, r => r
  | fuel + 1, r =>
    let r4 := r * r * r * r
    if r4 == 0 then r
    else
      let q := target / r4
      let next := (4 * r + q) / 5
      if next == r then r else newtonFifthRoot target fuel next

/-- Linearize an 8-bit sRGB channel into millionths `[0..1_000_000]`,
matching `collet_term::contrast::srgb_channel_linear_millionths`. -/
def srgbChannelLinearMillionths (c : Nat) : Nat :=
  let v := min c 255
  if v ≤ 10 then
    (v * 1000000) / 3295
  else
    let x := ((v * 10000 + 140250) * 1000) / 269025
    let x2 := (x * x) / 10000
    let target := x2 * 100000000000
    let r := newtonFifthRoot target 16 500
    (x2 * r) / 10

/-- WCAG 2.1 relative luminance scaled to `[0..1_000_000]`. -/
def relativeLuminanceMillionths (rgb : Rgb) : Nat :=
  let r := srgbChannelLinearMillionths rgb.r
  let g := srgbChannelLinearMillionths rgb.g
  let b := srgbChannelLinearMillionths rgb.b
  (2126 * r + 7152 * g + 722 * b) / 10000

/-- Symmetric integer WCAG 2.1 contrast ratio from two relative luminances,
scaled by 100 (`450 == 4.50:1`). -/
def wcagContrastFromLum (la lb : Nat) : Nat :=
  let hi := if lb ≤ la then la else lb
  let lo := if lb ≤ la then lb else la
  ((hi + 50000) * 100) / (lo + 50000)

/-- Symmetric integer WCAG 2.1 contrast ratio over `Rgb` using `relativeLuminanceMillionths`. -/
def wcagContrastX100 (a b : Rgb) : Nat :=
  wcagContrastFromLum (relativeLuminanceMillionths a) (relativeLuminanceMillionths b)

/-- Minimum required contrast (`x100`) for ANSI-16 slot index `idx`:
slot `0` unconstrained (ground), slot `8` `>= 3.00:1` (`300`), foreground slots `>= 4.50:1` (`450`). -/
def ansi16MinContrastX100 (idx : Nat) : Nat :=
  if idx == 0 then 0
  else if idx == 8 then 300
  else 450

def ansi16SlotsOkFrom (lum : Rgb → Nat) (bg : Rgb) (idx : Nat) : List Rgb → Bool
  | [] => true
  | c :: cs =>
    decide (ansi16MinContrastX100 idx ≤ wcagContrastFromLum (lum bg) (lum c)) &&
      ansi16SlotsOkFrom lum bg (idx + 1) cs

/-- Verifies the RFC-0005 ANSI-16 contrast contract over `bg` for any luminance model `lum`. -/
def ansi16PaletteContrastOk (lum : Rgb → Nat) (bg : Rgb) (slots : List Rgb) : Bool :=
  ansi16SlotsOkFrom lum bg 0 slots

/-- WCAG 2.1 contrast ratio is symmetric in its two luminance arguments. -/
theorem wcagContrastFromLum_symm (la lb : Nat) :
    wcagContrastFromLum la lb = wcagContrastFromLum lb la := by
  unfold wcagContrastFromLum
  by_cases h : lb ≤ la
  · by_cases h2 : la ≤ lb
    · have heq : la = lb := Nat.le_antisymm h2 h
      subst heq
      rfl
    · simp [h, h2]
  · have h2 : la ≤ lb := Nat.le_of_not_ge h
    simp [h, h2]

/-- WCAG 2.1 contrast ratio is always at least `1.00:1` (`100`). -/
theorem wcagContrastFromLum_ge_100 (la lb : Nat) :
    100 ≤ wcagContrastFromLum la lb := by
  unfold wcagContrastFromLum
  dsimp only
  have hle : (if lb ≤ la then lb else la) ≤ (if lb ≤ la then la else lb) := by
    by_cases h : lb ≤ la
    · simp [h]
    · simp [h, Nat.le_of_not_ge h]
  have hadd : (if lb ≤ la then lb else la) + 50000 ≤ (if lb ≤ la then la else lb) + 50000 :=
    Nat.add_le_add_right hle 50000
  have hpos : 0 < (if lb ≤ la then lb else la) + 50000 :=
    Nat.add_pos_right _ (Nat.succ_pos 49999)
  have hmul :
      100 * ((if lb ≤ la then lb else la) + 50000) ≤
      ((if lb ≤ la then la else lb) + 50000) * 100 := by
    rw [Nat.mul_comm]
    exact Nat.mul_le_mul_right 100 hadd
  exact (Nat.le_div_iff_mul_le hpos).mpr hmul

private theorem ansi16SlotsOkFrom_sound (lum : Rgb → Nat) (bg : Rgb) (base : Nat)
    (slots : List Rgb) (h : ansi16SlotsOkFrom lum bg base slots = true) :
    ∀ (k : Nat) (hk : k < slots.length),
      ansi16MinContrastX100 (base + k) ≤ wcagContrastFromLum (lum bg) (lum slots[k]) := by
  induction slots generalizing base with
  | nil =>
    intro k hk
    cases hk
  | cons c cs ih =>
    simp only [ansi16SlotsOkFrom, Bool.and_eq_true, decide_eq_true_eq] at h
    intro k hk
    cases k with
    | zero =>
      simpa using h.1
    | succ k' =>
      have hk' : k' < cs.length := Nat.lt_of_succ_lt_succ hk
      have hrec := ih (base + 1) h.2 k' hk'
      have hidx : base + (k' + 1) = base + 1 + k' := by omega
      rw [hidx]
      exact hrec

/-- Soundness of the ANSI-16 contrast verifier: acceptance guarantees every foreground
slot (`i ≥ 1, i ≠ 8`) achieves `≥ 4.50:1` (`450`) and muted slot `8` achieves `≥ 3.00:1` (`300`). -/
theorem ansi16_contrast_sound (lum : Rgb → Nat) (bg : Rgb) (slots : List Rgb)
    (h : ansi16PaletteContrastOk lum bg slots = true) :
    ∀ (i : Nat) (hi : i < slots.length),
      ansi16MinContrastX100 i ≤ wcagContrastFromLum (lum bg) (lum slots[i]) := by
  intro i hi
  have hsound := ansi16SlotsOkFrom_sound lum bg 0 slots h i hi
  simpa using hsound

end Collet.Term
