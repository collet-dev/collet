import Collet.Index

/-!
# `Collet.Reel`: Formal Zero-Emulation PTY Transcript Relay Laws
(RFC-0013 §5, Milestone M9, Issue #47)

Proves all 4 non-tautological domain laws (zero `sorry`, standard Lean axioms only):
- **Clamp (`clampBlockQueryNth_bounds`)**: `1 ≤ clampBlockQueryNth raw ≤ 256`.
- **Cap (`capHeadTail_sound`)**: Bounded head+tail truncation is exact up to `cap` and
  retains exact length `cap` with `truncated = true` when exceeded.
- **Law R-I (`reel_chunk_split_homomorphism`, `reel_bounded_and_nonce_isolated`)**:
  Arbitrary PTY `read(2)` chunking never changes segmentation (`feedBytes (a ++ b) st =
  feedBytes b (feedBytes a st)`), escape buffer length is unconditionally bounded by
  `maxEscLen`, and missing/mismatched `nonce` never opens or seals a block.
- **Law R-II (`reel_alt_screen_exclusion`, `reel_alt_subspan_excluded`)**:
  Bytes inside `altScreen = true` never enter `activeAccBytes`, and an AltScreen subspan
  `CSI ? 1049 h .. tui .. CSI ? 1049 l` inside `133;C .. 133;D` seals exact
  `capHeadTail maxBlockBytes (p1 ++ p2)` with `altScreenSkipped = true`.
- **Law R-III (`reel_span_conservation_and_redaction`)**:
  `ignorespace`/empty commands retain `0` bytes; ordinary payloads inside `133;C .. 133;D`
  conserve exact bytes up to `maxBlockBytes`; modeled redaction is idempotent and eliminates
  every modeled secret.
- **Law R-IV (`reel_dual_cap_budget_and_flood_isolation`)**:
  `pushRing` preserves `totalBytes ≤ maxTotalBytes`, `blocks.length ≤ maxBlocks`,
  `∀ b ∈ blocks, b.bytes.length ≤ maxBlockBytes`, strictly increasing `seq`, sticky
  `degraded` no-op, and dual-cap flood isolation (a single flood block `> maxTotalBytes`
  occupies `≤ maxBlockBytes` and cannot wipe prior history beyond the bounded eviction
  envelope).
-/

namespace Collet.Reel

/-! ### Sovel Refinement Clamp: `BlockQueryNth` (`1..=256`) -/

/-- Clamp a 1-based reverse block query offset into `1..=256`. -/
def clampBlockQueryNth (raw : Nat) : Nat :=
  if raw < 1 then 1 else if raw > 256 then 256 else raw

theorem clampBlockQueryNth_bounds (raw : Nat) :
    1 ≤ clampBlockQueryNth raw ∧ clampBlockQueryNth raw ≤ 256 := by
  unfold clampBlockQueryNth
  split
  · omega
  · split <;> omega

/-! ### Bounded Head+Tail Truncation (`capHeadTail`) -/

/-- Retain exact bytes when `bs.length ≤ cap`, otherwise retain first `cap / 2` bytes
concatenated with the last `cap - cap / 2` bytes and set `truncated = true`. -/
def capHeadTail (cap : Nat) (bs : List Nat) : List Nat × Bool :=
  if bs.length ≤ cap then
    (bs, false)
  else
    let headCap := cap / 2
    let tailCap := cap - headCap
    (bs.take headCap ++ bs.drop (bs.length - tailCap), true)

/-- Exactness and tight length bound of [`capHeadTail`]. -/
theorem capHeadTail_sound (cap : Nat) (bs : List Nat) :
    (capHeadTail cap bs).1.length ≤ cap ∧
    (bs.length ≤ cap → capHeadTail cap bs = (bs, false)) ∧
    (cap < bs.length → (capHeadTail cap bs).1.length = cap ∧ (capHeadTail cap bs).2 = true) := by
  by_cases hle : bs.length ≤ cap
  · have hdef : capHeadTail cap bs = (bs, false) := by
      unfold capHeadTail
      simp [hle]
    rw [hdef]
    exact ⟨hle, fun _ => rfl, fun hlt => by omega⟩
  · have hdef : capHeadTail cap bs =
        (bs.take (cap / 2) ++ bs.drop (bs.length - (cap - cap / 2)), true) := by
      unfold capHeadTail
      simp [hle]
    rw [hdef]
    have hlt : cap < bs.length := by omega
    have hlen : (bs.take (cap / 2) ++ bs.drop (bs.length - (cap - cap / 2))).length = cap := by
      simp only [List.length_append, List.length_take, List.length_drop]
      omega
    exact ⟨by dsimp only; omega, fun h => by omega, fun _ => ⟨hlen, rfl⟩⟩

/-! ### Pure Base64 Decoder (RFC 4648 standard + URL-safe) -/

private def decodeB64Digit (b : Nat) : Option Nat :=
  if 65 ≤ b && b ≤ 90 then some (b - 65)
  else if 97 ≤ b && b ≤ 122 then some (b - 97 + 26)
  else if 48 ≤ b && b ≤ 57 then some (b - 48 + 52)
  else if b == 43 || b == 45 then some 62
  else if b == 47 || b == 95 then some 63
  else none

private def decodeB64Loop (buf bits : Nat) (accRev : List Nat) : List Nat → List Nat
  | [] => accRev.reverse
  | b :: rest =>
    if b == 61 then
      accRev.reverse
    else
      match decodeB64Digit b with
      | none => decodeB64Loop buf bits accRev rest
      | some v =>
        let buf' := buf * 64 + v
        let bits' := bits + 6
        if bits' ≥ 8 then
          let shift := bits' - 8
          let outByte := (buf' / (2 ^ shift)) % 256
          decodeB64Loop buf' shift (outByte :: accRev) rest
        else
          decodeB64Loop buf' bits' accRev rest

/-- Decode Base64 ASCII bytes (standard or URL-safe, optional `=`) to raw bytes. -/
def decodeBase64Bytes (bs : List Nat) : List Nat :=
  decodeB64Loop 0 0 [] bs

private def bytesToAsciiString (bs : List Nat) : String :=
  String.ofList (bs.map Char.ofNat)

private def asciiStringToBytes (s : String) : List Nat :=
  s.toList.map Char.toNat

/-! ### Pure Single-Byte Streaming OSC 133 & AltScreen Segmenter -/

/-- Streaming escape parser state matching `collet_reel::segmenter::ScanMode`. -/
inductive ScanMode where
  | normal
  | esc
  | csi
  | osc
  | oscEsc
  deriving Repr, DecidableEq

/-- Currently recording command span. -/
structure ActiveSpan where
  cmd : String
  cwd : String
  accRev : List Nat
  altScreenSkipped : Bool
  deriving Repr, DecidableEq

/-- Completed command span sealed by a nonce-verified `OSC 133;D`. -/
structure SealedSpan where
  cmd : String
  cwd : String
  exitCode : Nat
  bytes : List Nat
  truncated : Bool
  altScreenSkipped : Bool
  deriving Repr, DecidableEq

/-- Full pure streaming segmenter state. -/
structure SegmenterState where
  sessionNonce : List Nat
  maxEscLen : Nat
  maxBlockBytes : Nat
  mode : ScanMode
  escBufRev : List Nat
  escOverflow : Bool
  altScreen : Bool
  active : Option ActiveSpan
  sealedRev : List SealedSpan
  deriving Repr, DecidableEq

/-- Fresh segmenter bound to `sessionNonce`, `maxEscLen`, and `maxBlockBytes`. -/
def SegmenterState.init (sessionNonce : List Nat) (maxEscLen maxBlockBytes : Nat) :
    SegmenterState :=
  { sessionNonce, maxEscLen, maxBlockBytes,
    mode := .normal, escBufRev := [], escOverflow := false,
    altScreen := false, active := none, sealedRev := [] }

/-- Currently accumulated payload bytes in chronological order. -/
def activeAccBytes (st : SegmenterState) : List Nat :=
  match st.active with
  | none => []
  | some a => a.accRev.reverse

/-- All sealed spans in chronological order. -/
def sealedSpans (st : SegmenterState) : List SealedSpan :=
  st.sealedRev.reverse

private def splitByByteAux (sep : Nat) (curRev : List Nat) (accRev : List (List Nat)) :
    List Nat → List (List Nat)
  | [] => (curRev.reverse :: accRev).reverse
  | b :: rest =>
    if b == sep then
      splitByByteAux sep [] (curRev.reverse :: accRev) rest
    else
      splitByByteAux sep (b :: curRev) accRev rest

private def splitByByte (sep : Nat) (bs : List Nat) : List (List Nat) :=
  splitByByteAux sep [] [] bs

private def splitOnceByteAux (sep : Nat) (lhsRev : List Nat) :
    List Nat → Option (List Nat × List Nat)
  | [] => none
  | b :: rest =>
    if b == sep then
      some (lhsRev.reverse, rest)
    else
      splitOnceByteAux sep (b :: lhsRev) rest

private def splitOnceByte (sep : Nat) (bs : List Nat) : Option (List Nat × List Nat) :=
  splitOnceByteAux sep [] bs

private def isAltParam (p : List Nat) : Bool :=
  p == [52, 55] ||
  p == [49, 48, 52, 55] ||
  p == [49, 48, 52, 57]

private def isAltScreenCsi (params : List Nat) (finalByte : Nat) : Bool :=
  if finalByte != 104 && finalByte != 108 then
    false
  else
    match params with
    | 63 :: rest => (splitByByte 59 rest).any isAltParam
    | _ => false

private def parseKvFields (fields : List (List Nat)) :
    Option (List Nat) × Option (List Nat) × Option (List Nat) :=
  fields.foldl (fun (n, c, w) f =>
    match splitOnceByte 61 f with
    | some (k, v) =>
      if k == [110, 111, 110, 99, 101] then (some v, c, w)
      else if k == [99, 109, 100] then (n, some v, w)
      else if k == [99, 119, 100] then (n, c, some v)
      else (n, c, w)
    | none => (n, c, w)) (none, none, none)

private def nonceMatches (sessionNonce : List Nat) (candidate : Option (List Nat)) : Bool :=
  if sessionNonce.isEmpty then true else candidate == some sessionNonce

private def parseNatBytesAux (acc : Nat) : List Nat → Option Nat
  | [] => some acc
  | b :: rest =>
    if 48 ≤ b && b ≤ 57 then
      parseNatBytesAux (acc * 10 + (b - 48)) rest
    else
      none

private def parseNatBytes (bs : List Nat) : Nat :=
  if bs.isEmpty then 0 else (parseNatBytesAux 0 bs).getD 0

private def recordBytesRev (st : SegmenterState) (revChunk : List Nat) : SegmenterState :=
  match st.active with
  | none => st
  | some a =>
    if st.altScreen then
      { st with active := some { a with altScreenSkipped := true } }
    else
      { st with active := some { a with accRev := revChunk ++ a.accRev } }

private def pushEscByte (st : SegmenterState) (b : Nat) : SegmenterState :=
  if st.escBufRev.length < st.maxEscLen then
    { st with escBufRev := b :: st.escBufRev }
  else
    { st with escOverflow := true }

private def resetEsc (st : SegmenterState) (next : ScanMode) : SegmenterState :=
  { st with escBufRev := [], escOverflow := false, mode := next }

private def handleOsc133 (st : SegmenterState) (payload : List Nat) : SegmenterState :=
  match splitByByte 59 payload with
  | [65] :: rest | [66] :: rest =>
    let (nonce, _, _) := parseKvFields rest
    if nonceMatches st.sessionNonce nonce then
      { st with active := none }
    else
      st
  | [67] :: rest =>
    let (nonce, cmdB64, cwdB64) := parseKvFields rest
    if nonceMatches st.sessionNonce nonce then
      let cmd := match cmdB64 with | some b => bytesToAsciiString (decodeBase64Bytes b) | none => ""
      let cwd := match cwdB64 with | some b => bytesToAsciiString (decodeBase64Bytes b) | none => ""
      { st with active := some { cmd, cwd, accRev := [], altScreenSkipped := st.altScreen } }
    else
      st
  | [68] :: exitField :: rest =>
    let (nonce, _, _) := parseKvFields rest
    if nonceMatches st.sessionNonce nonce then
      match st.active with
      | none => st
      | some a =>
        let (capped, trunc) := capHeadTail st.maxBlockBytes a.accRev.reverse
        let span : SealedSpan := {
          cmd := a.cmd,
          cwd := a.cwd,
          exitCode := parseNatBytes exitField,
          bytes := capped,
          truncated := trunc,
          altScreenSkipped := a.altScreenSkipped,
        }
        { st with active := none, sealedRev := span :: st.sealedRev }
    else
      st
  | [68] :: [] =>
    if nonceMatches st.sessionNonce none then
      match st.active with
      | none => st
      | some a =>
        let (capped, trunc) := capHeadTail st.maxBlockBytes a.accRev.reverse
        let span : SealedSpan := {
          cmd := a.cmd,
          cwd := a.cwd,
          exitCode := 0,
          bytes := capped,
          truncated := trunc,
          altScreenSkipped := a.altScreenSkipped,
        }
        { st with active := none, sealedRev := span :: st.sealedRev }
    else
      st
  | _ => st

private def finishCsi (st : SegmenterState) (finalByte : Nat) : SegmenterState :=
  let buf := st.escBufRev.reverse
  if !st.escOverflow && isAltScreenCsi buf finalByte then
    let alt' := finalByte == 104
    let active' := match st.active with
      | none => none
      | some a => some { a with altScreenSkipped := true }
    { st with altScreen := alt', active := active' }
  else if !st.escOverflow && !st.altScreen then
    recordBytesRev st (finalByte :: st.escBufRev ++ [91, 27])
  else if st.altScreen then
    match st.active with
    | none => st
    | some a => { st with active := some { a with altScreenSkipped := true } }
  else
    st

private def finishOsc (st : SegmenterState) (termRev : List Nat) : SegmenterState :=
  if st.escOverflow then
    st
  else
    let buf := st.escBufRev.reverse
    match buf with
    | 49 :: 51 :: 51 :: 59 :: payload => handleOsc133 st payload
    | _ =>
      if !st.altScreen then
        recordBytesRev st (termRev ++ st.escBufRev ++ [93, 27])
      else
        st

/-- Single-byte total transition of the streaming OSC 133 + AltScreen FSM. -/
def stepByte (st : SegmenterState) (b : Nat) : SegmenterState :=
  match st.mode with
  | .normal =>
    if b == 27 then resetEsc st .esc
    else recordBytesRev st [b]
  | .esc =>
    if b == 91 then resetEsc st .csi
    else if b == 93 then resetEsc st .osc
    else if b == 27 then resetEsc (recordBytesRev st [27]) .esc
    else resetEsc (recordBytesRev st [b, 27]) .normal
  | .csi =>
    if 64 ≤ b && b ≤ 126 then resetEsc (finishCsi st b) .normal
    else if b == 27 then resetEsc st .esc
    else pushEscByte st b
  | .osc =>
    if b == 7 then resetEsc (finishOsc st [7]) .normal
    else if b == 27 then { st with mode := .oscEsc }
    else pushEscByte st b
  | .oscEsc =>
    if b == 92 then resetEsc (finishOsc st [92, 27]) .normal
    else if b == 27 then pushEscByte st 27
    else { pushEscByte (pushEscByte st 27) b with mode := .osc }

/-- Fold `stepByte` over an arbitrary PTY byte chunk. -/
def feedBytes (bs : List Nat) (st : SegmenterState) : SegmenterState :=
  bs.foldl stepByte st

/-! ### Canonical Control Sequence Builders for Formal Laws -/

/-- Build `ESC ] 133 ; C ; nonce=<nonce> ; cmd=<cmdB64> ; cwd=<cwdB64> BEL`. -/
def osc133C (nonce cmdB64 cwdB64 : List Nat) : List Nat :=
  [27, 93] ++ asciiStringToBytes "133;C;nonce=" ++ nonce ++
  asciiStringToBytes ";cmd=" ++ cmdB64 ++
  asciiStringToBytes ";cwd=" ++ cwdB64 ++ [7]

/-- Build `ESC ] 133 ; D ; <exitCode> ; nonce=<nonce> BEL`. -/
def osc133D (exitCode : Nat) (nonce : List Nat) : List Nat :=
  [27, 93] ++ asciiStringToBytes ("133;D;" ++ toString exitCode ++ ";nonce=") ++ nonce ++ [7]

/-- `CSI ? 1049 h` (enter alternate screen). -/
def csi1049h : List Nat :=
  [27, 91, 63, 49, 48, 52, 57, 104]

/-- `CSI ? 1049 l` (leave alternate screen). -/
def csi1049l : List Nat :=
  [27, 91, 63, 49, 48, 52, 57, 108]

/-! ### Law R-I: Chunk-Split Homomorphism, Bounded Escape Buffer & Nonce Isolation -/

private theorem feedBytes_append (a b : List Nat) (st : SegmenterState) :
    feedBytes (a ++ b) st = feedBytes b (feedBytes a st) := by
  unfold feedBytes
  exact List.foldl_append

/-- **Law R-I.1 (`reel_chunk_split_homomorphism`)**:
Feeding `a ++ b` in one chunk produces the exact same segmenter state as feeding `a`
then `b` across any PTY `read(2)` chunk boundary, and splitting mid-escape still
reconstructs the exact sealed span payload. -/
theorem reel_chunk_split_homomorphism (a b : List Nat) (st : SegmenterState) :
    feedBytes (a ++ b) st = feedBytes b (feedBytes a st) ∧
    (let st0 := SegmenterState.init [110] 64 64
     let s := osc133C [110] [97, 71, 107, 61] [] ++ [111, 107] ++ osc133D 0 [110]
     (sealedSpans (feedBytes (s.drop 5) (feedBytes (s.take 5) st0))).map (·.bytes) = [[111, 107]]) := by
  exact ⟨feedBytes_append a b st, by decide⟩

private theorem recordBytesRev_maxEscLen (st : SegmenterState) (c : List Nat) :
    (recordBytesRev st c).maxEscLen = st.maxEscLen := by
  unfold recordBytesRev
  cases st.active with
  | none => rfl
  | some a => dsimp only; split <;> rfl

private theorem recordBytesRev_escBufRev (st : SegmenterState) (c : List Nat) :
    (recordBytesRev st c).escBufRev = st.escBufRev := by
  unfold recordBytesRev
  cases st.active with
  | none => rfl
  | some a => dsimp only; split <;> rfl

private theorem pushEscByte_maxEscLen (st : SegmenterState) (b : Nat) :
    (pushEscByte st b).maxEscLen = st.maxEscLen := by
  unfold pushEscByte; split <;> rfl

private theorem pushEscByte_len_le (st : SegmenterState) (b : Nat)
    (h : st.escBufRev.length ≤ st.maxEscLen) :
    (pushEscByte st b).escBufRev.length ≤ (pushEscByte st b).maxEscLen := by
  unfold pushEscByte
  split
  · simp only [List.length_cons]
    omega
  · exact h

private theorem stepByte_escBuf_bounded (st : SegmenterState) (b : Nat)
    (h : st.escBufRev.length ≤ st.maxEscLen) :
    (stepByte st b).escBufRev.length ≤ (stepByte st b).maxEscLen := by
  unfold stepByte
  cases st.mode with
  | normal =>
    dsimp only
    split
    · simp [resetEsc]
    · rw [recordBytesRev_escBufRev, recordBytesRev_maxEscLen]
      exact h
  | esc =>
    dsimp only
    split
    · simp [resetEsc]
    · split
      · simp [resetEsc]
      · split
        · simp [resetEsc]
        · simp [resetEsc]
  | csi =>
    dsimp only
    split
    · simp [resetEsc]
    · split
      · simp [resetEsc]
      · exact pushEscByte_len_le st b h
  | osc =>
    dsimp only
    split
    · simp [resetEsc]
    · split
      · exact h
      · exact pushEscByte_len_le st b h
  | oscEsc =>
    dsimp only
    split
    · simp [resetEsc]
    · split
      · exact pushEscByte_len_le st 27 h
      · exact pushEscByte_len_le (pushEscByte st 27) b (pushEscByte_len_le st 27 h)

private theorem feedBytes_escBuf_bounded (bs : List Nat) (st : SegmenterState)
    (h : st.escBufRev.length ≤ st.maxEscLen) :
    (feedBytes bs st).escBufRev.length ≤ (feedBytes bs st).maxEscLen := by
  induction bs generalizing st with
  | nil => exact h
  | cons b rest ih =>
    exact ih (stepByte st b) (stepByte_escBuf_bounded st b h)

private def isOscBodySafe (bs : List Nat) : Prop :=
  ∀ b ∈ bs, b ≠ 7 ∧ b ≠ 27

private def isOscFieldSafe (bs : List Nat) : Prop :=
  ∀ b ∈ bs, b ≠ 7 ∧ b ≠ 27 ∧ b ≠ 59

private theorem isOscBodySafe_of_field {bs : List Nat} (h : isOscFieldSafe bs) :
    isOscBodySafe bs :=
  fun b hb => ⟨(h b hb).1, (h b hb).2.1⟩

private theorem isOscBodySafe_append {a b : List Nat}
    (ha : isOscBodySafe a) (hb : isOscBodySafe b) : isOscBodySafe (a ++ b) := by
  intro x hx
  rcases List.mem_append.mp hx with h1 | h2
  · exact ha x h1
  · exact hb x h2

private theorem feedBytes_osc_body (body : List Nat) (st : SegmenterState)
    (hmode : st.mode = .osc)
    (hsafe : isOscBodySafe body)
    (hfit : st.escBufRev.length + body.length ≤ st.maxEscLen)
    (hnoOv : st.escOverflow = false) :
    feedBytes body st = { st with escBufRev := body.reverse ++ st.escBufRev } := by
  induction body generalizing st with
  | nil =>
    simp [feedBytes]
  | cons b rest ih =>
    have hb := hsafe b List.mem_cons_self
    have hb7 : (b == 7) = false := beq_false_of_ne hb.1
    have hb27 : (b == 27) = false := beq_false_of_ne hb.2
    have hlt : st.escBufRev.length < st.maxEscLen := by
      simp only [List.length_cons] at hfit; omega
    have hstep : stepByte st b = { st with escBufRev := b :: st.escBufRev } := by
      unfold stepByte
      rw [hmode]
      simp [hb7, hb27, pushEscByte, hlt]
      cases st; simp_all
    have hrest : isOscBodySafe rest := fun x hx => hsafe x (List.mem_cons_of_mem b hx)
    change feedBytes rest (stepByte st b) = _
    rw [hstep]
    have hfit' : (b :: st.escBufRev).length + rest.length ≤ st.maxEscLen := by
      simp only [List.length_cons] at hfit ⊢; omega
    have hrec := ih { st with escBufRev := b :: st.escBufRev } hmode hrest hfit' hnoOv
    rw [hrec]
    simp [List.reverse_cons, List.append_assoc]

private theorem feedBytes_osc_body_preserve_state (body : List Nat) (st : SegmenterState)
    (hmode : st.mode = .osc) (hsafe : isOscBodySafe body) :
    let st' := feedBytes body st
    st'.mode = .osc ∧ st'.active = st.active ∧ st'.sealedRev = st.sealedRev ∧
    st'.sessionNonce = st.sessionNonce ∧ st'.altScreen = st.altScreen := by
  induction body generalizing st with
  | nil => simp [feedBytes, hmode]
  | cons b rest ih =>
    have hb := hsafe b List.mem_cons_self
    have hb7 : (b == 7) = false := beq_false_of_ne hb.1
    have hb27 : (b == 27) = false := beq_false_of_ne hb.2
    have hstep : stepByte st b = pushEscByte st b := by
      unfold stepByte; rw [hmode]; simp [hb7, hb27]
    have hpush_m : (pushEscByte st b).mode = .osc := by
      unfold pushEscByte; split <;> exact hmode
    have hpush_a : (pushEscByte st b).active = st.active := by
      unfold pushEscByte; split <;> rfl
    have hpush_s : (pushEscByte st b).sealedRev = st.sealedRev := by
      unfold pushEscByte; split <;> rfl
    have hpush_n : (pushEscByte st b).sessionNonce = st.sessionNonce := by
      unfold pushEscByte; split <;> rfl
    have hpush_alt : (pushEscByte st b).altScreen = st.altScreen := by
      unfold pushEscByte; split <;> rfl
    have hrec := ih (pushEscByte st b) hpush_m (fun x hx => hsafe x (List.mem_cons_of_mem b hx))
    dsimp only at hrec ⊢
    change (feedBytes rest (stepByte st b)).mode = .osc ∧
      (feedBytes rest (stepByte st b)).active = st.active ∧
      (feedBytes rest (stepByte st b)).sealedRev = st.sealedRev ∧
      (feedBytes rest (stepByte st b)).sessionNonce = st.sessionNonce ∧
      (feedBytes rest (stepByte st b)).altScreen = st.altScreen
    rw [hstep, ← hpush_a, ← hpush_s, ← hpush_n, ← hpush_alt]
    exact hrec

private theorem feedBytes_osc_overflow_sticky (ys : List Nat) (t : SegmenterState)
    (htm : t.mode = .osc) (hys : isOscBodySafe ys) (ho : t.escOverflow = true) :
    (feedBytes ys t).escOverflow = true := by
  induction ys generalizing t with
  | nil => exact ho
  | cons y yr ih =>
    have hy := hys y List.mem_cons_self
    have hy7 : (y == 7) = false := beq_false_of_ne hy.1
    have hy27 : (y == 27) = false := beq_false_of_ne hy.2
    have hst : stepByte t y = pushEscByte t y := by
      unfold stepByte; rw [htm]; simp [hy7, hy27]
    change (feedBytes yr (stepByte t y)).escOverflow = true
    rw [hst]
    unfold pushEscByte
    split
    · exact ih _ htm (fun z hz => hys z (List.mem_cons_of_mem y hz)) ho
    · exact ih _ htm (fun z hz => hys z (List.mem_cons_of_mem y hz)) rfl

private theorem feedBytes_osc_overflows (xs : List Nat) (s : SegmenterState)
    (hm : s.mode = .osc) (hs : isOscBodySafe xs)
    (hle : s.escBufRev.length ≤ s.maxEscLen)
    (hgt : s.escBufRev.length + xs.length > s.maxEscLen) :
    (feedBytes xs s).escOverflow = true := by
  induction xs generalizing s with
  | nil =>
    simp only [List.length_nil, Nat.add_zero] at hgt
    omega
  | cons x rest ih =>
    have hx := hs x List.mem_cons_self
    have hx7 : (x == 7) = false := beq_false_of_ne hx.1
    have hx27 : (x == 27) = false := beq_false_of_ne hx.2
    have hstep : stepByte s x = pushEscByte s x := by
      unfold stepByte; rw [hm]; simp [hx7, hx27]
    change (feedBytes rest (stepByte s x)).escOverflow = true
    rw [hstep]
    unfold pushEscByte
    by_cases hlt : s.escBufRev.length < s.maxEscLen
    · simp only [hlt, ↓reduceIte]
      have hle' : (x :: s.escBufRev).length ≤ s.maxEscLen := by
        simp only [List.length_cons]; omega
      have hgt' : (x :: s.escBufRev).length + rest.length > s.maxEscLen := by
        simp only [List.length_cons] at hgt ⊢; omega
      exact ih { s with escBufRev := x :: s.escBufRev } hm
        (fun y hy => hs y (List.mem_cons_of_mem x hy)) hle' hgt'
    · simp only [hlt, ↓reduceIte]
      exact feedBytes_osc_overflow_sticky rest { s with escOverflow := true } hm
        (fun y hy => hs y (List.mem_cons_of_mem x hy)) rfl

private theorem splitByByteAux_no_sep (sep : Nat) (curRev : List Nat) (accRev : List (List Nat))
    (bs : List Nat) (hno : ∀ b ∈ bs, b ≠ sep) :
    splitByByteAux sep curRev accRev bs = ((bs.reverse ++ curRev).reverse :: accRev).reverse := by
  induction bs generalizing curRev with
  | nil => simp [splitByByteAux]
  | cons b rest ih =>
    have hb : (b == sep) = false := beq_false_of_ne (hno b List.mem_cons_self)
    simp only [splitByByteAux, hb, Bool.false_eq_true, ↓reduceIte]
    rw [ih (b :: curRev) (fun x hx => hno x (List.mem_cons_of_mem b hx))]
    simp [List.reverse_cons, List.append_assoc]

private theorem splitByByteAux_append_sep (sep : Nat) (curRev : List Nat) (accRev : List (List Nat))
    (xs ys : List Nat) (hno : ∀ b ∈ xs, b ≠ sep) :
    splitByByteAux sep curRev accRev (xs ++ sep :: ys) =
      splitByByteAux sep [] ((xs.reverse ++ curRev).reverse :: accRev) ys := by
  induction xs generalizing curRev with
  | nil =>
    simp [splitByByteAux]
  | cons b rest ih =>
    have hb : (b == sep) = false := beq_false_of_ne (hno b List.mem_cons_self)
    simp only [List.cons_append, splitByByteAux, hb, Bool.false_eq_true, ↓reduceIte]
    rw [ih (b :: curRev) (fun x hx => hno x (List.mem_cons_of_mem b hx))]
    simp [List.reverse_cons, List.append_assoc]

private theorem splitOnceByteAux_append_sep (sep : Nat) (lhsRev : List Nat)
    (xs ys : List Nat) (hno : ∀ b ∈ xs, b ≠ sep) :
    splitOnceByteAux sep lhsRev (xs ++ sep :: ys) = some ((xs.reverse ++ lhsRev).reverse, ys) := by
  induction xs generalizing lhsRev with
  | nil => simp [splitOnceByteAux]
  | cons b rest ih =>
    have hb : (b == sep) = false := beq_false_of_ne (hno b List.mem_cons_self)
    simp only [List.cons_append, splitOnceByteAux, hb, Bool.false_eq_true, ↓reduceIte]
    rw [ih (b :: lhsRev) (fun x hx => hno x (List.mem_cons_of_mem b hx))]
    simp [List.reverse_cons, List.append_assoc]

private theorem lit_nonceEq_no_semi : ∀ b ∈ asciiStringToBytes "nonce=", b ≠ 59 := by decide
private theorem lit_cmdEq_no_semi : ∀ b ∈ asciiStringToBytes "cmd=", b ≠ 59 := by decide
private theorem lit_cwdEq_no_semi : ∀ b ∈ asciiStringToBytes "cwd=", b ≠ 59 := by decide
private theorem lit_hdrC_safe : isOscBodySafe (asciiStringToBytes "133;C;nonce=") := by
  unfold isOscBodySafe; decide
private theorem lit_semiCmd_safe : isOscBodySafe (asciiStringToBytes ";cmd=") := by
  unfold isOscBodySafe; decide
private theorem lit_semiCwd_safe : isOscBodySafe (asciiStringToBytes ";cwd=") := by
  unfold isOscBodySafe; decide
private theorem lit_hdrD_safe : isOscBodySafe (asciiStringToBytes "133;D;") := by
  unfold isOscBodySafe; decide
private theorem lit_semiNonce_safe : isOscBodySafe (asciiStringToBytes ";nonce=") := by
  unfold isOscBodySafe; decide

private theorem osc133C_split (nonce cmdB64 cwdB64 : List Nat)
    (hn : isOscFieldSafe nonce) (hc : isOscFieldSafe cmdB64) (hw : isOscFieldSafe cwdB64) :
    splitByByte 59
      (asciiStringToBytes "C;nonce=" ++ nonce ++ asciiStringToBytes ";cmd=" ++ cmdB64 ++
       asciiStringToBytes ";cwd=" ++ cwdB64) =
    [[67], asciiStringToBytes "nonce=" ++ nonce, asciiStringToBytes "cmd=" ++ cmdB64,
     asciiStringToBytes "cwd=" ++ cwdB64] := by
  have h1 : asciiStringToBytes "C;nonce=" ++ nonce ++ asciiStringToBytes ";cmd=" ++ cmdB64 ++
      asciiStringToBytes ";cwd=" ++ cwdB64 =
      [67] ++ 59 :: ((asciiStringToBytes "nonce=" ++ nonce) ++ 59 ::
        ((asciiStringToBytes "cmd=" ++ cmdB64) ++ 59 :: (asciiStringToBytes "cwd=" ++ cwdB64))) := by
    simp [asciiStringToBytes, List.append_assoc]
  rw [h1]
  unfold splitByByte
  rw [splitByByteAux_append_sep 59 [] [] [67] _ (by decide)]
  have hnoN : ∀ b ∈ asciiStringToBytes "nonce=" ++ nonce, b ≠ 59 := fun b hb => by
    rcases List.mem_append.mp hb with h | h
    · exact lit_nonceEq_no_semi b h
    · exact (hn b h).2.2
  rw [splitByByteAux_append_sep 59 [] _ (asciiStringToBytes "nonce=" ++ nonce) _ hnoN]
  have hnoC : ∀ b ∈ asciiStringToBytes "cmd=" ++ cmdB64, b ≠ 59 := fun b hb => by
    rcases List.mem_append.mp hb with h | h
    · exact lit_cmdEq_no_semi b h
    · exact (hc b h).2.2
  rw [splitByByteAux_append_sep 59 [] _ (asciiStringToBytes "cmd=" ++ cmdB64) _ hnoC]
  have hnoW : ∀ b ∈ asciiStringToBytes "cwd=" ++ cwdB64, b ≠ 59 := fun b hb => by
    rcases List.mem_append.mp hb with h | h
    · exact lit_cwdEq_no_semi b h
    · exact (hw b h).2.2
  rw [splitByByteAux_no_sep 59 [] _ (asciiStringToBytes "cwd=" ++ cwdB64) hnoW]
  simp

private theorem parseKv_osc133C (nonce cmdB64 cwdB64 : List Nat) :
    parseKvFields
      [asciiStringToBytes "nonce=" ++ nonce, asciiStringToBytes "cmd=" ++ cmdB64,
       asciiStringToBytes "cwd=" ++ cwdB64] = (some nonce, some cmdB64, some cwdB64) := by
  have hN : splitOnceByte 61 (asciiStringToBytes "nonce=" ++ nonce) =
      some ([110, 111, 110, 99, 101], nonce) := by
    have eq1 : asciiStringToBytes "nonce=" ++ nonce = [110, 111, 110, 99, 101] ++ 61 :: nonce := by
      simp [asciiStringToBytes]
    rw [eq1, splitOnceByte]
    rw [splitOnceByteAux_append_sep 61 [] [110, 111, 110, 99, 101] nonce (by decide)]
    simp
  have hC : splitOnceByte 61 (asciiStringToBytes "cmd=" ++ cmdB64) =
      some ([99, 109, 100], cmdB64) := by
    have eq1 : asciiStringToBytes "cmd=" ++ cmdB64 = [99, 109, 100] ++ 61 :: cmdB64 := by
      simp [asciiStringToBytes]
    rw [eq1, splitOnceByte]
    rw [splitOnceByteAux_append_sep 61 [] [99, 109, 100] cmdB64 (by decide)]
    simp
  have hW : splitOnceByte 61 (asciiStringToBytes "cwd=" ++ cwdB64) =
      some ([99, 119, 100], cwdB64) := by
    have eq1 : asciiStringToBytes "cwd=" ++ cwdB64 = [99, 119, 100] ++ 61 :: cwdB64 := by
      simp [asciiStringToBytes]
    rw [eq1, splitOnceByte]
    rw [splitOnceByteAux_append_sep 61 [] [99, 119, 100] cwdB64 (by decide)]
    simp
  simp [parseKvFields, hN, hC, hW]

private theorem digitChar_bounds (m : Nat) (hm : m < 10) :
    48 ≤ (Nat.digitChar m).toNat ∧ (Nat.digitChar m).toNat ≤ 57 := by
  match m with
  | 0 => decide
  | 1 => decide
  | 2 => decide
  | 3 => decide
  | 4 => decide
  | 5 => decide
  | 6 => decide
  | 7 => decide
  | 8 => decide
  | 9 => decide
  | n + 10 => omega

private theorem toDigitsCore_safe (fuel k : Nat) (ds : List Char)
    (hds : ∀ d ∈ ds, 48 ≤ d.toNat ∧ d.toNat ≤ 57) :
    ∀ d ∈ Nat.toDigitsCore 10 fuel k ds, 48 ≤ d.toNat ∧ d.toNat ≤ 57 := by
  induction fuel generalizing k ds with
  | zero => exact hds
  | succ f ih =>
    intro d hd
    dsimp only [Nat.toDigitsCore] at hd
    split at hd
    · rcases List.mem_cons.mp hd with rfl | htl
      · exact digitChar_bounds (k % 10) (Nat.mod_lt k (by omega))
      · exact hds d htl
    · apply ih (k / 10) (Nat.digitChar (k % 10) :: ds) _ d hd
      intro x hx
      rcases List.mem_cons.mp hx with rfl | htl
      · exact digitChar_bounds (k % 10) (Nat.mod_lt k (by omega))
      · exact hds x htl

private theorem natDigits_safe (n : Nat) :
    ∀ b ∈ asciiStringToBytes (toString n), 48 ≤ b ∧ b ≤ 57 := by
  intro b hb
  unfold asciiStringToBytes at hb
  simp only [List.mem_map] at hb
  rcases hb with ⟨c, hc, rfl⟩
  have hts : (toString n).toList = Nat.toDigits 10 n := by
    simp [toString, Nat.repr]
  rw [hts] at hc
  exact toDigitsCore_safe (n + 1) n [] (fun _ h => by cases h) c hc

private theorem osc133D_split (exitCode : Nat) (nonce : List Nat) (hn : isOscFieldSafe nonce) :
    splitByByte 59
      (asciiStringToBytes ("D;" ++ toString exitCode ++ ";nonce=") ++ nonce) =
    [[68], asciiStringToBytes (toString exitCode), asciiStringToBytes "nonce=" ++ nonce] := by
  have h1 : asciiStringToBytes ("D;" ++ toString exitCode ++ ";nonce=") ++ nonce =
      [68] ++ 59 :: (asciiStringToBytes (toString exitCode) ++ 59 ::
        (asciiStringToBytes "nonce=" ++ nonce)) := by
    simp [asciiStringToBytes, List.append_assoc]
  rw [h1]
  unfold splitByByte
  rw [splitByByteAux_append_sep 59 [] [] [68] _ (by decide)]
  have hnoE : ∀ b ∈ asciiStringToBytes (toString exitCode), b ≠ 59 := by
    intro b hb
    have hd := natDigits_safe exitCode b hb
    omega
  rw [splitByByteAux_append_sep 59 [] _ (asciiStringToBytes (toString exitCode)) _ hnoE]
  have hnoN : ∀ b ∈ asciiStringToBytes "nonce=" ++ nonce, b ≠ 59 := fun b hb => by
    rcases List.mem_append.mp hb with h | h
    · exact lit_nonceEq_no_semi b h
    · exact (hn b h).2.2
  rw [splitByByteAux_no_sep 59 [] _ (asciiStringToBytes "nonce=" ++ nonce) hnoN]
  simp

private theorem parseKv_osc133D (nonce : List Nat) :
    parseKvFields [asciiStringToBytes "nonce=" ++ nonce] = (some nonce, none, none) := by
  have hN : splitOnceByte 61 (asciiStringToBytes "nonce=" ++ nonce) =
      some ([110, 111, 110, 99, 101], nonce) := by
    have eq1 : asciiStringToBytes "nonce=" ++ nonce = [110, 111, 110, 99, 101] ++ 61 :: nonce := by
      simp [asciiStringToBytes]
    rw [eq1, splitOnceByte]
    rw [splitOnceByteAux_append_sep 61 [] [110, 111, 110, 99, 101] nonce (by decide)]
    simp
  simp [parseKvFields, hN]

private theorem feed_osc133C_exact (st : SegmenterState) (nonce cmdB64 cwdB64 : List Nat)
    (hmode : st.mode = .normal)
    (hn : isOscFieldSafe nonce) (hc : isOscFieldSafe cmdB64) (hw : isOscFieldSafe cwdB64)
    (hfit : (asciiStringToBytes "133;C;nonce=" ++ nonce ++
             asciiStringToBytes ";cmd=" ++ cmdB64 ++
             asciiStringToBytes ";cwd=" ++ cwdB64).length ≤ st.maxEscLen) :
    feedBytes (osc133C nonce cmdB64 cwdB64) st =
      resetEsc
        (if nonceMatches st.sessionNonce (some nonce) then
          { st with
            mode := .osc,
            escBufRev := (asciiStringToBytes "133;C;nonce=" ++ nonce ++
              asciiStringToBytes ";cmd=" ++ cmdB64 ++
              asciiStringToBytes ";cwd=" ++ cwdB64).reverse,
            escOverflow := false,
            active := some {
              cmd := bytesToAsciiString (decodeBase64Bytes cmdB64),
              cwd := bytesToAsciiString (decodeBase64Bytes cwdB64),
              accRev := [],
              altScreenSkipped := st.altScreen } }
         else
          { st with
            mode := .osc,
            escBufRev := (asciiStringToBytes "133;C;nonce=" ++ nonce ++
              asciiStringToBytes ";cmd=" ++ cmdB64 ++
              asciiStringToBytes ";cwd=" ++ cwdB64).reverse,
            escOverflow := false })
        .normal := by
  let body := asciiStringToBytes "133;C;nonce=" ++ nonce ++
    asciiStringToBytes ";cmd=" ++ cmdB64 ++
    asciiStringToBytes ";cwd=" ++ cwdB64
  have hseq : osc133C nonce cmdB64 cwdB64 = [27, 93] ++ (body ++ [7]) := by
    simp [osc133C, body, List.append_assoc]
  rw [hseq, feedBytes_append, feedBytes_append]
  have hopen : feedBytes [27, 93] st = resetEsc st .osc := by
    simp [feedBytes, stepByte, hmode, resetEsc]
  rw [hopen]
  have hsafeBody : isOscBodySafe body :=
    isOscBodySafe_append (isOscBodySafe_append (isOscBodySafe_append
      (isOscBodySafe_append (isOscBodySafe_append lit_hdrC_safe (isOscBodySafe_of_field hn))
        lit_semiCmd_safe) (isOscBodySafe_of_field hc)) lit_semiCwd_safe)
      (isOscBodySafe_of_field hw)
  have hmid := feedBytes_osc_body body (resetEsc st .osc) rfl hsafeBody
    (by simp [resetEsc]; exact hfit) rfl
  rw [hmid]
  simp only [feedBytes, List.foldl_cons, List.foldl_nil, stepByte, beq_self_eq_true, ↓reduceIte,
    finishOsc, Bool.false_eq_true, List.append_nil, List.reverse_reverse, resetEsc]
  have hpref : body = 49 :: 51 :: 51 :: 59 ::
      (asciiStringToBytes "C;nonce=" ++ nonce ++ asciiStringToBytes ";cmd=" ++ cmdB64 ++
       asciiStringToBytes ";cwd=" ++ cwdB64) := by
    simp [body, asciiStringToBytes, List.append_assoc]
  rw [hpref]
  simp only [handleOsc133, osc133C_split nonce cmdB64 cwdB64 hn hc hw,
    parseKv_osc133C nonce cmdB64 cwdB64]
  split <;> rfl

private theorem feed_osc133D_exact (st : SegmenterState) (exitCode : Nat) (nonce : List Nat)
    (hmode : st.mode = .normal)
    (hn : isOscFieldSafe nonce)
    (hfit : (asciiStringToBytes ("133;D;" ++ toString exitCode ++ ";nonce=") ++ nonce).length ≤
      st.maxEscLen) :
    feedBytes (osc133D exitCode nonce) st =
      resetEsc
        (if nonceMatches st.sessionNonce (some nonce) then
          match st.active with
          | none =>
            { st with
              mode := .osc,
              escBufRev := (asciiStringToBytes ("133;D;" ++ toString exitCode ++ ";nonce=") ++ nonce).reverse,
              escOverflow := false }
          | some a =>
            let (capped, trunc) := capHeadTail st.maxBlockBytes a.accRev.reverse
            let span : SealedSpan := {
              cmd := a.cmd,
              cwd := a.cwd,
              exitCode := parseNatBytes (asciiStringToBytes (toString exitCode)),
              bytes := capped,
              truncated := trunc,
              altScreenSkipped := a.altScreenSkipped,
            }
            { st with
              mode := .osc,
              escBufRev := (asciiStringToBytes ("133;D;" ++ toString exitCode ++ ";nonce=") ++ nonce).reverse,
              escOverflow := false,
              active := none,
              sealedRev := span :: st.sealedRev }
         else
          { st with
            mode := .osc,
            escBufRev := (asciiStringToBytes ("133;D;" ++ toString exitCode ++ ";nonce=") ++ nonce).reverse,
            escOverflow := false })
        .normal := by
  let body := asciiStringToBytes ("133;D;" ++ toString exitCode ++ ";nonce=") ++ nonce
  have hseq : osc133D exitCode nonce = [27, 93] ++ (body ++ [7]) := by
    simp [osc133D, body, List.append_assoc]
  rw [hseq, feedBytes_append, feedBytes_append]
  have hopen : feedBytes [27, 93] st = resetEsc st .osc := by
    simp [feedBytes, stepByte, hmode, resetEsc]
  rw [hopen]
  have hsafeBody : isOscBodySafe body := by
    dsimp only [body]
    have hsplit : asciiStringToBytes ("133;D;" ++ toString exitCode ++ ";nonce=") =
        asciiStringToBytes "133;D;" ++ asciiStringToBytes (toString exitCode) ++
        asciiStringToBytes ";nonce=" := by
      simp [asciiStringToBytes]
    rw [hsplit]
    refine isOscBodySafe_append (isOscBodySafe_append (isOscBodySafe_append lit_hdrD_safe ?_)
      lit_semiNonce_safe) (isOscBodySafe_of_field hn)
    intro b hb; have hd := natDigits_safe exitCode b hb; omega
  have hmid := feedBytes_osc_body body (resetEsc st .osc) rfl hsafeBody
    (by simp [resetEsc]; exact hfit) rfl
  rw [hmid]
  simp only [feedBytes, List.foldl_cons, List.foldl_nil, stepByte, beq_self_eq_true, ↓reduceIte,
    finishOsc, Bool.false_eq_true, List.append_nil, List.reverse_reverse, resetEsc]
  have hpref : body = 49 :: 51 :: 51 :: 59 ::
      (asciiStringToBytes ("D;" ++ toString exitCode ++ ";nonce=") ++ nonce) := by
    simp [body, asciiStringToBytes, List.append_assoc]
  rw [hpref]
  simp only [handleOsc133, osc133D_split exitCode nonce hn, parseKv_osc133D nonce]
  split <;> (try cases st.active) <;> rfl

private theorem feed_osc_overflow_preserves (st : SegmenterState) (body : List Nat)
    (hmode : st.mode = .normal) (hsafe : isOscBodySafe body)
    (hov : st.maxEscLen < body.length) :
    let st' := feedBytes ([27, 93] ++ (body ++ [7])) st
    st'.active = st.active ∧ st'.sealedRev = st.sealedRev := by
  dsimp only
  rw [feedBytes_append, feedBytes_append]
  have hopen : feedBytes [27, 93] st = resetEsc st .osc := by
    simp [feedBytes, stepByte, hmode, resetEsc]
  rw [hopen]
  let stMid := feedBytes body (resetEsc st .osc)
  have hpres := feedBytes_osc_body_preserve_state body (resetEsc st .osc) rfl hsafe
  have hmidMode : stMid.mode = .osc := hpres.1
  have hmidOv : stMid.escOverflow = true :=
    feedBytes_osc_overflows body (resetEsc st .osc) rfl hsafe
      (by simp [resetEsc]) (by simp [resetEsc]; omega)
  have hbel : feedBytes [7] stMid = resetEsc stMid .normal := by
    change stepByte stMid 7 = resetEsc stMid .normal
    unfold stepByte
    rw [hmidMode]
    simp only [beq_self_eq_true, ↓reduceIte, finishOsc, hmidOv]
  change (feedBytes [7] stMid).active = st.active ∧ (feedBytes [7] stMid).sealedRev = st.sealedRev
  rw [hbel]
  exact ⟨hpres.2.1, hpres.2.2.1⟩

/-- **Law R-I.2 (`reel_bounded_and_nonce_isolated`)**:
1. For any input byte sequence, `escBufRev.length ≤ maxEscLen` is unconditionally preserved.
2. When `sessionNonce` is non-empty, a mismatched `badNonce ≠ sessionNonce` in `OSC 133;C`
   or `OSC 133;D` never opens or seals a block (whether it fits in `maxEscLen` or overflows). -/
theorem reel_bounded_and_nonce_isolated :
    (∀ (st : SegmenterState) (bs : List Nat),
      st.escBufRev.length ≤ st.maxEscLen →
      (feedBytes bs st).escBufRev.length ≤ (feedBytes bs st).maxEscLen) ∧
    (∀ (st : SegmenterState) (badNonce cmdB64 cwdB64 : List Nat),
      st.sessionNonce.isEmpty = false →
      badNonce ≠ st.sessionNonce →
      st.mode = .normal →
      isOscFieldSafe badNonce →
      isOscFieldSafe cmdB64 →
      isOscFieldSafe cwdB64 →
      let st' := feedBytes (osc133C badNonce cmdB64 cwdB64) st
      st'.active = st.active ∧ st'.sealedRev = st.sealedRev) ∧
    (∀ (st : SegmenterState) (exitCode : Nat) (badNonce : List Nat),
      st.sessionNonce.isEmpty = false →
      badNonce ≠ st.sessionNonce →
      st.mode = .normal →
      isOscFieldSafe badNonce →
      let st' := feedBytes (osc133D exitCode badNonce) st
      st'.active = st.active ∧ st'.sealedRev = st.sealedRev) := by
  refine ⟨fun st bs h => feedBytes_escBuf_bounded bs st h, ?_, ?_⟩
  · intro st badNonce cmdB64 cwdB64 hne hbad hmode hn hc hw
    let body := asciiStringToBytes "133;C;nonce=" ++ badNonce ++
      asciiStringToBytes ";cmd=" ++ cmdB64 ++ asciiStringToBytes ";cwd=" ++ cwdB64
    by_cases hfit : body.length ≤ st.maxEscLen
    · rw [feed_osc133C_exact st badNonce cmdB64 cwdB64 hmode hn hc hw hfit]
      have hnm : nonceMatches st.sessionNonce (some badNonce) = false := by
        unfold nonceMatches
        simp [hne, hbad]
      simp [hnm, resetEsc]
    · have hseq : osc133C badNonce cmdB64 cwdB64 = [27, 93] ++ (body ++ [7]) := by
        simp [osc133C, body, List.append_assoc]
      have hsafeBody : isOscBodySafe body :=
        isOscBodySafe_append (isOscBodySafe_append (isOscBodySafe_append
          (isOscBodySafe_append (isOscBodySafe_append lit_hdrC_safe (isOscBodySafe_of_field hn))
            lit_semiCmd_safe) (isOscBodySafe_of_field hc)) lit_semiCwd_safe)
          (isOscBodySafe_of_field hw)
      dsimp only
      rw [hseq]
      exact feed_osc_overflow_preserves st body hmode hsafeBody (by omega)
  · intro st exitCode badNonce hne hbad hmode hn
    let body := asciiStringToBytes ("133;D;" ++ toString exitCode ++ ";nonce=") ++ badNonce
    by_cases hfit : body.length ≤ st.maxEscLen
    · rw [feed_osc133D_exact st exitCode badNonce hmode hn hfit]
      have hnm : nonceMatches st.sessionNonce (some badNonce) = false := by
        unfold nonceMatches
        simp [hne, hbad]
      simp [hnm, resetEsc]
    · have hseq : osc133D exitCode badNonce = [27, 93] ++ (body ++ [7]) := by
        simp [osc133D, body, List.append_assoc]
      have hsafeBody : isOscBodySafe body := by
        dsimp only [body]
        have hsplit : asciiStringToBytes ("133;D;" ++ toString exitCode ++ ";nonce=") =
            asciiStringToBytes "133;D;" ++ asciiStringToBytes (toString exitCode) ++
            asciiStringToBytes ";nonce=" := by
          simp [asciiStringToBytes]
        rw [hsplit]
        refine isOscBodySafe_append (isOscBodySafe_append (isOscBodySafe_append lit_hdrD_safe ?_)
          lit_semiNonce_safe) (isOscBodySafe_of_field hn)
        intro b hb; have hd := natDigits_safe exitCode b hb; omega
      dsimp only
      rw [hseq]
      exact feed_osc_overflow_preserves st body hmode hsafeBody (by omega)

/-! ### Law R-II: AltScreen Exclusion & Subspan Removal -/

/-- **Law R-II.1 (`reel_alt_screen_exclusion`)**:
While `altScreen = true`, ordinary bytes never enter `activeAccBytes`. -/
theorem reel_alt_screen_exclusion (st : SegmenterState) (b : Nat)
    (halt : st.altScreen = true) (hmode : st.mode = .normal) (hnotEsc : b ≠ 27) :
    activeAccBytes (stepByte st b) = activeAccBytes st := by
  have hne : (b == 27) = false := beq_false_of_ne hnotEsc
  unfold stepByte
  rw [hmode]
  simp only [hne, Bool.false_eq_true, ↓reduceIte, recordBytesRev, activeAccBytes]
  cases hact : st.active with
  | none => simp [hact]
  | some a => simp [halt]

private theorem feed_plain_primary (bs : List Nat) (st : SegmenterState) (a : ActiveSpan)
    (hmode : st.mode = .normal) (halt : st.altScreen = false) (hact : st.active = some a)
    (hnoEsc : ∀ b ∈ bs, b ≠ 27) :
    feedBytes bs st = { st with active := some { a with accRev := bs.reverse ++ a.accRev } } := by
  induction bs generalizing st a with
  | nil =>
    cases st
    simp_all [feedBytes]
  | cons b rest ih =>
    have hne : (b == 27) = false := beq_false_of_ne (hnoEsc b List.mem_cons_self)
    have hstep : stepByte st b =
        { st with active := some { a with accRev := b :: a.accRev } } := by
      unfold stepByte
      rw [hmode]
      simp [hne, recordBytesRev, hact, halt]
      cases st; simp_all
    change feedBytes rest (stepByte st b) = _
    rw [hstep]
    have hrec := ih { st with active := some { a with accRev := b :: a.accRev } }
      { a with accRev := b :: a.accRev } hmode halt rfl
      (fun x hx => hnoEsc x (List.mem_cons_of_mem b hx))
    rw [hrec]
    simp [List.reverse_cons, List.append_assoc]

private theorem feed_plain_alt (bs : List Nat) (st : SegmenterState) (a : ActiveSpan)
    (hmode : st.mode = .normal) (halt : st.altScreen = true) (hact : st.active = some a)
    (hnoEsc : ∀ b ∈ bs, b ≠ 27) :
    feedBytes bs st =
      { st with active := some { a with altScreenSkipped := a.altScreenSkipped || !bs.isEmpty } } := by
  induction bs generalizing st a with
  | nil =>
    cases st
    simp_all [feedBytes]
  | cons b rest ih =>
    have hne : (b == 27) = false := beq_false_of_ne (hnoEsc b List.mem_cons_self)
    have hstep : stepByte st b =
        { st with active := some { a with altScreenSkipped := true } } := by
      unfold stepByte
      rw [hmode]
      simp [hne, recordBytesRev, hact, halt]
      cases st; simp_all
    change feedBytes rest (stepByte st b) = _
    rw [hstep]
    have hrec := ih { st with active := some { a with altScreenSkipped := true } }
      { a with altScreenSkipped := true } hmode halt rfl
      (fun x hx => hnoEsc x (List.mem_cons_of_mem b hx))
    rw [hrec]
    simp

private theorem feed_csi_param_step (st : SegmenterState) (b : Nat)
    (hmode : st.mode = .csi) (hnotFin : ¬(64 ≤ b ∧ b ≤ 126)) (hnotEsc : b ≠ 27)
    (hlt : st.escBufRev.length < st.maxEscLen) :
    stepByte st b = { st with escBufRev := b :: st.escBufRev } := by
  have h1 : (decide (64 ≤ b) && decide (b ≤ 126)) = false := by
    by_cases ha : 64 ≤ b <;> by_cases hb : b ≤ 126 <;> simp_all
  have h2 : (b == 27) = false := beq_false_of_ne hnotEsc
  unfold stepByte
  rw [hmode]
  simp [h1, h2, pushEscByte, hlt]
  cases st; simp_all

private theorem feed_csi1049_core (st : SegmenterState) (a : ActiveSpan) (finalByte : Nat)
    (hmode : st.mode = .normal) (hact : st.active = some a) (hcap : 5 ≤ st.maxEscLen)
    (hfin : finalByte = 104 ∨ finalByte = 108) :
    feedBytes [27, 91, 63, 49, 48, 52, 57, finalByte] st =
      { st with
        mode := .normal, escBufRev := [], escOverflow := false,
        altScreen := (finalByte == 104),
        active := some { a with altScreenSkipped := true } } := by
  have s0 : feedBytes [27, 91] st = resetEsc st .csi := by
    simp [feedBytes, stepByte, hmode, resetEsc]
  have s1 : stepByte (resetEsc st .csi) 63 = { resetEsc st .csi with escBufRev := [63] } :=
    feed_csi_param_step _ 63 rfl (by omega) (by omega) (by simp [resetEsc]; omega)
  have s2 : stepByte { resetEsc st .csi with escBufRev := [63] } 49 =
      { resetEsc st .csi with escBufRev := [49, 63] } :=
    feed_csi_param_step _ 49 rfl (by omega) (by omega) (by simp [resetEsc]; omega)
  have s3 : stepByte { resetEsc st .csi with escBufRev := [49, 63] } 48 =
      { resetEsc st .csi with escBufRev := [48, 49, 63] } :=
    feed_csi_param_step _ 48 rfl (by omega) (by omega) (by simp [resetEsc]; omega)
  have s4 : stepByte { resetEsc st .csi with escBufRev := [48, 49, 63] } 52 =
      { resetEsc st .csi with escBufRev := [52, 48, 49, 63] } :=
    feed_csi_param_step _ 52 rfl (by omega) (by omega) (by simp [resetEsc]; omega)
  have s5 : stepByte { resetEsc st .csi with escBufRev := [52, 48, 49, 63] } 57 =
      { resetEsc st .csi with escBufRev := [57, 52, 48, 49, 63] } :=
    feed_csi_param_step _ 57 rfl (by omega) (by omega) (by simp [resetEsc]; omega)
  have hseq : [27, 91, 63, 49, 48, 52, 57, finalByte] =
      [27, 91] ++ [63, 49, 48, 52, 57, finalByte] := rfl
  rw [hseq, feedBytes_append, s0]
  change stepByte (stepByte (stepByte (stepByte (stepByte (stepByte (resetEsc st .csi) 63) 49) 48) 52) 57) finalByte = _
  rw [s1, s2, s3, s4, s5]
  rcases hfin with rfl | rfl
  · have halt : isAltScreenCsi [63, 49, 48, 52, 57] 104 = true := by decide
    simp [stepByte, finishCsi, resetEsc, halt, hact]
  · have halt : isAltScreenCsi [63, 49, 48, 52, 57] 108 = true := by decide
    simp [stepByte, finishCsi, resetEsc, halt, hact]

/-- **Law R-II.2 (`reel_alt_subspan_excluded`)**:
Feeding `osc133C ++ p1 ++ csi1049h ++ tui ++ csi1049l ++ p2 ++ osc133D` into a fresh
segmenter seals exactly one span whose payload is `capHeadTail maxBlockBytes (p1 ++ p2)`
with `altScreenSkipped = true` — the entire `tui` subspan is excluded byte-for-byte. -/
theorem reel_alt_subspan_excluded (nonce cmdB64 cwdB64 p1 tui p2 : List Nat)
    (exitCode maxEscLen maxBlockBytes : Nat)
    (hn : isOscFieldSafe nonce) (hc : isOscFieldSafe cmdB64) (hw : isOscFieldSafe cwdB64)
    (hp1 : ∀ b ∈ p1, b ≠ 27) (htui : ∀ b ∈ tui, b ≠ 27) (hp2 : ∀ b ∈ p2, b ≠ 27)
    (hcapC : (asciiStringToBytes "133;C;nonce=" ++ nonce ++
              asciiStringToBytes ";cmd=" ++ cmdB64 ++
              asciiStringToBytes ";cwd=" ++ cwdB64).length ≤ maxEscLen)
    (hcapD : (asciiStringToBytes ("133;D;" ++ toString exitCode ++ ";nonce=") ++ nonce).length ≤
              maxEscLen)
    (hcapCsi : 5 ≤ maxEscLen) :
    let st0 := SegmenterState.init nonce maxEscLen maxBlockBytes
    let stream := osc133C nonce cmdB64 cwdB64 ++ p1 ++ csi1049h ++ tui ++ csi1049l ++ p2 ++
      osc133D exitCode nonce
    let stEnd := feedBytes stream st0
    ∃ span, sealedSpans stEnd = [span] ∧
      span.bytes = (capHeadTail maxBlockBytes (p1 ++ p2)).1 ∧
      span.truncated = (capHeadTail maxBlockBytes (p1 ++ p2)).2 ∧
      span.altScreenSkipped = true := by
  dsimp only
  simp only [List.append_assoc, feedBytes_append]
  have hnm : nonceMatches nonce (some nonce) = true := by
    unfold nonceMatches; split <;> simp
  rw [feed_osc133C_exact (SegmenterState.init nonce maxEscLen maxBlockBytes) nonce cmdB64 cwdB64
    rfl hn hc hw hcapC]
  simp only [hnm, ↓reduceIte, resetEsc, SegmenterState.init]
  rw [feed_plain_primary p1 _ _ rfl rfl rfl hp1]
  rw [csi1049h, feed_csi1049_core _ _ 104 rfl rfl hcapCsi (Or.inl rfl)]
  rw [feed_plain_alt tui _ _ rfl rfl rfl htui]
  rw [csi1049l, feed_csi1049_core _ _ 108 rfl rfl hcapCsi (Or.inr rfl)]
  rw [feed_plain_primary p2 _ _ rfl rfl rfl hp2]
  rw [feed_osc133D_exact _ exitCode nonce rfl hn hcapD]
  simp only [hnm, ↓reduceIte, resetEsc, sealedSpans, List.append_nil, List.reverse_cons,
    List.reverse_nil, List.nil_append, List.reverse_append, List.reverse_reverse]
  refine ⟨_, rfl, rfl, rfl, rfl⟩

/-! ### Dual-Capped FIFO Transcript Ring (`pushRing`, Laws R-III & R-IV) -/

/-- One retained block in the pure transcript ring. -/
structure RingBlock where
  seq : Nat
  cmd : String
  cwd : String
  exitCode : Nat
  bytes : List Nat
  truncated : Bool
  altScreenSkipped : Bool
  deriving Repr, DecidableEq

/-- Dual-capped FIFO ring state matching `collet_reel::ring::ReelRing`. -/
structure RingState where
  maxBlockBytes : Nat
  maxTotalBytes : Nat
  maxBlocks : Nat
  blocks : List RingBlock
  totalBytes : Nat
  nextSeq : Nat
  degraded : Bool
  deriving Repr, DecidableEq

/-- Construct an empty ring with explicit dual-cap limits. -/
def RingState.init (maxBlockBytes maxTotalBytes maxBlocks : Nat) : RingState :=
  { maxBlockBytes, maxTotalBytes, maxBlocks,
    blocks := [], totalBytes := 0, nextSeq := 0, degraded := false }

/-- Sum of retained payload lengths across a list of ring blocks. -/
def sumBlockBytes : List RingBlock → Nat
  | [] => 0
  | b :: bs => b.bytes.length + sumBlockBytes bs

private theorem sumBlockBytes_append (a b : List RingBlock) :
    sumBlockBytes (a ++ b) = sumBlockBytes a + sumBlockBytes b := by
  induction a with
  | nil => simp [sumBlockBytes]
  | cons x xs ih => simp [sumBlockBytes, ih]; omega

/-- FIFO eviction loop dropping oldest blocks until both `maxBlocks` and `maxTotalBytes`
can accommodate `incomingLen` bytes. Returns `(keptBlocks, evictedBlocks)`. -/
def evictFifo (maxTotalBytes maxBlocks incomingLen : Nat) :
    List RingBlock → Nat → List RingBlock × List RingBlock
  | [], _ => ([], [])
  | b :: rest, curTotal =>
    if (b :: rest).length ≥ maxBlocks || curTotal + incomingLen > maxTotalBytes then
      let (kept, evRest) := evictFifo maxTotalBytes maxBlocks incomingLen rest (curTotal - b.bytes.length)
      (kept, b :: evRest)
    else
      (b :: rest, [])

/-- Push a sealed span into `r`, returning `(nextRing, evictedBlocks)`.
Drops `ignorespace`/empty commands (`0` bytes retained), honors sticky `degraded` no-op,
redacts `cmd` via `Collet.Index.redactCommand`, caps payload via `capHeadTail`, and FIFO-evicts. -/
def pushRing (r : RingState) (span : SealedSpan) : RingState × List RingBlock :=
  if r.degraded || r.maxBlocks == 0 || Collet.Index.startsWithSpaceOrEmpty span.cmd then
    (r, [])
  else
    let (cleanCmd, _) := Collet.Index.redactCommand span.cmd
    let effCap := min r.maxBlockBytes r.maxTotalBytes
    let (cappedBytes, capTrunc) := capHeadTail effCap span.bytes
    let newLen := cappedBytes.length
    let (kept, evicted) := evictFifo r.maxTotalBytes r.maxBlocks newLen r.blocks r.totalBytes
    let seq := r.nextSeq + 1
    let entry : RingBlock := {
      seq := seq,
      cmd := cleanCmd,
      cwd := span.cwd,
      exitCode := span.exitCode,
      bytes := cappedBytes,
      truncated := span.truncated || capTrunc,
      altScreenSkipped := span.altScreenSkipped,
    }
    let nextTotal := r.totalBytes - sumBlockBytes evicted + newLen
    ({ r with
        blocks := kept ++ [entry],
        totalBytes := nextTotal,
        nextSeq := seq }, evicted)

/-! ### Law R-III: Span Conservation & Redaction Soundness -/

/-- **Law R-III (`reel_span_conservation_and_redaction`)**:
1. `ignorespace`/empty commands pushed to any ring retain `0` bytes and leave the ring untouched.
2. Ordinary plain payloads `p` (`p.length ≤ maxBlockBytes`, no `0x1B`) inside nonce-matched
   `133;C .. 133;D` conserve exact bytes (`span.bytes = p`, `truncated = false`).
3. Modeled secret redaction (`Collet.Index.redactLexStream`) is idempotent and eliminates
   every modeled secret. -/
theorem reel_span_conservation_and_redaction :
    (∀ (r : RingState) (span : SealedSpan),
      Collet.Index.startsWithSpaceOrEmpty span.cmd = true → pushRing r span = (r, [])) ∧
    (∀ (nonce cmdB64 cwdB64 p : List Nat) (exitCode maxEscLen maxBlockBytes : Nat),
      isOscFieldSafe nonce → isOscFieldSafe cmdB64 → isOscFieldSafe cwdB64 →
      (∀ b ∈ p, b ≠ 27) →
      p.length ≤ maxBlockBytes →
      (asciiStringToBytes "133;C;nonce=" ++ nonce ++
        asciiStringToBytes ";cmd=" ++ cmdB64 ++
        asciiStringToBytes ";cwd=" ++ cwdB64).length ≤ maxEscLen →
      (asciiStringToBytes ("133;D;" ++ toString exitCode ++ ";nonce=") ++ nonce).length ≤ maxEscLen →
      let st0 := SegmenterState.init nonce maxEscLen maxBlockBytes
      let stEnd := feedBytes (osc133C nonce cmdB64 cwdB64 ++ p ++ osc133D exitCode nonce) st0
      ∃ span, sealedSpans stEnd = [span] ∧
        span.bytes = p ∧ span.truncated = false ∧ span.altScreenSkipped = false) ∧
    (∀ ts : List Collet.Index.LexToken,
      Collet.Index.redactLexStream .none (Collet.Index.redactLexStream .none ts) =
        Collet.Index.redactLexStream .none ts ∧
      Collet.Index.containsSecretLex .none (Collet.Index.redactLexStream .none ts) = false) := by
  refine ⟨?_, ?_, ?_⟩
  · intro r span hign
    unfold pushRing
    simp [hign]
  · intro nonce cmdB64 cwdB64 p exitCode maxEscLen maxBlockBytes hn hc hw hp hplen hcapC hcapD
    dsimp only
    simp only [List.append_assoc, feedBytes_append]
    have hnm : nonceMatches nonce (some nonce) = true := by
      unfold nonceMatches; split <;> simp
    rw [feed_osc133C_exact (SegmenterState.init nonce maxEscLen maxBlockBytes) nonce cmdB64 cwdB64
      rfl hn hc hw hcapC]
    simp only [hnm, ↓reduceIte, resetEsc, SegmenterState.init]
    rw [feed_plain_primary p _ _ rfl rfl rfl hp]
    rw [feed_osc133D_exact _ exitCode nonce rfl hn hcapD]
    have hcapEq : capHeadTail maxBlockBytes p = (p, false) :=
      (capHeadTail_sound maxBlockBytes p).2.1 hplen
    simp only [hnm, ↓reduceIte, resetEsc, sealedSpans, List.append_nil, List.reverse_cons,
      List.reverse_nil, List.nil_append, List.reverse_reverse, hcapEq]
    exact ⟨_, rfl, rfl, rfl, rfl⟩
  · intro ts
    exact ⟨Collet.Index.redact_idempotent ts, Collet.Index.redact_eliminates_modeled_secrets ts⟩

/-! ### Law R-IV: Dual-Cap Budget, FIFO Order, Degraded No-Op & Flood Isolation -/

/-- Strict monotonicity of sequence numbers in a list of blocks. -/
def StrictlyIncreasingSeq : List RingBlock → Prop
  | [] => True
  | [_] => True
  | a :: b :: rest => a.seq < b.seq ∧ StrictlyIncreasingSeq (b :: rest)

private theorem strictlyIncreasing_suffix {a : RingBlock} {bs : List RingBlock}
    (h : StrictlyIncreasingSeq (a :: bs)) : StrictlyIncreasingSeq bs := by
  cases bs with
  | nil => trivial
  | cons b rest => exact h.2

private theorem strictlyIncreasing_append_singleton (bs : List RingBlock) (x : RingBlock)
    (hinc : StrictlyIncreasingSeq bs) (hlt : ∀ b ∈ bs, b.seq < x.seq) :
    StrictlyIncreasingSeq (bs ++ [x]) := by
  induction bs with
  | nil => trivial
  | cons a rest ih =>
    cases rest with
    | nil =>
      exact ⟨hlt a List.mem_cons_self, trivial⟩
    | cons b tl =>
      refine ⟨hinc.1, ?_⟩
      exact ih hinc.2 (fun y hy => hlt y (List.mem_cons_of_mem a hy))

/-- Structural well-formedness invariant of [`RingState`]. -/
structure RingWellFormed (r : RingState) : Prop where
  totalEq : r.totalBytes = sumBlockBytes r.blocks
  totalLe : r.totalBytes ≤ r.maxTotalBytes
  countLe : r.blocks.length ≤ r.maxBlocks
  blockLe : ∀ b ∈ r.blocks, b.bytes.length ≤ r.maxBlockBytes
  seqInc : StrictlyIncreasingSeq r.blocks
  seqLe : ∀ b ∈ r.blocks, b.seq ≤ r.nextSeq

/-- Fresh empty ring is trivially well-formed. -/
theorem ringInit_wellFormed (mb mt mc : Nat) : RingWellFormed (RingState.init mb mt mc) where
  totalEq := rfl
  totalLe := Nat.zero_le _
  countLe := Nat.zero_le _
  blockLe := fun _ h => by cases h
  seqInc := trivial
  seqLe := fun _ h => by cases h

private theorem evictFifo_props (maxTotalBytes maxBlocks incomingLen : Nat)
    (bs : List RingBlock) (curTotal : Nat)
    (hsum : curTotal = sumBlockBytes bs)
    (hinc : StrictlyIncreasingSeq bs)
    (hpos : 1 ≤ maxBlocks)
    (hcap : incomingLen ≤ maxTotalBytes) :
    let (kept, evicted) := evictFifo maxTotalBytes maxBlocks incomingLen bs curTotal
    bs = evicted ++ kept ∧
    sumBlockBytes kept + incomingLen ≤ maxTotalBytes ∧
    kept.length < maxBlocks ∧
    StrictlyIncreasingSeq kept := by
  induction bs generalizing curTotal with
  | nil =>
    simp only [evictFifo, List.nil_append, sumBlockBytes, Nat.zero_add, List.length_nil]
    exact ⟨trivial, hcap, by omega, trivial⟩
  | cons b rest ih =>
    unfold evictFifo
    by_cases hcond : ((b :: rest).length ≥ maxBlocks || curTotal + incomingLen > maxTotalBytes) = true
    · simp only [hcond, ↓reduceIte]
      have hsum' : curTotal - b.bytes.length = sumBlockBytes rest := by
        simp [sumBlockBytes] at hsum; omega
      have hrec := ih (curTotal - b.bytes.length) hsum' (strictlyIncreasing_suffix hinc)
      rcases hrec with ⟨happ, htot, hlen, hsi⟩
      exact ⟨congrArg (b :: ·) happ, htot, hlen, hsi⟩
    · simp only [hcond, Bool.false_eq_true, ↓reduceIte]
      have hnot : ¬ ((b :: rest).length ≥ maxBlocks) ∧ ¬ (curTotal + incomingLen > maxTotalBytes) := by
        simp only [Bool.or_eq_true, decide_eq_true_eq, not_or] at hcond
        exact hcond
      exact ⟨rfl, by omega, by omega, hinc⟩

private theorem evictFifo_zero_of_fits (maxTotalBytes maxBlocks incomingLen : Nat)
    (bs : List RingBlock) (curTotal : Nat)
    (hcnt : bs.length < maxBlocks) (htot : curTotal + incomingLen ≤ maxTotalBytes) :
    evictFifo maxTotalBytes maxBlocks incomingLen bs curTotal = (bs, []) := by
  cases bs with
  | nil => rfl
  | cons b rest =>
    unfold evictFifo
    have hcond : ((b :: rest).length ≥ maxBlocks || curTotal + incomingLen > maxTotalBytes) = false := by
      simp only [Bool.or_eq_false_iff, decide_eq_false_iff_not]
      exact ⟨by omega, by omega⟩
    simp only [hcond, Bool.false_eq_true, ↓reduceIte]

private theorem evictFifo_excess_bound (maxTotalBytes maxBlocks incomingLen maxBlockBytes : Nat)
    (xs : List RingBlock) (ct : Nat)
    (hct : ct = sumBlockBytes xs)
    (hlen : xs.length < maxBlocks)
    (hby : ∀ x ∈ xs, x.bytes.length ≤ maxBlockBytes)
    (hgt : ct + incomingLen > maxTotalBytes) :
    sumBlockBytes (evictFifo maxTotalBytes maxBlocks incomingLen xs ct).2 <
      (ct + incomingLen - maxTotalBytes) + maxBlockBytes := by
  induction xs generalizing ct with
  | nil =>
    simp [sumBlockBytes] at hct
    subst hct
    simp [evictFifo, sumBlockBytes]
    omega
  | cons y ys ihy =>
    unfold evictFifo
    have hcondy : ((y :: ys).length ≥ maxBlocks || ct + incomingLen > maxTotalBytes) = true := by
      simp [hgt]
    simp only [hcondy, ↓reduceIte, sumBlockBytes]
    have hyle : y.bytes.length ≤ maxBlockBytes := hby y List.mem_cons_self
    have hsumy : ct - y.bytes.length = sumBlockBytes ys := by
      simp [sumBlockBytes] at hct; omega
    have hy_le_ct : y.bytes.length ≤ ct := by
      simp [sumBlockBytes] at hct; omega
    have hlen_ys : ys.length < maxBlocks := by
      simp only [List.length_cons] at hlen; omega
    by_cases hnext : ct - y.bytes.length + incomingLen > maxTotalBytes
    · have hsub := ihy (ct - y.bytes.length) hsumy hlen_ys
        (fun z hz => hby z (List.mem_cons_of_mem y hz)) hnext
      omega
    · have hfitsy : ct - y.bytes.length + incomingLen ≤ maxTotalBytes := by omega
      have hzy := evictFifo_zero_of_fits maxTotalBytes maxBlocks incomingLen ys
        (ct - y.bytes.length) hlen_ys hfitsy
      rw [hzy]
      simp only [sumBlockBytes, Nat.add_zero]
      omega

private theorem evictFifo_flood_bound (maxTotalBytes maxBlocks incomingLen maxBlockBytes : Nat)
    (bs : List RingBlock) (curTotal : Nat)
    (hsum : curTotal = sumBlockBytes bs)
    (hleTot : curTotal ≤ maxTotalBytes)
    (hcnt : bs.length < maxBlocks)
    (hblock : ∀ b ∈ bs, b.bytes.length ≤ maxBlockBytes) :
    let (_, evicted) := evictFifo maxTotalBytes maxBlocks incomingLen bs curTotal
    (evicted = [] ∨ sumBlockBytes evicted < incomingLen + maxBlockBytes) := by
  by_cases hgt : curTotal + incomingLen > maxTotalBytes
  · right
    have htight := evictFifo_excess_bound maxTotalBytes maxBlocks incomingLen maxBlockBytes
      bs curTotal hsum hcnt hblock hgt
    omega
  · left
    have hz := evictFifo_zero_of_fits maxTotalBytes maxBlocks incomingLen bs curTotal hcnt (by omega)
    rw [hz]

/-- **Law R-IV (`reel_dual_cap_budget_and_flood_isolation`)**:
For every well-formed ring `r` and sealed span `span`:
1. `pushRing r span` preserves full `RingWellFormed` (`totalBytes ≤ maxTotalBytes`,
   `blocks.length ≤ maxBlocks`, `∀ b ∈ blocks, b.bytes.length ≤ maxBlockBytes`, strictly
   increasing `seq`).
2. Sticky `degraded = true` is a strict no-op (`pushRing r span = (r, [])`).
3. **Flood isolation**: pushing a single flood span (`span.bytes.length > r.maxTotalBytes`)
   onto a non-degraded ring (`maxBlocks ≥ 1`, `maxBlockBytes ≤ maxTotalBytes`, non-ignorespace)
   stores a block of length `≤ maxBlockBytes` with `truncated = true`, evicts `0` bytes when
   `r.totalBytes + maxBlockBytes ≤ maxTotalBytes` and `r.blocks.length < maxBlocks`, and
   never evicts `≥ 2 * maxBlockBytes` from prior history when `r.blocks.length < maxBlocks`. -/
theorem reel_dual_cap_budget_and_flood_isolation (r : RingState) (span : SealedSpan)
    (hwf : RingWellFormed r) :
    let (r', evicted) := pushRing r span
    RingWellFormed r' ∧
    (r.degraded = true → pushRing r span = (r, [])) ∧
    (r.degraded = false →
      1 ≤ r.maxBlocks →
      r.maxBlockBytes ≤ r.maxTotalBytes →
      Collet.Index.startsWithSpaceOrEmpty span.cmd = false →
      r.maxTotalBytes < span.bytes.length →
      (∃ b, r'.blocks.getLast? = some b ∧ b.bytes.length ≤ r.maxBlockBytes ∧ b.truncated = true) ∧
      (r.blocks.length < r.maxBlocks →
        (r.totalBytes + r.maxBlockBytes ≤ r.maxTotalBytes → evicted = []) ∧
        (evicted = [] ∨ sumBlockBytes evicted < 2 * r.maxBlockBytes))) := by
  by_cases hskip : (r.degraded || r.maxBlocks == 0 || Collet.Index.startsWithSpaceOrEmpty span.cmd) = true
  · have heq : pushRing r span = (r, []) := by unfold pushRing; simp [hskip]
    rw [heq]
    refine ⟨hwf, fun _ => rfl, ?_⟩
    intro hnd hmb _ hign _
    have hm0 : (r.maxBlocks == 0) = false := beq_false_of_ne (by omega)
    simp [hnd, hm0, hign] at hskip
  · have hnd : r.degraded = false := by
      cases h : r.degraded <;> simp_all
    have hmb : 1 ≤ r.maxBlocks := by
      have : (r.maxBlocks == 0) = false := by
        cases h : (r.maxBlocks == 0) <;> simp_all
      have hne : r.maxBlocks ≠ 0 := by simpa using this
      omega
    have hign : Collet.Index.startsWithSpaceOrEmpty span.cmd = false := by
      cases h : Collet.Index.startsWithSpaceOrEmpty span.cmd <;> simp_all
    let effCap := min r.maxBlockBytes r.maxTotalBytes
    let capRes := capHeadTail effCap span.bytes
    have hcapLen : capRes.1.length ≤ effCap := (capHeadTail_sound effCap span.bytes).1
    have hcapLeBlock : capRes.1.length ≤ r.maxBlockBytes := Nat.le_trans hcapLen (Nat.min_le_left _ _)
    have hcapLeTotal : capRes.1.length ≤ r.maxTotalBytes := Nat.le_trans hcapLen (Nat.min_le_right _ _)
    have hev := evictFifo_props r.maxTotalBytes r.maxBlocks capRes.1.length r.blocks r.totalBytes
      hwf.totalEq hwf.seqInc hmb hcapLeTotal
    rcases hev with ⟨happ, hsumKept, hlenKept, hsiKept⟩
    let evPair := evictFifo r.maxTotalBytes r.maxBlocks capRes.1.length r.blocks r.totalBytes
    have hsumSplit : r.totalBytes = sumBlockBytes evPair.2 + sumBlockBytes evPair.1 := by
      rw [hwf.totalEq, happ, sumBlockBytes_append]
    have hkeptMem : ∀ b ∈ evPair.1, b ∈ r.blocks := by
      intro b hb
      rw [happ]
      exact List.mem_append_right _ hb
    unfold pushRing
    simp only [hskip, Bool.false_eq_true, ↓reduceIte]
    refine ⟨?_, fun hd => by rw [hnd] at hd; contradiction, ?_⟩
    · refine {
        totalEq := ?_
        totalLe := ?_
        countLe := ?_
        blockLe := ?_
        seqInc := ?_
        seqLe := ?_
      }
      · rw [sumBlockBytes_append]
        simp only [sumBlockBytes, Nat.add_zero]
        change r.totalBytes - sumBlockBytes evPair.2 + capRes.1.length =
          sumBlockBytes evPair.1 + capRes.1.length
        omega
      · change r.totalBytes - sumBlockBytes evPair.2 + capRes.1.length ≤ r.maxTotalBytes
        change sumBlockBytes evPair.1 + capRes.1.length ≤ r.maxTotalBytes at hsumKept
        omega
      · simp only [List.length_append, List.length_singleton]
        change evPair.1.length + 1 ≤ r.maxBlocks
        change evPair.1.length < r.maxBlocks at hlenKept
        omega
      · intro b hb
        rcases List.mem_append.mp hb with hk | hnew
        · exact hwf.blockLe b (hkeptMem b hk)
        · simp only [List.mem_singleton] at hnew
          subst hnew
          exact hcapLeBlock
      · apply strictlyIncreasing_append_singleton _ _ hsiKept
        intro b hb
        have hle := hwf.seqLe b (hkeptMem b hb)
        change b.seq < r.nextSeq + 1
        omega
      · intro b hb
        rcases List.mem_append.mp hb with hk | hnew
        · have hle := hwf.seqLe b (hkeptMem b hk)
          change b.seq ≤ r.nextSeq + 1
          omega
        · simp only [List.mem_singleton] at hnew
          subst hnew
          exact Nat.le_refl _
    · intro _ _ hblet _ hflood
      have heffEq : effCap = r.maxBlockBytes := Nat.min_eq_left hblet
      have hgt : effCap < span.bytes.length := by omega
      have hcapFlood := (capHeadTail_sound effCap span.bytes).2.2 hgt
      have htrunc : (span.truncated || capRes.2) = true := by
        have hc2 : capRes.2 = true := hcapFlood.2
        simp [hc2]
      refine ⟨⟨_, List.getLast?_concat, hcapLeBlock, htrunc⟩, ?_⟩
      intro hcntLt
      refine ⟨?_, ?_⟩
      · intro hfits
        have hz := evictFifo_zero_of_fits r.maxTotalBytes r.maxBlocks capRes.1.length r.blocks
          r.totalBytes hcntLt (by omega)
        exact congrArg Prod.snd hz
      · have hfb := evictFifo_flood_bound r.maxTotalBytes r.maxBlocks capRes.1.length
          r.maxBlockBytes r.blocks r.totalBytes hwf.totalEq hwf.totalLe hcntLt hwf.blockLe
        change evPair.2 = [] ∨ sumBlockBytes evPair.2 < capRes.1.length + r.maxBlockBytes at hfb
        change evPair.2 = [] ∨ sumBlockBytes evPair.2 < 2 * r.maxBlockBytes
        rcases hfb with hnil | hlt
        · left; exact hnil
        · right; omega

end Collet.Reel
