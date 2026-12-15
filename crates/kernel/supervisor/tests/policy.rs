// @relation(SPH-SUP-001, SPH-SUP-002, SPH-SUP-003, SPH-SUP-004, SPH-SUP-005, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the restart policy: at most N restarts in any T seconds, where T can be unbounded.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_supervisor::{
    Decision, History, MAX_TIMES, MAX_WINDOW_SECONDS, Policy, RestartPolicy, Window, decide,
};
use hs_sophron_task::{FaultKind, FaultRecord, MAX_TASKS};

fn policy(policies: &[RestartPolicy]) -> Policy {
    let mut all = [RestartPolicy::NEVER; MAX_TASKS];
    all[..policies.len()].copy_from_slice(policies);
    Policy {
        fault_bits: 1 << 31,
        task_count: u8::try_from(policies.len()).unwrap(),
        restarts: all,
    }
}

fn rate(times: u8, seconds: u32) -> RestartPolicy {
    RestartPolicy {
        times,
        window: Window::Seconds(seconds),
    }
}

fn limit(times: u8) -> RestartPolicy {
    RestartPolicy {
        times,
        window: Window::Unbounded,
    }
}

fn record(faulted: &[usize]) -> FaultRecord {
    let mut record = FaultRecord::CLEAR;
    for index in faulted {
        record.faults[*index] = Some(FaultKind::Panic);
    }
    record
}

/// Applies one decision for task `index` at `now`, and gives the decision and the new history.
fn step(history: &History, policy: &Policy, faulted: &[usize], now: u32) -> Decision {
    decide(&record(faulted), history, policy, now)
}

/// @relation(SPH-SUP-001, SPH-SUP-002, SPH-SUP-003, scope=function, role=Verifies)
#[test]
fn a_faulted_task_inside_its_rate_is_restarted() {
    let decision = step(
        &History::EMPTY,
        &policy(&[RestartPolicy::NEVER, rate(3, 10)]),
        &[1],
        5,
    );
    assert_eq!(decision.restart, 0b10);
    assert_eq!(decision.defer, 0);
    assert_eq!(decision.abandon, 0);
}

/// The history of task 1 after restarts at 100 and 101, with a rate of 2 in 10 s.
fn two_restarts() -> (Policy, History) {
    let policy = policy(&[RestartPolicy::NEVER, rate(2, 10)]);
    let first = step(&History::EMPTY, &policy, &[1], 100);
    let second = step(&first.history, &policy, &[1], 101);
    assert_eq!(first.restart & second.restart, 0b10, "both restarts run");
    (policy, second.history)
}

/// @relation(SPH-SUP-003, scope=function, role=Verifies)
#[test]
fn a_task_over_its_rate_is_deferred_until_the_oldest_restart_leaves_the_window_in_real_time() {
    let (policy, history) = two_restarts();
    let decision = step(&history, &policy, &[1], 102);
    assert_eq!(decision.restart, 0, "a third restart inside 10 s waits");
    assert_eq!(decision.defer, 0b10);
    assert_eq!(decision.abandon, 0, "a rate never abandons a task");
    assert_eq!(
        decision.next,
        Some(111),
        "the restart in second 100 can be at 100.999, so it leaves the window in second 111"
    );
}

/// @relation(SPH-SUP-003, scope=function, role=Verifies)
#[test]
fn a_deferred_restart_runs_at_the_first_time_it_is_permitted() {
    let (policy, history) = two_restarts();
    let early = step(&history, &policy, &[1], 110);
    assert_eq!(
        early.restart, 0,
        "second 110 can be less than 10 s after 100.999"
    );
    assert_eq!(early.next, Some(111));
    let due = step(&history, &policy, &[1], 111);
    assert_eq!(due.restart, 0b10);
    assert_eq!(due.next, None);
}

/// @relation(SPH-SUP-003, scope=function, role=Verifies)
#[test]
fn an_unbounded_window_is_a_limit_for_the_life_of_the_system() {
    let policy = policy(&[RestartPolicy::NEVER, limit(2)]);
    let mut history = History::EMPTY;
    for now in [0, 1] {
        let decision = step(&history, &policy, &[1], now);
        assert_eq!(decision.restart, 0b10);
        history = decision.history;
    }
    let decision = step(&history, &policy, &[1], u32::MAX);
    assert_eq!(decision.restart, 0, "no time ends an unbounded window");
    assert_eq!(decision.abandon, 0b10, "the task stays stopped");
    assert_eq!(decision.defer, 0);
    assert_eq!(decision.next, None);
}

/// @relation(SPH-SUP-003, scope=function, role=Verifies)
#[test]
fn n_of_zero_never_restarts() {
    let decision = step(
        &History::EMPTY,
        &policy(&[RestartPolicy::NEVER, RestartPolicy::NEVER]),
        &[1],
        0,
    );
    assert_eq!(decision.restart, 0);
    assert_eq!(decision.abandon, 0b10);
    assert_eq!(decision.defer, 0);
}

/// @relation(SPH-SUP-005, scope=function, role=Verifies)
#[test]
fn a_clock_that_goes_back_only_delays_a_restart() {
    let policy = policy(&[RestartPolicy::NEVER, rate(1, 10)]);
    let first = step(&History::EMPTY, &policy, &[1], 1000);
    assert_eq!(first.restart, 0b10);
    let back = step(&first.history, &policy, &[1], 0);
    assert_eq!(
        back.restart, 0,
        "an earlier reading does not open the window"
    );
    assert_eq!(back.defer, 0b10);
    assert_eq!(
        back.history.now, 1000,
        "the current time stays the latest reading"
    );
    let later = step(&back.history, &policy, &[1], 1010);
    assert_eq!(later.restart, 0);
    let due = step(&later.history, &policy, &[1], 1011);
    assert_eq!(due.restart, 0b10);
}

/// @relation(SPH-SUP-004, scope=function, role=Verifies)
#[test]
fn n_above_the_bound_is_held_to_the_bound() {
    let policy = policy(&[RestartPolicy::NEVER, limit(255)]);
    let mut history = History::EMPTY;
    let mut restarts = 0;
    for now in 0..20 {
        let decision = step(&history, &policy, &[1], now);
        restarts += (decision.restart >> 1) & 1;
        history = decision.history;
    }
    assert_eq!(
        restarts,
        hs_sophron_task::TaskMask::from(MAX_TIMES),
        "the history holds at most MAX_TIMES restarts"
    );
}

/// @relation(SPH-SUP-002, scope=function, role=Verifies)
#[test]
fn faults_outside_the_task_count_are_ignored() {
    let decision = step(
        &History::EMPTY,
        &policy(&[RestartPolicy::NEVER, rate(3, 10)]),
        &[5],
        0,
    );
    assert_eq!(decision.restart | decision.defer | decision.abandon, 0);
    assert_eq!(decision.history.restarts, History::EMPTY.restarts);
}

/// @relation(SPH-SUP-001, scope=function, role=Verifies)
#[test]
fn several_faults_are_decided_together() {
    let policy = policy(&[
        RestartPolicy::NEVER,
        rate(1, 10),
        RestartPolicy::NEVER,
        limit(1),
    ]);
    let first = step(&History::EMPTY, &policy, &[1, 2, 3], 0);
    assert_eq!(first.restart, 0b1010);
    assert_eq!(first.abandon, 0b0100);
    let second = step(&first.history, &policy, &[1, 3], 1);
    assert_eq!(second.restart, 0);
    assert_eq!(second.defer, 0b0010);
    assert_eq!(second.abandon, 0b1000);
    assert_eq!(second.next, Some(11));
}

/// @relation(SPH-SUP-003, scope=function, role=Verifies)
#[test]
fn the_earliest_deferred_restart_sets_the_next_time() {
    let policy = policy(&[RestartPolicy::NEVER, rate(1, 30), rate(1, 10)]);
    let first = step(&History::EMPTY, &policy, &[1, 2], 0);
    let second = step(&first.history, &policy, &[1, 2], 1);
    assert_eq!(second.defer, 0b110);
    assert_eq!(second.next, Some(11), "task 2 is due before task 1");
}

/// @relation(SPH-SUP-002, scope=function, role=Verifies)
#[test]
fn a_later_deferred_restart_keeps_the_earlier_next_time() {
    let policy = policy(&[RestartPolicy::NEVER, rate(1, 10), rate(1, 30)]);
    let first = step(&History::EMPTY, &policy, &[1, 2], 0);
    let second = step(&first.history, &policy, &[1, 2], 1);
    assert_eq!(second.defer, 0b110);
    assert_eq!(
        second.next,
        Some(11),
        "task 1 is due before task 2, which is decided after it"
    );
}

/// The policy of task 1 with N = MAX_TIMES in 10 s, and the history after a restart in each second
/// from 0 to N - 1.
fn full_history() -> (Policy, History) {
    let policy = policy(&[RestartPolicy::NEVER, rate(MAX_TIMES, 10)]);
    let mut history = History::EMPTY;
    for now in 0..u32::from(MAX_TIMES) {
        let decision = step(&history, &policy, &[1], now);
        assert_eq!(decision.restart, 0b10, "restart {now} is inside N");
        history = decision.history;
    }
    (policy, history)
}

/// @relation(SPH-SUP-003, SPH-SUP-004, scope=function, role=Verifies)
#[test]
fn a_full_history_defers_until_its_oldest_restart_leaves_the_window() {
    let (policy, history) = full_history();
    let full = step(&history, &policy, &[1], 8);
    assert_eq!(full.restart, 0, "restart N + 1 inside T waits");
    assert_eq!(
        full.next,
        Some(11),
        "the oldest restart, in second 0, leaves the window in second 11"
    );
}

/// @relation(SPH-SUP-003, SPH-SUP-004, scope=function, role=Verifies)
#[test]
fn a_full_history_keeps_the_last_n_restarts() {
    let (policy, history) = full_history();
    let due = step(&history, &policy, &[1], 11);
    assert_eq!(due.restart, 0b10);
    let restarts = due.history.restarts[1];
    assert_eq!(restarts.count, MAX_TIMES, "the history holds N restarts");
    assert_eq!(
        restarts.times,
        [1, 2, 3, 4, 5, 6, 7, 11],
        "the oldest restart leaves the history"
    );
    assert_eq!(restarts.total, u32::from(MAX_TIMES) + 1);
    let next = step(&due.history, &policy, &[1], 11);
    assert_eq!(next.restart, 0);
    assert_eq!(
        next.next,
        Some(12),
        "the oldest of the last N restarts is now the one in second 1"
    );
}

/// @relation(SPH-SUP-001, scope=function, role=Verifies)
#[test]
fn a_task_count_above_the_task_array_decides_each_task_of_the_array() {
    let mut policy = policy(&[RestartPolicy::NEVER; MAX_TASKS]);
    policy.restarts[MAX_TASKS - 1] = rate(1, 10);
    policy.task_count = u8::MAX;
    let decision = step(&History::EMPTY, &policy, &[0, MAX_TASKS - 1], 0);
    assert_eq!(
        decision.restart,
        1 << (MAX_TASKS - 1),
        "the last task restarts"
    );
    assert_eq!(decision.abandon, 1, "task 0 has N of 0");
}

/// @relation(SPH-SUP-004, scope=function, role=Verifies)
#[test]
fn a_window_of_zero_seconds_in_the_declarations_is_unbounded() {
    let mut times = [0u8; MAX_TASKS];
    let mut windows = [0u32; MAX_TASKS];
    times[1] = 2;
    times[2] = 3;
    windows[2] = MAX_WINDOW_SECONDS;
    let policy = Policy::from_declarations(1 << 31, 3, &times, &windows);
    assert_eq!(policy.fault_bits, 1 << 31);
    assert_eq!(policy.task_count, 3);
    assert_eq!(policy.restarts[0], RestartPolicy::NEVER);
    assert_eq!(
        policy.restarts[1],
        limit(2),
        "T of 0 is an unbounded window"
    );
    assert_eq!(policy.restarts[2], rate(3, MAX_WINDOW_SECONDS));
    let first = step(&History::EMPTY, &policy, &[1], 0);
    let second = step(&first.history, &policy, &[1], 1);
    let third = step(&second.history, &policy, &[1], u32::MAX);
    assert_eq!(
        third.abandon, 0b10,
        "no time ends the window of a task with T of 0"
    );
}

/// A clock fault that reads the largest time stops the clock there (SPH-SUP-005). The task then
/// restarts at most N times: no later second exists at which the oldest restart leaves the window.
/// @relation(SPH-SUP-003, SPH-SUP-005, scope=function, role=Verifies)
#[test]
fn a_clock_stopped_at_its_largest_time_permits_no_more_than_n_restarts() {
    let policy = policy(&[RestartPolicy::NEVER, rate(2, 10)]);
    let mut history = History::EMPTY;
    let mut restarts = 0;
    for _ in 0..10 {
        let decision = step(&history, &policy, &[1], u32::MAX);
        restarts += (decision.restart >> 1) & 1;
        history = decision.history;
    }
    assert_eq!(
        restarts, 2,
        "N restarts, then the task waits for a second that never comes"
    );
}

/// @relation(SPH-SUP-003, scope=function, role=Verifies)
#[test]
fn the_last_second_of_the_clock_permits_a_restart_only_when_it_is_t_plus_one_after_the_oldest() {
    let policy = policy(&[RestartPolicy::NEVER, rate(1, 10)]);
    let last = step(&History::EMPTY, &policy, &[1], u32::MAX - 11);
    let early = step(&last.history, &policy, &[1], u32::MAX - 1);
    assert_eq!(
        early.next,
        Some(u32::MAX),
        "the last second permits the restart"
    );
    let due = step(&early.history, &policy, &[1], u32::MAX);
    assert_eq!(due.restart, 0b10);
    let first = step(&History::EMPTY, &policy, &[1], u32::MAX - 10);
    let never = step(&first.history, &policy, &[1], u32::MAX - 1);
    assert_eq!(
        never.restart | never.defer,
        0,
        "no second of the clock permits the restart"
    );
    assert_eq!(never.abandon, 0b10);
    assert_eq!(never.next, None);
}
