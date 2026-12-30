import Collet.Term

/-!
# `Collet.Index`: Prompt Width, Secret Redaction, Q16.16 Frecency, Fuzzy Scoring,
  2D Line-Editor & Bash Completeness Laws (RFC-0004 §5)

Part 1–2 (Issues #17 & #18):
- Sovel refinement clamps: `clampPromptBudgetCols`, `clampDecayShiftBits`, `clampDecayLutFactor`
- Law I: Prompt visible-width fit, Readline `\x01...\x02` framing & vital exit-signal preservation
- Law II: Secret redaction idempotence, modeled-secret elimination & unredacted prefix suggestion
- Law III: Pure-integer Q16.16 half-life frecency decay, execution monotonicity & total ranking
- Law IV: Smith-Waterman-Gotoh smart-case subsequence equivalence & contiguous prefix dominance
-/

namespace Collet.Index

-- ============================================================================
-- Sovel Refinement Clamps
-- ============================================================================

/-- Clamp prompt line-1 column budget into `[16, 2048]`. -/
def clampPromptBudgetCols (raw : Nat) : Nat :=
  if raw < 16 then 16 else if raw > 2048 then 2048 else raw

theorem clampPromptBudgetCols_bounds (raw : Nat) :
    16 ≤ clampPromptBudgetCols raw ∧ clampPromptBudgetCols raw ≤ 2048 := by
  unfold clampPromptBudgetCols
  split
  · omega
  · split <;> omega

-- ============================================================================
-- Law I — Prompt Visible-Width Fit, Readline Framing & Vital Signal Preservation
-- ============================================================================

/-- Minimal prompt input record for Law I width & framing verification. -/
structure PromptSpec where
  exitCode : Nat
  cwd : List Char
  branch : List Char
  badges : List Char
  rightMeta : List Char
  deriving Repr, DecidableEq

/-- Take the longest prefix of `cs` whose `charWidth` sum fits within `rem`. -/
def takeByWidth (charWidth : Char → Nat) : Nat → List Char → List Char
  | _, [] => []
  | rem, c :: cs =>
    let w := charWidth c
    if w ≤ rem then c :: takeByWidth charWidth (rem - w) cs else []

private theorem takeByWidth_width_le (charWidth : Char → Nat) (rem : Nat) (cs : List Char) :
    Collet.Term.visibleWidth charWidth (takeByWidth charWidth rem cs) ≤ rem := by
  induction cs generalizing rem with
  | nil => simp [takeByWidth, Collet.Term.visibleWidth]
  | cons c cs ih =>
    unfold takeByWidth; dsimp only
    split
    · rename_i hle
      simp only [Collet.Term.visibleWidth]
      have hrec := ih (rem - charWidth c)
      omega
    · simp [Collet.Term.visibleWidth]

private theorem takeByWidth_safe (charWidth : Char → Nat) (rem : Nat) (cs : List Char)
    (hsafe : ∀ c ∈ cs, Collet.Term.isForbiddenControl c = false) :
    ∀ c ∈ takeByWidth charWidth rem cs, Collet.Term.isForbiddenControl c = false := by
  induction cs generalizing rem with
  | nil => intro c hc; simp [takeByWidth] at hc
  | cons x xs ih =>
    intro c hc
    unfold takeByWidth at hc; dsimp only at hc
    split at hc
    · simp only [List.mem_cons] at hc
      rcases hc with rfl | hmem
      · exact hsafe c List.mem_cons_self
      · exact ih (rem - charWidth x) (fun y hy => hsafe y (List.mem_cons_of_mem x hy)) c hmem
    · simp at hc

private def ansiDanger : List Char := [Char.ofNat 0x1B, '[', '1', ';', '3', '1', 'm']
private def ansiInk : List Char := [Char.ofNat 0x1B, '[', '1', 'm']
private def ansiReset : List Char := [Char.ofNat 0x1B, '[', '0', 'm']

/-- Styled text fragment emitted strictly via `Collet.Term.PromptOp` (`\x01...\x02` framed). -/
def styledOps (esc : List Char) (txt : List Char) : List Collet.Term.PromptOp :=
  [.escape esc, .text txt, .escape ansiReset]

/-- Render prompt line 1 strictly within `clampPromptBudgetCols budget`, preserving
    a vital exit signal (`!` prefix) whenever `spec.exitCode ≠ 0`. -/
def fitPromptLine1 (charWidth : Char → Nat) (budget : Nat) (spec : PromptSpec) : List Char × Nat :=
  let maxCols := clampPromptBudgetCols budget
  let exitTxt :=
    if spec.exitCode == 0 then []
    else Collet.Term.sanitize ('!' :: (toString spec.exitCode).toList ++ [' '])
  let exitFit := takeByWidth charWidth maxCols exitTxt
  let exitW := Collet.Term.visibleWidth charWidth exitFit
  let remAfterExit := maxCols - exitW
  let fullRest := Collet.Term.sanitize (spec.cwd ++ spec.branch ++ spec.badges ++ spec.rightMeta)
  let restFit := takeByWidth charWidth remAfterExit fullRest
  let ops : List Collet.Term.PromptOp :=
    (if exitFit.isEmpty then [] else styledOps ansiDanger exitFit) ++
    (if restFit.isEmpty then [] else styledOps ansiInk restFit)
  Collet.Term.renderPrompt charWidth ops

private theorem renderPrompt_ops_width_append (charWidth : Char → Nat)
    (a b : List Collet.Term.PromptOp) :
    (Collet.Term.renderPrompt charWidth (a ++ b)).2 =
      (Collet.Term.renderPrompt charWidth a).2 + (Collet.Term.renderPrompt charWidth b).2 := by
  induction a with
  | nil => simp [Collet.Term.renderPrompt]
  | cons op rest ih =>
    cases op with
    | text cs =>
      simp only [List.cons_append, Collet.Term.renderPrompt, ih]
      omega
    | escape seq =>
      simp only [List.cons_append, Collet.Term.renderPrompt]
      split <;> exact ih

private theorem renderPrompt_styled_width (charWidth : Char → Nat)
    (esc txt : List Char) (hsafe : ∀ c ∈ txt, Collet.Term.isForbiddenControl c = false) :
    (Collet.Term.renderPrompt charWidth (styledOps esc txt)).2 =
      Collet.Term.visibleWidth charWidth txt := by
  unfold styledOps
  simp only [Collet.Term.renderPrompt]
  rw [Collet.Term.sanitize_safe_identity txt hsafe]
  split <;> split <;> simp

/-- Law I.1: Visible width of fitted line 1 never exceeds `clampPromptBudgetCols budget`. -/
theorem fitPrompt_width_le_budget (charWidth : Char → Nat) (budget : Nat) (spec : PromptSpec) :
    let out := fitPromptLine1 charWidth budget spec
    ∃ vis, Collet.Term.stripIgnored out.1 = some vis ∧
      Collet.Term.visibleWidth charWidth vis ≤ clampPromptBudgetCols budget ∧
      out.2 = Collet.Term.visibleWidth charWidth vis := by
  unfold fitPromptLine1
  dsimp only
  let maxCols := clampPromptBudgetCols budget
  let exitTxt :=
    if spec.exitCode == 0 then []
    else Collet.Term.sanitize ('!' :: (toString spec.exitCode).toList ++ [' '])
  let exitFit := takeByWidth charWidth maxCols exitTxt
  let restFit := takeByWidth charWidth (maxCols - Collet.Term.visibleWidth charWidth exitFit)
    (Collet.Term.sanitize (spec.cwd ++ spec.branch ++ spec.badges ++ spec.rightMeta))
  let ops :=
    (if exitFit.isEmpty then [] else styledOps ansiDanger exitFit) ++
    (if restFit.isEmpty then [] else styledOps ansiInk restFit)
  obtain ⟨vis, hstrip, hwidth, _⟩ := Collet.Term.renderPrompt_balanced_and_width charWidth ops
  have hexitSafe : ∀ c ∈ exitFit, Collet.Term.isForbiddenControl c = false := by
    apply takeByWidth_safe
    dsimp only [exitTxt]
    split
    · intro c hc; cases hc
    · exact Collet.Term.sanitize_no_forbidden _
  have hrestSafe : ∀ c ∈ restFit, Collet.Term.isForbiddenControl c = false :=
    takeByWidth_safe _ _ _ (Collet.Term.sanitize_no_forbidden _)
  have hwExit : (Collet.Term.renderPrompt charWidth (if exitFit.isEmpty then [] else styledOps ansiDanger exitFit)).2 ≤
      Collet.Term.visibleWidth charWidth exitFit := by
    split
    · simp [Collet.Term.renderPrompt]
    · rw [renderPrompt_styled_width charWidth ansiDanger exitFit hexitSafe]
      exact Nat.le_refl _
  have hwRest : (Collet.Term.renderPrompt charWidth (if restFit.isEmpty then [] else styledOps ansiInk restFit)).2 ≤
      Collet.Term.visibleWidth charWidth restFit := by
    split
    · simp [Collet.Term.renderPrompt]
    · rw [renderPrompt_styled_width charWidth ansiInk restFit hrestSafe]
      exact Nat.le_refl _
  have h1 : Collet.Term.visibleWidth charWidth exitFit ≤ maxCols := takeByWidth_width_le _ _ _
  have h2 : Collet.Term.visibleWidth charWidth restFit ≤ maxCols - Collet.Term.visibleWidth charWidth exitFit :=
    takeByWidth_width_le _ _ _
  have htot : (Collet.Term.renderPrompt charWidth ops).2 ≤ maxCols := by
    dsimp only [ops]
    rw [renderPrompt_ops_width_append]
    omega
  exact ⟨vis, hstrip, by omega, hwidth.symm⟩

/-- Law I.2: Every ANSI escape in `fitPromptLine1` is strictly enclosed in balanced,
    non-nested `[\x01, \x02]` Readline ignore spans with zero forbidden controls outside. -/
theorem fitPrompt_escapes_framed (charWidth : Char → Nat) (budget : Nat) (spec : PromptSpec) :
    let out := fitPromptLine1 charWidth budget spec
    ∃ vis, Collet.Term.stripIgnored out.1 = some vis ∧
      ∀ c ∈ vis, Collet.Term.isForbiddenControl c = false := by
  unfold fitPromptLine1
  dsimp only
  obtain ⟨vis, hstrip, _, hsafe⟩ := Collet.Term.renderPrompt_balanced_and_width charWidth _
  exact ⟨vis, hstrip, hsafe⟩

private theorem bang_not_forbidden : Collet.Term.isForbiddenControl '!' = false := by decide

private theorem sanitize_bang_cons (rest : List Char) :
    Collet.Term.sanitize ('!' :: rest) = '!' :: Collet.Term.sanitize rest := by
  unfold Collet.Term.sanitize
  rw [Collet.Term.sanitizeFrom]
  have hstep : Collet.Term.sanitizeStep .normal '!' = (.normal, some '!') := by decide
  rw [hstep]

private theorem safe_ne_rl (c : Char) (h : Collet.Term.isForbiddenControl c = false) :
    c ≠ Collet.Term.rlStart ∧ c ≠ Collet.Term.rlEnd ∧ c ≠ Collet.Term.escChar := by
  refine ⟨?_, ?_, ?_⟩
  · intro heq; subst heq; exact absurd h (by decide)
  · intro heq; subst heq; exact absurd h (by decide)
  · intro heq; subst heq; exact absurd h (by decide)

private theorem stripLoop_safe_append (a b : List Char)
    (hsafe : ∀ c ∈ a, Collet.Term.isForbiddenControl c = false) :
    Collet.Term.stripIgnoredLoop false (a ++ b) =
      (Collet.Term.stripIgnoredLoop false b).map (a ++ ·) := by
  induction a with
  | nil => cases h : Collet.Term.stripIgnoredLoop false b <;> simp [h]
  | cons x xs ih =>
    have ⟨h1, h2, h3⟩ := safe_ne_rl x (hsafe x List.mem_cons_self)
    have hxs : ∀ c ∈ xs, Collet.Term.isForbiddenControl c = false :=
      fun c hc => hsafe c (List.mem_cons_of_mem x hc)
    simp only [List.cons_append, Collet.Term.stripIgnoredLoop, beq_iff_eq, h1, h2, h3,
      ↓reduceIte, Bool.false_eq_true, ih hxs]
    cases Collet.Term.stripIgnoredLoop false b <;> rfl

private theorem stripLoop_ignore_append (seq rest : List Char)
    (hclean : ∀ c ∈ seq, c ≠ Collet.Term.rlStart ∧ c ≠ Collet.Term.rlEnd) :
    Collet.Term.stripIgnoredLoop true (seq ++ Collet.Term.rlEnd :: rest) =
      Collet.Term.stripIgnoredLoop false rest := by
  induction seq with
  | nil =>
    have hne : Collet.Term.rlEnd ≠ Collet.Term.rlStart := by decide
    simp [Collet.Term.stripIgnoredLoop, hne]
  | cons x xs ih =>
    have ⟨h1, h2⟩ := hclean x List.mem_cons_self
    have hxs := fun c hc => hclean c (List.mem_cons_of_mem x hc)
    simp [Collet.Term.stripIgnoredLoop, h1, h2, ih hxs]

private theorem filterEsc_clean (seq : List Char) :
    ∀ c ∈ Collet.Term.filterPromptEscape seq, c ≠ Collet.Term.rlStart ∧ c ≠ Collet.Term.rlEnd := by
  intro c hc
  unfold Collet.Term.filterPromptEscape at hc
  rw [List.mem_filter] at hc
  simpa [Bool.and_eq_true, bne_iff_ne] using hc.2

private theorem renderPrompt_styled_strip (charWidth : Char → Nat)
    (esc txt : List Char) (restOps : List Collet.Term.PromptOp)
    (hsafe : ∀ c ∈ txt, Collet.Term.isForbiddenControl c = false) :
    ∃ visRest, Collet.Term.stripIgnored (Collet.Term.renderPrompt charWidth (styledOps esc txt ++ restOps)).1 =
      some (txt ++ visRest) := by
  obtain ⟨visRest, hstripRest, _, _⟩ := Collet.Term.renderPrompt_balanced_and_width charWidth restOps
  refine ⟨visRest, ?_⟩
  unfold styledOps Collet.Term.stripIgnored
  simp only [List.cons_append, List.nil_append, Collet.Term.renderPrompt]
  rw [Collet.Term.sanitize_safe_identity txt hsafe]
  have hTail : Collet.Term.stripIgnoredLoop false
      (if (Collet.Term.filterPromptEscape ansiReset).isEmpty = true then
        ((Collet.Term.renderPrompt charWidth restOps).1, (Collet.Term.renderPrompt charWidth restOps).2)
      else
        (Collet.Term.rlStart :: (Collet.Term.filterPromptEscape ansiReset ++
          Collet.Term.rlEnd :: (Collet.Term.renderPrompt charWidth restOps).1),
          (Collet.Term.renderPrompt charWidth restOps).2)).1 = some visRest := by
    split
    · exact hstripRest
    · simp only [Collet.Term.stripIgnoredLoop, beq_self_eq_true, ↓reduceIte]
      rw [stripLoop_ignore_append _ _ (filterEsc_clean ansiReset)]
      exact hstripRest
  split
  · rw [stripLoop_safe_append txt _ hsafe, hTail]; rfl
  · simp only [Collet.Term.stripIgnoredLoop, beq_self_eq_true, ↓reduceIte, Bool.false_eq_true]
    rw [stripLoop_ignore_append _ _ (filterEsc_clean esc)]
    rw [stripLoop_safe_append txt _ hsafe, hTail]; rfl

/-- Law I.3: Whenever `spec.exitCode ≠ 0`, `fitPromptLine1` always preserves the leading
    non-zero exit signal `'!'` even at minimum 16-column budget. -/
theorem fitPrompt_preserves_vital_signal (charWidth : Char → Nat) (budget : Nat) (spec : PromptSpec)
    (hExit : spec.exitCode ≠ 0) (hBangW : charWidth '!' ≤ 16) :
    ∃ vis, Collet.Term.stripIgnored (fitPromptLine1 charWidth budget spec).1 = some vis ∧
      vis.head? = some '!' := by
  unfold fitPromptLine1
  dsimp only
  have hNe : (spec.exitCode == 0) = false := beq_false_of_ne hExit
  simp only [hNe, Bool.false_eq_true, ↓reduceIte, List.cons_append]
  rw [sanitize_bang_cons]
  have hBudget16 : 16 ≤ clampPromptBudgetCols budget := (clampPromptBudgetCols_bounds budget).1
  have hWle : charWidth '!' ≤ clampPromptBudgetCols budget := Nat.le_trans hBangW hBudget16
  have hFitCons : takeByWidth charWidth (clampPromptBudgetCols budget)
      ('!' :: Collet.Term.sanitize ((toString spec.exitCode).toList ++ [' '])) =
      '!' :: takeByWidth charWidth (clampPromptBudgetCols budget - charWidth '!')
        (Collet.Term.sanitize ((toString spec.exitCode).toList ++ [' '])) := by
    rw [takeByWidth]
    simp [hWle]
  rw [hFitCons]
  simp only [List.isEmpty_cons, Bool.false_eq_true, ↓reduceIte]
  have hSafe : ∀ c ∈ ('!' :: takeByWidth charWidth (clampPromptBudgetCols budget - charWidth '!')
      (Collet.Term.sanitize ((toString spec.exitCode).toList ++ [' ']))),
      Collet.Term.isForbiddenControl c = false := by
    intro c hc
    simp only [List.mem_cons] at hc
    rcases hc with rfl | hmem
    · exact bang_not_forbidden
    · exact takeByWidth_safe _ _ _ (Collet.Term.sanitize_no_forbidden _) c hmem
  obtain ⟨visRest, hstrip⟩ := renderPrompt_styled_strip charWidth ansiDanger _ _ hSafe
  exact ⟨('!' :: _) ++ visRest, hstrip, rfl⟩

/-- Clamp half-life shift bits into `[0, 31]`. -/
def clampDecayShiftBits (raw : Nat) : Nat :=
  if raw > 31 then 31 else raw

theorem clampDecayShiftBits_le_31 (raw : Nat) :
    clampDecayShiftBits raw ≤ 31 := by
  unfold clampDecayShiftBits
  split <;> omega

/-- Clamp a Q16.16 LUT factor into `[32768, 65536]`. -/
def clampDecayLutFactor (raw : Nat) : Nat :=
  if raw < 32768 then 32768 else if raw > 65536 then 65536 else raw

theorem clampDecayLutFactor_bounds (raw : Nat) :
    32768 ≤ clampDecayLutFactor raw ∧ clampDecayLutFactor raw ≤ 65536 := by
  unfold clampDecayLutFactor
  split
  · omega
  · split <;> omega

-- ============================================================================
-- Law II — Secret Redaction & Unredacted Ghost-Text Prefix Suggestions
-- ============================================================================

/-- Canonical replacement marker for scrubbed secret values. -/
def redactedMarker : String := "<REDACTED>"

/-- Pre-persistence decision matching `collet_index::redact::PersistDecision`. -/
inductive PersistDecision where
  | drop
  | store (cmdText : String) (redactionCount : Nat)
  deriving Repr, DecidableEq

/-- Previous-token context for single-pass lexical secret scrubbing. -/
inductive PrevTokenCtx where
  | none
  | authHeader
  | authScheme
  | authFlag
  | curlUserFlag
  deriving Repr, DecidableEq

def isAsciiWs (c : Char) : Bool :=
  c == ' ' || c == '\t' || c == '\n' || c == '\r'

def isAsciiUpper (c : Char) : Bool :=
  let n := c.toNat
  65 ≤ n && n ≤ 90

def isAsciiLower (c : Char) : Bool :=
  let n := c.toNat
  97 ≤ n && n ≤ 122

def isAsciiDigit (c : Char) : Bool :=
  let n := c.toNat
  48 ≤ n && n ≤ 57

def isAsciiAlpha (c : Char) : Bool :=
  isAsciiUpper c || isAsciiLower c

def isAsciiAlnum (c : Char) : Bool :=
  isAsciiAlpha c || isAsciiDigit c

def toAsciiLowerChar (c : Char) : Char :=
  if isAsciiUpper c then Char.ofNat (c.toNat + 32) else c

def toAsciiUpperChar (c : Char) : Char :=
  if isAsciiLower c then Char.ofNat (c.toNat - 32) else c

def toAsciiUpperStr (s : String) : String :=
  String.ofList (s.toList.map toAsciiUpperChar)

def toAsciiLowerStr (s : String) : String :=
  String.ofList (s.toList.map toAsciiLowerChar)

def startsWithSpaceOrEmpty (cmd : String) : Bool :=
  match cmd.toList with
  | [] => true
  | c :: cs =>
    if c == ' ' || c == '\t' then
      true
    else
      (c :: cs).all isAsciiWs

def hasSublistAux : List Char → List Char → Bool
  | [], _ => true
  | _, [] => false
  | needle, h :: t =>
    if needle.isPrefixOf (h :: t) then true else hasSublistAux needle t

def strContains (hay needle : String) : Bool :=
  hasSublistAux needle.toList hay.toList

def stripOuterQuotes (tok : String) : String :=
  let cs := tok.toList
  if cs.length ≥ 2 then
    match cs.head?, cs.getLast? with
    | some '"', some '"' => String.ofList (cs.drop 1 |>.dropLast)
    | some '\'', some '\'' => String.ofList (cs.drop 1 |>.dropLast)
    | _, _ => tok
  else
    tok

def emitRedactedPreservingQuotes (tok : String) : String :=
  let cs := tok.toList
  if cs.length ≥ 2 then
    match cs.head?, cs.getLast? with
    | some '"', some '"' => "\"" ++ redactedMarker ++ "\""
    | some '\'', some '\'' => "'" ++ redactedMarker ++ "'"
    | _, _ => redactedMarker
  else
    redactedMarker

def isRedactableValue (raw : String) : Bool :=
  let inner := stripOuterQuotes raw
  !inner.isEmpty && inner != redactedMarker && !inner.startsWith "$"

def isAuthSchemeWord (tok : String) : Bool :=
  let l := toAsciiLowerStr (stripOuterQuotes tok)
  l == "bearer" || l == "basic" || l == "token"

def isAuthFlagName (tok : String) : Bool :=
  tok == "--token" || tok == "--api-key" || tok == "--password" ||
  tok == "--secret" || tok == "--passwd" || tok == "--bearer"

def isShellIdent (key : String) : Bool :=
  match key.toList with
  | [] => false
  | c :: cs =>
    (isAsciiAlpha c || c == '_') && cs.all (fun ch => isAsciiAlnum ch || ch == '_')

def isSensitiveKeyName (key : String) : Bool :=
  let up := toAsciiUpperStr key
  strContains up "SECRET" || strContains up "TOKEN" ||
  strContains up "PASSWORD" || strContains up "PASSWD" ||
  strContains up "API_KEY" || strContains up "APIKEY" ||
  strContains up "PRIVATE_KEY" || strContains up "ACCESS_KEY" ||
  strContains up "AUTH_KEY" || strContains up "CLIENT_SECRET" ||
  strContains up "CREDENTIALS"

def isAwsAccessKey (tok : String) : Bool :=
  (tok.startsWith "AKIA" || tok.startsWith "ASIA") &&
  tok.length ≥ 20 &&
  tok.toList.all (fun c => isAsciiUpper c || isAsciiDigit c)

def isJwtSeg (seg : String) : Bool :=
  seg.length ≥ 10 &&
  seg.toList.all (fun c => isAsciiAlnum c || c == '-' || c == '_')

def isJwtToken (tok : String) : Bool :=
  if !tok.startsWith "eyJ" then
    false
  else
    match tok.splitOn "." with
    | [h, p, s] => isJwtSeg h && isJwtSeg p && p.startsWith "eyJ" && isJwtSeg s
    | _ => false

def isProviderSecretToken (tok : String) : Bool :=
  if tok == redactedMarker || tok.length < 8 then
    false
  else
    (tok.startsWith "ghp_" && tok.length ≥ 12) ||
    (tok.startsWith "gho_" && tok.length ≥ 12) ||
    (tok.startsWith "ghu_" && tok.length ≥ 12) ||
    (tok.startsWith "ghs_" && tok.length ≥ 12) ||
    (tok.startsWith "ghr_" && tok.length ≥ 12) ||
    (tok.startsWith "github_pat_" && tok.length ≥ 15) ||
    (tok.startsWith "AIza" && tok.length ≥ 20) ||
    (tok.startsWith "ya29." && tok.length ≥ 12) ||
    (tok.startsWith "sk-ant-" && tok.length ≥ 16) ||
    (tok.startsWith "sk-" && tok.length ≥ 20) ||
    (tok.startsWith "sk_live_" && tok.length ≥ 12) ||
    (tok.startsWith "rk_live_" && tok.length ≥ 12) ||
    (tok.startsWith "npm_" && tok.length ≥ 20) ||
    (tok.startsWith "pypi-" && tok.length ≥ 20) ||
    ((tok.startsWith "xoxb-" || tok.startsWith "xoxa-" || tok.startsWith "xoxp-" ||
      tok.startsWith "xoxr-" || tok.startsWith "xoxs-") && tok.length ≥ 10) ||
    isAwsAccessKey tok ||
    isJwtToken tok

def splitFirstChar (s : String) (sep : Char) : Option (String × String) :=
  let rec go (acc : List Char) : List Char → Option (String × String)
    | [] => none
    | c :: cs =>
      if c == sep then
        some (String.ofList acc.reverse, String.ofList cs)
      else
        go (c :: acc) cs
  go [] s.toList

def splitLastChar (s : String) (sep : Char) : Option (String × String) :=
  match splitFirstChar (String.ofList s.toList.reverse) sep with
  | none => none
  | some (revR, revL) =>
    some (String.ofList revL.toList.reverse, String.ofList revR.toList.reverse)

def splitSubstr (s needle : String) : Option (String × String) :=
  let nl := needle.toList
  let rec go (acc : List Char) : List Char → Option (String × String)
    | [] => none
    | h :: t =>
      if nl.isPrefixOf (h :: t) then
        some (String.ofList acc.reverse, String.ofList ((h :: t).drop nl.length))
      else
        go (h :: acc) t
  if nl.isEmpty then none else go [] s.toList

def tryRedactUrlUserinfo (tok : String) : Option String :=
  match splitSubstr tok "://" with
  | none => none
  | some (scheme, afterScheme) =>
    let (authority, restPath) :=
      match splitFirstChar afterScheme '/' with
      | some (a, r) => (a, "/" ++ r)
      | none => (afterScheme, "")
    match splitLastChar authority '@' with
    | none => none
    | some (userinfo, host) =>
      match splitFirstChar userinfo ':' with
      | none => none
      | some (user, pass) =>
        if isRedactableValue pass then
          some (scheme ++ "://" ++ user ++ ":" ++ redactedMarker ++ "@" ++ host ++ restPath)
        else
          none

def tryRedactFlagEqValue (tok : String) : Option String :=
  match splitFirstChar tok '=' with
  | none => none
  | some (flag, val) =>
    if flag == "--user" then
      match splitFirstChar val ':' with
      | some (user, pass) =>
        if isRedactableValue pass then
          some (flag ++ "=" ++ user ++ ":" ++ redactedMarker)
        else
          none
      | none => none
    else if isAuthFlagName flag && isRedactableValue val then
      some (flag ++ "=" ++ emitRedactedPreservingQuotes val)
    else
      none

def tryRedactSensitiveKv (tok : String) : Option String :=
  match splitFirstChar tok '=' with
  | none => none
  | some (key, val) =>
    if isShellIdent key && isSensitiveKeyName key && isRedactableValue val then
      some (key ++ "=" ++ emitRedactedPreservingQuotes val)
    else
      none

def redactUserColonPass (tok : String) : String × Nat :=
  let inner := stripOuterQuotes tok
  match splitFirstChar inner ':' with
  | none => (tok, 0)
  | some (user, pass) =>
    if !isRedactableValue pass then
      (tok, 0)
    else
      let cs := tok.toList
      let quoted := cs.length ≥ 2 && inner.length + 2 == cs.length
      if quoted then
        match cs.head? with
        | some q => (String.singleton q ++ user ++ ":" ++ redactedMarker ++ String.singleton q, 1)
        | none => (user ++ ":" ++ redactedMarker, 1)
      else
        (user ++ ":" ++ redactedMarker, 1)

def classifyNextCtx (tok : String) : PrevTokenCtx :=
  let inner := stripOuterQuotes tok
  if toAsciiLowerStr inner == "authorization:" then .authHeader
  else if inner == "-u" || inner == "--user" then .curlUserFlag
  else if isAuthFlagName inner then .authFlag
  else .none

/-- Scrub one non-whitespace token given previous-token context. -/
def redactToken (prev : PrevTokenCtx) (tok : String) : String × Nat × PrevTokenCtx :=
  match prev with
  | .authScheme | .authFlag =>
    if isRedactableValue tok then
      (emitRedactedPreservingQuotes tok, 1, .none)
    else
      (tok, 0, .none)
  | .curlUserFlag =>
    let (r, c) := redactUserColonPass tok
    (r, c, .none)
  | .authHeader =>
    if isAuthSchemeWord tok then
      (tok, 0, .authScheme)
    else
      match tryRedactUrlUserinfo tok with
      | some r => (r, 1, .none)
      | none =>
        match tryRedactFlagEqValue tok with
        | some r => (r, 1, .none)
        | none =>
          match tryRedactSensitiveKv tok with
          | some r => (r, 1, .none)
          | none =>
            if isProviderSecretToken (stripOuterQuotes tok) then
              (emitRedactedPreservingQuotes tok, 1, .none)
            else
              (tok, 0, classifyNextCtx tok)
  | .none =>
    match tryRedactUrlUserinfo tok with
    | some r => (r, 1, .none)
    | none =>
      match tryRedactFlagEqValue tok with
      | some r => (r, 1, .none)
      | none =>
        match tryRedactSensitiveKv tok with
        | some r => (r, 1, .none)
        | none =>
          if isProviderSecretToken (stripOuterQuotes tok) then
            (emitRedactedPreservingQuotes tok, 1, .none)
          else
            (tok, 0, classifyNextCtx tok)

/-- Scrub a PEM private key block if present (bounded by fuel = input length + 1). -/
def scrubPemFuel : Nat → String → String × Nat
  | 0, s => (s, 0)
  | fuel + 1, s =>
    match splitSubstr s "-----BEGIN " with
    | none => (s, 0)
    | some (before, afterBegin) =>
      let isPriv :=
        match splitSubstr afterBegin "-----" with
        | some (hdr, _) => strContains hdr "PRIVATE KEY"
        | none => false
      if !isPriv then
        let (rest, c) := scrubPemFuel fuel afterBegin
        (before ++ "-----BEGIN " ++ rest, c)
      else
        let tail :=
          match splitSubstr afterBegin "-----END " with
          | none => ""
          | some (_, afterEnd) =>
            match splitSubstr afterEnd "-----" with
            | none => ""
            | some (_, rem) => rem
        let (rest, c) := scrubPemFuel fuel tail
        (before ++ redactedMarker ++ rest, c + 1)

/-- Segment a string into alternating whitespace and non-whitespace runs. -/
def splitWsRuns (s : String) : List (Bool × String) :=
  let rec go (curWs : Bool) (acc : List Char) : List Char → List (Bool × String)
    | [] => if acc.isEmpty then [] else [(curWs, String.ofList acc.reverse)]
    | c :: cs =>
      let w := isAsciiWs c
      if acc.isEmpty then
        go w [c] cs
      else if w == curWs then
        go curWs (c :: acc) cs
      else
        (curWs, String.ofList acc.reverse) :: go w [c] cs
  go false [] s.toList

def redactRuns (prev : PrevTokenCtx) : List (Bool × String) → String × Nat
  | [] => ("", 0)
  | (true, ws) :: rest =>
    let (s, c) := redactRuns prev rest
    (ws ++ s, c)
  | (false, tok) :: rest =>
    let (rtok, c1, nextPrev) := redactToken prev tok
    let (s, c2) := redactRuns nextPrev rest
    (rtok ++ s, c1 + c2)

/-- Full linear-time command scrubber matching `collet_index::redact::redact_command`. -/
def redactCommand (rawCmd : String) : String × Nat :=
  let (pemClean, cPem) := scrubPemFuel (rawCmd.length + 1) rawCmd
  let (tokClean, cTok) := redactRuns .none (splitWsRuns pemClean)
  (tokClean, cPem + cTok)

/-- Top-level persistence gate matching `collet_index::redact::decide_persist`. -/
def decidePersist (rawCmd : String) (envSkip : Bool) : PersistDecision :=
  if envSkip || startsWithSpaceOrEmpty rawCmd then
    .drop
  else
    let (sanitized, count) := redactCommand rawCmd
    .store sanitized count

/-- Law II.1: Empty, whitespace-only, or leading-space (`ignorespace`) commands are dropped. -/
theorem decidePersist_ignorespace (cmd : String) (h : startsWithSpaceOrEmpty cmd = true) :
    decidePersist cmd false = .drop := by
  unfold decidePersist
  simp [h]

/-- Structured token model for formal proof of redaction idempotence and secret elimination. -/
inductive LexToken where
  | plain (text : String)
  | exportKw
  | sensitiveKv (key val : String)
  | providerSecret (tok : String)
  | authFlag (flag : String)
  | authHeader
  | authScheme (scheme : String)
  | urlUserinfo (scheme user pass host : String)
  | redacted
  deriving Repr, DecidableEq

/-- Redact a structured command token stream. -/
def redactLexStream (prev : PrevTokenCtx) : List LexToken → List LexToken
  | [] => []
  | tok :: rest =>
    match prev with
    | .authScheme | .authFlag =>
      let out := match tok with
        | .redacted => .redacted
        | _ => .redacted
      out :: redactLexStream .none rest
    | .authHeader =>
      match tok with
      | .authScheme s => .authScheme s :: redactLexStream .authScheme rest
      | other =>
        let (o, np) := match other with
          | .sensitiveKv k _ => (.sensitiveKv k redactedMarker, .none)
          | .providerSecret _ => (.redacted, .none)
          | .urlUserinfo sc u _ h => (.urlUserinfo sc u redactedMarker h, .none)
          | .authFlag f => (.authFlag f, .authFlag)
          | .authHeader => (.authHeader, .authHeader)
          | x => (x, .none)
        o :: redactLexStream np rest
    | .none | .curlUserFlag =>
      match tok with
      | .exportKw => .exportKw :: redactLexStream .none rest
      | .sensitiveKv k _ => .sensitiveKv k redactedMarker :: redactLexStream .none rest
      | .providerSecret _ => .redacted :: redactLexStream .none rest
      | .urlUserinfo sc u _ h => .urlUserinfo sc u redactedMarker h :: redactLexStream .none rest
      | .authFlag f => .authFlag f :: redactLexStream .authFlag rest
      | .authHeader => .authHeader :: redactLexStream .authHeader rest
      | .authScheme s => .authScheme s :: redactLexStream .none rest
      | .plain p => .plain p :: redactLexStream .none rest
      | .redacted => .redacted :: redactLexStream .none rest

/-- Predicate holding iff any unredacted modeled secret remains in the token stream. -/
def containsSecretLex (prev : PrevTokenCtx) : List LexToken → Bool
  | [] => false
  | tok :: rest =>
    match prev with
    | .authScheme | .authFlag =>
      match tok with
      | .redacted => containsSecretLex .none rest
      | _ => true
    | .authHeader =>
      match tok with
      | .authScheme _ => containsSecretLex .authScheme rest
      | .sensitiveKv _ v => (v != redactedMarker) || containsSecretLex .none rest
      | .providerSecret _ => true
      | .urlUserinfo _ _ p _ => (p != redactedMarker) || containsSecretLex .none rest
      | .authFlag _ => containsSecretLex .authFlag rest
      | .authHeader => containsSecretLex .authHeader rest
      | _ => containsSecretLex .none rest
    | .none | .curlUserFlag =>
      match tok with
      | .sensitiveKv _ v => (v != redactedMarker) || containsSecretLex .none rest
      | .providerSecret _ => true
      | .urlUserinfo _ _ p _ => (p != redactedMarker) || containsSecretLex .none rest
      | .authFlag _ => containsSecretLex .authFlag rest
      | .authHeader => containsSecretLex .authHeader rest
      | _ => containsSecretLex .none rest

private theorem redactLexStream_idempotent_aux (prev : PrevTokenCtx) (ts : List LexToken) :
    redactLexStream prev (redactLexStream prev ts) = redactLexStream prev ts := by
  induction ts generalizing prev with
  | nil => simp [redactLexStream]
  | cons tok rest ih =>
    cases prev with
    | authScheme | authFlag =>
      cases tok <;> simp [redactLexStream, ih]
    | authHeader =>
      cases tok <;> simp [redactLexStream, ih]
    | none | curlUserFlag =>
      cases tok <;> simp [redactLexStream, ih]

/-- Law II.2: Secret redaction is strictly idempotent (`redact (redact ts) = redact ts`). -/
theorem redact_idempotent (ts : List LexToken) :
    redactLexStream .none (redactLexStream .none ts) = redactLexStream .none ts :=
  redactLexStream_idempotent_aux .none ts

private theorem redactLexStream_eliminates_aux (prev : PrevTokenCtx) (ts : List LexToken) :
    containsSecretLex prev (redactLexStream prev ts) = false := by
  induction ts generalizing prev with
  | nil => simp [redactLexStream, containsSecretLex]
  | cons tok rest ih =>
    cases prev with
    | authScheme | authFlag =>
      cases tok <;> simp [redactLexStream, containsSecretLex, ih]
    | authHeader =>
      cases tok <;> simp [redactLexStream, containsSecretLex, ih]
    | none | curlUserFlag =>
      cases tok <;> simp [redactLexStream, containsSecretLex, ih]

/-- Law II.3: No modeled secret token survives `redactLexStream`. -/
theorem redact_eliminates_modeled_secrets (ts : List LexToken) :
    containsSecretLex .none (redactLexStream .none ts) = false :=
  redactLexStream_eliminates_aux .none ts

/-- History entry for prefix ghost-text suggestion law. -/
structure CommandEntry where
  cmdText : String
  hasRedaction : Bool
  frecencyQ16 : Nat
  lastSeenMs : Nat
  lastCwd : String
  deriving Repr, DecidableEq

/-- Single fold step for `prefixSuggest`. -/
def prefixSuggestStep (buf cwd : String)
    (acc : Option (String × Nat × Nat)) (e : CommandEntry) : Option (String × Nat × Nat) :=
  if e.hasRedaction then
    acc
  else if buf.toList.isPrefixOf e.cmdText.toList && e.cmdText.toList.length > buf.toList.length then
    let suf := String.ofList (e.cmdText.toList.drop buf.toList.length)
    let loc := if !cwd.isEmpty && e.lastCwd == cwd then 320 else 0
    let sc := loc + e.frecencyQ16
    match acc with
    | none => some (suf, sc, e.lastSeenMs)
    | some (_, bs, bt) =>
      if sc > bs || (sc == bs && e.lastSeenMs > bt) then
        some (suf, sc, e.lastSeenMs)
      else
        acc
  else
    acc

/-- Pure prefix suggestion returning the best unredacted non-empty suffix of `buf`. -/
def prefixSuggest (table : List CommandEntry) (buf : String) (cwd : String) : Option String :=
  if buf.isEmpty then
    none
  else
    (table.foldl (prefixSuggestStep buf cwd) none).map fun (s, _, _) => s

private theorem list_append_drop_of_prefix {α : Type} (p xs : List α) (h : p <+: xs) :
    p ++ xs.drop p.length = xs := by
  rcases h with ⟨t, rfl⟩
  simp

private theorem prefixSuggest_fold_inv (buf cwd : String)
    (table : List CommandEntry) (seen : List CommandEntry)
    (init : Option (String × Nat × Nat))
    (hinit : ∀ s sc t, init = some (s, sc, t) →
      s ≠ "" ∧ ∃ e : CommandEntry, e ∈ seen ∧ e.hasRedaction = false ∧ e.cmdText = buf ++ s) :
    ∀ s sc t,
      table.foldl (prefixSuggestStep buf cwd) init = some (s, sc, t) →
      s ≠ "" ∧ ∃ e : CommandEntry, (e ∈ table ∨ e ∈ seen) ∧ e.hasRedaction = false ∧ e.cmdText = buf ++ s := by
  induction table generalizing seen init with
  | nil =>
    intro s sc t hres
    simp only [List.foldl_nil] at hres
    obtain ⟨hne, e, hmem, hred, hcmd⟩ := hinit s sc t hres
    exact ⟨hne, e, Or.inr hmem, hred, hcmd⟩
  | cons hd tl ih =>
    intro s sc t hres
    simp only [List.foldl_cons] at hres
    have hstep : ∀ s1 sc1 t1, prefixSuggestStep buf cwd init hd = some (s1, sc1, t1) →
        s1 ≠ "" ∧ ∃ e : CommandEntry, e ∈ (hd :: seen) ∧ e.hasRedaction = false ∧ e.cmdText = buf ++ s1 := by
      intro s1 sc1 t1 hs1
      unfold prefixSuggestStep at hs1
      by_cases hred : hd.hasRedaction = true
      · simp [hred] at hs1
        obtain ⟨hne, e, hmem, hr, hc⟩ := hinit s1 sc1 t1 hs1
        exact ⟨hne, e, List.mem_cons_of_mem hd hmem, hr, hc⟩
      · simp [hred] at hs1
        by_cases hpre : buf.toList <+: hd.cmdText.toList ∧ buf.toList.length < hd.cmdText.toList.length
        · have hpreB : (buf.toList.isPrefixOf hd.cmdText.toList && decide (buf.toList.length < hd.cmdText.toList.length)) = true := by
            simp [hpre.1, hpre.2]
          simp [hpre.1, hpre.2] at hs1
          have hdropNe : hd.cmdText.toList.drop buf.toList.length ≠ [] := by
            intro hnil
            have := congrArg List.length hnil
            simp at this
            omega
          have hsufNe : String.ofList (hd.cmdText.toList.drop buf.toList.length) ≠ "" := by
            intro hEq
            have hL := congrArg String.toList hEq
            simp at hL
            omega
          have hconcat : hd.cmdText = buf ++ String.ofList (hd.cmdText.toList.drop buf.toList.length) := by
            have hlist := list_append_drop_of_prefix buf.toList hd.cmdText.toList hpre.1
            apply String.ext
            simpa [String.toList_append] using hlist.symm
          have hredF : hd.hasRedaction = false := Bool.eq_false_iff.mpr hred
          cases hinitEq : init with
          | none =>
            simp [hinitEq] at hs1
            rcases hs1 with ⟨rfl, _, _⟩
            exact ⟨hsufNe, hd, List.mem_cons_self, hredF, hconcat⟩
          | some prev =>
            rcases prev with ⟨ps, psc, pt⟩
            rw [hinitEq] at hs1
            dsimp only at hs1
            split at hs1
            · split at hs1
              · simp only [Option.some.injEq, Prod.mk.injEq] at hs1
                rcases hs1 with ⟨rfl, _, _⟩
                exact ⟨hsufNe, hd, List.mem_cons_self, hredF, hconcat⟩
              · simp only [Option.some.injEq, Prod.mk.injEq] at hs1
                rcases hs1 with ⟨rfl, rfl, rfl⟩
                obtain ⟨hne, e, hmem, hr, hc⟩ := hinit ps psc pt hinitEq
                exact ⟨hne, e, List.mem_cons_of_mem hd hmem, hr, hc⟩
            · split at hs1
              · simp only [Option.some.injEq, Prod.mk.injEq] at hs1
                rcases hs1 with ⟨rfl, _, _⟩
                exact ⟨hsufNe, hd, List.mem_cons_self, hredF, hconcat⟩
              · simp only [Option.some.injEq, Prod.mk.injEq] at hs1
                rcases hs1 with ⟨rfl, rfl, rfl⟩
                obtain ⟨hne, e, hmem, hr, hc⟩ := hinit ps psc pt hinitEq
                exact ⟨hne, e, List.mem_cons_of_mem hd hmem, hr, hc⟩
        · have hpreF : ¬ (buf.toList <+: hd.cmdText.toList ∧ buf.toList.length < hd.cmdText.toList.length) := hpre
          simp [hpreF] at hs1
          obtain ⟨hne, e, hmem, hr, hc⟩ := hinit s1 sc1 t1 hs1
          exact ⟨hne, e, List.mem_cons_of_mem hd hmem, hr, hc⟩
    obtain ⟨hne, e, hmem, hr, hc⟩ := ih (hd :: seen) (prefixSuggestStep buf cwd init hd) hstep s sc t hres
    rcases hmem with hTl | hSeen
    · exact ⟨hne, e, Or.inl (List.mem_cons_of_mem hd hTl), hr, hc⟩
    · simp only [List.mem_cons] at hSeen
      rcases hSeen with rfl | hOld
      · exact ⟨hne, e, Or.inl List.mem_cons_self, hr, hc⟩
      · exact ⟨hne, e, Or.inr hOld, hr, hc⟩

/-- Law II.4: Every ghost-text suffix strictly extends non-empty `buf` from an unredacted entry. -/
theorem prefixSuggest_sound_and_unredacted (table : List CommandEntry) (buf cwd : String) :
    ∀ sug, prefixSuggest table buf cwd = some sug →
      buf ≠ "" ∧ sug ≠ "" ∧ ∃ e ∈ table, e.hasRedaction = false ∧ e.cmdText = buf ++ sug := by
  intro sug h
  unfold prefixSuggest at h
  by_cases hemp : buf.isEmpty = true
  · simp [hemp] at h
  · simp [hemp] at h
    have hbufNe : buf ≠ "" := by
      intro hb
      subst hb
      simp at hemp
    rcases h with ⟨sc, t, hfold⟩
    have hinit : ∀ s0 sc0 t0, (none : Option (String × Nat × Nat)) = some (s0, sc0, t0) →
        s0 ≠ "" ∧ ∃ e : CommandEntry, e ∈ ([] : List CommandEntry) ∧ e.hasRedaction = false ∧ e.cmdText = buf ++ s0 := by
      intro _ _ _ hn; cases hn
    obtain ⟨hne, e, hmem, hred, hcmd⟩ := prefixSuggest_fold_inv buf cwd table [] none hinit sug sc t hfold
    rcases hmem with hIn | hEmpty
    · exact ⟨hbufNe, hne, e, hIn, hred, hcmd⟩
    · cases hEmpty

-- ============================================================================
-- Law III — Pure-Integer Q16.16 Frecency Decay, Monotonicity & Total Ranking
-- ============================================================================

def halfLifeMs : Nat := 604800000
def oneQ16 : Nat := 65536
def fMaxQ16 : Nat := 655360000

/-- 16-entry monotone decreasing LUT matching `collet_index::frecency::DECAY_LUT_16`. -/
def decayLut (slot : Nat) : Nat :=
  match slot with
  | 0 => 65536
  | 1 => 62757
  | 2 => 60097
  | 3 => 57549
  | 4 => 55109
  | 5 => 52773
  | 6 => 50535
  | 7 => 48393
  | 8 => 46341
  | 9 => 44376
  | 10 => 42495
  | 11 => 40693
  | 12 => 38968
  | 13 => 37316
  | 14 => 35734
  | _ => 34219

private theorem decayLut_bounds (k : Nat) :
    34219 ≤ decayLut k ∧ decayLut k ≤ 65536 := by
  match k with
  | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 =>
    simp [decayLut]
  | _ + 15 =>
    simp [decayLut]

private theorem decayLut_antitone (k1 k2 : Nat) (h : k1 ≤ k2) :
    decayLut k2 ≤ decayLut k1 := by
  match k1, k2 with
  | 0, k2 => exact (decayLut_bounds k2).2
  | 1, 0 => omega
  | 1, 1 | 1, 2 | 1, 3 | 1, 4 | 1, 5 | 1, 6 | 1, 7 | 1, 8 | 1, 9 | 1, 10 | 1, 11 | 1, 12 | 1, 13 | 1, 14 | 1, _ + 15 => simp [decayLut]
  | 2, 0 | 2, 1 => omega
  | 2, 2 | 2, 3 | 2, 4 | 2, 5 | 2, 6 | 2, 7 | 2, 8 | 2, 9 | 2, 10 | 2, 11 | 2, 12 | 2, 13 | 2, 14 | 2, _ + 15 => simp [decayLut]
  | 3, 0 | 3, 1 | 3, 2 => omega
  | 3, 3 | 3, 4 | 3, 5 | 3, 6 | 3, 7 | 3, 8 | 3, 9 | 3, 10 | 3, 11 | 3, 12 | 3, 13 | 3, 14 | 3, _ + 15 => simp [decayLut]
  | 4, 0 | 4, 1 | 4, 2 | 4, 3 => omega
  | 4, 4 | 4, 5 | 4, 6 | 4, 7 | 4, 8 | 4, 9 | 4, 10 | 4, 11 | 4, 12 | 4, 13 | 4, 14 | 4, _ + 15 => simp [decayLut]
  | 5, 0 | 5, 1 | 5, 2 | 5, 3 | 5, 4 => omega
  | 5, 5 | 5, 6 | 5, 7 | 5, 8 | 5, 9 | 5, 10 | 5, 11 | 5, 12 | 5, 13 | 5, 14 | 5, _ + 15 => simp [decayLut]
  | 6, 0 | 6, 1 | 6, 2 | 6, 3 | 6, 4 | 6, 5 => omega
  | 6, 6 | 6, 7 | 6, 8 | 6, 9 | 6, 10 | 6, 11 | 6, 12 | 6, 13 | 6, 14 | 6, _ + 15 => simp [decayLut]
  | 7, 0 | 7, 1 | 7, 2 | 7, 3 | 7, 4 | 7, 5 | 7, 6 => omega
  | 7, 7 | 7, 8 | 7, 9 | 7, 10 | 7, 11 | 7, 12 | 7, 13 | 7, 14 | 7, _ + 15 => simp [decayLut]
  | 8, 0 | 8, 1 | 8, 2 | 8, 3 | 8, 4 | 8, 5 | 8, 6 | 8, 7 => omega
  | 8, 8 | 8, 9 | 8, 10 | 8, 11 | 8, 12 | 8, 13 | 8, 14 | 8, _ + 15 => simp [decayLut]
  | 9, 0 | 9, 1 | 9, 2 | 9, 3 | 9, 4 | 9, 5 | 9, 6 | 9, 7 | 9, 8 => omega
  | 9, 9 | 9, 10 | 9, 11 | 9, 12 | 9, 13 | 9, 14 | 9, _ + 15 => simp [decayLut]
  | 10, 0 | 10, 1 | 10, 2 | 10, 3 | 10, 4 | 10, 5 | 10, 6 | 10, 7 | 10, 8 | 10, 9 => omega
  | 10, 10 | 10, 11 | 10, 12 | 10, 13 | 10, 14 | 10, _ + 15 => simp [decayLut]
  | 11, 0 | 11, 1 | 11, 2 | 11, 3 | 11, 4 | 11, 5 | 11, 6 | 11, 7 | 11, 8 | 11, 9 | 11, 10 => omega
  | 11, 11 | 11, 12 | 11, 13 | 11, 14 | 11, _ + 15 => simp [decayLut]
  | 12, 0 | 12, 1 | 12, 2 | 12, 3 | 12, 4 | 12, 5 | 12, 6 | 12, 7 | 12, 8 | 12, 9 | 12, 10 | 12, 11 => omega
  | 12, 12 | 12, 13 | 12, 14 | 12, _ + 15 => simp [decayLut]
  | 13, 0 | 13, 1 | 13, 2 | 13, 3 | 13, 4 | 13, 5 | 13, 6 | 13, 7 | 13, 8 | 13, 9 | 13, 10 | 13, 11 | 13, 12 => omega
  | 13, 13 | 13, 14 | 13, _ + 15 => simp [decayLut]
  | 14, 0 | 14, 1 | 14, 2 | 14, 3 | 14, 4 | 14, 5 | 14, 6 | 14, 7 | 14, 8 | 14, 9 | 14, 10 | 14, 11 | 14, 12 | 14, 13 => omega
  | 14, 14 | 14, _ + 15 => simp [decayLut]
  | _ + 15, k2 =>
    have : 15 ≤ k2 := by omega
    match k2 with
    | _ + 15 => simp [decayLut]

/-- Exact Q16.16 half-life integer decay factor (`0..=65536`). -/
def decayQ16 (dtMs : Nat) : Nat :=
  let q := dtMs / halfLifeMs
  let rem := dtMs % halfLifeMs
  let s := clampDecayShiftBits q
  let slot := (rem * 16) / halfLifeMs
  decayLut slot / 2 ^ s

private theorem decayQ16_le_one (dtMs : Nat) : decayQ16 dtMs ≤ 65536 := by
  unfold decayQ16
  have h1 := (decayLut_bounds ((dtMs % halfLifeMs) * 16 / halfLifeMs)).2
  exact Nat.le_trans (Nat.div_le_self _ _) h1

/-- Law III.1: `decayQ16` is globally antitone across all half-life boundaries and `1.0` at `0`. -/
theorem decayQ16_antitone_and_unit (dt1 dt2 : Nat) (h : dt1 ≤ dt2) :
    decayQ16 dt2 ≤ decayQ16 dt1 ∧ decayQ16 0 = 65536 := by
  refine ⟨?_, by decide⟩
  unfold decayQ16
  dsimp only
  have hq : dt1 / halfLifeMs ≤ dt2 / halfLifeMs := Nat.div_le_div_right h
  by_cases hEq : dt1 / halfLifeMs = dt2 / halfLifeMs
  · have hrem : dt1 % halfLifeMs ≤ dt2 % halfLifeMs := by
      have h1 := Nat.div_add_mod dt1 halfLifeMs
      have h2 := Nat.div_add_mod dt2 halfLifeMs
      rw [hEq] at h1
      omega
    have hslot : (dt1 % halfLifeMs) * 16 / halfLifeMs ≤ (dt2 % halfLifeMs) * 16 / halfLifeMs :=
      Nat.div_le_div_right (Nat.mul_le_mul_right 16 hrem)
    have hlut := decayLut_antitone _ _ hslot
    rw [hEq]
    exact Nat.div_le_div_right hlut
  · have hlt : dt1 / halfLifeMs < dt2 / halfLifeMs := Nat.lt_of_le_of_ne hq hEq
    by_cases hbig : 17 ≤ dt1 / halfLifeMs
    · have hs2 : 17 ≤ clampDecayShiftBits (dt2 / halfLifeMs) := by
        unfold clampDecayShiftBits; split <;> omega
      have hpow : 2 ^ 17 ≤ 2 ^ clampDecayShiftBits (dt2 / halfLifeMs) := Nat.pow_le_pow_right (by omega) hs2
      have hltPow : decayLut ((dt2 % halfLifeMs) * 16 / halfLifeMs) < 2 ^ clampDecayShiftBits (dt2 / halfLifeMs) := by
        have hb := (decayLut_bounds ((dt2 % halfLifeMs) * 16 / halfLifeMs)).2
        have hp17 : 65536 < 2 ^ 17 := by decide
        omega
      rw [Nat.div_eq_of_lt hltPow]
      exact Nat.zero_le _
    · have hs1 : clampDecayShiftBits (dt1 / halfLifeMs) = dt1 / halfLifeMs := by
        unfold clampDecayShiftBits; split <;> omega
      have hs2 : dt1 / halfLifeMs + 1 ≤ clampDecayShiftBits (dt2 / halfLifeMs) := by
        unfold clampDecayShiftBits; split <;> omega
      have hpow : 2 ^ (dt1 / halfLifeMs + 1) ≤ 2 ^ clampDecayShiftBits (dt2 / halfLifeMs) :=
        Nat.pow_le_pow_right (by omega) hs2
      have hpos : 0 < 2 ^ (dt1 / halfLifeMs + 1) := Nat.pow_pos (by omega)
      have hb2 := (decayLut_bounds ((dt2 % halfLifeMs) * 16 / halfLifeMs)).2
      have hb1 := (decayLut_bounds ((dt1 % halfLifeMs) * 16 / halfLifeMs)).1
      have hhalf : 65536 / 2 = 32768 := by decide
      calc
        decayLut ((dt2 % halfLifeMs) * 16 / halfLifeMs) / 2 ^ clampDecayShiftBits (dt2 / halfLifeMs)
            ≤ 65536 / 2 ^ clampDecayShiftBits (dt2 / halfLifeMs) := Nat.div_le_div_right hb2
        _ ≤ 65536 / 2 ^ (dt1 / halfLifeMs + 1) := Nat.div_le_div_left hpow hpos
        _ = (65536 / 2) / 2 ^ (dt1 / halfLifeMs) := by
          rw [Nat.pow_succ, Nat.mul_comm, ← Nat.div_div_eq_div_mul]
        _ = 32768 / 2 ^ (dt1 / halfLifeMs) := by rw [hhalf]
        _ ≤ 34219 / 2 ^ (dt1 / halfLifeMs) := Nat.div_le_div_right (by omega)
        _ ≤ decayLut ((dt1 % halfLifeMs) * 16 / halfLifeMs) / 2 ^ (dt1 / halfLifeMs) := Nat.div_le_div_right hb1
        _ = decayLut ((dt1 % halfLifeMs) * 16 / halfLifeMs) / 2 ^ clampDecayShiftBits (dt1 / halfLifeMs) := by rw [hs1]

/-- Apply Q16.16 half-life decay to `fOld` over elapsed `dtMs`. -/
def decayFrecency (fOld dtMs : Nat) : Nat :=
  let clamped := if fOld > fMaxQ16 then fMaxQ16 else fOld
  (clamped * decayQ16 dtMs) / 65536

/-- Increment frecency on execution after elapsed `dtMs`, clamped at `fMaxQ16`. -/
def stepFrecency (fOld dtMs : Nat) : Nat :=
  let d := decayFrecency fOld dtMs
  let added := d + oneQ16
  if added > fMaxQ16 then fMaxQ16 else added

private theorem decayFrecency_le_self (fOld dtMs : Nat) (h : fOld ≤ fMaxQ16) :
    decayFrecency fOld dtMs ≤ fOld := by
  unfold decayFrecency
  have hc : (if fOld > fMaxQ16 then fMaxQ16 else fOld) = fOld := by split <;> omega
  dsimp only
  rw [hc]
  have hd := decayQ16_le_one dtMs
  have hmul : fOld * decayQ16 dtMs ≤ fOld * 65536 := Nat.mul_le_mul_left fOld hd
  have hdiv : fOld * decayQ16 dtMs / 65536 ≤ fOld * 65536 / 65536 := Nat.div_le_div_right hmul
  rw [Nat.mul_div_cancel fOld (by omega : 0 < 65536)] at hdiv
  exact hdiv

/-- Law III.2: Re-execution never decreases decayed score, stays bounded by `fMaxQ16`,
    and strictly increases whenever `fOld < fMaxQ16`. -/
theorem stepFrecency_monotone_and_bounded (fOld dt : Nat) (h : fOld ≤ fMaxQ16) :
    decayFrecency fOld dt ≤ stepFrecency fOld dt ∧
    stepFrecency fOld dt ≤ fMaxQ16 ∧
    (fOld < fMaxQ16 → decayFrecency fOld dt < stepFrecency fOld dt) := by
  have hdLe := decayFrecency_le_self fOld dt h
  unfold stepFrecency oneQ16
  dsimp only
  refine ⟨?_, ?_, ?_⟩
  · split <;> omega
  · split <;> omega
  · intro hlt
    split <;> omega

/-- Candidate tie-break key matching `collet_index::frecency::CandidateRankKey`. -/
structure CandidateKey where
  rankScore : Nat
  lastSeenMs : Nat
  cmdBytes : List Nat
  deriving Repr, DecidableEq

def cmpNat (a b : Nat) : Ordering :=
  if a < b then .lt else if a == b then .eq else .gt

def cmpNatList : List Nat → List Nat → Ordering
  | [], [] => .eq
  | [], _ :: _ => .lt
  | _ :: _, [] => .gt
  | a :: as, b :: bs =>
    match cmpNat a b with
    | .eq => cmpNatList as bs
    | o => o

/-- Total tie-breaking comparator: `(rankScore DESC, lastSeenMs DESC, cmdLen ASC, cmdBytes ASC)`. -/
def candidateCmp (a b : CandidateKey) : Ordering :=
  match cmpNat b.rankScore a.rankScore with
  | .eq =>
    match cmpNat b.lastSeenMs a.lastSeenMs with
    | .eq =>
      match cmpNat a.cmdBytes.length b.cmdBytes.length with
      | .eq => cmpNatList a.cmdBytes b.cmdBytes
      | o => o
    | o => o
  | o => o

def candidateLt (a b : CandidateKey) : Prop :=
  candidateCmp a b = .lt

private theorem cmpNat_refl (a : Nat) : cmpNat a a = .eq := by
  unfold cmpNat; simp

private theorem cmpNat_eq_iff (a b : Nat) : cmpNat a b = .eq ↔ a = b := by
  unfold cmpNat
  by_cases h1 : a < b
  · simp [h1]; omega
  · by_cases h2 : a = b
    · simp [h2]
    · simp [h1, h2]

private theorem cmpNat_lt_iff (a b : Nat) : cmpNat a b = .lt ↔ a < b := by
  unfold cmpNat
  by_cases h1 : a < b
  · simp [h1]
  · by_cases h2 : a = b
    · simp [h2]
    · simp [h1, h2]

private theorem cmpNatList_refl (xs : List Nat) : cmpNatList xs xs = .eq := by
  induction xs with
  | nil => rfl
  | cons x xs ih => simp [cmpNatList, cmpNat_refl, ih]

private theorem cmpNatList_eq_iff (xs ys : List Nat) :
    cmpNatList xs ys = .eq ↔ xs = ys := by
  induction xs generalizing ys with
  | nil => cases ys <;> simp [cmpNatList]
  | cons x xs ih =>
    cases ys with
    | nil => simp [cmpNatList]
    | cons y ys =>
      simp only [cmpNatList]
      cases hxy : cmpNat x y
      · simp
        have hlt := (cmpNat_lt_iff x y).mp hxy
        omega
      · have heq := (cmpNat_eq_iff x y).mp hxy
        subst heq
        simp [ih]
      · simp
        intro hxe _
        subst hxe
        rw [cmpNat_refl] at hxy
        cases hxy

private theorem cmpNatList_trans (xs ys zs : List Nat)
    (h1 : cmpNatList xs ys = .lt) (h2 : cmpNatList ys zs = .lt) :
    cmpNatList xs zs = .lt := by
  induction xs generalizing ys zs with
  | nil =>
    cases ys with
    | nil => simp [cmpNatList] at h1
    | cons _ _ =>
      cases zs with
      | nil => simp [cmpNatList] at h2
      | cons _ _ => simp [cmpNatList]
  | cons x xs ih =>
    cases ys with
    | nil => simp [cmpNatList] at h1
    | cons y ys =>
      cases zs with
      | nil => simp [cmpNatList] at h2
      | cons z zs =>
        simp only [cmpNatList] at h1 h2 ⊢
        cases hxy : cmpNat x y <;> cases hyz : cmpNat y z
        · have hx := (cmpNat_lt_iff x y).mp hxy
          have hy := (cmpNat_lt_iff y z).mp hyz
          have hxz : cmpNat x z = .lt := (cmpNat_lt_iff x z).mpr (Nat.lt_trans hx hy)
          simp [hxz]
        · have hy := (cmpNat_eq_iff y z).mp hyz
          subst hy
          simp [hxy]
        · rw [hyz] at h2; cases h2
        · have hx := (cmpNat_eq_iff x y).mp hxy
          subst hx
          simp [hyz]
        · have hx := (cmpNat_eq_iff x y).mp hxy
          have hy := (cmpNat_eq_iff y z).mp hyz
          subst hx; subst hy
          simp only [cmpNat_refl]
          rw [hxy] at h1; rw [hyz] at h2
          exact ih ys zs h1 h2
        · rw [hyz] at h2; cases h2
        · rw [hxy] at h1; cases h1
        · rw [hxy] at h1; cases h1
        · rw [hxy] at h1; cases h1

/-- Law III.3: `candidateCmp` defines a strict weak order with deterministic total tie-breaking. -/
theorem compareCandidate_strictWeakOrder :
    (∀ a, ¬ candidateLt a a) ∧
    (∀ a b c, candidateLt a b → candidateLt b c → candidateLt a c) ∧
    (∀ a b, candidateCmp a b = .eq → a = b) := by
  refine ⟨?_, ?_, ?_⟩
  · intro a h
    unfold candidateLt candidateCmp at h
    simp [cmpNat_refl, cmpNatList_refl] at h
  · intro a b c hab hbc
    unfold candidateLt candidateCmp at hab hbc ⊢
    cases hr1 : cmpNat b.rankScore a.rankScore <;>
    cases hr2 : cmpNat c.rankScore b.rankScore
    · have h1 := (cmpNat_lt_iff _ _).mp hr1
      have h2 := (cmpNat_lt_iff _ _).mp hr2
      have h3 : cmpNat c.rankScore a.rankScore = .lt := (cmpNat_lt_iff _ _).mpr (Nat.lt_trans h2 h1)
      simp [h3]
    · have h2 := (cmpNat_eq_iff _ _).mp hr2
      rw [h2]; simp [hr1]
    · rw [hr2] at hbc; cases hbc
    · have h1 := (cmpNat_eq_iff _ _).mp hr1
      rw [← h1]; simp [hr2]
    · have h1 := (cmpNat_eq_iff _ _).mp hr1
      have h2 := (cmpNat_eq_iff _ _).mp hr2
      rw [hr1] at hab; rw [hr2] at hbc
      have hr3 : cmpNat c.rankScore a.rankScore = .eq := (cmpNat_eq_iff _ _).mpr (h2.trans h1)
      simp only [hr3]
      cases ht1 : cmpNat b.lastSeenMs a.lastSeenMs <;>
      cases ht2 : cmpNat c.lastSeenMs b.lastSeenMs
      · have hlt := Nat.lt_trans ((cmpNat_lt_iff _ _).mp ht2) ((cmpNat_lt_iff _ _).mp ht1)
        simp [(cmpNat_lt_iff _ _).mpr hlt]
      · rw [(cmpNat_eq_iff _ _).mp ht2]; simp [ht1]
      · rw [ht2] at hbc; cases hbc
      · rw [← (cmpNat_eq_iff _ _).mp ht1]; simp [ht2]
      · have ht3 : cmpNat c.lastSeenMs a.lastSeenMs = .eq :=
          (cmpNat_eq_iff _ _).mpr (((cmpNat_eq_iff _ _).mp ht2).trans ((cmpNat_eq_iff _ _).mp ht1))
        rw [ht1] at hab; rw [ht2] at hbc
        simp only [ht3]
        cases hl1 : cmpNat a.cmdBytes.length b.cmdBytes.length <;>
        cases hl2 : cmpNat b.cmdBytes.length c.cmdBytes.length
        · have hlt := Nat.lt_trans ((cmpNat_lt_iff _ _).mp hl1) ((cmpNat_lt_iff _ _).mp hl2)
          simp [(cmpNat_lt_iff _ _).mpr hlt]
        · rw [← (cmpNat_eq_iff _ _).mp hl2]; simp [hl1]
        · rw [hl2] at hbc; cases hbc
        · rw [(cmpNat_eq_iff _ _).mp hl1]; simp [hl2]
        · have hl3 : cmpNat a.cmdBytes.length c.cmdBytes.length = .eq :=
            (cmpNat_eq_iff _ _).mpr (((cmpNat_eq_iff _ _).mp hl1).trans ((cmpNat_eq_iff _ _).mp hl2))
          rw [hl1] at hab; rw [hl2] at hbc
          simp only [hl3]
          exact cmpNatList_trans a.cmdBytes b.cmdBytes c.cmdBytes hab hbc
        · rw [hl2] at hbc; cases hbc
        · rw [hl1] at hab; cases hab
        · rw [hl1] at hab; cases hab
        · rw [hl1] at hab; cases hab
      · rw [ht2] at hbc; cases hbc
      · rw [ht1] at hab; cases hab
      · rw [ht1] at hab; cases hab
      · rw [ht1] at hab; cases hab
    · rw [hr2] at hbc; cases hbc
    · rw [hr1] at hab; cases hab
    · rw [hr1] at hab; cases hab
    · rw [hr1] at hab; cases hab
  · intro a b heq
    unfold candidateCmp at heq
    cases hr : cmpNat b.rankScore a.rankScore
    · rw [hr] at heq; cases heq
    · rw [hr] at heq
      cases ht : cmpNat b.lastSeenMs a.lastSeenMs
      · rw [ht] at heq; cases heq
      · rw [ht] at heq
        cases hl : cmpNat a.cmdBytes.length b.cmdBytes.length
        · rw [hl] at heq; cases heq
        · rw [hl] at heq
          have h1 := ((cmpNat_eq_iff _ _).mp hr).symm
          have h2 := ((cmpNat_eq_iff _ _).mp ht).symm
          have h3 := (cmpNatList_eq_iff _ _).mp heq
          cases a; cases b
          simp only at h1 h2 h3
          subst h1; subst h2; subst h3; rfl
        · rw [hl] at heq; cases heq
      · rw [ht] at heq; cases heq
    · rw [hr] at heq; cases heq

-- ============================================================================
-- Law IV — Smith-Waterman-Gotoh Fuzzy Filter & Prefix Dominance
-- ============================================================================

def smartCaseEq (q c : Char) : Bool :=
  if isAsciiUpper q then q == c
  else if isAsciiLower q then q == toAsciiLowerChar c
  else q == c

private theorem smartCaseEq_refl (c : Char) : smartCaseEq c c = true := by
  unfold smartCaseEq
  by_cases h1 : isAsciiUpper c = true
  · simp [h1]
  · simp only [h1, Bool.false_eq_true, ↓reduceIte]
    by_cases h2 : isAsciiLower c = true
    · simp only [h2, ↓reduceIte, toAsciiLowerChar, h1, Bool.false_eq_true, beq_self_eq_true]
    · simp [h2]

def isSmartCaseSubseq : List Char → List Char → Bool
  | [], _ => true
  | _ :: _, [] => false
  | q :: qs, c :: cs =>
    if smartCaseEq q c then isSmartCaseSubseq qs cs else isSmartCaseSubseq (q :: qs) cs

def boundaryBonus (prev : Option Char) (cur : Char) : Int :=
  match prev with
  | none => 12
  | some p =>
    if p == '/' || p == ' ' || p == '\t' || p == '\n' then 10
    else if p == '-' || p == '_' || p == '.' || p == ':' || p == '=' then 8
    else if (isAsciiLower p && isAsciiUpper cur) || (isAsciiAlpha p && isAsciiDigit cur) then 6
    else 0

private theorem boundaryBonus_some_le_10 (p cur : Char) :
    boundaryBonus (some p) cur ≤ 10 := by
  unfold boundaryBonus
  dsimp only
  split
  · omega
  · split
    · omega
    · split <;> omega

private theorem boundaryBonus_le_12 (prev : Option Char) (cur : Char) :
    boundaryBonus prev cur ≤ 12 := by
  cases prev with
  | none => simp [boundaryBonus]
  | some p => exact Int.le_trans (boundaryBonus_some_le_10 p cur) (by omega)

/-- Single DP cell `(mScore, runBonus, gScore)` for row `i` at candidate index `j`. -/
structure FuzzyCell where
  mScore : Option Int
  runBonus : Int
  gScore : Option Int
  deriving Repr, DecidableEq

def optMax (a b : Option Int) : Option Int :=
  match a, b with
  | none, y => y
  | x, none => x
  | some x, some y => some (if x ≥ y then x else y)

def stepGap (left : FuzzyCell) : Option Int :=
  let o := left.mScore.map (fun v => v - 3)
  let e := left.gScore.map (fun v => v - 1)
  optMax o e

def cellReach (c : FuzzyCell) : Bool :=
  c.mScore.isSome || c.gScore.isSome

/-- Compute one cell of row `0`. -/
def stepInitCell (q : Char) (prev : Option Char) (c : Char) (leftOpt : Option FuzzyCell) : FuzzyCell :=
  let b := boundaryBonus prev c
  let exact : Int := if q == c then 2 else 0
  let g := match leftOpt with | none => none | some l => stepGap l
  if smartCaseEq q c then
    { mScore := some (16 + b + exact), runBonus := b, gScore := g }
  else
    { mScore := none, runBonus := 0, gScore := g }

/-- Helper selecting the better match-vs-gap DP transition cleanly. -/
def chooseCell (vm vg rb1 rb2 : Int) (g : Option Int) : FuzzyCell :=
  if vm ≥ vg then
    { mScore := some vm, runBonus := rb1, gScore := g }
  else
    { mScore := some vg, runBonus := rb2, gScore := g }

private theorem chooseCell_gScore (vm vg rb1 rb2 : Int) (g : Option Int) :
    (chooseCell vm vg rb1 rb2 g).gScore = g := by
  unfold chooseCell; split <;> rfl

private theorem chooseCell_mScore_isSome (vm vg rb1 rb2 : Int) (g : Option Int) :
    (chooseCell vm vg rb1 rb2 g).mScore.isSome = true := by
  unfold chooseCell; split <;> rfl

private theorem chooseCell_runBonus_le (vm vg rb1 rb2 : Int) (g : Option Int)
    (h1 : rb1 ≤ 12) (h2 : rb2 ≤ 12) :
    (chooseCell vm vg rb1 rb2 g).runBonus ≤ 12 := by
  unfold chooseCell; split <;> simpa

private theorem chooseCell_mScore_le (vm vg rb1 rb2 : Int) (g : Option Int) (B : Int)
    (h1 : vm ≤ B) (h2 : vg ≤ B) :
    ∀ mv, (chooseCell vm vg rb1 rb2 g).mScore = some mv → mv ≤ B := by
  intro mv hmv
  unfold chooseCell at hmv
  split at hmv <;> (injection hmv with hmv; omega)

/-- Compute one cell of row `i > 0`. -/
def stepNextCell (q : Char) (prevCh : Option Char) (c : Char)
    (diagOpt leftOpt : Option FuzzyCell) : FuzzyCell :=
  let b := boundaryBonus prevCh c
  let exact : Int := if q == c then 2 else 0
  let g := match leftOpt with | none => none | some l => stepGap l
  if smartCaseEq q c then
    match diagOpt with
    | none => { mScore := none, runBonus := 0, gScore := g }
    | some d =>
      let carry := if d.runBonus > 4 then d.runBonus else 4
      let bestConsec := if b > carry then b else carry
      let viaM := d.mScore.map (fun v => v + 16 + bestConsec + exact)
      let viaG := d.gScore.map (fun v => v + 16 + b + exact)
      match viaM, viaG with
      | none, none => { mScore := none, runBonus := 0, gScore := g }
      | some vm, none => { mScore := some vm, runBonus := bestConsec, gScore := g }
      | none, some vg => { mScore := some vg, runBonus := b, gScore := g }
      | some vm, some vg => chooseCell vm vg bestConsec b g
  else
    { mScore := none, runBonus := 0, gScore := g }

/-- Compute row `0` across all candidate characters. -/
def initFuzzyRow (q : Char) (prev : Option Char) : List Char → Option FuzzyCell → List FuzzyCell
  | [], _ => []
  | c :: cs, leftOpt =>
    let cell := stepInitCell q prev c leftOpt
    cell :: initFuzzyRow q (some c) cs (some cell)

/-- Advance one DP row `i > 0` from `prevRow` across `cand`. -/
def nextFuzzyRow (q : Char) (prevCh : Option Char) :
    List Char → List FuzzyCell → Option FuzzyCell → Option FuzzyCell → List FuzzyCell
  | [], _, _, _ => []
  | _, [], _, _ => []
  | c :: cs, pCell :: pRest, diagOpt, leftOpt =>
    let cell := stepNextCell q prevCh c diagOpt leftOpt
    cell :: nextFuzzyRow q (some c) cs pRest (some pCell) (some cell)

def runFuzzyRows : List Char → List Char → List FuzzyCell → List FuzzyCell
  | [], _, row => row
  | q :: qs, cand, row =>
    runFuzzyRows qs cand (nextFuzzyRow q none cand row none none)

def bestRowScore : List FuzzyCell → Option Int
  | [] => none
  | c :: cs => optMax c.mScore (bestRowScore cs)

/-- Pure integer Smith-Waterman-Gotoh fuzzy score (`none` iff not a smart-case subsequence). -/
def fuzzyScore (q cand : List Char) : Option Nat :=
  match q with
  | [] => some 0
  | q0 :: qs =>
    let row0 := initFuzzyRow q0 none cand none
    let finalRow := runFuzzyRows qs cand row0
    match bestRowScore finalRow with
    | none => none
    | some v => some (if v < 0 then 0 else v.toNat)

-- Helpers for Law IV.1

private theorem optMax_isSome (a b : Option Int) :
    (optMax a b).isSome = (a.isSome || b.isSome) := by
  cases a <;> cases b <;> simp [optMax]

private theorem stepGap_isSome (l : FuzzyCell) :
    (stepGap l).isSome = cellReach l := by
  unfold stepGap cellReach
  rw [optMax_isSome]
  cases l.mScore <;> cases l.gScore <;> simp

private theorem leftOpt_gScore_isSome (leftOpt : Option FuzzyCell) :
    (match leftOpt with | none => none | some l => stepGap l).isSome =
      (leftOpt.map cellReach).getD false := by
  cases leftOpt with
  | none => rfl
  | some l => simp [stepGap_isSome]

private theorem stepInitCell_gScore (q : Char) (prev : Option Char) (c : Char) (l : Option FuzzyCell) :
    (stepInitCell q prev c l).gScore = match l with | none => none | some cl => stepGap cl := by
  unfold stepInitCell; dsimp only; split <;> rfl

private theorem stepInitCell_mScore_isSome (q : Char) (prev : Option Char) (c : Char) (l : Option FuzzyCell) :
    (stepInitCell q prev c l).mScore.isSome = smartCaseEq q c := by
  unfold stepInitCell; dsimp only; split <;> simp_all

private theorem stepNextCell_gScore (q : Char) (prev : Option Char) (c : Char) (d l : Option FuzzyCell) :
    (stepNextCell q prev c d l).gScore = match l with | none => none | some cl => stepGap cl := by
  unfold stepNextCell; dsimp only
  split
  · cases d with
    | none => rfl
    | some dc =>
      dsimp only
      cases dc.mScore <;> cases dc.gScore <;> dsimp only [Option.map_none, Option.map_some] <;>
        first | rfl | exact chooseCell_gScore _ _ _ _ _
  · rfl

private theorem stepNextCell_mScore_isSome (q : Char) (prev : Option Char) (c : Char) (d l : Option FuzzyCell) :
    (stepNextCell q prev c d l).mScore.isSome = (smartCaseEq q c && (d.map cellReach).getD false) := by
  unfold stepNextCell; dsimp only
  cases hq : smartCaseEq q c
  · simp
  · simp only [Bool.true_and]
    cases d with
    | none => simp
    | some dc =>
      dsimp only [Option.map_some, Option.getD_some, cellReach]
      cases dc.mScore <;> cases dc.gScore <;>
        dsimp only [Option.map_none, Option.map_some, Option.isSome_none, Option.isSome_some, Bool.false_or, Bool.true_or, Bool.or_true]
      · rfl
      · rfl
      · rfl
      · exact chooseCell_mScore_isSome _ _ _ _ _

private theorem initFuzzyRow_len (q : Char) (prev : Option Char) (cand : List Char) (l : Option FuzzyCell) :
    (initFuzzyRow q prev cand l).length = cand.length := by
  induction cand generalizing prev l with
  | nil => rfl
  | cons c cs ih => simp [initFuzzyRow, ih]

private theorem nextFuzzyRow_len (q : Char) (prev : Option Char) (cand : List Char)
    (prow : List FuzzyCell) (d l : Option FuzzyCell) (hlen : prow.length = cand.length) :
    (nextFuzzyRow q prev cand prow d l).length = cand.length := by
  induction cand generalizing prev prow d l with
  | nil => cases prow <;> simp [nextFuzzyRow]
  | cons c cs ih =>
    cases prow with
    | nil => simp at hlen
    | cons p ps =>
      simp only [List.length_cons, Nat.add_right_cancel_iff] at hlen
      simp [nextFuzzyRow, ih _ ps _ _ hlen]

private theorem runFuzzyRows_len (qs cand : List Char) (row : List FuzzyCell)
    (hlen : row.length = cand.length) :
    (runFuzzyRows qs cand row).length = cand.length := by
  induction qs generalizing row with
  | nil => exact hlen
  | cons q qs ih =>
    exact ih (nextFuzzyRow q none cand row none none) (nextFuzzyRow_len _ _ _ _ _ _ hlen)

private theorem bestRowScore_isSome (row : List FuzzyCell) :
    (bestRowScore row).isSome = row.any (fun c => c.mScore.isSome) := by
  induction row with
  | nil => rfl
  | cons c cs ih => simp [bestRowScore, optMax_isSome, ih]

private theorem isSmartCaseSubseq_snoc_single (q : Char) (xs : List Char) (c : Char) :
    isSmartCaseSubseq [q] (xs ++ [c]) = (isSmartCaseSubseq [q] xs || smartCaseEq q c) := by
  induction xs with
  | nil => simp [isSmartCaseSubseq]
  | cons x xs ih =>
    simp only [List.cons_append, isSmartCaseSubseq]
    cases h : smartCaseEq q x
    · simp only [Bool.false_eq_true, ↓reduceIte]; exact ih
    · simp

private theorem isSmartCaseSubseq_snoc (qs : List Char) (q : Char) (xs : List Char) (c : Char) :
    isSmartCaseSubseq (qs ++ [q]) (xs ++ [c]) =
      (isSmartCaseSubseq (qs ++ [q]) xs || (smartCaseEq q c && isSmartCaseSubseq qs xs)) := by
  induction xs generalizing qs with
  | nil =>
    cases qs with
    | nil => simp [isSmartCaseSubseq]
    | cons q0 qs' =>
      simp only [List.nil_append, List.cons_append, isSmartCaseSubseq, Bool.false_or, Bool.and_false]
      cases smartCaseEq q0 c
      · rfl
      · cases qs' <;> rfl
  | cons x xs ih =>
    cases qs with
    | nil =>
      simp only [List.nil_append, List.cons_append, isSmartCaseSubseq, Bool.and_true]
      cases h : smartCaseEq q x
      · simp only [Bool.false_eq_true, ↓reduceIte]; exact isSmartCaseSubseq_snoc_single q xs c
      · simp
    | cons q0 qs' =>
      simp only [List.cons_append, isSmartCaseSubseq]
      cases h : smartCaseEq q0 x
      · simp only [Bool.false_eq_true, ↓reduceIte]; exact ih (q0 :: qs')
      · simp only [↓reduceIte]; exact ih qs'

private theorem initFuzzyRow_reach_spec (q : Char) (prev : Option Char)
    (seen : Bool) (l : Option FuzzyCell) (cand : List Char)
    (hl : (l.map cellReach).getD false = seen) :
    ∀ j (hj : j < cand.length),
      cellReach ((initFuzzyRow q prev cand l)[j]'(by rw [initFuzzyRow_len]; exact hj)) =
        (seen || isSmartCaseSubseq [q] (cand.take (j + 1))) := by
  induction cand generalizing prev seen l with
  | nil => intro j hj; simp at hj
  | cons c cs ih =>
    have hcell : cellReach (stepInitCell q prev c l) = (seen || smartCaseEq q c) := by
      unfold cellReach
      rw [stepInitCell_mScore_isSome, stepInitCell_gScore, leftOpt_gScore_isSome, hl, Bool.or_comm]
    intro j hj
    cases j with
    | zero =>
      simp only [initFuzzyRow, List.getElem_cons_zero, List.take_succ_cons, List.take_zero, isSmartCaseSubseq]
      rw [hcell]
      cases smartCaseEq q c <;> simp
    | succ j' =>
      have hj' : j' < cs.length := by simp at hj; exact hj
      have hih := ih (some c) (seen || smartCaseEq q c) (some (stepInitCell q prev c l))
        (by simpa using hcell) j' hj'
      simp only [initFuzzyRow, List.getElem_cons_succ, List.take_succ_cons, isSmartCaseSubseq]
      rw [hih]
      cases smartCaseEq q c <;> simp

private theorem nextFuzzyRow_reach_spec (q : Char) (prev : Option Char)
    (qs pre cand : List Char) (prow : List FuzzyCell) (diagOpt leftOpt : Option FuzzyCell)
    (hLen : prow.length = cand.length)
    (hDiag : (diagOpt.map cellReach).getD false = isSmartCaseSubseq qs pre)
    (hLeft : (leftOpt.map cellReach).getD false = isSmartCaseSubseq (qs ++ [q]) pre)
    (hPrev : ∀ j (hj : j < cand.length),
      cellReach (prow[j]'(by rw [hLen]; exact hj)) = isSmartCaseSubseq qs (pre ++ cand.take (j + 1))) :
    ∀ j (hj : j < cand.length),
      cellReach ((nextFuzzyRow q prev cand prow diagOpt leftOpt)[j]'(by rw [nextFuzzyRow_len _ _ _ _ _ _ hLen]; exact hj)) =
        isSmartCaseSubseq (qs ++ [q]) (pre ++ cand.take (j + 1)) := by
  induction cand generalizing prev pre prow diagOpt leftOpt with
  | nil =>
    cases prow with
    | nil => intro j hj; simp at hj
    | cons _ _ => simp at hLen
  | cons c cs ih =>
    cases prow with
    | nil => simp at hLen
    | cons p ps =>
      simp only [List.length_cons, Nat.add_right_cancel_iff] at hLen
      have hcell : cellReach (stepNextCell q prev c diagOpt leftOpt) =
          isSmartCaseSubseq (qs ++ [q]) (pre ++ [c]) := by
        unfold cellReach
        rw [stepNextCell_mScore_isSome, stepNextCell_gScore, leftOpt_gScore_isSome, hDiag, hLeft,
          isSmartCaseSubseq_snoc, Bool.or_comm]
      have hp0 : cellReach p = isSmartCaseSubseq qs (pre ++ [c]) := by
        simpa using hPrev 0 (by simp)
      have hPs : ∀ j (hj : j < cs.length),
          cellReach (ps[j]'(by rw [hLen]; exact hj)) = isSmartCaseSubseq qs ((pre ++ [c]) ++ cs.take (j + 1)) := by
        intro j hj
        simpa [List.append_assoc] using hPrev (j + 1) (by simp; exact hj)
      have hNext := ih (some c) (pre ++ [c]) ps (some p) (some (stepNextCell q prev c diagOpt leftOpt))
        hLen (by simpa using hp0) (by simpa using hcell) hPs
      intro j hj
      cases j with
      | zero => simpa [nextFuzzyRow] using hcell
      | succ j' =>
        have hj' : j' < cs.length := by simp at hj; exact hj
        simpa [nextFuzzyRow, List.append_assoc] using hNext j' hj'

private theorem initFuzzyRow_gScore_chain (q : Char) (prev : Option Char)
    (cand : List Char) (l : Option FuzzyCell) :
    (∀ (hpos : 0 < (initFuzzyRow q prev cand l).length),
      ((initFuzzyRow q prev cand l)[0]'hpos).gScore.isSome = (l.map cellReach).getD false) ∧
    (∀ i (hi : i + 1 < (initFuzzyRow q prev cand l).length),
      ((initFuzzyRow q prev cand l)[i + 1]'hi).gScore.isSome =
        cellReach ((initFuzzyRow q prev cand l)[i]'(by omega))) := by
  induction cand generalizing prev l with
  | nil => simp [initFuzzyRow]
  | cons c cs ih =>
    have hSub := ih (some c) (some (stepInitCell q prev c l))
    refine ⟨?_, ?_⟩
    · intro _
      simp [initFuzzyRow, stepInitCell_gScore, leftOpt_gScore_isSome]
    · intro i hi
      cases i with
      | zero =>
        have hp : 0 < (initFuzzyRow q (some c) cs (some (stepInitCell q prev c l))).length := by
          simp [initFuzzyRow] at hi; exact hi
        simpa [initFuzzyRow] using hSub.1 hp
      | succ i' =>
        have hi' : i' + 1 < (initFuzzyRow q (some c) cs (some (stepInitCell q prev c l))).length := by
          simp [initFuzzyRow] at hi; exact hi
        simpa [initFuzzyRow] using hSub.2 i' hi'

private theorem nextFuzzyRow_gScore_chain (q : Char) (prev : Option Char)
    (cand : List Char) (prow : List FuzzyCell) (d l : Option FuzzyCell)
    (hLen : prow.length = cand.length) :
    (∀ (hpos : 0 < (nextFuzzyRow q prev cand prow d l).length),
      ((nextFuzzyRow q prev cand prow d l)[0]'hpos).gScore.isSome = (l.map cellReach).getD false) ∧
    (∀ i (hi : i + 1 < (nextFuzzyRow q prev cand prow d l).length),
      ((nextFuzzyRow q prev cand prow d l)[i + 1]'hi).gScore.isSome =
        cellReach ((nextFuzzyRow q prev cand prow d l)[i]'(by omega))) := by
  induction cand generalizing prev prow d l with
  | nil => cases prow <;> simp [nextFuzzyRow]
  | cons c cs ih =>
    cases prow with
    | nil => simp at hLen
    | cons p ps =>
      simp only [List.length_cons, Nat.add_right_cancel_iff] at hLen
      have hSub := ih (some c) ps (some p) (some (stepNextCell q prev c d l)) hLen
      refine ⟨?_, ?_⟩
      · intro _
        simp [nextFuzzyRow, stepNextCell_gScore, leftOpt_gScore_isSome]
      · intro i hi
        cases i with
        | zero =>
          have hp : 0 < (nextFuzzyRow q (some c) cs ps (some p) (some (stepNextCell q prev c d l))).length := by
            simp [nextFuzzyRow] at hi; exact hi
          simpa [nextFuzzyRow] using hSub.1 hp
        | succ i' =>
          have hi' : i' + 1 < (nextFuzzyRow q (some c) cs ps (some p) (some (stepNextCell q prev c d l))).length := by
            simp [nextFuzzyRow] at hi; exact hi
          simpa [nextFuzzyRow] using hSub.2 i' hi'

private theorem any_mScore_eq_last_reach (row : List FuzzyCell)
    (h0 : ∀ (hpos : 0 < row.length), (row[0]'hpos).gScore.isSome = false)
    (hstep : ∀ i (hi : i + 1 < row.length),
      (row[i + 1]'hi).gScore.isSome = cellReach (row[i]'(by omega)))
    (hne : row ≠ []) :
    row.any (fun c => c.mScore.isSome) = cellReach (row[row.length - 1]'(by cases row <;> simp_all)) := by
  have hPrefix : ∀ k (hk : k < row.length),
      cellReach (row[k]'hk) = (row.take (k + 1)).any (fun c => c.mScore.isSome) := by
    intro k
    induction k with
    | zero =>
      intro hk
      cases row with
      | nil => simp at hk
      | cons a as =>
        have hg0 := h0 (by simp)
        simp only [List.getElem_cons_zero] at hg0
        simp [cellReach, hg0]
    | succ k' ihk =>
      intro hk
      have hk' : k' < row.length := by omega
      have hg := hstep k' hk
      rw [List.take_succ_eq_append_getElem hk, List.any_append, List.any_cons, List.any_nil, Bool.or_false]
      rw [← ihk hk', ← hg, cellReach, Bool.or_comm]
  have hPos : 0 < row.length := by cases row <;> simp_all
  have hlast := hPrefix (row.length - 1) (by omega)
  have hlenEq : row.length - 1 + 1 = row.length := by omega
  rw [hlenEq, List.take_length] at hlast
  exact hlast.symm

private theorem runFuzzyRows_reach_spec (qs pref cand : List Char) (row : List FuzzyCell)
    (hPref : pref ≠ [])
    (hLen : row.length = cand.length)
    (hReach : ∀ j (hj : j < cand.length),
      cellReach (row[j]'(by rw [hLen]; exact hj)) = isSmartCaseSubseq pref (cand.take (j + 1)))
    (hChain0 : ∀ (hpos : 0 < row.length), (row[0]'hpos).gScore.isSome = false)
    (hChain : ∀ i (hi : i + 1 < row.length),
      (row[i + 1]'hi).gScore.isSome = cellReach (row[i]'(by omega))) :
    (∀ j (hj : j < cand.length),
      cellReach ((runFuzzyRows qs cand row)[j]'(by rw [runFuzzyRows_len _ _ _ hLen]; exact hj)) =
        isSmartCaseSubseq (pref ++ qs) (cand.take (j + 1))) ∧
    (∀ (hpos : 0 < (runFuzzyRows qs cand row).length),
      ((runFuzzyRows qs cand row)[0]'hpos).gScore.isSome = false) ∧
    (∀ i (hi : i + 1 < (runFuzzyRows qs cand row).length),
      ((runFuzzyRows qs cand row)[i + 1]'hi).gScore.isSome =
        cellReach ((runFuzzyRows qs cand row)[i]'(by omega))) := by
  induction qs generalizing pref row with
  | nil =>
    simp only [runFuzzyRows, List.append_nil]
    exact ⟨hReach, hChain0, hChain⟩
  | cons q qs ih =>
    have hNilPref : isSmartCaseSubseq pref [] = false := by
      cases pref with
      | nil => contradiction
      | cons _ _ => rfl
    have hNilPrefQ : isSmartCaseSubseq (pref ++ [q]) [] = false := by
      cases pref with
      | nil => contradiction
      | cons _ _ => rfl
    have hNext := nextFuzzyRow_reach_spec q none pref [] cand row none none hLen
      (by simp [hNilPref]) (by simp [hNilPrefQ]) (by simpa using hReach)
    have hCh := nextFuzzyRow_gScore_chain q none cand row none none hLen
    have hRes := ih (pref ++ [q]) (nextFuzzyRow q none cand row none none)
      (by simp) (nextFuzzyRow_len _ _ _ _ _ _ hLen) (by simpa using hNext) (by simpa using hCh.1) hCh.2
    simpa [runFuzzyRows, List.append_assoc] using hRes

/-- Law IV.1: `fuzzyScore` returns `some _` iff `q` is a smart-case subsequence of `cand`. -/
theorem fuzzyScore_some_iff_subseq (q cand : List Char) (hq : q ≠ []) :
    (fuzzyScore q cand).isSome ↔ isSmartCaseSubseq q cand = true := by
  cases q with
  | nil => contradiction
  | cons q0 qs =>
    unfold fuzzyScore
    cases cand with
    | nil =>
      have hlen : (runFuzzyRows qs [] (initFuzzyRow q0 none [] none)).length = 0 :=
        runFuzzyRows_len qs [] _ rfl
      have hnil : runFuzzyRows qs [] (initFuzzyRow q0 none [] none) = [] :=
        List.eq_nil_of_length_eq_zero hlen
      simp [hnil, bestRowScore, isSmartCaseSubseq]
    | cons c0 cs =>
      let row0 := initFuzzyRow q0 none (c0 :: cs) none
      have h0Reach := initFuzzyRow_reach_spec q0 none false none (c0 :: cs) rfl
      have h0Ch := initFuzzyRow_gScore_chain q0 none (c0 :: cs) none
      have hFinal := runFuzzyRows_reach_spec qs [q0] (c0 :: cs) row0 (by simp)
        (initFuzzyRow_len _ _ _ _) (by simpa [row0] using h0Reach) (by simpa [row0] using h0Ch.1) h0Ch.2
      let finalRow := runFuzzyRows qs (c0 :: cs) row0
      have hFLen : finalRow.length = (c0 :: cs).length :=
        runFuzzyRows_len qs (c0 :: cs) row0 (initFuzzyRow_len _ _ _ _)
      have hne : finalRow ≠ [] := by
        intro hnil; rw [hnil] at hFLen; simp at hFLen
      have hAny := any_mScore_eq_last_reach finalRow hFinal.2.1 hFinal.2.2 hne
      have hLast := hFinal.1 ((c0 :: cs).length - 1) (by simp)
      have hTake : (c0 :: cs).take ((c0 :: cs).length - 1 + 1) = c0 :: cs := by
        simp [List.take_length]
      rw [hTake] at hLast
      have hBest : (bestRowScore finalRow).isSome = isSmartCaseSubseq (q0 :: qs) (c0 :: cs) := by
        rw [bestRowScore_isSome, hAny]
        simpa [finalRow, hFLen] using hLast
      change (match bestRowScore finalRow with | none => none | some v => some (if v < 0 then 0 else v.toNat)).isSome ↔ _
      cases hb : bestRowScore finalRow
      · rw [hb] at hBest; simp at hBest; simp [hBest]
      · rw [hb] at hBest; simp at hBest; simp [hBest]

-- ============================================================================
-- Law IV.2 — Contiguous Start-of-Command Prefix Strictly Dominates Gapped / Non-Prefix
-- ============================================================================

private def CellBound (k j : Nat) (qPref cand : List Char) (cell : FuzzyCell) : Prop :=
  cell.runBonus ≤ 12 ∧
  (∀ gv, cell.gScore = some gv → gv ≤ 30 * ((k : Int) + 1) - 3) ∧
  (j < k → cell.mScore = none ∧ cell.gScore = none) ∧
  (j = k → cell.gScore = none ∧
    (qPref = cand.take (k + 1) → cell.mScore = some (30 * ((k : Int) + 1)) ∧ cell.runBonus = 12) ∧
    (qPref ≠ cand.take (k + 1) → ∀ mv, cell.mScore = some mv → mv ≤ 30 * ((k : Int) + 1) - 2)) ∧
  (j > k → ∀ mv, cell.mScore = some mv → mv ≤ 30 * ((k : Int) + 1) - 2)

private theorem stepGap_le_of_bounds (cl : FuzzyCell) (B : Int)
    (hm : ∀ mv, cl.mScore = some mv → mv ≤ B)
    (hg : ∀ gv, cl.gScore = some gv → gv ≤ B - 3) :
    ∀ v, stepGap cl = some v → v ≤ B - 3 := by
  intro v hv
  unfold stepGap optMax at hv
  cases h1 : cl.mScore <;> cases h2 : cl.gScore <;> simp [h1, h2] at hv
  · have := hg _ h2; omega
  · have := hm _ h1; omega
  · have a := hm _ h1; have b := hg _ h2; split at hv <;> omega

private theorem initFuzzyRow_bounds (q0 : Char) (cand : List Char) :
    ∀ j (hj : j < cand.length),
      CellBound 0 j [q0] cand
        ((initFuzzyRow q0 none cand none)[j]'(by rw [initFuzzyRow_len]; exact hj)) := by
  have hAux : ∀ (offset : Nat) (prev : Option Char) (cs : List Char) (l : Option FuzzyCell),
      (offset = 0 → prev = none ∧ l = none) →
      (offset > 0 → prev.isSome = true ∧
        ∀ cl, l = some cl →
          (∀ mv, cl.mScore = some mv → mv ≤ 30) ∧
          (∀ gv, cl.gScore = some gv → gv ≤ 27)) →
      ∀ j (hj : j < cs.length),
        let absJ := offset + j
        let cell := (initFuzzyRow q0 prev cs l)[j]'(by rw [initFuzzyRow_len]; exact hj)
        cell.runBonus ≤ 12 ∧
        (∀ gv, cell.gScore = some gv → gv ≤ 27) ∧
        (absJ = 0 → cell.gScore = none ∧
          (cs[0]'(by omega) = q0 → cell.mScore = some 30 ∧ cell.runBonus = 12) ∧
          (cs[0]'(by omega) ≠ q0 → ∀ mv, cell.mScore = some mv → mv ≤ 28)) ∧
        (absJ > 0 → ∀ mv, cell.mScore = some mv → mv ≤ 28) := by
    intro offset prev cs l h0 hpos
    induction cs generalizing offset prev l with
    | nil => intro j hj; simp at hj
    | cons c cs ih =>
      have hb12 : boundaryBonus prev c ≤ 12 := boundaryBonus_le_12 prev c
      have hcellG27 : ∀ gv, (stepInitCell q0 prev c l).gScore = some gv → gv ≤ 27 := by
        intro gv hgv
        rw [stepInitCell_gScore] at hgv
        cases l with
        | none => simp at hgv
        | some cl =>
          by_cases hoff : offset = 0
          · rw [(h0 hoff).2] at hgv; simp at hgv
          · have hcl := (hpos (by omega)).2 cl rfl
            exact stepGap_le_of_bounds cl 30 hcl.1 hcl.2 gv hgv
      have hcellM30 : ∀ mv, (stepInitCell q0 prev c l).mScore = some mv → mv ≤ 30 := by
        intro mv hmv
        unfold stepInitCell at hmv; dsimp only at hmv
        split at hmv
        · simp only [Option.some.injEq] at hmv; split at hmv <;> omega
        · cases hmv
      have hcellRb : (stepInitCell q0 prev c l).runBonus ≤ 12 := by
        unfold stepInitCell; dsimp only; split <;> (dsimp only; omega)
      intro j hj
      cases j with
      | zero =>
        simp only [initFuzzyRow, List.getElem_cons_zero]
        refine ⟨hcellRb, hcellG27, ?_, ?_⟩
        · intro hoff0
          have ⟨hprev, hl⟩ := h0 (by omega)
          refine ⟨by rw [stepInitCell_gScore, hl], ?_, ?_⟩
          · intro hcq
            subst hcq
            simp [stepInitCell, smartCaseEq_refl, hprev, boundaryBonus]
          · intro hne mv hmv
            have hEx : (if (q0 == c) = true then (2 : Int) else 0) = 0 := by
              have : (q0 == c) = false := beq_false_of_ne (Ne.symm hne)
              simp [this]
            unfold stepInitCell at hmv; dsimp only at hmv
            rw [hEx] at hmv
            split at hmv
            · simp only [Option.some.injEq] at hmv; omega
            · cases hmv
        · intro hgt mv hmv
          have hps := (hpos (by omega)).1
          cases prev with
          | none => simp at hps
          | some p =>
            have hb10 := boundaryBonus_some_le_10 p c
            unfold stepInitCell at hmv; dsimp only at hmv
            split at hmv
            · simp only [Option.some.injEq] at hmv; split at hmv <;> omega
            · cases hmv
      | succ j' =>
        have hj' : j' < cs.length := by simp at hj; exact hj
        have hih := ih (offset + 1) (some c) (some (stepInitCell q0 prev c l))
          (fun h => by omega)
          (fun _ => ⟨rfl, fun cl hcl => by injection hcl with hcl; subst hcl; exact ⟨hcellM30, hcellG27⟩⟩)
          j' hj'
        refine ⟨hih.1, hih.2.1, fun h => by omega, fun _ => hih.2.2.2 (by omega)⟩
  intro j hj
  have h := hAux 0 none cand none (fun _ => ⟨rfl, rfl⟩) (fun h => by omega) j hj
  refine ⟨h.1, by simpa using h.2.1, fun hlt => by omega, ?_, by simpa using h.2.2.2⟩
  intro hj0
  have ⟨hg, heq, hne⟩ := h.2.2.1 (by omega)
  refine ⟨hg, ?_, ?_⟩
  · intro htake
    cases cand with
    | nil => simp at hj
    | cons c0 cs =>
      simp only [List.take_succ_cons, List.take_zero, List.cons.injEq, and_true] at htake
      simpa using heq htake.symm
  · intro htake
    cases cand with
    | nil => simp at hj
    | cons c0 cs =>
      have hne0 : c0 ≠ q0 := fun hc => htake (by simp [hc])
      have := hne hne0
      simpa using this

private theorem stepNextCell_bounds (k offset : Nat) (q : Char) (prevCh : Option Char) (c : Char)
    (qPref cand : List Char) (diagOpt leftOpt : Option FuzzyCell)
    (hQlen : qPref.length = k + 1)
    (hInBounds : offset < cand.length)
    (hCeq : c = cand[offset]'hInBounds)
    (h0 : offset = 0 → prevCh = none ∧ diagOpt = none ∧ leftOpt = none)
    (hpos : offset > 0 → prevCh.isSome = true ∧
      (∃ d, diagOpt = some d ∧ CellBound k (offset - 1) qPref cand d) ∧
      (∀ l, leftOpt = some l →
        (∀ gv, l.gScore = some gv → gv ≤ 30 * ((k : Int) + 2) - 3) ∧
        (∀ mv, l.mScore = some mv → mv ≤ 30 * ((k : Int) + 2)) ∧
        (offset - 1 < k + 1 → l.mScore = none ∧ l.gScore = none))) :
    CellBound (k + 1) offset (qPref ++ [q]) cand (stepNextCell q prevCh c diagOpt leftOpt) := by
  have hb12 : boundaryBonus prevCh c ≤ 12 := boundaryBonus_le_12 prevCh c
  have hDiagB : ∀ d, diagOpt = some d → CellBound k (offset - 1) qPref cand d := by
    intro d hd
    by_cases hoff : offset = 0
    · rw [(h0 hoff).2.1] at hd; cases hd
    · obtain ⟨d', hd', hb⟩ := (hpos (by omega)).2.1
      rw [hd'] at hd; injection hd with hEq; subst hEq; exact hb
  have hRb : (stepNextCell q prevCh c diagOpt leftOpt).runBonus ≤ 12 := by
    unfold stepNextCell; dsimp only
    split
    · cases hd : diagOpt with
      | none => simp
      | some d =>
        have hdr := (hDiagB d hd).1
        dsimp only
        cases d.mScore <;> cases d.gScore <;> dsimp only [Option.map_none, Option.map_some]
        · omega
        · omega
        · omega
        · exact chooseCell_runBonus_le _ _ _ _ _ (by omega) hb12
    · simp
  have hGnoneOfLe : offset ≤ k + 1 → (stepNextCell q prevCh c diagOpt leftOpt).gScore = none := by
    intro hle
    rw [stepNextCell_gScore]
    cases hl : leftOpt with
    | none => rfl
    | some cl =>
      by_cases hoff : offset = 0
      · rw [(h0 hoff).2.2] at hl; cases hl
      · have ⟨hm, hg⟩ := ((hpos (by omega)).2.2 cl hl).2.2 (by omega)
        simp [stepGap, optMax, hm, hg]
  have hGbound : ∀ gv, (stepNextCell q prevCh c diagOpt leftOpt).gScore = some gv → gv ≤ 30 * ((k : Int) + 2) - 3 := by
    intro gv hgv
    rw [stepNextCell_gScore] at hgv
    cases hl : leftOpt with
    | none => rw [hl] at hgv; cases hgv
    | some cl =>
      rw [hl] at hgv
      by_cases hoff : offset = 0
      · rw [(h0 hoff).2.2] at hl; cases hl
      · have ⟨hgL, hmL, _⟩ := (hpos (by omega)).2.2 cl hl
        exact stepGap_le_of_bounds cl (30 * ((k : Int) + 2)) hmL hgL gv hgv
  refine ⟨hRb, by intro gv hgv; have := hGbound gv hgv; omega, ?_, ?_, ?_⟩
  · intro hlt
    refine ⟨?_, hGnoneOfLe (by omega)⟩
    unfold stepNextCell; dsimp only
    split
    · cases hd : diagOpt with
      | none => rfl
      | some d =>
        by_cases hoff : offset = 0
        · rw [(h0 hoff).2.1] at hd; cases hd
        · have ⟨hm, hg⟩ := (hDiagB d hd).2.2.1 (by omega)
          simp [hm, hg]
    · rfl
  · intro heqOff
    have ⟨_, ⟨d, hd, hdb⟩, _⟩ := hpos (by omega)
    have ⟨hdG, hdEq, hdNe⟩ := hdb.2.2.2.1 (by omega)
    have hTakeSplit : cand.take (k + 2) = cand.take (k + 1) ++ [c] := by
      have hKlt : k + 1 < cand.length := by omega
      have hC : c = cand[k + 1]'hKlt := by simpa [heqOff] using hCeq
      rw [hC, List.take_succ_eq_append_getElem hKlt]
    refine ⟨hGnoneOfLe (by omega), ?_, ?_⟩
    · intro hPrefEq
      rw [hTakeSplit] at hPrefEq
      have hLenTake : (cand.take (k + 1)).length = k + 1 := by rw [List.length_take]; omega
      have hParts := List.append_inj hPrefEq (by omega)
      have hqPrevEq : qPref = cand.take (k + 1) := hParts.1
      have hqLastEq : q = c := by simpa using hParts.2
      have ⟨hdm, hdr⟩ := hdEq hqPrevEq
      unfold stepNextCell; dsimp only
      rw [hqLastEq, smartCaseEq_refl, hd]
      dsimp only
      rw [hdm, hdG, hdr]
      have hB12 : (if boundaryBonus prevCh c > (if (12 : Int) > 4 then 12 else 4) then boundaryBonus prevCh c else if (12 : Int) > 4 then 12 else 4) = 12 := by omega
      simp
      omega
    · intro hPrefNe mv hmv
      rw [hTakeSplit] at hPrefNe
      unfold stepNextCell at hmv; dsimp only at hmv
      split at hmv
      · rw [hd] at hmv
        dsimp only at hmv
        rw [hdG] at hmv
        cases hdm : d.mScore with
        | none => simp [hdm] at hmv
        | some dv =>
          simp only [hdm, Option.map_some, Option.map_none, Option.some.injEq] at hmv
          have hdr := hdb.1
          by_cases hPrevEq : qPref = cand.take (k + 1)
          · have hqcNe : q ≠ c := fun h => hPrefNe (by simp [hPrevEq, h])
            have hEx0 : (if (q == c) = true then (2 : Int) else 0) = 0 := by
              simp [beq_false_of_ne hqcNe]
            rw [hEx0] at hmv
            have ⟨hdmVal, _⟩ := hdEq hPrevEq
            rw [hdm] at hdmVal; injection hdmVal with hdvEq
            omega
          · have hdv := hdNe hPrevEq dv hdm
            split at hmv <;> omega
      · simp at hmv
  · intro hgtOff mv hmv
    have ⟨hPrevSome, ⟨d, hd, hdb⟩, _⟩ := hpos (by omega)
    have hb10 : boundaryBonus prevCh c ≤ 10 := by
      cases prevCh with
      | none => simp at hPrevSome
      | some ch => exact boundaryBonus_some_le_10 ch c
    have hdr := hdb.1
    have hdg := hdb.2.1
    have hdm := hdb.2.2.2.2 (by omega)
    unfold stepNextCell at hmv; dsimp only at hmv
    split at hmv
    · rw [hd] at hmv
      dsimp only at hmv
      cases hdmEq : d.mScore <;> cases hdgEq : d.gScore <;>
        simp only [hdmEq, hdgEq, Option.map_none, Option.map_some] at hmv
      · cases hmv
      · simp only [Option.some.injEq] at hmv
        have h1 := hdg _ hdgEq; split at hmv <;> omega
      · simp only [Option.some.injEq] at hmv
        have h1 := hdm _ hdmEq; split at hmv <;> omega
      · have h1 := hdm _ hdmEq; have h2 := hdg _ hdgEq
        exact chooseCell_mScore_le _ _ _ _ _ _ (by omega) (by omega) mv hmv
    · simp at hmv

private theorem cellBound_mScore_max (k j : Nat) (qPref cand : List Char) (c : FuzzyCell)
    (h : CellBound k j qPref cand c) :
    ∀ mv, c.mScore = some mv → mv ≤ 30 * ((k : Int) + 1) := by
  intro mv hmv
  by_cases h1 : j < k
  · rw [(h.2.2.1 h1).1] at hmv; cases hmv
  · by_cases h2 : j = k
    · by_cases hp : qPref = cand.take (k + 1)
      · have := (h.2.2.2.1 h2).2.1 hp
        rw [this.1] at hmv; injection hmv with hmv; omega
      · have := (h.2.2.2.1 h2).2.2 hp mv hmv; omega
    · have := h.2.2.2.2 (by omega) mv hmv; omega

private theorem nextFuzzyRow_bounds (k : Nat) (q : Char) (qPref cand : List Char)
    (prow : List FuzzyCell)
    (hLen : prow.length = cand.length)
    (hQlen : qPref.length = k + 1)
    (hPrev : ∀ j (hj : j < cand.length), CellBound k j qPref cand (prow[j]'(by rw [hLen]; exact hj))) :
    ∀ j (hj : j < cand.length),
      CellBound (k + 1) j (qPref ++ [q]) cand
        ((nextFuzzyRow q none cand prow none none)[j]'(by rw [nextFuzzyRow_len _ _ _ _ _ _ hLen]; exact hj)) := by
  have hAux : ∀ (offset : Nat) (prevCh : Option Char) (cs : List Char) (ps : List FuzzyCell)
      (diagOpt leftOpt : Option FuzzyCell)
      (hpsLen : ps.length = cs.length)
      (hOffLen : offset + cs.length = cand.length),
      (∀ t (ht : t < cs.length), cs[t]'ht = cand[offset + t]'(by omega)) →
      (offset = 0 → prevCh = none ∧ diagOpt = none ∧ leftOpt = none) →
      (offset > 0 → prevCh.isSome = true ∧
        (∃ d, diagOpt = some d ∧ CellBound k (offset - 1) qPref cand d) ∧
        (∀ l, leftOpt = some l →
          (∀ gv, l.gScore = some gv → gv ≤ 30 * ((k : Int) + 2) - 3) ∧
          (∀ mv, l.mScore = some mv → mv ≤ 30 * ((k : Int) + 2)) ∧
          (offset - 1 < k + 1 → l.mScore = none ∧ l.gScore = none))) →
      (∀ t (ht : t < cs.length),
        CellBound k (offset + t) qPref cand (ps[t]'(by rw [hpsLen]; exact ht))) →
      ∀ j (hj : j < cs.length),
        CellBound (k + 1) (offset + j) (qPref ++ [q]) cand
          ((nextFuzzyRow q prevCh cs ps diagOpt leftOpt)[j]'(by
            rw [nextFuzzyRow_len _ _ _ _ _ _ hpsLen]; exact hj)) := by
    intro offset prevCh cs ps diagOpt leftOpt hpsLen hOffLen hCsEq h0 hpos hPs
    induction cs generalizing offset prevCh ps diagOpt leftOpt with
    | nil => intro j hj; simp at hj
    | cons c cs ih =>
      cases ps with
      | nil => simp at hpsLen
      | cons p ps' =>
        simp only [List.length_cons, Nat.add_right_cancel_iff] at hpsLen
        have hOffLt : offset < cand.length := by simp at hOffLen; omega
        have hC0 : c = cand[offset]'hOffLt := by
          have := hCsEq 0 (by simp)
          simp only [List.getElem_cons_zero, Nat.add_zero] at this
          exact this
        have hCellB := stepNextCell_bounds k offset q prevCh c qPref cand diagOpt leftOpt
          hQlen hOffLt hC0 h0 hpos
        intro j hj
        cases j with
        | zero => simpa [nextFuzzyRow] using hCellB
        | succ j' =>
          have hj' : j' < cs.length := by simp at hj; exact hj
          have hOffLen' : offset + 1 + cs.length = cand.length := by simp at hOffLen; omega
          have hih := ih (offset + 1) (some c) ps' (some p) (some (stepNextCell q prevCh c diagOpt leftOpt))
            hpsLen hOffLen'
            (fun t ht => by
              have := hCsEq (t + 1) (by simp; exact ht)
              have hIdx : offset + 1 + t = offset + (t + 1) := by omega
              simpa [hIdx] using this)
            (fun h => by omega)
            (fun _ => ⟨rfl,
              ⟨p, rfl, by simpa using hPs 0 (by simp)⟩,
              fun cl hcl => by
                injection hcl with hcl; subst hcl
                exact ⟨fun gv hgv => by have := hCellB.2.1 gv hgv; omega,
                  fun mv hmv => by have := cellBound_mScore_max _ _ _ _ _ hCellB mv hmv; omega,
                  fun hlt => hCellB.2.2.1 (by omega)⟩⟩)
            (fun t ht => by
              have := hPs (t + 1) (by simp; exact ht)
              have hIdx : offset + 1 + t = offset + (t + 1) := by omega
              simpa [hIdx] using this)
            j' hj'
          have hIdx : offset + (j' + 1) = offset + 1 + j' := by omega
          rw [hIdx]
          simpa [nextFuzzyRow] using hih
  intro j hj
  simpa only [Nat.zero_add] using hAux 0 none cand prow none none hLen (by simp) (fun t ht => by simp)
    (fun _ => ⟨rfl, rfl, rfl⟩) (fun h => by omega) (fun t ht => by simpa using hPrev t ht) j hj

private theorem runFuzzyRows_bounds (qs pref cand : List Char) (row : List FuzzyCell) (k : Nat)
    (hLen : row.length = cand.length)
    (hPrefLen : pref.length = k + 1)
    (hRow : ∀ j (hj : j < cand.length), CellBound k j pref cand (row[j]'(by rw [hLen]; exact hj))) :
    ∀ j (hj : j < cand.length),
      CellBound (k + qs.length) j (pref ++ qs) cand
        ((runFuzzyRows qs cand row)[j]'(by rw [runFuzzyRows_len _ _ _ hLen]; exact hj)) := by
  induction qs generalizing pref row k with
  | nil =>
    simp only [runFuzzyRows, List.length_nil, Nat.add_zero, List.append_nil]
    exact hRow
  | cons q qs ih =>
    have hNextB := nextFuzzyRow_bounds k q pref cand row hLen hPrefLen hRow
    have hNextLen := nextFuzzyRow_len q none cand row none none hLen
    have hRes := ih (pref ++ [q]) (nextFuzzyRow q none cand row none none) (k + 1)
      hNextLen (by simp [hPrefLen]) hNextB
    have hK : k + 1 + qs.length = k + (q :: qs).length := by simp; omega
    intro j hj
    have hB := hRes j hj
    simpa [runFuzzyRows, List.append_assoc, hK] using hB

private theorem bestRowScore_le_of_all (row : List FuzzyCell) (bound : Int)
    (h : ∀ c ∈ row, ∀ v, c.mScore = some v → v ≤ bound) :
    ∀ v, bestRowScore row = some v → v ≤ bound := by
  induction row with
  | nil => intro v hv; simp [bestRowScore] at hv
  | cons c cs ih =>
    intro v hv
    simp only [bestRowScore, optMax] at hv
    cases hm : c.mScore <;> cases hb : bestRowScore cs <;> simp [hm, hb] at hv
    · subst hv; exact ih (fun x hx => h x (List.mem_cons_of_mem c hx)) _ hb
    · subst hv; exact h c List.mem_cons_self _ hm
    · have h1 := h c List.mem_cons_self _ hm
      have h2 := ih (fun x hx => h x (List.mem_cons_of_mem c hx)) _ hb
      split at hv <;> omega

private theorem bestRowScore_ge_mem (row : List FuzzyCell) (c : FuzzyCell) (hc : c ∈ row)
    (v : Int) (hm : c.mScore = some v) :
    ∃ w, bestRowScore row = some w ∧ v ≤ w := by
  induction row with
  | nil => cases hc
  | cons x xs ih =>
    simp only [List.mem_cons] at hc
    rcases hc with rfl | hIn
    · simp only [bestRowScore, hm, optMax]
      cases hb : bestRowScore xs with
      | none => exact ⟨v, rfl, Int.le_refl _⟩
      | some w =>
        by_cases hge : v ≥ w
        · exact ⟨v, by simp [hge], Int.le_refl _⟩
        · exact ⟨w, by simp [hge], by omega⟩
    · obtain ⟨w, hw, hle⟩ := ih hIn
      simp only [bestRowScore, hw, optMax]
      cases hx : x.mScore with
      | none => exact ⟨w, rfl, hle⟩
      | some u =>
        by_cases hge : u ≥ w
        · exact ⟨u, by simp [hge], by omega⟩
        · exact ⟨w, by simp [hge], hle⟩

private theorem take_isPrefixOf_self (n : Nat) (xs : List Char) :
    (xs.take n).isPrefixOf xs = true := by
  induction xs generalizing n with
  | nil => simp
  | cons x xs ih =>
    cases n with
    | zero => simp
    | succ n' => simp [ih n']

/-- Law IV.2: Any exact start-of-command prefix `q ++ tail` achieves maximum score `30 * q.length`
    and strictly dominates any alignment in a candidate `gapped` that does not start with `q`. -/
theorem fuzzyScore_prefix_dominates_gapped (q tail gapped : List Char) (hq : q ≠ [])
    (hNotPrefix : ¬ (q.isPrefixOf gapped = true)) :
    fuzzyScore q (q ++ tail) = some (30 * q.length) ∧
    ∀ s, fuzzyScore q gapped = some s → s < 30 * q.length := by
  cases q with
  | nil => contradiction
  | cons q0 qs =>
    refine ⟨?_, ?_⟩
    · unfold fuzzyScore
      let cand := (q0 :: qs) ++ tail
      let row0 := initFuzzyRow q0 none cand none
      have h0B := initFuzzyRow_bounds q0 cand
      have hFLen : (runFuzzyRows qs cand row0).length = cand.length :=
        runFuzzyRows_len qs cand row0 (initFuzzyRow_len _ _ _ _)
      have hFinal := runFuzzyRows_bounds qs [q0] cand row0 0 (initFuzzyRow_len _ _ _ _) rfl h0B
      let finalRow := runFuzzyRows qs cand row0
      have hAllLe : ∀ c ∈ finalRow, ∀ v, c.mScore = some v → v ≤ 30 * ((qs.length : Int) + 1) := by
        intro c hc v hv
        obtain ⟨j, hj, rfl⟩ := List.mem_iff_getElem.mp hc
        have hjC : j < cand.length := by rw [← hFLen]; exact hj
        have hcb := hFinal j hjC
        simp only [Nat.zero_add, List.singleton_append] at hcb
        exact cellBound_mScore_max _ _ _ _ _ hcb v hv
      have hIdxLt : qs.length < cand.length := by simp [cand]; omega
      have hcbAt := hFinal qs.length hIdxLt
      simp only [Nat.zero_add, List.singleton_append] at hcbAt
      have hTake : q0 :: qs = cand.take (qs.length + 1) := by simp [cand]
      have hAtEq := (hcbAt.2.2.2.1 rfl).2.1 hTake |>.1
      have hMem : finalRow[qs.length]'(by rw [hFLen]; exact hIdxLt) ∈ finalRow :=
        List.getElem_mem _
      obtain ⟨w, hw, hge⟩ := bestRowScore_ge_mem finalRow _ hMem _ hAtEq
      have hle := bestRowScore_le_of_all finalRow _ hAllLe w hw
      have hwEq : w = 30 * ((qs.length : Int) + 1) := by omega
      dsimp only
      change (match bestRowScore finalRow with | none => none | some v => some (if v < 0 then 0 else v.toNat)) = _
      rw [hw, hwEq]
      simp only [List.length_cons, Option.some.injEq]
      split <;> omega
    · intro s hs
      unfold fuzzyScore at hs
      let row0 := initFuzzyRow q0 none gapped none
      have h0B := initFuzzyRow_bounds q0 gapped
      have hFLen : (runFuzzyRows qs gapped row0).length = gapped.length :=
        runFuzzyRows_len qs gapped row0 (initFuzzyRow_len _ _ _ _)
      have hFinal := runFuzzyRows_bounds qs [q0] gapped row0 0 (initFuzzyRow_len _ _ _ _) rfl h0B
      let finalRow := runFuzzyRows qs gapped row0
      have hTakeNe : q0 :: qs ≠ gapped.take (qs.length + 1) := by
        intro hEq
        apply hNotPrefix
        rw [hEq]
        exact take_isPrefixOf_self (qs.length + 1) gapped
      have hAllLt : ∀ c ∈ finalRow, ∀ v, c.mScore = some v → v ≤ 30 * ((qs.length : Int) + 1) - 2 := by
        intro c hc v hv
        obtain ⟨j, hj, rfl⟩ := List.mem_iff_getElem.mp hc
        have hjG : j < gapped.length := by rw [← hFLen]; exact hj
        have hcb := hFinal j hjG
        simp only [Nat.zero_add, List.singleton_append] at hcb
        by_cases h1 : j < qs.length
        · rw [(hcb.2.2.1 h1).1] at hv; cases hv
        · by_cases h2 : j = qs.length
          · exact (hcb.2.2.2.1 h2).2.2 hTakeNe v hv
          · exact hcb.2.2.2.2 (by omega) v hv
      change (match bestRowScore finalRow with | none => none | some v => some (if v < 0 then 0 else v.toNat)) = some s at hs
      cases hb : bestRowScore finalRow with
      | none => rw [hb] at hs; cases hs
      | some w =>
        rw [hb] at hs
        have hle := bestRowScore_le_of_all finalRow _ hAllLt w hb
        injection hs with hs
        subst hs
        simp only [List.length_cons]
        split <;> omega

end Collet.Index
