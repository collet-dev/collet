/*
 * `gauge signal`: which process a pidfd-verified signal reaches.
 *
 * World:  docs/world-charter.md §4.2 (safety, outcome "the wrong process signalled", actor (a):
 *         kernel and time). This covers the pidfd path only and is not tied to the binary.
 * Prose:  docs/rfcs/0002-gauge-process-observatory.md §2.7
 * Code:   bins/gauge/src/pidfd.rs (`send_one_verified`; `fanout_verified` in part, see below)
 *
 * Modelled
 *   - A confirmed batch of signal effects, consumed one at a time through the four syscall
 *     phases of `send_one_verified`: pidfd_open, read stat, read fdinfo + verify,
 *     pidfd_send_signal. A batch of several is the fan-out over marked rows or a process group.
 *   - The adversary is the kernel's process table. In EVERY step, including the steps in which
 *     the driver makes a syscall, any set of processes may exit and any set of new processes
 *     may start, reusing freed PIDs at once. The initial process table is arbitrary.
 *
 * Premises. The first two are premises of the asserts that need them, and a run shows what
 * happens without each. The third is built into the state.
 *   1. `StartTicksIdentifyLifetime`: no PID is reused within the clock tick in which its
 *      previous holder started.
 *   2. `RefsNameLiveProcesses`: each confirmed (pid, start_ticks) was read from a process that
 *      was live at that moment. True of a snapshot row in the TUI. Not guaranteed on
 *      `gauge signal --stdin-jsonl` or `--start-ticks`, where the caller supplies the pair.
 *   3. A pidfd never retargets: `Driver.fd` is one process lifetime.
 *
 * Not modelled
 *   - C5. That confirming changes nothing is how `confirm` is written here, not a result; the
 *     reducer behind it is not in the model, and neither is the staging of patches.
 *   - How a fan-out ends. In the code an I/O or "unsupported" error stops the remaining members
 *     and loses the counts so far, and a member refused for permission is not counted
 *     (`fanout_verified`). Here every member gets `Sent` or `Gone`, or is never consumed.
 *   - `Gone` for a live process when its `stat` or fdinfo text cannot be parsed.
 *   - The `cgroup.kill` path, which checks no identity; threads, whose IDs share the PID space;
 *     zombies (a process is live until reaped); and liveness (that a batch is ever finished).
 *
 * A bounded check, not a proof: the scopes are at the commands.
 */
module PidfdSignal

// ---------------------------------------------------------------------------
// Processes and effects
// ---------------------------------------------------------------------------

sig Pid {}
sig Ticks {}

// One process lifetime. Two lifetimes may share a PID.
sig Proc {
  pid: one Pid,
  birth: one Ticks       // `start_ticks`, field 22 of /proc/<pid>/stat
}

// A confirmed `ProcessRef(pid, start_ticks)`: all that the driver knows about the target.
sig SignalEffect { refPid: one Pid, refTicks: one Ticks }

pred names[e: SignalEffect, p: Proc] {
  e.refPid = p.pid and e.refTicks = p.birth
}

// PREMISE 1.
pred StartTicksIdentifyLifetime {
  all disj p, q: Proc | p.pid = q.pid implies p.birth != q.birth
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

var sig live in Proc {}           // kernel process table
var sig pending in SignalEffect {} // confirmed and not yet consumed by the driver

// Events of the step that led to this state (meaningless in the first state).
var lone sig hit in Proc {}            // process that received a signal (`Sent`)
var lone sig gone in SignalEffect {}   // effect reported as `Gone`

enum Phase { Idle, Opened, StatRead, Verified }

// Local variables of `send_one_verified`. Outside the phases that read them they are left
// unconstrained, so no result may depend on a value left over from an earlier run.
one sig Driver {
  var phase: one Phase,
  var target: lone SignalEffect,
  var fd: lone Proc,            // what the pidfd is bound to; it never retargets
  var seen: lone Ticks          // start_ticks read from /proc/<pid>/stat
}

fun at[x: Pid]: set Proc { live & pid.x }

fun emitted: set SignalEffect { pending' - pending }
fun consumed: set SignalEffect { pending - pending' }

// PREMISE 2.
pred RefsNameLiveProcesses {
  always all e: emitted | some p: live | names[e, p]
}

// ---------------------------------------------------------------------------
// The adversary: process turnover, in every step
// ---------------------------------------------------------------------------

fact ProcessTable {
  always all disj p, q: live | p.pid != q.pid
  always all p: live' - live | historically p not in live
}

// ---------------------------------------------------------------------------
// Steps
// ---------------------------------------------------------------------------

pred noVerdict {
  no hit'
  no gone'
}

pred driverUnchanged {
  Driver.phase' = Driver.phase
  Driver.target' = Driver.target
  Driver.fd' = Driver.fd
  Driver.seen' = Driver.seen
}

// The user confirms a batch of effects, or nothing (then only the process table moves).
pred confirm {
  pending in pending'
  noVerdict
  driverUnchanged
}

// Every abort path: report `Gone`, deliver nothing.
pred refuse[e: SignalEffect] {
  gone' = e
  no hit'
  Driver.phase' = Idle
}

// Phase 1: pidfd_open(pid).
pred mOpen[e: SignalEffect] {
  Driver.phase = Idle
  e in pending
  pending' = pending - e
  some p: at[e.refPid] | Driver.fd' = p
  Driver.target' = e
  Driver.phase' = Opened
  noVerdict
}
pred mOpenFails[e: SignalEffect] {
  Driver.phase = Idle
  e in pending
  pending' = pending - e
  no at[e.refPid]
  refuse[e]
}

// Phase 2: read start_ticks from /proc/<pid>/stat.
pred mReadStat {
  Driver.phase = Opened
  some p: at[Driver.target.refPid] | Driver.seen' = p.birth
  Driver.fd' = Driver.fd
  Driver.target' = Driver.target
  Driver.phase' = StatRead
  pending' = pending
  noVerdict
}
pred mReadStatFails {
  Driver.phase = Opened
  no at[Driver.target.refPid]
  pending' = pending
  refuse[Driver.target]
}

// Phase 3: read /proc/self/fdinfo/<fd> and run `verify_signal_target`.
pred mVerify {
  Driver.phase = StatRead
  Driver.seen = Driver.target.refTicks
  Driver.fd in live                       // fdinfo reports `Pid: -1` once the process is reaped
  Driver.fd' = Driver.fd
  Driver.target' = Driver.target
  Driver.phase' = Verified
  pending' = pending
  noVerdict
}
pred mVerifyFails {
  Driver.phase = StatRead
  Driver.seen != Driver.target.refTicks or Driver.fd not in live
  pending' = pending
  refuse[Driver.target]
}

// Phase 4: pidfd_send_signal(fd). The kernel answers ESRCH when the process is gone.
pred mSend {
  Driver.phase = Verified
  Driver.fd in live
  hit' = Driver.fd
  no gone'
  Driver.phase' = Idle
  pending' = pending
}
pred mSendFails {
  Driver.phase = Verified
  Driver.fd not in live
  pending' = pending
  refuse[Driver.target]
}

fact Traces {
  no pending
  Driver.phase = Idle
  always (
    confirm
    or (some e: SignalEffect | mOpen[e] or mOpenFails[e])
    or mReadStat or mReadStatFails
    or mVerify or mVerifyFails
    or mSend or mSendFails
  )
}

// ---------------------------------------------------------------------------
// Properties, over the process table, the outbox and the verdicts only
// ---------------------------------------------------------------------------

// Each verdict is about the effect consumed for it: since that effect was consumed there was
// no other verdict, and the signalled process is the one it names. Needs neither premise.
assert VerdictIsForTheEffectConsumed {
  always {
    all p: hit' | (no hit + gone) since (some e: consumed | names[e, p])
    all e: gone' | (no hit + gone) since (e in consumed)
  }
}

// A signalled process was live when an effect naming it was confirmed and has been live ever
// since: it is a process the user saw, never one that took over its PID.
assert DeliveryReachesOnlyAProcessTheUserSaw {
  (StartTicksIdentifyLifetime and RefsNameLiveProcesses) implies always all p: hit' |
    (p in live) since (p in live and some e: emitted | names[e, p])
}

// When `Gone` is reported, the named process no longer exists.
assert GoneIsReportedOnlyForDeadTargets {
  (StartTicksIdentifyLifetime and RefsNameLiveProcesses) implies always all e: gone' |
    no p: live | names[e, p]
}

// The driver serves one effect at a time: after consuming one it consumes no other until the
// first has its verdict. This does not say that every confirmed effect is consumed.
assert OneEffectInServiceAtATime {
  always ((some consumed and no hit' + gone') implies
    after ((some hit' + gone') releases (no consumed)))
}

// Two full deliveries with a confirmation before each take 11 states. Exactly 12 states also
// cover every shorter run, whose loop can be unrolled to that length.
check VerdictIsForTheEffectConsumed for 3 but 4 Proc, 4 Ticks, 12 .. 12 steps expect 0
check DeliveryReachesOnlyAProcessTheUserSaw for 3 but 4 Proc, 4 Ticks, 12 .. 12 steps expect 0
check GoneIsReportedOnlyForDeadTargets for 3 but 4 Proc, 4 Ticks, 12 .. 12 steps expect 0
check OneEffectInServiceAtATime for 3 but 4 Proc, 4 Ticks, 12 .. 12 steps expect 0

// ---------------------------------------------------------------------------
// Witnesses
// ---------------------------------------------------------------------------

// One confirmation and two deliveries to two processes.
run FanOutDeliversTwice {
  StartTicksIdentifyLifetime
  some disj p, q: Proc, d, e: SignalEffect {
    names[d, p] and names[e, q]
    emitted = d + e
    eventually (hit' = p and after eventually hit' = q)
    always emitted in d + e
  }
} for 3 but 4 Proc, 4 Ticks, 12 steps expect 1

// Attack refused: `victim` is the confirmed target of e, `impostor` takes its PID.
pred attackRefused[e: SignalEffect, victim, impostor: Proc] {
  StartTicksIdentifyLifetime
  names[e, victim]
  impostor.pid = victim.pid
  victim in live
  emitted = e
  eventually gone' = e
  always no hit'
}

run Attack_RecycledBeforeOpen {
  some e: SignalEffect, v, i: Proc {
    attackRefused[e, v, i]
    eventually (mOpen[e] and i in live and Driver.fd' = i)
  }
} for 3 but 4 Proc, 4 Ticks, 12 steps expect 1

run Attack_RecycledBetweenOpenAndStat {
  some e: SignalEffect, v, i: Proc {
    attackRefused[e, v, i]
    eventually (mOpen[e] and v in live and after (mReadStat and i in live))
  }
} for 3 but 4 Proc, 4 Ticks, 12 steps expect 1

run Attack_RecycledBetweenStatAndFdinfo {
  some e: SignalEffect, v, i: Proc {
    attackRefused[e, v, i]
    eventually (mReadStat and v in live and after (mVerifyFails and i in live))
  }
} for 3 but 4 Proc, 4 Ticks, 12 steps expect 1

run Attack_RecycledBetweenFdinfoAndSend {
  some e: SignalEffect, v, i: Proc {
    attackRefused[e, v, i]
    eventually (mVerify and v in live and after (mSendFails and i in live))
  }
} for 3 but 4 Proc, 4 Ticks, 12 steps expect 1

// A PID recycled twice while one effect is in flight.
run Attack_RecycledTwice {
  some e: SignalEffect, v, i: Proc, j: Proc - i {
    attackRefused[e, v, i]
    j.pid = v.pid
    eventually (i in live and eventually (j in live and Driver.phase != Idle))
  }
} for 3 but 4 Proc, 4 Ticks, 12 steps expect 1

// LIMIT: without premise 1 an impostor is signalled, all checks passing.
run SameTickReuseDefeatsTheProtocol {
  some e: SignalEffect, disj v, i: Proc {
    names[e, v]
    names[e, i]
    v in live
    i not in live
    emitted = e
    eventually (mVerify and after hit' = i)
  }
} for 3 but 4 Proc, 4 Ticks, 12 steps expect 1

// LIMIT: without premise 2 the pair may name nobody yet, and reach a process that starts later.
run RefFromACallerReachesALaterProcess {
  StartTicksIdentifyLifetime
  some e: SignalEffect, p: Proc {
    names[e, p]
    emitted = e
    p not in live
    eventually hit' = p
  }
} for 3 but 4 Proc, 4 Ticks, 12 steps expect 1
