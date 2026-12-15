// @relation(SPH-PROC-014, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The invariant of the kernel state, which the contracts of the step phases keep (SPH-PROC-014).
//!
//! The contracts state each phase in terms of this invariant, so that a harness can replace a
//! phase by its contract and the model checker does not expand the whole step at once.

use crate::config::Config;
use crate::event::{EventKind, HaltReason, Outcome};
use crate::kernel::Kernel;
use crate::period::PeriodState;
use crate::state::Waits;
use hs_sophron_task::{DeviceId, MAX_PAYLOAD, TaskIndex};

/// The largest interrupt count of the proof scope.
pub const IRQS: u8 = 1;

/// Tells whether the kernel state obeys the invariant:
///
/// - the configuration has one task or more, not more than the capacity, and no task may send
///   outside the configuration;
/// - each task of the configuration is in exactly one wait state, and a task outside the
///   configuration is in none;
/// - `accepting` is a subset of `receiving`;
/// - the running task is a task of the configuration that is not stopped, or no task runs;
/// - only a task of the configuration has a `queued` or a `serving` mask that is not empty;
/// - a task in a `queued` or a `serving` mask is in the mask of the receiver of its request;
/// - each request length and reply capacity fits in one payload;
/// - a transfer names tasks of the configuration and fits in one payload.
///
/// The harnesses use at most [`IRQS`] interrupts, so the invariant holds that bound too. Each
/// contract that requires the invariant is therefore proved for the scope of the harnesses.
pub fn holds<const N: usize>(kernel: &Kernel<N>) -> bool {
    kernel.config.irq_count <= IRQS
        && config_holds(&kernel.config)
        && waits_hold(kernel)
        && running_holds(kernel)
        && peers_hold(kernel)
        && payloads_hold(kernel)
        && transfer_holds(kernel)
}

/// Tells whether each bit of `before` is set in `after`.
pub fn includes(after: u32, before: u32) -> bool {
    after & before == before
}

// The predicates use index loops over the full capacity `N`, and not iterator adapters over a
// symbolic count: the model checker then unrolls each loop `N` times and creates little code.

fn config_holds<const N: usize>(config: &Config<N>) -> bool {
    let count = usize::from(config.task_count);
    if count == 0 || count > Config::<N>::CAPACITY {
        return false;
    }
    let table = config.task_mask();
    let mut sends_inside = true;
    for index in 0..N {
        let outside = config.tasks[index].send_mask & !table != 0;
        sends_inside &= index >= count || !outside;
    }
    sends_inside
}

fn waits_hold<const N: usize>(kernel: &Kernel<N>) -> bool {
    let waits = &kernel.waits;
    let count = usize::from(kernel.config.task_count);
    let mut seen = waits.runnable | waits.receiving | waits.stopped;
    let mut disjoint = waits.runnable & waits.receiving == 0
        && waits.runnable & waits.stopped == 0
        && waits.receiving & waits.stopped == 0;
    for receiver in 0..N {
        let queue = waits.queued[receiver];
        let set = waits.serving[receiver];
        let empty = queue == 0 && set == 0;
        disjoint &= seen & queue == 0 && seen & set == 0 && queue & set == 0;
        disjoint &= empty || receiver < count;
        seen |= queue | set;
    }
    disjoint && seen == kernel.config.task_mask() && includes(waits.receiving, waits.accepting)
}

/// Tells whether the running task is a task of the configuration that is not stopped, or no task
/// runs.
fn running_holds<const N: usize>(kernel: &Kernel<N>) -> bool {
    let Some(running) = kernel.running else {
        return true;
    };
    running.0 < kernel.config.task_count && kernel.waits.stopped & running.bit() == 0
}

fn peers_hold<const N: usize>(kernel: &Kernel<N>) -> bool {
    let waits = &kernel.waits;
    let mut waiting: hs_sophron_task::TaskMask = 0;
    for receiver in 0..N {
        waiting |= waits.queued[receiver] | waits.serving[receiver];
    }
    let mut at_peers = true;
    for index in 0..N {
        let bit = 1u32 << index;
        let peer = kernel.tasks[index].outgoing.to;
        let at_peer = (waits.queued_to(peer) | waits.served_by(peer)) & bit != 0;
        at_peers &= waiting & bit == 0 || at_peer;
    }
    at_peers
}

fn payloads_hold<const N: usize>(kernel: &Kernel<N>) -> bool {
    let mut fit = true;
    for index in 0..N {
        let outgoing = kernel.tasks[index].outgoing;
        fit &= usize::from(outgoing.len) <= MAX_PAYLOAD;
        fit &= usize::from(outgoing.reply_capacity) <= MAX_PAYLOAD;
    }
    fit
}

fn transfer_holds<const N: usize>(kernel: &Kernel<N>) -> bool {
    let Some(transfer) = kernel.transfer else {
        return true;
    };
    let count = kernel.config.task_count;
    transfer.from.0 < count && transfer.to.0 < count && usize::from(transfer.len) <= MAX_PAYLOAD
}

/// Tells whether a completion of `task` made it runnable, kept every runnable task runnable, and
/// stopped no task.
pub fn completed<const N: usize>(kernel: &Kernel<N>, before: &Waits<N>, task: TaskIndex) -> bool {
    let waits = &kernel.waits;
    let outside = task.0 >= kernel.config.task_count;
    let runnable = outside || waits.runnable & task.bit() != 0;
    let stopped_kept = waits.stopped == before.stopped & !task.bit();
    runnable && stopped_kept && includes(waits.runnable, before.runnable)
}

/// Tells whether a phase kept every runnable task runnable, and did not change the stopped tasks.
pub fn progressed<const N: usize>(kernel: &Kernel<N>, before: &Waits<N>) -> bool {
    let waits = &kernel.waits;
    includes(waits.runnable, before.runnable) && waits.stopped == before.stopped
}

/// Tells whether a stop left `task` stopped and not running, and kept every stopped task stopped.
pub fn stopped<const N: usize>(kernel: &Kernel<N>, before: &Waits<N>, task: TaskIndex) -> bool {
    let outside = task.0 >= kernel.config.task_count;
    let is_stopped = kernel.waits.stopped & task.bit() != 0;
    let not_running = kernel.running != Some(task);
    includes(kernel.waits.stopped, before.stopped) && (outside || (is_stopped && not_running))
}

/// Tells whether a dispatch of `kind` that is the boot event marked the kernel booted, masked
/// each interrupt, kept the device ID of the event (SPH-KRN-085), and kept the wait states and the
/// halt reason.
pub fn booted<const N: usize>(
    kernel: &Kernel<N>,
    kind: EventKind,
    before: &Waits<N>,
    halted: Option<HaltReason>,
) -> bool {
    let EventKind::Boot { device_id } = kind else {
        return true;
    };
    let masked = kernel.masked_irqs == u32::MAX;
    let kept = same_device_id(kernel.device_id, device_id);
    kernel.booted && masked && kept && same_waits(&kernel.waits, before) && kernel.halted == halted
}

/// Tells whether two device IDs are equal. It compares each word on its own: the derived equality
/// of the word array is a `memcmp` loop, which the unwind bound of the harnesses does not hold.
pub fn same_device_id(first: Option<DeviceId>, second: Option<DeviceId>) -> bool {
    let (Some(first), Some(second)) = (first, second) else {
        return first.is_none() && second.is_none();
    };
    let [a0, a1, a2, a3] = first.words();
    let [b0, b1, b2, b3] = second.words();
    first.bits() == second.bits() && a0 == b0 && a1 == b1 && a2 == b2 && a3 == b3
}

/// Tells whether the period update obeys SPH-KRN-053: only tasks of the configuration are
/// throttled, and each task of the configuration is throttled exactly when its period use reaches
/// its period budget.
pub fn periods_updated<const N: usize>(kernel: &Kernel<N>) -> bool {
    let count = usize::from(kernel.config.task_count);
    let mut holds = kernel.throttled & !kernel.config.task_mask() == 0;
    for index in 0..N {
        let at_budget =
            kernel.periods[index].used_us >= kernel.config.tasks[index].period_budget_us;
        let throttled = kernel.throttled & (1u32 << index) != 0;
        holds &= index >= count || throttled == at_budget;
    }
    holds
}

/// Tells whether a charge without a running task kept the period use of each task: the idle
/// context uses no period budget (SPH-KRN-052).
pub fn idle_charged<const N: usize>(
    kernel: &Kernel<N>,
    running: Option<TaskIndex>,
    before: &[PeriodState; N],
) -> bool {
    if running.is_some() {
        return true;
    }
    let mut same = true;
    for index in 0..N {
        same &= kernel.periods[index] == before[index];
    }
    same
}

/// Tells whether a budget check without a running task found no overrun, and kept the wait states
/// and the halt reason.
pub fn idle_kept<const N: usize>(
    kernel: &Kernel<N>,
    overran: bool,
    running: Option<TaskIndex>,
    before: &Waits<N>,
    halted: Option<HaltReason>,
) -> bool {
    if running.is_some() {
        return true;
    }
    !overran && same_waits(&kernel.waits, before) && kernel.halted == halted
}

/// Tells whether two wait states are equal. An index loop, because `==` on the arrays becomes a
/// `memcmp` loop that the model checker unrolls to its unwind bound.
fn same_waits<const N: usize>(first: &Waits<N>, second: &Waits<N>) -> bool {
    let mut same = first.runnable == second.runnable
        && first.receiving == second.receiving
        && first.accepting == second.accepting
        && first.stopped == second.stopped;
    for index in 0..N {
        same &= first.queued[index] == second.queued[index];
        same &= first.serving[index] == second.serving[index];
    }
    same
}

/// Tells whether a request can move from `sender` to `receiver`: both are tasks of the
/// configuration, `sender` waits in the queue of `receiver`, and its request names `receiver`.
pub fn deliverable<const N: usize>(
    kernel: &Kernel<N>,
    sender: TaskIndex,
    receiver: TaskIndex,
) -> bool {
    let count = kernel.config.task_count;
    let Some(state) = kernel.tasks.get(sender.as_usize()) else {
        return false;
    };
    let queued = kernel.waits.queued_to(receiver) & sender.bit() != 0;
    sender.0 < count && receiver.0 < count && queued && state.outgoing.to == receiver
}

/// Tells whether an outcome of the decide phase obeys SPH-PROC-014: it does not command the safe
/// state, it runs a task exactly when a task is runnable and not throttled (SPH-KRN-053), the task
/// is not throttled, the task is a runnable task of the
/// configuration and the kernel records it as running, and the outcome carries the transfer and
/// the interrupt mask of the kernel.
pub fn decided<const N: usize>(kernel: &Kernel<N>, outcome: &Outcome) -> bool {
    let eligible = kernel.waits.runnable & !kernel.throttled;
    let selected = outcome.run.is_some() == (eligible != 0);
    let not_throttled = outcome
        .run
        .is_none_or(|run| kernel.throttled & run.bit() == 0);
    !outcome.safe_state
        && selected
        && not_throttled
        && runs_runnable(kernel, outcome.run)
        && outcome.run == kernel.running
        && outcome.transfer == kernel.transfer
        && outcome.masked_irqs == kernel.masked_irqs
}

fn runs_runnable<const N: usize>(kernel: &Kernel<N>, run: Option<TaskIndex>) -> bool {
    let Some(run) = run else {
        return true;
    };
    run.0 < kernel.config.task_count && kernel.waits.runnable & run.bit() != 0
}

/// Tells whether an outcome obeys SPH-PROC-014: it commands the safe state exactly when the kernel
/// is halted, and is then [`Outcome::SAFE`]; a halted kernel stays halted; and a task to run is a
/// runnable task of the configuration that is not stopped. The invariant gives the bounds of a
/// transfer.
pub fn obeys<const N: usize>(kernel: &Kernel<N>, outcome: &Outcome, was_halted: bool) -> bool {
    let halted = kernel.halted.is_some();
    if was_halted && !halted {
        return false;
    }
    if halted {
        return is_safe(outcome);
    }
    let not_stopped = outcome
        .run
        .is_none_or(|run| kernel.waits.stopped & run.bit() == 0);
    !outcome.safe_state
        && runs_runnable(kernel, outcome.run)
        && not_stopped
        && outcome.transfer == kernel.transfer
}

/// Tells whether an outcome is [`Outcome::SAFE`], field by field, so that the model checker does
/// not compare a fault record.
pub fn is_safe(outcome: &Outcome) -> bool {
    outcome.safe_state
        && outcome.run.is_none()
        && outcome.result.is_none()
        && outcome.transfer.is_none()
        && outcome.alarm_us.is_none()
        && outcome.masked_irqs == u32::MAX
        && outcome.reset == 0
}
