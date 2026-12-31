/-!
# `Collet.Motion`: Read-Only Cursor & Vim Motion Laws (RFC-0014 §4, Issues #49–#53)

Rows are lists of character classes (`0` blank, `1` word, `2` punctuation; `W`/`B`/`E` callers merge
`1` and `2`) or, for char-find and quotes, lists of code points. Zero `sorry`, standard axioms only:

1. **Law M-I (`word_motion_in_bounds`, `vertical_in_bounds`, `screenAnchorRow_visible`,
   `alignScroll_shows_cursor`, `pushDigit_le_max`)**: every landing is a real cell.
2. **Law M-II (`vertical_sticky_column`)**: any run of vertical moves keeps the desired column.
3. **Law M-III (`word_motion_monotone`, `charFind_sound`)**: forward motions never go back,
   backward motions never go forward; every definition is structurally terminating.
4. **Law M-IV (`normalize_sound`)**: visual spans are ordered and independent of the swap `o`.
5. **Law M-V (`wordObject_containment`, `quoteObject_containment`)**: inner ⊆ around, and the
   cursor lies in the around span (and in the inner span for words).
-/

namespace Collet.Motion

/-- Logical `(row, col)` position. -/
structure Pos where
  row : Nat
  col : Nat
  deriving Repr, DecidableEq

/-- Reading order. -/
def Pos.le (p q : Pos) : Prop :=
  p.row < q.row ∨ (p.row = q.row ∧ p.col ≤ q.col)

theorem Pos.le_refl (p : Pos) : p.le p := Or.inr ⟨rfl, Nat.le_refl _⟩

theorem Pos.le_trans {p q r : Pos} (h1 : p.le q) (h2 : q.le r) : p.le r := by
  unfold Pos.le at *
  omega

/-! ### Counts and viewport anchors -/

def maxCount : Nat := 99999

/-- `CountPrefix::push_digit`. -/
def pushDigit (n d : Nat) : Nat := min (n * 10 + d) maxCount

/-- Law M-I (counts): the prefix never exceeds the clamp and is exact below it. -/
theorem pushDigit_le_max (n d : Nat) :
    pushDigit n d ≤ maxCount ∧ (n * 10 + d ≤ maxCount → pushDigit n d = n * 10 + d) := by
  unfold pushDigit
  omega

/-- `H` / `M` / `L` (`anchor` = 0 / 1 / other). -/
def screenAnchorRow (anchor top height total count : Nat) : Nat :=
  if total = 0 ∨ height = 0 then 0
  else
    let first := min top (total - 1)
    let last := min (first + (height - 1)) (total - 1)
    if anchor = 0 then min (first + (count - 1)) last
    else if anchor = 1 then first + (last - first) / 2
    else max (last - (count - 1)) first

/-- Law M-I (screen anchors): the target exists and is inside the viewport. -/
theorem screenAnchorRow_visible (anchor top height total count : Nat)
    (ht : 0 < total) (hh : 0 < height) (htop : top < total) :
    let r := screenAnchorRow anchor top height total count
    r < total ∧ top ≤ r ∧ r < top + height := by
  unfold screenAnchorRow
  have h0 : ¬ (total = 0 ∨ height = 0) := by omega
  simp only [h0, ↓reduceIte]
  split
  · omega
  · split <;> omega

/-- `zt` / `zz` / `zb` (`anchor` = 0 / 1 / other). -/
def alignScroll (anchor total height cursor : Nat) : Nat :=
  if total = 0 ∨ height = 0 then 0
  else
    let raw :=
      if anchor = 0 then cursor
      else if anchor = 1 then cursor - height / 2
      else cursor - (height - 1)
    min raw (total - height)

/-- Law M-I (alignment): the cursor row stays visible and the viewport never over-scrolls. -/
theorem alignScroll_shows_cursor (anchor total height cursor : Nat)
    (hh : 0 < height) (hc : cursor < total) :
    let s := alignScroll anchor total height cursor
    s ≤ cursor ∧ cursor < s + height ∧ s + min height total ≤ total := by
  unfold alignScroll
  have h0 : ¬ (total = 0 ∨ height = 0) := by omega
  simp only [h0, ↓reduceIte]
  split
  · omega
  · split <;> omega

/-! ### Documents and vertical motion -/

/-- Rows of a document. -/
abbrev Doc := List (List Nat)

def rowOf (doc : Doc) (r : Nat) : List Nat := doc.getD r []

/-- `clamp_col`: last column of a row of `len` cells, `0` on empty rows. -/
def clampCol (col len : Nat) : Nat := min col (len - 1)

/-- A position a cursor may rest on. -/
def valid (doc : Doc) (p : Pos) : Prop :=
  p.row < doc.length ∧ p.col ≤ (rowOf doc p.row).length - 1

/-- Cursor with its sticky column. -/
structure Cursor where
  pos : Pos
  desired : Nat
  deriving Repr, DecidableEq

/-- Vertical landing on (clamped) `row`. -/
def verticalTo (doc : Doc) (cur : Cursor) (row : Nat) : Cursor :=
  let r := min row (doc.length - 1)
  { pos := { row := r, col := clampCol cur.desired (rowOf doc r).length }, desired := cur.desired }

/-- Law M-I (vertical motions). -/
theorem vertical_in_bounds (doc : Doc) (cur : Cursor) (row : Nat) (h : 0 < doc.length) :
    valid doc (verticalTo doc cur row).pos := by
  unfold valid verticalTo clampCol
  constructor
  · simp only; omega
  · simp only; exact Nat.min_le_right _ _

/-- Law M-II: after any run of vertical moves, `desired` is untouched and the column is
`min desired (len - 1)` of the arrival row, whatever shorter rows were crossed. -/
theorem vertical_sticky_column (doc : Doc) (cur : Cursor) (path : List Nat) (row : Nat) :
    let fin := verticalTo doc (path.foldl (verticalTo doc) cur) row
    fin.desired = cur.desired ∧
    fin.pos.col = min cur.desired ((rowOf doc fin.pos.row).length - 1) := by
  have hd : ∀ (p : List Nat) (c : Cursor), (p.foldl (verticalTo doc) c).desired = c.desired := by
    intro p
    induction p with
    | nil => intro c; rfl
    | cons x xs ih => intro c; rw [List.foldl_cons, ih]; rfl
  refine ⟨hd path cur, ?_⟩
  show min (path.foldl (verticalTo doc) cur).desired _ = _
  rw [hd path cur]
  rfl

/-! ### Class runs -/

/-- Length of the leading run of `c`. -/
def runLen (c : Nat) : List Nat → Nat
  | [] => 0
  | x :: xs => if x = c then runLen c xs + 1 else 0

theorem runLen_le (c : Nat) (xs : List Nat) : runLen c xs ≤ xs.length := by
  induction xs with
  | nil => exact Nat.le_refl _
  | cons x xs ih =>
    unfold runLen
    split
    · simp only [List.length_cons]; omega
    · exact Nat.zero_le _

/-- `run_end`: first index `≥ start` whose class differs from `c`, or the row length. -/
def runEnd (line : List Nat) (start c : Nat) : Nat :=
  min (start + runLen c (line.drop start)) line.length

/-- `run_start`: first index of the run of `c` ending just before `stop`. -/
def runStart (line : List Nat) (stop c : Nat) : Nat :=
  min stop line.length - runLen c (line.take stop).reverse

theorem runEnd_bounds (line : List Nat) (start c : Nat) (h : start ≤ line.length) :
    start ≤ runEnd line start c ∧ runEnd line start c ≤ line.length := by
  unfold runEnd
  omega

theorem runEnd_gt (line : List Nat) (i : Nat) (h : i < line.length) :
    i < runEnd line i (line.getD i 0) := by
  have hd : line.drop i = line[i] :: line.drop (i + 1) := List.drop_eq_getElem_cons h
  have hg : line.getD i 0 = line[i] := by simp [List.getD, h]
  unfold runEnd
  rw [hd, hg]
  simp only [runLen, ↓reduceIte]
  omega

theorem runStart_le (line : List Nat) (stop c : Nat) :
    runStart line stop c ≤ stop ∧ runStart line stop c ≤ line.length := by
  unfold runStart
  omega

theorem take_reverse_head (line : List Nat) (e : Nat) (he : e < line.length) :
    (line.take (e + 1)).reverse = line.getD e 0 :: (line.take e).reverse := by
  have hg : line.getD e 0 = line[e] := by simp [List.getD, he]
  rw [hg, List.take_succ_eq_append_getElem he, List.reverse_append]
  rfl

theorem runStart_lt (line : List Nat) (e : Nat) (hle : e ≤ line.length) (hpos : 0 < e) :
    runStart line e (line.getD (e - 1) 0) < e := by
  obtain ⟨k, rfl⟩ : ∃ k, e = k + 1 := ⟨e - 1, by omega⟩
  unfold runStart
  rw [Nat.add_sub_cancel, take_reverse_head line k (by omega)]
  simp only [runLen, ↓reduceIte]
  omega

/-! ### Word motions -/

/-- Forward scan shared by `w` and `e`. `fuel` is the number of rows still available. -/
def scanFwd (doc : Doc) (toEnd : Bool) : Nat → Nat → Nat → Nat → Pos
  | 0, row, _, col => { row := row, col := max col ((rowOf doc row).length - 1) }
  | fuel + 1, row, start, col =>
    let line := rowOf doc row
    let a := runEnd line start 0
    if a < line.length then
      { row := row, col := if toEnd then runEnd line a (line.getD a 0) - 1 else a }
    else if row + 1 < doc.length then
      if !toEnd && (rowOf doc (row + 1)).isEmpty then { row := row + 1, col := 0 }
      else scanFwd doc toEnd fuel (row + 1) 0 0
    else { row := row, col := max col (line.length - 1) }

/-- Backward scan shared by `b` and `ge`. -/
def scanBack (doc : Doc) (toEnd : Bool) : Nat → Nat → Pos
  | row, stop =>
    let line := rowOf doc row
    let e := runStart line stop 0
    if 0 < e then
      { row := row, col := if toEnd then e - 1 else runStart line e (line.getD (e - 1) 0) }
    else match row with
      | 0 => { row := 0, col := 0 }
      | r + 1 =>
        if (rowOf doc r).isEmpty then { row := r, col := 0 }
        else scanBack doc toEnd r (rowOf doc r).length

/-- One word step: `0` = `w`, `1` = `b`, `2` = `e`, other = `ge`. -/
def wordStep (doc : Doc) (kind : Nat) (p : Pos) : Pos :=
  let line := rowOf doc p.row
  let c := line.getD p.col 0
  if kind = 0 then
    scanFwd doc false (doc.length - p.row) p.row (if c = 0 then p.col else runEnd line p.col c) p.col
  else if kind = 1 then scanBack doc false p.row p.col
  else if kind = 2 then scanFwd doc true (doc.length - p.row) p.row (p.col + 1) p.col
  else scanBack doc true p.row (if c = 0 then p.col else runStart line p.col c)

/-- `count` repetitions. -/
def wordMotion (doc : Doc) (kind : Nat) : Nat → Pos → Pos
  | 0, p => p
  | n + 1, p => wordMotion doc kind n (wordStep doc kind p)

theorem runEnd_ge_of_lt (line : List Nat) (start c : Nat) (h : runEnd line start c < line.length) :
    start ≤ runEnd line start c := by
  unfold runEnd at *
  omega

theorem scanFwd_sound (doc : Doc) (toEnd : Bool) (fuel row start col : Nat)
    (hrow : row < doc.length) (hcol : col ≤ (rowOf doc row).length - 1) (hs : col ≤ start) :
    valid doc (scanFwd doc toEnd fuel row start col) ∧
    Pos.le { row := row, col := col } (scanFwd doc toEnd fuel row start col) := by
  induction fuel generalizing row start col with
  | zero =>
    unfold scanFwd valid Pos.le
    refine ⟨⟨hrow, ?_⟩, Or.inr ⟨rfl, ?_⟩⟩
    · simp only; omega
    · simp only; omega
  | succ fuel ih =>
    unfold scanFwd
    simp only
    split
    · rename_i ha
      have hge := runEnd_ge_of_lt _ _ _ ha
      have hgt := runEnd_gt _ _ ha
      have hle := (runEnd_bounds (rowOf doc row) _
        ((rowOf doc row).getD (runEnd (rowOf doc row) start 0) 0) (Nat.le_of_lt ha)).2
      unfold valid Pos.le
      cases toEnd
      · simp only [Bool.false_eq_true, ↓reduceIte]
        refine ⟨⟨?_, ?_⟩, Or.inr ⟨by trivial, ?_⟩⟩ <;> (try simp only) <;> omega
      · simp only [↓reduceIte]
        refine ⟨⟨?_, ?_⟩, Or.inr ⟨by trivial, ?_⟩⟩ <;> (try simp only) <;> omega
    · split
      · rename_i hnext
        split
        · unfold valid Pos.le
          simp only
          refine ⟨⟨?_, ?_⟩, ?_⟩ <;> omega
        · have h := ih (row + 1) 0 0 hnext (Nat.zero_le _) (Nat.le_refl _)
          refine ⟨h.1, Pos.le_trans ?_ h.2⟩
          unfold Pos.le
          simp only
          omega
      · unfold valid Pos.le
        simp only
        refine ⟨⟨?_, ?_⟩, Or.inr ⟨by trivial, ?_⟩⟩ <;> (try simp only) <;> omega

theorem scanBack_sound (doc : Doc) (toEnd : Bool) (row stop : Nat) (hrow : row < doc.length) :
    valid doc (scanBack doc toEnd row stop) ∧
    Pos.le (scanBack doc toEnd row stop) { row := row, col := stop } := by
  induction row generalizing stop with
  | zero =>
    have h1 := runStart_le (rowOf doc 0) stop 0
    have h2 := runStart_le (rowOf doc 0) (runStart (rowOf doc 0) stop 0)
      ((rowOf doc 0).getD (runStart (rowOf doc 0) stop 0 - 1) 0)
    have h3 := runStart_lt (rowOf doc 0) (runStart (rowOf doc 0) stop 0) h1.2
    unfold scanBack
    simp only
    split
    · rename_i hpos
      have h3 := h3 hpos
      unfold valid Pos.le
      cases toEnd <;> simp only [Bool.false_eq_true, ↓reduceIte] <;>
        refine ⟨⟨?_, ?_⟩, Or.inr ⟨by trivial, ?_⟩⟩ <;> (try simp only) <;> omega
    · unfold valid Pos.le
      simp only
      refine ⟨⟨?_, ?_⟩, Or.inr ⟨by trivial, ?_⟩⟩ <;> (try simp only) <;> omega
  | succ r ih =>
    have h1 := runStart_le (rowOf doc (r + 1)) stop 0
    have h3 := runStart_lt (rowOf doc (r + 1)) (runStart (rowOf doc (r + 1)) stop 0) h1.2
    unfold scanBack
    simp only
    split
    · rename_i hpos
      have h3 := h3 hpos
      unfold valid Pos.le
      cases toEnd <;> simp only [Bool.false_eq_true, ↓reduceIte] <;>
        refine ⟨⟨?_, ?_⟩, Or.inr ⟨by trivial, ?_⟩⟩ <;> (try simp only) <;> omega
    · split
      · unfold valid Pos.le
        simp only
        refine ⟨⟨?_, ?_⟩, ?_⟩ <;> omega
      · have h := ih (rowOf doc r).length (by omega)
        refine ⟨h.1, Pos.le_trans h.2 ?_⟩
        unfold Pos.le
        simp only
        omega

theorem wordStep_valid (doc : Doc) (kind : Nat) (p : Pos) (h : valid doc p) :
    valid doc (wordStep doc kind p) := by
  unfold wordStep
  simp only
  split
  · refine (scanFwd_sound doc _ _ _ _ _ h.1 h.2 ?_).1
    split
    · exact Nat.le_refl _
    · unfold runEnd
      have := h.2
      omega
  · split
    · exact (scanBack_sound doc _ _ _ h.1).1
    · split
      · exact (scanFwd_sound doc _ _ _ _ _ h.1 h.2 (Nat.le_succ _)).1
      · exact (scanBack_sound doc _ _ _ h.1).1

/-- Law M-I (word motions): any count lands on a real cell. -/
theorem word_motion_in_bounds (doc : Doc) (kind count : Nat) (p : Pos) (h : valid doc p) :
    valid doc (wordMotion doc kind count p) := by
  induction count generalizing p with
  | zero => exact h
  | succ n ih => exact ih _ (wordStep_valid doc kind p h)

/-- Law M-III (word motions): `w` / `e` never move backward, `b` / `ge` never move forward. -/
theorem word_motion_monotone (doc : Doc) (count : Nat) (p : Pos) (h : valid doc p) :
    p.le (wordMotion doc 0 count p) ∧ p.le (wordMotion doc 2 count p) ∧
    (wordMotion doc 1 count p).le p ∧ (wordMotion doc 3 count p).le p := by
  have fwd : ∀ k, (k = 0 ∨ k = 2) → ∀ q, valid doc q → q.le (wordStep doc k q) := by
    intro k hk q hq
    unfold wordStep
    rcases hk with rfl | rfl
    · simp only [↓reduceIte]
      refine (scanFwd_sound doc _ _ _ _ _ hq.1 hq.2 ?_).2
      split
      · exact Nat.le_refl _
      · unfold runEnd
        have := hq.2
        omega
    · simp only [Nat.reduceEqDiff, ↓reduceIte]
      exact (scanFwd_sound doc _ _ _ _ _ hq.1 hq.2 (Nat.le_succ _)).2
  have bwd : ∀ k, (k = 1 ∨ k = 3) → ∀ q, valid doc q → (wordStep doc k q).le q := by
    intro k hk q hq
    unfold wordStep
    rcases hk with rfl | rfl
    · simp only [Nat.one_ne_zero, ↓reduceIte]
      exact (scanBack_sound doc _ _ _ hq.1).2
    · simp only [Nat.reduceEqDiff, ↓reduceIte]
      refine Pos.le_trans (scanBack_sound doc _ _ _ hq.1).2 ?_
      unfold Pos.le
      split
      · simp
      · have := (runStart_le (rowOf doc q.row) q.col ((rowOf doc q.row).getD q.col 0)).1
        exact Or.inr ⟨rfl, this⟩
  have fwdN : ∀ k, (k = 0 ∨ k = 2) → ∀ n q, valid doc q → q.le (wordMotion doc k n q) := by
    intro k hk n
    induction n with
    | zero => intro q _; exact Pos.le_refl q
    | succ n ih =>
      intro q hq
      exact Pos.le_trans (fwd k hk q hq) (ih _ (wordStep_valid doc k q hq))
  have bwdN : ∀ k, (k = 1 ∨ k = 3) → ∀ n q, valid doc q → (wordMotion doc k n q).le q := by
    intro k hk n
    induction n with
    | zero => intro q _; exact Pos.le_refl q
    | succ n ih =>
      intro q hq
      exact Pos.le_trans (ih _ (wordStep_valid doc k q hq)) (bwd k hk q hq)
  exact ⟨fwdN 0 (.inl rfl) count p h, fwdN 2 (.inr rfl) count p h,
    bwdN 1 (.inl rfl) count p h, bwdN 3 (.inr rfl) count p h⟩

/-! ### Char-find -/

/-- `f` (`fwd`), `F` (`!fwd`), `t` / `T` (`till`); `rep` is the `;` / `,` step past an adjacent hit. -/
def charFind (line : List Nat) (col : Nat) (fwd till rep : Bool) (ch count : Nat) : Option Nat :=
  let skip := if till && rep then 1 else 0
  if fwd then
    (((List.range line.length).filter
      (fun i => decide (col + 1 + skip ≤ i) && line.getD i 0 == ch))[count - 1]?).map
      (fun i => if till then i - 1 else i)
  else
    (((List.range line.length).filter
      (fun i => decide (i < col - skip) && line.getD i 0 == ch)).reverse[count - 1]?).map
      (fun i => if till then i + 1 else i)

/-- Laws M-I and M-III (char-find): a hit is a real cell on the correct side of the cursor, and
without `till` it is the requested character, strictly past the cursor. -/
theorem charFind_sound (line : List Nat) (col : Nat) (fwd till rep : Bool) (ch count r : Nat)
    (hc : col < line.length) (h : charFind line col fwd till rep ch count = some r) :
    r < line.length ∧ (if fwd then col ≤ r else r ≤ col) ∧
    (till = false → line.getD r 0 = ch ∧ r ≠ col) := by
  unfold charFind at h
  cases fwd
  · simp only [Bool.false_eq_true, ↓reduceIte, Option.map_eq_some_iff] at h
    obtain ⟨i, hi, hr⟩ := h
    have hm := List.mem_of_getElem? hi
    simp only [List.mem_reverse, List.mem_filter, List.mem_range, Bool.and_eq_true,
      decide_eq_true_eq, beq_iff_eq] at hm
    obtain ⟨hlen, hlt, hch⟩ := hm
    cases till
    · simp only [Bool.false_eq_true, ↓reduceIte] at hr
      subst hr
      simp only [Bool.false_eq_true, ↓reduceIte]
      exact ⟨hlen, by omega, fun _ => ⟨hch, by omega⟩⟩
    · simp only [↓reduceIte] at hr
      subst hr
      simp only [Bool.false_eq_true, ↓reduceIte]
      exact ⟨by omega, by omega, fun hf => by simp at hf⟩
  · simp only [↓reduceIte, Option.map_eq_some_iff] at h
    obtain ⟨i, hi, hr⟩ := h
    have hm := List.mem_of_getElem? hi
    simp only [List.mem_filter, List.mem_range, Bool.and_eq_true,
      decide_eq_true_eq, beq_iff_eq] at hm
    obtain ⟨hlen, hlt, hch⟩ := hm
    cases till
    · simp only [Bool.false_eq_true, ↓reduceIte] at hr
      subst hr
      simp only [↓reduceIte]
      exact ⟨hlen, by omega, fun _ => ⟨hch, by omega⟩⟩
    · simp only [↓reduceIte] at hr
      subst hr
      simp only [↓reduceIte]
      exact ⟨by omega, by omega, fun hf => by simp at hf⟩

/-! ### Visual spans -/

/-- Order two endpoints. -/
def normalize (a b : Pos) : Pos × Pos :=
  if a.row < b.row ∨ (a.row = b.row ∧ a.col ≤ b.col) then (a, b) else (b, a)

/-- Law M-IV: spans are ordered, `o` (swapping endpoints) cannot change them, and a linewise
selection covers exactly `min row ..= max row`. -/
theorem normalize_sound (a b : Pos) :
    (normalize a b).1.le (normalize a b).2 ∧
    normalize a b = normalize b a ∧
    (normalize a b).1.row = min a.row b.row ∧
    (normalize a b).2.row = max a.row b.row := by
  obtain ⟨ar, ac⟩ := a
  obtain ⟨br, bc⟩ := b
  unfold normalize Pos.le
  simp only
  refine ⟨?_, ?_, ?_, ?_⟩
  · split <;> simp only <;> omega
  · split <;> split <;> simp only [Prod.mk.injEq, Pos.mk.injEq] <;> omega
  · split <;> simp only <;> omega
  · split <;> simp only <;> omega

/-! ### Text objects -/

/-- `word_span`: half-open `iw` / `aw` span. -/
def wordObject (line : List Nat) (col : Nat) (around : Bool) : Option (Nat × Nat) :=
  if col < line.length then
    let c := line.getD col 0
    let s := runStart line col c
    let e := runEnd line col c
    if !around then some (s, e)
    else if c = 0 then
      some (s, if e < line.length then runEnd line e (line.getD e 0) else e)
    else if e < runEnd line e 0 then some (s, runEnd line e 0)
    else some (runStart line s 0, e)
  else none

/-- Law M-V (words): `around.start ≤ inner.start ≤ cursor < inner.end ≤ around.end ≤ len`, and
both objects exist whenever the cursor is on the row. -/
theorem wordObject_containment (line : List Nat) (col : Nat) (h : col < line.length) :
    ∃ s e s' e', wordObject line col false = some (s, e) ∧ wordObject line col true = some (s', e') ∧
      s' ≤ s ∧ s ≤ col ∧ col < e ∧ e ≤ e' ∧ e' ≤ line.length := by
  have hs := (runStart_le line col (line.getD col 0)).1
  have he := runEnd_gt line col h
  have hl := (runEnd_bounds line col (line.getD col 0) (Nat.le_of_lt h)).2
  unfold wordObject
  simp only [h, ↓reduceIte, Bool.not_false, Bool.not_true, Bool.false_eq_true]
  by_cases hc : line.getD col 0 = 0
  · simp only [hc, ↓reduceIte] at *
    refine ⟨_, _, _, _, rfl, rfl, Nat.le_refl _, hs, he, ?_, ?_⟩
    · split
      · rename_i hlt
        exact Nat.le_of_lt (runEnd_gt line _ hlt)
      · exact Nat.le_refl _
    · split
      · exact (runEnd_bounds line _ _ hl).2
      · exact hl
  · simp only [hc, ↓reduceIte]
    split
    · rename_i hlt
      exact ⟨_, _, _, _, rfl, rfl, Nat.le_refl _, hs, he, Nat.le_of_lt hlt,
        (runEnd_bounds line _ 0 hl).2⟩
    · exact ⟨_, _, _, _, rfl, rfl, (runStart_le line _ 0).1, hs, he, Nat.le_refl _, hl⟩

/-- `quote_pair` scan from index `i`: `opened` is the pending opener, `esc` a pending backslash. -/
def quoteScan (col q : Nat) : List Nat → Nat → Option Nat → Bool → Option (Nat × Nat)
  | [], _, _, _ => none
  | _ :: xs, i, opened, true => quoteScan col q xs (i + 1) opened false
  | x :: xs, i, opened, false =>
    if x = 92 then quoteScan col q xs (i + 1) opened true
    else if x = q then
      match opened with
      | some o => if o ≤ col ∧ col ≤ i then some (o, i) else quoteScan col q xs (i + 1) none false
      | none => if col < i then none else quoteScan col q xs (i + 1) (some i) false
    else quoteScan col q xs (i + 1) opened false

/-- Inclusive `i"` / `a"` columns. Empty inner spans do not resolve. -/
def quoteObject (line : List Nat) (col q : Nat) (around : Bool) : Option (Nat × Nat) :=
  match quoteScan col q line 0 none false with
  | none => none
  | some (o, c) =>
    if around then some (o, c)
    else if o + 1 ≤ c - 1 then some (o + 1, c - 1) else none

theorem quoteScan_sound (col q : Nat) (xs : List Nat) (i : Nat) (opened : Option Nat) (esc : Bool)
    (hop : ∀ o, opened = some o → o < i) (o c : Nat)
    (h : quoteScan col q xs i opened esc = some (o, c)) :
    o ≤ col ∧ col ≤ c ∧ o < c ∧ c < i + xs.length := by
  induction xs generalizing i opened esc with
  | nil => simp [quoteScan] at h
  | cons x xs ih =>
    have weaken : ∀ o', opened = some o' → o' < i + 1 := fun o' ho => Nat.lt_succ_of_lt (hop o' ho)
    simp only [List.length_cons]
    cases esc
    · unfold quoteScan at h
      split at h
      · have := ih _ _ _ weaken h; omega
      · split at h
        · cases opened with
          | none =>
            simp only at h
            split at h
            · simp at h
            · have := ih _ _ _ (by intro o' ho; cases ho; omega) h; omega
          | some p =>
            simp only at h
            have hp := hop p rfl
            split at h
            · simp only [Option.some.injEq, Prod.mk.injEq] at h; omega
            · have := ih _ _ _ (by intro o' ho; cases ho) h; omega
        · have := ih _ _ _ weaken h; omega
    · unfold quoteScan at h
      have := ih _ _ _ weaken h; omega

/-- Law M-V (quotes): the cursor is inside the around span, which strictly contains the inner. -/
theorem quoteObject_containment (line : List Nat) (col q a b a' b' : Nat)
    (hin : quoteObject line col q false = some (a, b))
    (har : quoteObject line col q true = some (a', b')) :
    a' < a ∧ a ≤ b ∧ b < b' ∧ b' < line.length ∧ a' ≤ col ∧ col ≤ b' := by
  unfold quoteObject at hin har
  cases hq : quoteScan col q line 0 none false with
  | none => simp [hq] at hin
  | some p =>
    obtain ⟨o, c⟩ := p
    have hs := quoteScan_sound col q line 0 none false (by intro o ho; cases ho) o c hq
    simp only [hq, Bool.false_eq_true, ↓reduceIte] at hin har
    split at hin
    · simp only [Option.some.injEq, Prod.mk.injEq] at hin har; omega
    · simp at hin

end Collet.Motion
