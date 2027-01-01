/*
 * Block recording by `reel` from a terminal stream that others can write to (Laws R-I, R-III).
 *
 * Prose:  docs/rfcs/0013-reel-transcript-relay.md §2.2, §2.3, §5
 * Code:   crates/collet-reel/src/segmenter.rs, bins/stride/src/cli_init.rs (nonce handling)
 *
 * Modelled: the PTY stream, one token per step. The shell writes an `OSC 133;C` mark when a
 * command starts and `133;D` when it ends. Everyone else with the terminal (the command, a
 * background job, a remote `ssh` host) may write output, switch the alternate screen, or write
 * marks of their own at any time. `reel` sees only the tokens, not who wrote them.
 * The asserts compare the ring with what the shell really ran.
 *
 * Assumption, named once: `NonceIsSecret`. It is a premise of the asserts, not a fact.
 * `LeakedNonceForgesASeal` shows that it is needed. The code supports it by unsetting
 * COLLET_REEL_NONCE in the shell, and RFC-0013 accepts a same-UID reader as a risk.
 *
 * Not modelled: the claim that only the holder of the PTY master sees another process's output
 * (that is a definition of Linux PTYs; see the position table in ColletBasis.als), prompt marks
 * `133;A/B`, nested shells, byte-level escape parsing and chunking (R-II, Lean), truncation and
 * eviction (R-IV, Lean), and secret redaction. Bounded check, not a proof.
 */
module ReelRing

sig Nonce {}
one sig Session { nonce: one Nonce }

// One command line run by the shell. `Spaced` begins with a space (`ignorespace`).
sig Cmd {}
sig Spaced in Cmd {}

abstract sig Token {}
sig Chunk extends Token {}                          // output bytes
abstract sig Mark extends Token { key: one Nonce }
sig Start extends Mark { cmd: one Cmd }             // OSC 133;C;nonce=..;cmd=..
sig End extends Mark {}                             // OSC 133;D;<exit>;nonce=..
one sig AltOn, AltOff extends Token {}              // CSI ? 1049 h / l

sig Genuine in Mark {}                              // written by the shell, not by others

// ASSUMPTION: nobody but the shell can write the session nonce.
pred NonceIsSecret {
  all m: Mark - Genuine | m.key != Session.nonce
}

var lone sig wire in Token {}                       // the token read in this step

one sig Shell { var running: lone Cmd }

one sig Reel {
  var recording: lone Cmd,                          // label of the block being recorded
  var alt: lone AltOn,                              // alternate screen active
  var buffer: set Chunk,
  var sealed: set Cmd,                              // blocks in the ring, by command
  var ring: Cmd -> Chunk                            // and their payload
}

// ---------------------------------------------------------------------------
// The shell
// ---------------------------------------------------------------------------

fact ShellProtocol {
  no Shell.running
  all m: Genuine | m.key = Session.nonce
  always {
    all m: wire & Genuine & Start {
      no Shell.running
      historically Shell.running != m.cmd           // a Cmd is one run, not one command text
      Shell.running' = m.cmd
    }
    some wire & Genuine & End implies no Shell.running'
    no wire & Genuine implies Shell.running' = Shell.running
  }
}

// ---------------------------------------------------------------------------
// The recorder: a function of its state and the token
// ---------------------------------------------------------------------------

fun accepted: set Mark { { m: wire & Mark | m.key = Session.nonce } }

pred ringUnchanged {
  Reel.sealed' = Reel.sealed
  Reel.ring' = Reel.ring
}

pred openBlock {
  Reel.recording' = (accepted & Start).cmd
  no Reel.buffer'
  Reel.alt' = Reel.alt
  ringUnchanged
}

pred sealBlock {
  no Reel.recording'
  Reel.alt' = Reel.alt
  Reel.sealed' = Reel.sealed + (Reel.recording - Spaced)
  Reel.ring' = Reel.ring + (Reel.recording - Spaced) -> Reel.buffer
}

pred record {
  some Reel.alt implies Reel.buffer' = Reel.buffer
  no Reel.alt implies Reel.buffer' = Reel.buffer + (wire & Chunk)
  Reel.recording' = Reel.recording
  Reel.alt' = Reel.alt
  ringUnchanged
}

pred switchScreen {
  Reel.alt' = wire & AltOn
  Reel.recording' = Reel.recording
  Reel.buffer' = Reel.buffer
  ringUnchanged
}

fact Recorder {
  no Reel.recording
  no Reel.alt
  no Reel.sealed
  no Reel.ring
  always {
    some accepted & Start implies openBlock
    some accepted & End implies sealBlock
    some wire & (AltOn + AltOff) implies switchScreen
    no accepted + (wire & (AltOn + AltOff)) implies record   // output, forged marks, silence
  }
}

// ---------------------------------------------------------------------------
// Properties: the ring against the history of the shell and the stream
// ---------------------------------------------------------------------------

pred fullScreen { (AltOff not in wire) since (AltOn in wire) }

// The ring holds a block for exactly the finished commands that were not typed with a space.
assert RI_BlocksAreTheCommandsTheShellRan {
  NonceIsSecret implies always all c: Cmd |
    c in Reel.sealed iff (c not in Spaced and c != Shell.running and once c = Shell.running)
}

// A block holds exactly the output written while its command ran, outside the full screen.
assert RIII_PayloadIsTheOutputOfThatCommand {
  NonceIsSecret implies always all c: Reel.sealed, x: Chunk |
    x in Reel.ring[c] iff once (x in wire and c = Shell.running and not before fullScreen)
}

// Nine states: two complete commands with output, and two tokens of the adversary. Exactly
// nine also cover every shorter run, which can be padded with silence.
check RI_BlocksAreTheCommandsTheShellRan for 3 but 2 Nonce, 9 Token, 3 Start, 2 End, 2 Chunk, 9 .. 9 steps expect 0
check RIII_PayloadIsTheOutputOfThatCommand for 3 but 2 Nonce, 9 Token, 3 Start, 2 End, 2 Chunk, 9 .. 9 steps expect 0

// ---------------------------------------------------------------------------
// Witnesses
// ---------------------------------------------------------------------------

run TwoCommandsRecorded {
  NonceIsSecret
  eventually some disj c, d: Reel.sealed | some Reel.ring[c] and some Reel.ring[d]
} for 3 but 2 Nonce, 9 Token, 3 Start, 2 End, 2 Chunk, 9 steps expect 1

// Attack refused: while a command runs, a remote host forges an end and a start, and then
// writes more. The output stays in the one block of the real command.
run Attack_ForgedMarksDuringACommand {
  NonceIsSecret
  some c: Cmd, disj x, y: Chunk, e: End - Genuine, s: Start - Genuine {
    s.cmd != c
    eventually (c = Shell.running and x in wire and after (e in wire and
      after (s in wire and after (y in wire))))
    eventually (Reel.sealed = c and Reel.ring[c] = x + y)
  }
} for 3 but 2 Nonce, 9 Token, 3 Start, 2 End, 2 Chunk, 9 steps expect 1

// Attack refused: a forged start and end at the prompt add no block.
run Attack_ForgedBlockAtThePrompt {
  NonceIsSecret
  no Genuine
  some s: Start, e: End, x: Chunk |
    eventually (s in wire and after (x in wire and after (e in wire and after no Reel.sealed)))
} for 3 but 2 Nonce, 9 Token, 3 Start, 2 End, 2 Chunk, 9 steps expect 1

run FullScreenAndSpacedOutputIsNotKept {
  NonceIsSecret
  some c: Cmd - Spaced, d: Spaced, disj x, y, z: Chunk {
    eventually (c = Shell.running and x in wire and some Reel.alt)
    eventually (c = Shell.running and y in wire and no Reel.alt)
    eventually (d = Shell.running and z in wire)
    eventually (Reel.sealed = c and Reel.ring[c] = y and once d = Shell.running and no Shell.running)
  }
} for 3 but 2 Nonce, 10 Token, 3 Start, 2 End, 3 Chunk, 12 steps expect 1

// LIMIT of the protocol: with a leaked nonce a forged end seals the running command.
run LeakedNonceForgesASeal {
  not NonceIsSecret
  eventually some Reel.sealed & Shell.running
} for 3 but 2 Nonce, 9 Token, 3 Start, 2 End, 2 Chunk, 9 steps expect 1
