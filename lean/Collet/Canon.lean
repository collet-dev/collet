import Collet.Draw

/-!
# `Collet.Canon`: Formal Key Canon, Derived Chrome, LineField & Escape Unwind Laws
(RFC-0009 §8, Issue #41)

Proves all 5 Key Canon Law Groups (zero `sorry`, standard Lean axioms only):
1. **Law C-I (`canon_uniqueness_iff`)**: `checkKeyMap km = true` iff no two bindings in the
   same mode share a chord or form a 1-key/2-key prefix collision.
2. **Law C-II (`canon_binding_immutability`)**: Under an accepted keymap, local surface bindings
   never shadow or remap any Canon binding (1-key or 2-key).
3. **Law C-III (`derived_footer_soundness`)**: `deriveKeycapRail` emits only whole chords
   originating from `km` in `mode`, fits strictly within `cols`, and preserves all rank-0 chords
   whenever rank-0 fits.
4. **Law C-IV (`modal_dispatch_determinism`, `field_cursor_in_bounds`, `field_backspace_insert_cancel`)**:
   Resolution is deterministic, finishes within 2 keys (no timeouts), matches at most one binding
   per `(mode, chord)`, and `LineField` edits preserve cursor bounds with exact `backspace ∘ insert`.
5. **Law C-V (`escape_layer_unwind`)**: Repeated `Esc`/`Back` from modal depth `d` reaches base
   layer `0` in exact `d` steps without quitting while `d > 0`, and returns `.atBase` at `d = 0`.
-/

namespace Collet.Canon

open Collet.Draw (KeyChord KeptChord KeycapPlan fitKeycapRail renderedRailWidth rank0MinRequired
  keycapRail_fits_within_cols keycapRail_whole_chords_only keycapRail_preserves_rank0)

/-- Logical key press `(code, mods)` matching `collet_tui::canon::KeyPress`. -/
structure KeyPress where
  code : Nat
  mods : Nat
  deriving Repr, DecidableEq

/-- One-key or two-key chord matching `collet_tui::canon::KeyChord`. -/
structure Chord where
  first : KeyPress
  second : Option KeyPress
  deriving Repr, DecidableEq

/-- Footer hint geometry attached to a binding. -/
structure HintSpec where
  keyWidth : Nat
  labelWidth : Nat
  shortLabelWidth : Option Nat
  rank : Nat
  deriving Repr, DecidableEq

/-- Single binding entry in a surface keymap. -/
structure Binding where
  mode : Nat
  chord : Chord
  intent : Nat
  isCanon : Bool
  hint : Option HintSpec
  deriving Repr, DecidableEq

/-- Layered keymap: immutable Canon layer + tool-specific Local layer. -/
structure KeyMap where
  canon : List Binding
  localBindings : List Binding
  deriving Repr, DecidableEq

/-- Result of one keystroke resolution step. -/
inductive Resolution where
  | intent (id : Nat)
  | pending
  | unbound
  deriving Repr, DecidableEq

/-- Two chords conflict iff they are equal or one is a 1-key prefix of a 2-key chord. -/
def chordsConflict (a b : Chord) : Bool :=
  (a == b) ||
  (a.second.isNone && b.second.isSome && a.first == b.first) ||
  (b.second.isNone && a.second.isSome && a.first == b.first)

/-- Two bindings conflict iff they share a mode and their chords conflict. -/
def bindingPairConflict (a b : Binding) : Bool :=
  (a.mode == b.mode) && chordsConflict a.chord b.chord

/-- Pairwise collision-freedom check over a list of bindings. -/
def pairwiseNoConflict : List Binding → Bool
  | [] => true
  | b :: bs => bs.all (fun x => !bindingPairConflict b x) && pairwiseNoConflict bs

/-- Keymap checker: accepts iff `canon ++ localBindings` has zero collisions or prefix overlaps. -/
def checkKeyMap (km : KeyMap) : Bool :=
  pairwiseNoConflict (km.canon ++ km.localBindings)

/-- Propositional pairwise collision-freedom predicate for Law C-I. -/
def PairwiseNoConflict (bs : List Binding) : Prop :=
  ∀ i j, (hij : i < j) → (hj : j < bs.length) →
    bindingPairConflict (bs[i]'(Nat.lt_trans hij hj)) bs[j] = false

private theorem chordsConflict_symm (a b : Chord) :
    chordsConflict a b = chordsConflict b a := by
  unfold chordsConflict
  by_cases h1 : a = b
  · subst h1; simp
  · have hne1 : (a == b) = false := beq_false_of_ne h1
    have hne2 : (b == a) = false := beq_false_of_ne (Ne.symm h1)
    by_cases hf : a.first = b.first
    · simp only [hne1, hne2, hf, beq_self_eq_true, Bool.false_or, Bool.and_true]
      exact Bool.or_comm _ _
    · have hfn1 : (a.first == b.first) = false := beq_false_of_ne hf
      have hfn2 : (b.first == a.first) = false := beq_false_of_ne (Ne.symm hf)
      simp [hne1, hne2, hfn1, hfn2]

private theorem bindingPairConflict_symm (a b : Binding) :
    bindingPairConflict a b = bindingPairConflict b a := by
  unfold bindingPairConflict
  by_cases hm : a.mode = b.mode
  · simp [hm, chordsConflict_symm]
  · have h1 : (a.mode == b.mode) = false := beq_false_of_ne hm
    have h2 : (b.mode == a.mode) = false := beq_false_of_ne (Ne.symm hm)
    simp [h1, h2]

private theorem pairwiseNoConflict_iff (bs : List Binding) :
    pairwiseNoConflict bs = true ↔ PairwiseNoConflict bs := by
  induction bs with
  | nil =>
    constructor
    · intro _ i j _ hj
      simp at hj
    · intro _
      rfl
  | cons b rest ih =>
    unfold pairwiseNoConflict
    simp only [Bool.and_eq_true, List.all_eq_true, Bool.not_eq_true']
    constructor
    · rintro ⟨hall, hrest⟩ i j hij hj
      cases i with
      | zero =>
        cases j with
        | zero => omega
        | succ k =>
          have hk : k < rest.length := Nat.lt_of_succ_lt_succ hj
          exact hall rest[k] (List.getElem_mem hk)
      | succ m =>
        cases j with
        | zero => omega
        | succ k =>
          have hmk : m < k := Nat.lt_of_succ_lt_succ hij
          have hk : k < rest.length := Nat.lt_of_succ_lt_succ hj
          exact (ih.mp hrest) m k hmk hk
    · intro hpair
      constructor
      · intro x hx
        rcases List.mem_iff_getElem.mp hx with ⟨k, hk, rfl⟩
        exact hpair 0 (k + 1) (Nat.zero_lt_succ k) (Nat.succ_lt_succ hk)
      · apply ih.mpr
        intro m k hmk hk
        exact hpair (m + 1) (k + 1) (Nat.succ_lt_succ hmk) (Nat.succ_lt_succ hk)

/-- **Law C-I (Canon Uniqueness / Collision Freedom):**
`checkKeyMap km = true` iff no two bindings in the same mode share a chord or prefix-collide. -/
theorem canon_uniqueness_iff (km : KeyMap) :
    checkKeyMap km = true ↔ PairwiseNoConflict (km.canon ++ km.localBindings) :=
  pairwiseNoConflict_iff (km.canon ++ km.localBindings)

/-! ### Law C-II & C-IV — Modal Dispatch & Canon Binding Immutability -/

/-- Find the first binding matching `(mode, ch)` exactly. -/
def findExact : List Binding → Nat → Chord → Option Nat
  | [], _, _ => none
  | b :: rest, mode, ch =>
    if b.mode == mode && b.chord == ch then some b.intent
    else findExact rest mode ch

/-- Whether any 2-key binding in `mode` begins with `k`. -/
def hasPrefix (bs : List Binding) (mode : Nat) (k : KeyPress) : Bool :=
  bs.any fun b => b.mode == mode && b.chord.first == k && b.chord.second.isSome

/-- Resolve a single key event against `(km, mode, pending)`. -/
def resolveKey (km : KeyMap) (mode : Nat) (pending : Option KeyPress) (key : KeyPress) :
    Resolution :=
  let all := km.canon ++ km.localBindings
  match pending with
  | some p =>
    match findExact all mode { first := p, second := some key } with
    | some i => .intent i
    | none => .unbound
  | none =>
    match findExact all mode { first := key, second := none } with
    | some i => .intent i
    | none =>
      if hasPrefix all mode key then .pending else .unbound

private theorem pairwiseNoConflict_tail {b : Binding} {rest : List Binding}
    (h : PairwiseNoConflict (b :: rest)) : PairwiseNoConflict rest := by
  intro i j hij hj
  exact h (i + 1) (j + 1) (Nat.succ_lt_succ hij) (Nat.succ_lt_succ hj)

private theorem pairwiseNoConflict_head {b : Binding} {rest : List Binding}
    (h : PairwiseNoConflict (b :: rest)) :
    ∀ x ∈ rest, bindingPairConflict b x = false := by
  intro x hx
  rcases List.mem_iff_getElem.mp hx with ⟨k, hk, rfl⟩
  exact h 0 (k + 1) (Nat.zero_lt_succ k) (Nat.succ_lt_succ hk)

private theorem pairwiseNoConflict_mem_ne {bs : List Binding}
    (h : PairwiseNoConflict bs) {i j : Nat} (hi : i < bs.length) (hj : j < bs.length)
    (hne : i ≠ j) :
    bindingPairConflict bs[i] bs[j] = false := by
  rcases Nat.lt_or_gt_of_ne hne with hlt | hgt
  · exact h i j hlt hj
  · rw [bindingPairConflict_symm]
    exact h j i hgt hi

private theorem chordsConflict_refl (c : Chord) : chordsConflict c c = true := by
  simp [chordsConflict]

private theorem findExact_of_mem (bs : List Binding) (h : PairwiseNoConflict bs)
    (b : Binding) (hmem : b ∈ bs) :
    findExact bs b.mode b.chord = some b.intent := by
  induction bs with
  | nil => cases hmem
  | cons x rest ih =>
    unfold findExact
    simp only [List.mem_cons] at hmem
    cases hmem with
    | inl heq =>
      subst heq
      simp
    | inr htail =>
      have hnc : bindingPairConflict x b = false := pairwiseNoConflict_head h b htail
      have hne : (x.mode == b.mode && x.chord == b.chord) = false := by
        by_cases hm : x.mode = b.mode
        · by_cases hc : x.chord = b.chord
          · unfold bindingPairConflict at hnc
            rw [hm, hc, chordsConflict_refl] at hnc
            simp at hnc
          · simp [hm, beq_false_of_ne hc]
        · simp [beq_false_of_ne hm]
      simp only [hne, Bool.false_eq_true, ↓reduceIte]
      exact ih (pairwiseNoConflict_tail h) htail

private theorem findExact_none_of_two_key_mem (bs : List Binding) (h : PairwiseNoConflict bs)
    (b : Binding) (hmem : b ∈ bs) (k2 : KeyPress) (hsec : b.chord.second = some k2) :
    findExact bs b.mode { first := b.chord.first, second := none } = none := by
  induction bs with
  | nil => rfl
  | cons x rest ih =>
    unfold findExact
    simp only [List.mem_cons] at hmem
    cases hmem with
    | inl heq =>
      subst heq
      have hne : (b.chord == { first := b.chord.first, second := none }) = false := by
        apply beq_false_of_ne
        intro hEq
        have hs : b.chord.second = none := congrArg Chord.second hEq
        rw [hsec] at hs
        cases hs
      simp only [beq_self_eq_true, hne, Bool.and_false, Bool.false_eq_true, ↓reduceIte]
      -- No element in rest can conflict with b either
      have hno := pairwiseNoConflict_head h
      clear ih h
      induction rest with
      | nil => rfl
      | cons y ys ihy =>
        unfold findExact
        have hyc : bindingPairConflict b y = false := hno y (List.mem_cons_self ..)
        have hyn : (y.mode == b.mode && y.chord == { first := b.chord.first, second := none }) = false := by
          by_cases hm : y.mode = b.mode
          · by_cases hc : y.chord = { first := b.chord.first, second := none }
            · unfold bindingPairConflict chordsConflict at hyc
              rw [hm, hc, hsec] at hyc
              simp at hyc
            · simp [hm, beq_false_of_ne hc]
          · simp [beq_false_of_ne hm]
        simp only [hyn, Bool.false_eq_true, ↓reduceIte]
        exact ihy (fun z hz => hno z (List.mem_cons_of_mem y hz))
    | inr htail =>
      have hnc : bindingPairConflict x b = false := pairwiseNoConflict_head h b htail
      have hxn : (x.mode == b.mode && x.chord == { first := b.chord.first, second := none }) = false := by
        by_cases hm : x.mode = b.mode
        · by_cases hc : x.chord = { first := b.chord.first, second := none }
          · unfold bindingPairConflict chordsConflict at hnc
            rw [hm, hc, hsec] at hnc
            simp at hnc
          · simp [hm, beq_false_of_ne hc]
        · simp [beq_false_of_ne hm]
      simp only [hxn, Bool.false_eq_true, ↓reduceIte]
      exact ih (pairwiseNoConflict_tail h) htail

private theorem hasPrefix_of_two_key_mem (bs : List Binding) (b : Binding) (hmem : b ∈ bs)
    (k2 : KeyPress) (hsec : b.chord.second = some k2) :
    hasPrefix bs b.mode b.chord.first = true := by
  unfold hasPrefix
  rw [List.any_eq_true]
  refine ⟨b, hmem, ?_⟩
  simp [hsec]

private theorem pairwiseNoConflict_left_append {a b : List Binding}
    (h : PairwiseNoConflict (a ++ b)) : PairwiseNoConflict a := by
  intro i j hij hj
  have h1 : j < (a ++ b).length := by simp; omega
  have h2 := h i j hij h1
  have hi : i < a.length := Nat.lt_trans hij hj
  simpa [List.getElem_append_left hi, List.getElem_append_left hj] using h2

/-- **Law C-II (Canon Binding Immutability):**
If `checkKeyMap km = true`, then local bindings never shadow or remap any Canon binding:
every 1-key Canon binding resolves identically with or without `localBindings`, and every
2-key Canon binding transitions through `.pending` to its exact Canon intent. -/
theorem canon_binding_immutability (km : KeyMap) (hchk : checkKeyMap km = true)
    (b : Binding) (hb : b ∈ km.canon) :
    (b.chord.second = none →
      resolveKey km b.mode none b.chord.first = .intent b.intent ∧
      resolveKey km b.mode none b.chord.first =
        resolveKey { canon := km.canon, localBindings := [] } b.mode none b.chord.first) ∧
    (∀ k2, b.chord.second = some k2 →
      resolveKey km b.mode none b.chord.first = .pending ∧
      resolveKey km b.mode (some b.chord.first) k2 = .intent b.intent) := by
  have hpair : PairwiseNoConflict (km.canon ++ km.localBindings) :=
    (canon_uniqueness_iff km).mp hchk
  have hpairCanon : PairwiseNoConflict km.canon := pairwiseNoConflict_left_append hpair
  have hbAll : b ∈ km.canon ++ km.localBindings := List.mem_append_left km.localBindings hb
  constructor
  · intro hnone
    have hch : ({ first := b.chord.first, second := none } : Chord) = b.chord := by
      cases hc : b.chord with
      | mk f s =>
        simp only [hc] at hnone
        subst hnone
        rfl
    have hall : findExact (km.canon ++ km.localBindings) b.mode
        { first := b.chord.first, second := none } = some b.intent := by
      rw [hch]
      exact findExact_of_mem _ hpair b hbAll
    have honly : findExact km.canon b.mode
        { first := b.chord.first, second := none } = some b.intent := by
      rw [hch]
      exact findExact_of_mem _ hpairCanon b hb
    constructor
    · unfold resolveKey
      simp [hall]
    · unfold resolveKey
      simp [hall, honly]
  · intro k2 hsome
    have hch2 : ({ first := b.chord.first, second := some k2 } : Chord) = b.chord := by
      cases hc : b.chord with
      | mk f s =>
        simp only [hc] at hsome
        subst hsome
        rfl
    have hnone1 := findExact_none_of_two_key_mem _ hpair b hbAll k2 hsome
    have hpref := hasPrefix_of_two_key_mem _ b hbAll k2 hsome
    have hexact2 : findExact (km.canon ++ km.localBindings) b.mode
        { first := b.chord.first, second := some k2 } = some b.intent := by
      rw [hch2]
      exact findExact_of_mem _ hpair b hbAll
    constructor
    · unfold resolveKey
      simp [hnone1, hpref]
    · unfold resolveKey
      simp [hexact2]

/-- **Law C-IV (Modal Dispatch Determinism & No Timeouts):**
1. Resolution finishes in at most 2 keys (a pending key never yields `.pending`).
2. Under an accepted keymap, `.pending` is returned only when no 1-key chord matches.
3. Under an accepted keymap, at most one binding in `canon ++ localBindings` matches any `(mode, chord)`. -/
theorem modal_dispatch_determinism (km : KeyMap) (mode : Nat) (p k : KeyPress) :
    (resolveKey km mode (some p) k ≠ .pending) ∧
    (resolveKey km mode none k = .pending →
      findExact (km.canon ++ km.localBindings) mode { first := k, second := none } = none) ∧
    (checkKeyMap km = true →
      let all := km.canon ++ km.localBindings
      ∀ i j (hi : i < all.length) (hj : j < all.length),
        all[i].mode = mode → all[j].mode = mode →
        all[i].chord = all[j].chord → i = j) := by
  refine ⟨?_, ?_, ?_⟩
  · unfold resolveKey
    dsimp only
    cases findExact (km.canon ++ km.localBindings) mode { first := p, second := some k } <;>
      simp
  · intro hpend
    unfold resolveKey at hpend
    dsimp only at hpend
    cases hfe : findExact (km.canon ++ km.localBindings) mode { first := k, second := none } with
    | none => rfl
    | some _ => simp [hfe] at hpend
  · intro hchk all i j hi hj hmi hmj hch
    have hpair : PairwiseNoConflict all := (canon_uniqueness_iff km).mp hchk
    by_cases heq : i = j
    · exact heq
    · exfalso
      have hnc := pairwiseNoConflict_mem_ne hpair hi hj heq
      unfold bindingPairConflict at hnc
      rw [hmi, hmj, hch, chordsConflict_refl] at hnc
      simp at hnc

/-! ### Law C-III — Derived Footer Soundness (`deriveKeycapRail`) -/

/-- Extract footer `KeyChord` specs from all bindings active in `mode`. -/
def extractHints (bs : List Binding) (mode : Nat) : List KeyChord :=
  bs.filterMap fun b =>
    if b.mode == mode then
      b.hint.map fun h => {
        keyWidth := h.keyWidth,
        labelWidth := h.labelWidth,
        shortLabelWidth := h.shortLabelWidth,
        rank := h.rank,
      }
    else
      none

/-- Derive the fitted bottom `KeycapPlan` directly from `km` for `mode` within `cols`. -/
def deriveKeycapRail (km : KeyMap) (mode cols stampW rightW : Nat) : KeycapPlan :=
  fitKeycapRail cols stampW (extractHints (km.canon ++ km.localBindings) mode) rightW

private theorem extractHints_origin (bs : List Binding) (mode : Nat) (c : KeyChord)
    (hc : c ∈ extractHints bs mode) :
    ∃ b ∈ bs, b.mode = mode ∧
      ∃ h, b.hint = some h ∧
        c = { keyWidth := h.keyWidth, labelWidth := h.labelWidth,
              shortLabelWidth := h.shortLabelWidth, rank := h.rank } := by
  unfold extractHints at hc
  rw [List.mem_filterMap] at hc
  rcases hc with ⟨b, hb, hopt⟩
  by_cases hm : b.mode = mode
  · simp only [hm, beq_self_eq_true, ↓reduceIte] at hopt
    cases hh : b.hint with
    | none => simp [hh] at hopt
    | some h =>
      simp only [hh, Option.map_some, Option.some.injEq] at hopt
      exact ⟨b, hb, hm, h, hh, hopt.symm⟩
  · have hne : (b.mode == mode) = false := beq_false_of_ne hm
    simp [hne] at hopt

/-- **Law C-III (Derived Footer Soundness):**
1. Width never exceeds `cols`.
2. Every emitted chord originates strictly from a binding in `km` active in `mode` (whole chord only).
3. Whenever rank-0 hints fit alongside `stampW`, every rank-0 hint survives in the plan. -/
theorem derived_footer_soundness (km : KeyMap) (mode cols stampW rightW : Nat) :
    let hints := extractHints (km.canon ++ km.localBindings) mode
    let plan := deriveKeycapRail km mode cols stampW rightW
    renderedRailWidth stampW rightW plan ≤ cols ∧
    (∀ kc ∈ plan.kept,
      ∃ b ∈ km.canon ++ km.localBindings, b.mode = mode ∧
        ∃ h, b.hint = some h ∧
          (kc.width = h.keyWidth + 3 + h.labelWidth ∨
           ∃ sw, h.shortLabelWidth = some sw ∧ kc.width = h.keyWidth + 3 + sw)) ∧
    (rank0MinRequired stampW hints ≤ cols →
      ∀ i (hi : i < hints.length), hints[i].rank = 0 → i ∈ plan.keptIndices) := by
  intro hints plan
  refine ⟨keycapRail_fits_within_cols cols stampW rightW hints, ?_, ?_⟩
  · intro kc hkc
    rcases keycapRail_whole_chords_only cols stampW rightW hints kc hkc with ⟨src, hsrc, hw⟩
    rcases extractHints_origin (km.canon ++ km.localBindings) mode src hsrc with
      ⟨b, hb, hm, h, hh, rfl⟩
    exact ⟨b, hb, hm, h, hh, hw⟩
  · intro hfit
    exact keycapRail_preserves_rank0 cols stampW rightW hints hfit

/-! ### Law C-IVb — Pure `LineField` Cursor & Edit Invariants -/

/-- Pure single-line field state modeled over grapheme tokens. -/
structure LineField where
  chars : List Nat
  cursor : Nat
  deriving Repr, DecidableEq

/-- Single-line field edit operations matching `collet_tui::field::LineField`. -/
inductive FieldOp where
  | insert (g : Nat)
  | backspace
  | moveLeft
  | moveRight
  | home
  | endPos
  | clear
  deriving Repr, DecidableEq

/-- Pure step function for `LineField`. -/
def fieldStep (s : LineField) (op : FieldOp) : LineField :=
  match op with
  | .insert g =>
    let pos := min s.cursor s.chars.length
    { chars := s.chars.take pos ++ [g] ++ s.chars.drop pos, cursor := pos + 1 }
  | .backspace =>
    let pos := min s.cursor s.chars.length
    if pos == 0 then
      { chars := s.chars, cursor := 0 }
    else
      { chars := s.chars.take (pos - 1) ++ s.chars.drop pos, cursor := pos - 1 }
  | .moveLeft =>
    { chars := s.chars, cursor := min s.cursor s.chars.length - 1 }
  | .moveRight =>
    { chars := s.chars, cursor := min (s.cursor + 1) s.chars.length }
  | .home =>
    { chars := s.chars, cursor := 0 }
  | .endPos =>
    { chars := s.chars, cursor := s.chars.length }
  | .clear =>
    { chars := [], cursor := 0 }

/-- **Law C-IVb.1 (`LineField` Cursor Invariant):** Every operation keeps `cursor ≤ chars.length`. -/
theorem field_cursor_in_bounds (s : LineField) (op : FieldOp) :
    (fieldStep s op).cursor ≤ (fieldStep s op).chars.length := by
  cases op with
  | insert g =>
    simp only [fieldStep, List.length_append, List.length_take, List.length_drop,
      List.length_singleton]
    omega
  | backspace =>
    unfold fieldStep
    dsimp only
    split
    · simp
    · simp only [List.length_append, List.length_take, List.length_drop]
      omega
  | moveLeft =>
    simp only [fieldStep]
    omega
  | moveRight =>
    simp only [fieldStep]
    omega
  | home =>
    simp [fieldStep]
  | endPos =>
    simp only [fieldStep]
    exact Nat.le_refl _
  | clear =>
    simp [fieldStep]

/-- **Law C-IVb.2 (`LineField` Exact Cancellation & Navigation):**
1. `backspace (insert s g) = s` for any valid `LineField`.
2. `home` moves cursor to `0`, `endPos` moves cursor to `chars.length`, `clear` empties text,
   `moveLeft` decrements positive cursor by 1, and `moveRight` increments cursor below length by 1. -/
theorem field_exact_ops (s : LineField) (g : Nat) (h : s.cursor ≤ s.chars.length) :
    fieldStep (fieldStep s (.insert g)) .backspace = s ∧
    (fieldStep s .home).cursor = 0 ∧
    (fieldStep s .endPos).cursor = s.chars.length ∧
    (fieldStep s .clear) = { chars := [], cursor := 0 } ∧
    (0 < s.cursor → (fieldStep s .moveLeft).cursor = s.cursor - 1) ∧
    (s.cursor < s.chars.length → (fieldStep s .moveRight).cursor = s.cursor + 1) := by
  refine ⟨?_, rfl, rfl, rfl, ?_, ?_⟩
  · have hmin1 : min s.cursor s.chars.length = s.cursor := Nat.min_eq_left h
    unfold fieldStep
    simp only [hmin1]
    have hlen : (s.chars.take s.cursor ++ [g] ++ s.chars.drop s.cursor).length = s.chars.length + 1 := by
      simp only [List.length_append, List.length_take, List.length_drop, List.length_singleton]
      omega
    have hmin2 : min (s.cursor + 1) (s.chars.take s.cursor ++ [g] ++ s.chars.drop s.cursor).length =
        s.cursor + 1 := by
      rw [hlen]; omega
    have hnz : ((s.cursor + 1) == 0) = false := by
      simp
    simp only [hmin2, hnz, Bool.false_eq_true, ↓reduceIte, Nat.add_sub_cancel]
    have htake : (s.chars.take s.cursor ++ [g] ++ s.chars.drop s.cursor).take s.cursor =
        s.chars.take s.cursor := by
      rw [List.append_assoc, List.take_append_of_le_length]
      · rw [List.take_take, Nat.min_self]
      · rw [List.length_take]; omega
    have hdrop : (s.chars.take s.cursor ++ [g] ++ s.chars.drop s.cursor).drop (s.cursor + 1) =
        s.chars.drop s.cursor := by
      have hl : (s.chars.take s.cursor ++ [g]).length = s.cursor + 1 := by
        simp only [List.length_append, List.length_take, List.length_singleton]
        omega
      rw [← hl, List.drop_left]
    rw [htake, hdrop, List.take_append_drop]
  · intro hpos
    simp only [fieldStep]
    omega
  · intro hlt
    simp only [fieldStep]
    omega

/-! ### Law C-V — Escape Layer Unwind (`backStep`, `backRepeat`) -/

/-- Outcome of pressing `Esc` / `Back` at modal depth `d`. -/
inductive BackOutcome where
  | unwound (newDepth : Nat)
  | atBase
  deriving Repr, DecidableEq

/-- Single `Esc` / `Back` transition at modal depth `d`. -/
def backStep (depth : Nat) : BackOutcome :=
  match depth with
  | 0 => .atBase
  | d + 1 => .unwound d

/-- Resulting depth after one `Esc` / `Back` press. -/
def backDepth (depth : Nat) : Nat :=
  match backStep depth with
  | .unwound d => d
  | .atBase => 0

/-- Depth after pressing `Esc` / `Back` `n` times from `depth`. -/
def backRepeat : Nat → Nat → Nat
  | 0, d => d
  | n + 1, d => backRepeat n (backDepth d)

private theorem backRepeat_eq_sub (n d : Nat) :
    backRepeat n d = d - n := by
  induction n generalizing d with
  | zero =>
    simp [backRepeat]
  | succ k ih =>
    unfold backRepeat backDepth backStep
    cases d with
    | zero =>
      simp only [Nat.zero_sub]
      rw [ih 0]
      simp
    | succ m =>
      simp only [ih m]
      omega

/-- **Law C-V (Escape Layer Unwind):**
1. While `d > 0`, `backStep d` unwinds strictly one layer (`d - 1 < d`) and never hits `.atBase`.
2. At base layer `d = 0`, `backStep 0 = .atBase` and `backDepth 0 = 0`.
3. Repeated `Esc` reaches base layer `0` in exact `d` steps (`backRepeat d d = 0`) and remains
   strictly above `0` for all `k < d`. -/
theorem escape_layer_unwind (d : Nat) :
    (0 < d → backStep d = .unwound (d - 1) ∧ backDepth d < d) ∧
    (backStep 0 = .atBase ∧ backDepth 0 = 0) ∧
    backRepeat d d = 0 ∧
    (∀ k, k < d → 0 < backRepeat k d) := by
  refine ⟨?_, ⟨rfl, rfl⟩, ?_, ?_⟩
  · intro hpos
    cases d with
    | zero => omega
    | succ m =>
      simp [backStep, backDepth]
  · rw [backRepeat_eq_sub]
    exact Nat.sub_self d
  · intro k hk
    rw [backRepeat_eq_sub]
    omega

end Collet.Canon
