// @relation(SPH-SUP-001, SPH-SUP-002, SPH-SUP-003, SPH-SUP-004, SPH-SUP-005, SPH-PROC-015, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron supervisor task: the restart policy for QM tasks.
//!
//! [`decide`] is the policy as a pure function (SPH-SUP-002): a task restarts at most N times in any
//! T seconds, and T can be unbounded (SPH-SUP-003). [`run`] is the task: it waits for a fault report
//! or for its timer, applies the policy, restarts tasks, and arms the timer for the earliest deferred
//! restart (SPH-SUP-001).
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::float_arithmetic,
    clippy::integer_division,
    clippy::large_stack_arrays,
    clippy::mem_forget,
    clippy::string_slice
)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )
)]

use hs_sophron_task::{FaultRecord, MAX_TASKS, Sys, TaskIndex, TaskMask, Timer};

/// The length of the restart history of each task (SPH-SUP-004).
const TIMES: usize = 8;
/// The largest N of a restart policy: the length of the restart history (SPH-SUP-004).
pub const MAX_TIMES: u8 = 8;
/// The largest finite T of a restart policy, in seconds: 24 hours (SPH-SUP-004).
pub const MAX_WINDOW_SECONDS: u32 = 86_400;

/// The time span of a restart policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    /// No time ends the window: N restarts in the life of the system.
    Unbounded,
    /// A window of this many seconds.
    Seconds(u32),
}

/// The restart policy of one task: at most `times` restarts in any `window` (SPH-SUP-003).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestartPolicy {
    /// N: the most restarts in one window. 0: the task stays stopped after its first fault.
    pub times: u8,
    /// T: the window.
    pub window: Window,
}

impl RestartPolicy {
    /// The task stays stopped after its first fault. A safety task has this policy; the kernel stops
    /// the system on a safety fault, so the supervisor never sees one.
    pub const NEVER: RestartPolicy = RestartPolicy {
        times: 0,
        window: Window::Unbounded,
    };

    /// N, held to [`MAX_TIMES`] (SPH-SUP-004). The build tool refuses a larger N, so this changes no
    /// policy of a valid manifest.
    fn bounded_times(&self) -> u8 {
        if self.times > MAX_TIMES {
            return MAX_TIMES;
        }
        self.times
    }
}

/// The restart policy of each task, from the manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// The fault notification bits.
    pub fault_bits: u32,
    /// The number of tasks.
    pub task_count: u8,
    /// The restart policy of each task index.
    pub restarts: [RestartPolicy; MAX_TASKS],
}

impl Policy {
    /// Gives the policy of the generated declarations: N of each task, and T in seconds with 0 for
    /// an unbounded window, as in the task record of the image table (SPH-SUP-004).
    pub fn from_declarations(
        fault_bits: u32,
        task_count: u8,
        times: &[u8; MAX_TASKS],
        windows_s: &[u32; MAX_TASKS],
    ) -> Policy {
        let mut restarts = [RestartPolicy::NEVER; MAX_TASKS];
        for (index, slot) in restarts.iter_mut().enumerate() {
            let (Some(times), Some(seconds)) = (times.get(index), windows_s.get(index)) else {
                continue;
            };
            let window = if *seconds == 0 {
                Window::Unbounded
            } else {
                Window::Seconds(*seconds)
            };
            *slot = RestartPolicy {
                times: *times,
                window,
            };
        }
        Policy {
            fault_bits,
            task_count,
            restarts,
        }
    }
}

/// The restarts of one task: the time in seconds of each of its last restarts, oldest first, and
/// the number of restarts since the system started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Restarts {
    /// The times of the restarts. The first `count` entries are valid.
    pub times: [u32; TIMES],
    /// The number of valid entries, at most [`MAX_TIMES`].
    pub count: u8,
    /// The number of restarts since the system started, for a report. It saturates.
    pub total: u32,
}

impl Restarts {
    /// No restart yet.
    pub const EMPTY: Restarts = Restarts {
        times: [0; TIMES],
        count: 0,
        total: 0,
    };

    /// The time of the oldest restart that counts against N, or `None` when fewer than `times`
    /// restarts are recorded.
    fn oldest_of(&self, times: u8) -> Option<u32> {
        if self.count < times {
            return None;
        }
        let skip = usize::from(self.count.saturating_sub(times));
        let Some(oldest) = self.times.get(skip) else {
            return None;
        };
        Some(*oldest)
    }

    /// Gives the restarts with one more at `now`. A full history drops its oldest entry. The function
    /// returns a new value, so that hax extracts it with no mutable reference (SPH-PROC-015).
    fn with_restart(&self, now: u32) -> Restarts {
        let full = self.count >= MAX_TIMES;
        let kept = if full {
            MAX_TIMES.saturating_sub(1)
        } else {
            self.count
        };
        let skip = usize::from(self.count.saturating_sub(kept));
        let mut times = [0u32; TIMES];
        // An index loop with a whole-array update, so that hax extracts it (SPH-PROC-015).
        for index in 0..MAX_TIMES {
            let value = self.entry(index, kept, skip, now);
            #[allow(
                clippy::indexing_slicing,
                reason = "index < MAX_TIMES, the length of `times`"
            )]
            {
                times[usize::from(index)] = value;
            }
        }
        Restarts {
            times,
            count: kept.saturating_add(1),
            total: self.total.saturating_add(1),
        }
    }

    /// Gives entry `index` of the history after a restart at `now`: the kept entries move down by
    /// `skip`, and the new restart follows them.
    fn entry(&self, index: u8, kept: u8, skip: usize, now: u32) -> u32 {
        if index == kept {
            return now;
        }
        if index > kept {
            return 0;
        }
        let from = usize::from(index).saturating_add(skip);
        let Some(time) = self.times.get(from) else {
            return 0;
        };
        *time
    }
}

/// The restart history of each task and the current time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct History {
    /// The restarts of each task index.
    pub restarts: [Restarts; MAX_TASKS],
    /// The latest time that the supervisor read, in seconds (SPH-SUP-005).
    pub now: u32,
}

impl History {
    /// No restart yet, at time 0.
    pub const EMPTY: History = History {
        restarts: [Restarts::EMPTY; MAX_TASKS],
        now: 0,
    };

    /// Gives the number of restarts of `task` since the system started, for a report.
    pub fn total(&self, task: TaskIndex) -> u32 {
        let Some(restarts) = self.restarts.get(task.as_usize()) else {
            return 0;
        };
        restarts.total
    }
}

/// Reads the monotonic time of the task in whole seconds, for [`decide`]. A time beyond the range of
/// `u32`, after 136 years, gives the largest value, so the clock only stops.
pub fn seconds_now<S: Sys>(sys: &S) -> u32 {
    let seconds = sys.now_us().checked_div(1_000_000).unwrap_or(0);
    u32::try_from(seconds).unwrap_or(u32::MAX)
}

/// Gives the deadline of the timer for a deferred restart at `next` seconds, in microseconds.
pub fn deadline_us(next: u32) -> u64 {
    u64::from(next).saturating_mul(1_000_000)
}

/// What the policy permits for one faulted task at one time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    /// Restart the task now.
    Restart,
    /// Restart the task at this time.
    Defer(u32),
    /// The task stays stopped.
    Abandon,
}

/// Gives the verdict for a faulted task with `policy` and `restarts` at `now` (SPH-SUP-003).
fn verdict(policy: &RestartPolicy, restarts: &Restarts, now: u32) -> Verdict {
    let times = policy.bounded_times();
    if times == 0 {
        return Verdict::Abandon;
    }
    let Some(oldest) = restarts.oldest_of(times) else {
        return Verdict::Restart;
    };
    let Window::Seconds(seconds) = policy.window else {
        return Verdict::Abandon;
    };
    // The clock stops at u32::MAX. When no second of the clock is T + 1 seconds after the oldest
    // restart, no time permits the restart, and a saturated due time would permit it at once.
    let latest = u32::MAX.saturating_sub(seconds).saturating_sub(1);
    if oldest > latest {
        return Verdict::Abandon;
    }
    // A time in whole seconds can be up to one second later than the real time of the restart, so the
    // restart waits one second more, and the bound holds in real time.
    let due = oldest.saturating_add(seconds).saturating_add(1);
    if now >= due {
        return Verdict::Restart;
    }
    Verdict::Defer(due)
}

/// The decision for one fault record at one time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    /// Bit `n` set: restart task `n` now.
    pub restart: TaskMask,
    /// Bit `n` set: task `n` faulted and its policy permits no restart yet.
    pub defer: TaskMask,
    /// Bit `n` set: task `n` faulted and its policy permits no restart again; it stays stopped.
    pub abandon: TaskMask,
    /// The earliest time in seconds at which a deferred restart is permitted.
    pub next: Option<u32>,
    /// The history after the restarts.
    pub history: History,
}

/// Tells whether the decision obeys the restart rule for task `index` (SPH-PROC-015): the task
/// restarts only when it faulted, is inside the task count, and fewer than N of its restarts fall in
/// the last T seconds. The F* proof of [`decide`] states this for each task.
#[cfg(hax)]
fn obeys_restart_rule(
    record: &FaultRecord,
    history: &History,
    policy: &Policy,
    now: u32,
    decision: &Decision,
    index: usize,
    done: usize,
) -> bool {
    if index >= MAX_TASKS {
        return true;
    }
    // The rule reads the restart total, not the restart bit, so that F* needs no lemma on bit masks.
    // The Kani harness `decide_obeys_the_restart_rule` shows that the bit and the history change
    // together.
    let restarted = decision.history.restarts[index].total != history.restarts[index].total;
    if !restarted {
        return true;
    }
    let permitted = verdict(
        &policy.restarts[index],
        &history.restarts[index],
        current(history, now),
    ) == Verdict::Restart;
    record.faults[index].is_some() && index < done && permitted
}

/// The current time of a decision at `now`: the later of `now` and the time of the history
/// (SPH-SUP-005).
fn current(history: &History, now: u32) -> u32 {
    if now > history.now {
        return now;
    }
    history.now
}

/// The number of task records that the policy covers: the task count, at most [`MAX_TASKS`].
fn covered(policy: &Policy) -> u8 {
    let limit = u8::try_from(MAX_TASKS).unwrap_or(u8::MAX);
    if policy.task_count > limit {
        return limit;
    }
    policy.task_count
}

/// The earlier of `next` and `due`.
fn earliest(next: Option<u32>, due: u32) -> Option<u32> {
    let Some(current) = next else {
        return Some(due);
    };
    if due < current {
        return Some(due);
    }
    Some(current)
}

/// Decides which faulted tasks to restart at `now`, in seconds (SPH-SUP-001, SPH-SUP-002,
/// SPH-SUP-003). A `now` earlier than the time of the history does not change the current time
/// (SPH-SUP-005).
///
/// The loop runs over an index, so that hax extracts it and F* proves the restart rule for every
/// task count, every policy and every time (SPH-PROC-015).
#[cfg_attr(hax, hax_lib::ensures(|result| hax_lib::forall(|index: usize| hax_lib::implies(
    index < MAX_TASKS,
    obeys_restart_rule(record, history, policy, now, &result, index, usize::from(covered(policy))),
))))]
// Each loop step of the proof holds three verdicts and a history update; the default solver
// limit of the module does not close it in one query.
#[cfg_attr(hax, hax_lib::fstar::options("--z3rlimit 200 --split_queries always"))]
pub fn decide(record: &FaultRecord, history: &History, policy: &Policy, now: u32) -> Decision {
    let time = current(history, now);
    let mut decision = Decision {
        restart: 0,
        defer: 0,
        abandon: 0,
        next: None,
        history: *history,
    };
    decision.history.now = time;
    for index in 0..covered(policy) {
        #[cfg(hax)]
        hax_lib::loop_invariant!(|index: u8| hax_lib::forall(|task: usize| hax_lib::implies(
            task < MAX_TASKS,
            obeys_restart_rule(
                record,
                history,
                policy,
                now,
                &decision,
                task,
                usize::from(index)
            ),
        )));
        let task = TaskIndex(index);
        let slot = task.as_usize();
        let Some(Some(_fault)) = record.faults.get(slot) else {
            continue;
        };
        // Each task is decided one time, so the verdict reads the history as it was given.
        let (Some(restart_policy), Some(before)) =
            (policy.restarts.get(slot), history.restarts.get(slot))
        else {
            continue;
        };
        let verdict = verdict(restart_policy, before, time);
        if let Verdict::Restart = verdict {
            let next = before.with_restart(time);
            // `slot` is below MAX_TASKS: `get` above found it, and the array has MAX_TASKS entries.
            // HA-NO-PANIC site allowance: the index cannot be out of bounds.
            #[allow(
                clippy::indexing_slicing,
                reason = "slot < MAX_TASKS, shown by the get above"
            )]
            {
                decision.history.restarts[slot] = next;
            }
            decision.restart |= task.bit();
            continue;
        }
        if let Verdict::Defer(due) = verdict {
            decision.defer |= task.bit();
            decision.next = earliest(decision.next, due);
            continue;
        }
        decision.abandon |= task.bit();
    }
    decision
}

/// Runs the supervisor task. It does not return.
///
/// The timer wakes the task for a deferred restart. The kernel keeps the fault of a stopped task in
/// the fault record, so a wake of the timer finds the task that waits.
pub fn run<S: Sys>(sys: &S, mut timer: Timer<S>, policy: &Policy) -> ! {
    let mut history = History::EMPTY;
    let mut abandoned: TaskMask = 0;
    let mask = policy.fault_bits | timer.bit();
    // HA-ALLOW(HA-BOUNDED-LOOP): each iteration waits in a receive for a fault report or the timer.
    loop {
        let _ = sys.recv(mask, false);
        let record = sys.faults();
        let decision = decide(&record, &history, policy, seconds_now(sys));
        history = decision.history;
        for index in 0..policy.task_count {
            let task = TaskIndex(index);
            let restart = decision.restart & task.bit() != 0;
            if restart {
                sys.log("restart", i64::from(index));
                sys.restart(task);
            }
        }
        if let Some(next) = decision.next {
            timer.arm(deadline_us(next));
        }
        let newly_abandoned = decision.abandon & !abandoned;
        for index in 0..policy.task_count {
            if newly_abandoned & TaskIndex(index).bit() != 0 {
                sys.log("abandon", i64::from(index));
            }
        }
        abandoned |= decision.abandon;
    }
}

#[cfg(kani)]
mod proofs;
