// @relation(SPH-SUP-001, SPH-SUP-002, SPH-SUP-003, SPH-SUP-004, SPH-SUP-005, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the restart policy (HA-PANIC-EVIDENCE).

use crate::{
    Decision, History, MAX_TIMES, MAX_WINDOW_SECONDS, Policy, RestartPolicy, Restarts, TIMES,
    Verdict, Window, decide, verdict,
};
use hs_sophron_task::{FaultKind, FaultRecord, MAX_TASKS, TaskIndex};

/// The tasks that the harnesses cover. Each task is decided on its own, so a few tasks show the rule
/// for each; the bound keeps the proof inside the time limit of `just kani`.
const TASKS: usize = 3;

fn any_window() -> Window {
    let unbounded: bool = kani::any();
    if unbounded {
        return Window::Unbounded;
    }
    let seconds: u32 = kani::any();
    kani::assume(seconds > 0 && seconds <= MAX_WINDOW_SECONDS);
    Window::Seconds(seconds)
}

fn any_policy() -> Policy {
    let mut restarts = [RestartPolicy::NEVER; MAX_TASKS];
    for slot in restarts.iter_mut().take(TASKS) {
        let times: u8 = kani::any();
        kani::assume(times <= MAX_TIMES);
        *slot = RestartPolicy {
            times,
            window: any_window(),
        };
    }
    let task_count: u8 = kani::any();
    kani::assume(usize::from(task_count) <= TASKS);
    Policy {
        fault_bits: kani::any(),
        task_count,
        restarts,
    }
}

/// A history whose times are in order and not later than its current time, as `decide` keeps it.
fn any_history() -> History {
    let mut history = History::EMPTY;
    history.now = kani::any();
    for restarts in history.restarts.iter_mut().take(TASKS) {
        let count: u8 = kani::any();
        kani::assume(count <= MAX_TIMES);
        let mut previous = 0u32;
        for (index, time) in restarts.times.iter_mut().enumerate() {
            if index < usize::from(count) {
                let value: u32 = kani::any();
                kani::assume(value >= previous && value <= history.now);
                *time = value;
                previous = value;
            }
        }
        restarts.count = count;
    }
    history
}

fn any_record() -> FaultRecord {
    let mut record = FaultRecord::CLEAR;
    for slot in record.faults.iter_mut().take(TASKS) {
        let faulted: bool = kani::any();
        if faulted {
            *slot = Some(FaultKind::Panic);
        }
    }
    record
}

/// Counts the restarts of `restarts` that fall in the window that ends at `now`.
fn inside(restarts: &Restarts, window: Window, now: u32) -> u8 {
    let mut count = 0u8;
    for (index, time) in restarts.times.iter().enumerate() {
        if index >= usize::from(restarts.count) {
            continue;
        }
        let Window::Seconds(seconds) = window else {
            count += 1;
            continue;
        };
        if time.saturating_add(seconds) > now {
            count += 1;
        }
    }
    count
}

/// For any fault record, history, policy and time: a task restarts only when it faulted, is inside
/// the task count, and fewer than N of its restarts fall in the last T seconds; each faulted task
/// inside the task count gets exactly one of restart, defer and abandon; a deferred task has a due
/// time after the current time; and the current time never goes back (SPH-SUP-003, SPH-SUP-005).
/// @relation(SPH-SUP-001, SPH-SUP-002, SPH-SUP-003, SPH-SUP-005, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(34)]
fn decide_obeys_the_restart_rule() {
    let record = any_record();
    let history = any_history();
    let policy = any_policy();
    let now: u32 = kani::any();
    let decision: Decision = decide(&record, &history, &policy, now);
    assert!(decision.history.now >= history.now);
    assert!(decision.history.now >= now || decision.history.now == history.now);
    assert_eq!(decision.restart & decision.defer, 0);
    assert_eq!(decision.restart & decision.abandon, 0);
    assert_eq!(decision.defer & decision.abandon, 0);
    let current = decision.history.now;
    for index in 0..TASKS {
        let bit = TaskIndex(u8::try_from(index).unwrap_or(0)).bit();
        let faulted = record.faults[index].is_some();
        let covered = index < usize::from(policy.task_count);
        let any = (decision.restart | decision.defer | decision.abandon) & bit != 0;
        assert_eq!(any, faulted && covered);
        let restart_policy = policy.restarts[index];
        let before = &history.restarts[index];
        let after = &decision.history.restarts[index];
        if decision.restart & bit != 0 {
            assert!(inside(before, restart_policy.window, current) < restart_policy.times);
            assert!(after.count >= 1);
            assert_eq!(after.times[usize::from(after.count) - 1], current);
        } else {
            assert_eq!(after, before);
        }
        if decision.defer & bit != 0 {
            let Some(next) = decision.next else {
                panic!("a deferred task has a due time");
            };
            assert!(next > current);
        }
    }
    if decision.defer == 0 {
        assert!(decision.next.is_none());
    }
}

/// For any policy of one task and any sequence of decisions at times that do not go back: the task
/// never restarts more than N times in any window of T seconds, and never more than N times in all
/// with an unbounded window (SPH-SUP-003, SPH-SUP-004).
/// @relation(SPH-SUP-003, SPH-SUP-004, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(12)]
fn restarts_never_exceed_n_in_any_window() {
    const STEPS: usize = 10;
    let times: u8 = kani::any();
    kani::assume(times <= MAX_TIMES);
    let window = any_window();
    let mut policy = Policy {
        fault_bits: 1,
        task_count: 1,
        restarts: [RestartPolicy::NEVER; MAX_TASKS],
    };
    policy.restarts[0] = RestartPolicy { times, window };
    let mut record = FaultRecord::CLEAR;
    record.faults[0] = Some(FaultKind::Panic);
    let mut history = History::EMPTY;
    let mut restarted = [0u32; STEPS];
    let mut count = 0usize;
    let mut now = 0u32;
    for _ in 0..STEPS {
        let step: u32 = kani::any();
        kani::assume(step <= MAX_WINDOW_SECONDS);
        now = now.saturating_add(step);
        let decision = decide(&record, &history, &policy, now);
        if decision.restart & 1 != 0 {
            restarted[count] = now;
            count += 1;
        }
        history = decision.history;
    }
    let n = usize::from(times);
    if let Window::Unbounded = window {
        assert!(count <= n);
        return;
    }
    let Window::Seconds(seconds) = window else {
        return;
    };
    // Any N + 1 consecutive restarts span more than T whole seconds, so at least T seconds of real
    // time.
    for first in 0..STEPS {
        let last = first + n;
        if last < count {
            assert!(restarted[last] - restarted[first] > seconds);
        }
    }
    let _ = TIMES;
}

/// The restarts of one task as `decide` keeps them: at most N entries, in order, none later than
/// `now`.
fn any_restarts(now: u32) -> Restarts {
    let mut restarts = Restarts::EMPTY;
    let count: u8 = kani::any();
    kani::assume(count <= MAX_TIMES);
    let mut previous = 0u32;
    for (index, time) in restarts.times.iter_mut().enumerate() {
        if index < usize::from(count) {
            let value: u32 = kani::any();
            kani::assume(value >= previous && value <= now);
            *time = value;
            previous = value;
        }
    }
    restarts.count = count;
    restarts.total = kani::any();
    restarts
}

/// For any policy, any ordered history and any time, also the times near the end of the clock: a
/// restart is permitted only when fewer than N of the restarts are less than T + 1 seconds before
/// the current time, counted without saturation. A deferred restart is due after the current time,
/// and its due time permits it (SPH-SUP-003).
/// @relation(SPH-SUP-003, SPH-SUP-004, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(10)]
fn verdict_counts_the_window_without_saturation() {
    let now: u32 = kani::any();
    let restarts = any_restarts(now);
    let times: u8 = kani::any();
    kani::assume(times <= MAX_TIMES);
    let policy = RestartPolicy {
        times,
        window: any_window(),
    };
    let Window::Seconds(seconds) = policy.window else {
        return;
    };
    let within = |at: u32| -> u8 {
        let mut count = 0u8;
        for index in 0..usize::from(restarts.count) {
            let reach = u64::from(restarts.times[index]) + u64::from(seconds) + 1;
            if reach > u64::from(at) {
                count += 1;
            }
        }
        count
    };
    match verdict(&policy, &restarts, now) {
        Verdict::Restart => assert!(within(now) < times),
        Verdict::Defer(due) => {
            assert!(due > now);
            assert!(within(due) < times);
        }
        Verdict::Abandon => assert!(times == 0 || within(u32::MAX) >= times),
    }
}

/// For any ordered restarts and any time not earlier than the last restart: the history after a
/// restart holds the last N restarts in order, ends with the new restart, and counts it in the
/// total (SPH-SUP-003, SPH-SUP-004).
/// @relation(SPH-SUP-003, SPH-SUP-004, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(10)]
fn a_restart_keeps_the_last_restarts_in_order() {
    let now: u32 = kani::any();
    let before = any_restarts(now);
    let after = before.with_restart(now);
    let full = before.count == MAX_TIMES;
    let expected = if full { MAX_TIMES } else { before.count + 1 };
    assert_eq!(after.count, expected);
    assert_eq!(after.times[usize::from(after.count) - 1], now);
    assert_eq!(after.total, before.total.saturating_add(1));
    let skip = usize::from(full);
    for index in 0..usize::from(after.count) - 1 {
        assert_eq!(after.times[index], before.times[index + skip]);
        assert!(after.times[index] <= after.times[index + 1]);
    }
    for index in usize::from(after.count)..TIMES {
        assert_eq!(after.times[index], 0);
    }
}
