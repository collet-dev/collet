/*
 * Reified effects (C5) and race-free `pidfd` signalling (`gauge signal`).
 *
 * Prose:  docs/terminal-basis.md §1 (C5), docs/rfcs/0002-gauge-process-observatory.md §2.7
 * Code:   bins/gauge/src/pidfd.rs (`send_one_verified`, `fanout_verified`)
 *
 * Modelled
 *   - An H surface confirms a batch of effects. An M morphism consumes them one at a time:
 *     `git apply --cached` for a patch, the four syscall phases of `send_one_verified`
 *     (pidfd_open, read stat, read fdinfo + verify, pidfd_send_signal) for a signal.
 *     A batch of several signal effects is the fan-out over marked rows or a process group.
 *   - The adversary is the kernel's process table. In EVERY step, including the steps in which
 *     the driver makes a syscall, any set of processes may exit and any set of new processes
 *     may start, reusing freed PIDs at once. The initial process table is arbitrary.
 *   - Emission stands for the snapshot row the user confirmed, so staleness of the snapshot is
 *     covered by turnover between emission and `pidfd_open`.
 *
 * Assumption, named once: `StartTicksIdentifyLifetime`. It is a premise of the two asserts that
 * need it, not a fact. `SameTickReuseDefeatsTheProtocol` shows that it is needed: when a PID is
 * reused within one USER_HZ tick before `pidfd_open`, the impostor is signalled although all
 * checks pass.
 *
 * Not modelled: the guarded `cgroup.kill` path, permission and I/O errors, unparsable `stat`
 * text, zombies (a process is live until reaped), liveness (that a driver run ends), and the
 * view state of the TUI. Bounded check, not a proof: see the scopes at the commands.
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

sig Patch {}

abstract sig Effect {}
sig PatchEffect extends Effect { patch: one Patch }
// `ProcessRef(pid, start_ticks)`: all that the machine plane knows about the target.
sig SignalEffect extends Effect { refPid: one Pid, refTicks: one Ticks }

pred names[e: SignalEffect, p: Proc] {
  e.refPid = p.pid and e.refTicks = p.birth
}

// ASSUMPTION: no PID is reused within the tick in which its previous holder started.
pred StartTicksIdentifyLifetime {
  all disj p, q: Proc | p.pid = q.pid implies p.birth != q.birth
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

var sig live in Proc {}           // kernel process table
var sig staged in Patch {}        // git index
var sig pending in Effect {}      // effects emitted by H and not yet consumed by M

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

fun emitted: set Effect { pending' - pending }
fun consumed: set Effect { pending - pending' }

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

// H plane: the user confirms a batch of effects, or nothing (then only the process table
// moves). Every signal effect names a process of the snapshot.
pred hEmit {
  pending in pending'
  all e: emitted & SignalEffect | some p: live | names[e, p]
  staged' = staged
  noVerdict
  driverUnchanged
}

// M plane: `git apply --cached`.
pred mApplyPatch[e: PatchEffect] {
  e in pending
  pending' = pending - e
  staged' = staged + e.patch
  noVerdict
  driverUnchanged
}

// Every abort path: report `Gone`, deliver nothing.
pred refuse[e: SignalEffect] {
  gone' = e
  no hit'
  Driver.phase' = Idle
  staged' = staged
}

// Phase 1: pidfd_open(pid).
pred mOpen[e: SignalEffect] {
  Driver.phase = Idle
  e in pending
  pending' = pending - e
  some p: at[e.refPid] | Driver.fd' = p
  Driver.target' = e
  Driver.phase' = Opened
  staged' = staged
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
  staged' = staged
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
  staged' = staged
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
  staged' = staged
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
    hEmit
    or (some e: PatchEffect | mApplyPatch[e])
    or (some e: SignalEffect | mOpen[e] or mOpenFails[e])
    or mReadStat or mReadStatFails
    or mVerify or mVerifyFails
    or mSend or mSendFails
  )
}

// ---------------------------------------------------------------------------
// Properties, over the index, the process table, the outbox and the verdicts only
// ---------------------------------------------------------------------------

// C5: state changes only by consuming an effect. The index changes only by the patch of an
// effect consumed in the same step. Every verdict, delivery included, uses up a consumed
// signal effect of its own: one effect never yields two deliveries, and a `Gone` names the
// effect consumed. That the process reached is the right one is the next assert.
assert C5_EveryMutationConsumesItsOwnEffect {
  always (
    (staged' != staged implies some e: consumed & PatchEffect | staged' = staged + e.patch)
    and
    (some hit' implies (no hit + gone) since (some consumed & SignalEffect))
    and
    (all e: gone' | (no hit + gone) since (e in consumed))
  )
}

// A signalled process was live when an effect naming it was emitted and has been live ever
// since: it is the process the user saw, never one that took over its PID.
assert DeliveryReachesOnlyTheProcessTheUserSaw {
  StartTicksIdentifyLifetime implies always all p: hit' |
    (p in live) since (p in live and some e: emitted & SignalEffect | names[e, p])
}

// `Gone` is true: when it is reported, the named process no longer exists.
assert GoneIsReportedOnlyForDeadTargets {
  StartTicksIdentifyLifetime implies always all e: gone' | no p: live | names[e, p]
}

// Fan-out accounting: the driver never drops a consumed effect. No second signal effect is
// consumed before the first one has its verdict (`sent_count + gone_count` = members).
assert NoConsumedEffectIsDropped {
  always ((some consumed & SignalEffect and no hit' + gone') implies
    after ((some hit' + gone') releases (no consumed & SignalEffect)))
}

// Two full deliveries with a confirmation before each take 11 states. Exactly 12 states also
// cover every shorter run: a run can always be padded with confirmations of nothing.
check C5_EveryMutationConsumesItsOwnEffect for 3 but 4 Proc, 4 Ticks, 12 .. 12 steps expect 0
check DeliveryReachesOnlyTheProcessTheUserSaw for 3 but 4 Proc, 4 Ticks, 12 .. 12 steps expect 0
check GoneIsReportedOnlyForDeadTargets for 3 but 4 Proc, 4 Ticks, 12 .. 12 steps expect 0
check NoConsumedEffectIsDropped for 3 but 4 Proc, 4 Ticks, 12 .. 12 steps expect 0

// ---------------------------------------------------------------------------
// Witnesses
// ---------------------------------------------------------------------------

// One confirmation, two deliveries to two processes, and a staged patch.
run FanOutDeliversTwiceAndStagesAPatch {
  StartTicksIdentifyLifetime
  some disj p, q: Proc, d, e: SignalEffect {
    names[d, p] and names[e, q]
    emitted = d + e
    eventually (hit' = p and after eventually hit' = q)
    always emitted in PatchEffect + d + e
  }
  eventually staged' != staged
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

// LIMIT of the protocol: without the assumption an impostor is signalled, all checks passing.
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
