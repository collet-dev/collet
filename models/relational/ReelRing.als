/*
 * `reel`: blocks and payloads recorded from a terminal stream that others can write to.
 *
 * World:  docs/world-charter.md §4.3 (faithfulness, of the ring to the session). The adversary,
 *         hostile output, is actor (c) of §4.2, which the charter leaves out of scope for now.
 * Prose:  docs/rfcs/0013-reel-transcript-relay.md §2.2, §2.3, §5 (laws R-I and R-III, in part)
 * Code:   crates/collet-reel/src/segmenter.rs, bins/stride/src/cli_init.rs (nonce handling)
 *
 * Modelled: the PTY stream as a sequence of whole tokens, one per step. The shell writes an
 * `OSC 133;C` mark when a command starts and `133;D` when it ends. Everyone else with the
 * terminal (the command, a background job, a remote host) may write output, switch the alternate
 * screen, or write marks of their own at any time. `reel` sees the tokens, not who wrote them.
 * The asserts compare the ring with what the shell really ran.
 *
 * Premise of both asserts: `NonceIsSecret`. `LeakedNonceForgesASeal` shows that it is needed.
 *   - It holds against a remote host: the nonce does not cross `ssh`.
 *   - It does not hold against a local program of the same user. The shell unsets
 *     COLLET_REEL_NONCE, which hides it from child processes, but /proc/<pid>/environ keeps the
 *     shell's initial environment and the user can read it.
 *
 * Not modelled
 *   - Framing. Tokens here are atomic, so attacks below that level are OUTSIDE this model, and no
 *     Lean law covers them either: the nonce law assumes that the parser is not inside a string
 *     when a mark arrives. In the code an unterminated `ESC ]` from any writer makes the parser
 *     read the shell's next mark as the body of that string. The mark is lost, no nonce needed.
 *   - How the shell decides that a command was typed with a space (`Spaced` is given here). The
 *     code drops a block when the history number did not advance, which under
 *     HISTCONTROL=ignoredups also drops a command repeated at once.
 *   - That a writer who leaves the alternate screen on empties every later block. The
 *     specification below accepts that.
 *   - Prompt marks `133;A/B`, nested shells, truncation, eviction and secret redaction. That only
 *     the holder of the PTY master sees another process's output is a definition of PTYs.
 *
 * A bounded check, not a proof: the scopes are at the commands.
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

// PREMISE: no mark but the shell's carries the session nonce. True of a remote host. Not true of a
// local program of the same user that looks for the nonce (see the header).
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
//
// Both hold only under `NonceIsSecret` and for marks that arrive whole. With that premise the
// recorder accepts exactly the shell's marks, so its label follows the shell by definition. What
// the asserts test is the rest: when a block is sealed and what its payload is.
// ---------------------------------------------------------------------------

pred fullScreen { (AltOff not in wire) since (AltOn in wire) }

// The ring holds a block for exactly the finished commands that are not `Spaced`.
assert RI_BlocksAreTheCommandsTheShellRan {
  NonceIsSecret implies always all c: Cmd |
    c in Reel.sealed iff (c not in Spaced and c != Shell.running and once c = Shell.running)
}

// A block holds exactly the output written while its command ran, outside the full screen, and
// nothing is kept for a command without a block.
assert RIII_PayloadIsTheOutputOfThatCommand {
  NonceIsSecret implies always all c: Cmd, x: Chunk |
    x in Reel.ring[c] iff
      (c in Reel.sealed and once (x in wire and c = Shell.running and not before fullScreen))
}

// Nine states: two complete commands with output, and two tokens of the adversary. Exactly
// nine also cover every shorter run, whose loop can be unrolled to that length.
check RI_BlocksAreTheCommandsTheShellRan for 3 but 2 Nonce, 9 Token, 3 Start, 2 End, 2 Chunk, 9 .. 9 steps expect 0
check RIII_PayloadIsTheOutputOfThatCommand for 3 but 2 Nonce, 9 Token, 3 Start, 2 End, 2 Chunk, 9 .. 9 steps expect 0

// ---------------------------------------------------------------------------
// Witnesses
// ---------------------------------------------------------------------------

run TwoCommandsRecorded {
  NonceIsSecret
  eventually some disj c, d: Reel.sealed | some Reel.ring[c] and some Reel.ring[d]
} for 3 but 2 Nonce, 9 Token, 3 Start, 2 End, 2 Chunk, 9 steps expect 1

// Attack refused: while a command runs, a writer without the nonce forges an end and a start, and then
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

// LIMIT: a writer that has the nonce seals the running command.
run LeakedNonceForgesASeal {
  not NonceIsSecret
  eventually some Reel.sealed & Shell.running
} for 3 but 2 Nonce, 9 Token, 3 Start, 2 End, 2 Chunk, 9 steps expect 1
