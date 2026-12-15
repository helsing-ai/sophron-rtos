// @relation(SPH-SUP-001, SPH-SUP-002, SPH-SUP-003, SPH-SUP-005, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Fuzzes the restart policy with arbitrary fault records, policies and times, and with a sequence
//! of decisions that feeds the history back as the supervisor task does.
//!
//! The target checks that `decide` does not panic, that each faulted task inside the task count
//! gets exactly one of restart, defer and abandon, that no bit is set at or above the task count,
//! that the current time never goes back, and that a task with a finite window never restarts more
//! than N times in any window of T seconds.
#![no_main]

use arbitrary::Arbitrary;
use hs_sophron_supervisor::{
    History, MAX_TIMES, MAX_WINDOW_SECONDS, Policy, RestartPolicy, Window, decide,
};
use hs_sophron_task::{FaultKind, FaultRecord, MAX_TASKS};
use libfuzzer_sys::fuzz_target;

#[derive(Arbitrary, Debug)]
struct Input {
    task_count: u8,
    times: [u8; MAX_TASKS],
    windows: [u32; MAX_TASKS],
    steps: Vec<(u32, u32)>,
}

fuzz_target!(|input: Input| {
    let mut restarts = [RestartPolicy::NEVER; MAX_TASKS];
    for (index, slot) in restarts.iter_mut().enumerate() {
        let window = input.windows[index] % (MAX_WINDOW_SECONDS + 1);
        *slot = RestartPolicy {
            times: input.times[index] % (MAX_TIMES + 1),
            window: if window == 0 {
                Window::Unbounded
            } else {
                Window::Seconds(window)
            },
        };
    }
    let policy = Policy {
        fault_bits: 1 << 31,
        task_count: input.task_count,
        restarts,
    };
    let inside = if usize::from(input.task_count) >= MAX_TASKS {
        u32::MAX
    } else {
        (1u32 << input.task_count) - 1
    };
    let mut history = History::EMPTY;
    let mut log: Vec<Vec<u32>> = vec![Vec::new(); MAX_TASKS];
    for (faulted, now) in input.steps.iter().take(64) {
        let mut record = FaultRecord::CLEAR;
        for (index, slot) in record.faults.iter_mut().enumerate() {
            if faulted & (1 << index) != 0 {
                *slot = Some(FaultKind::Panic);
            }
        }
        let decision = decide(&record, &history, &policy, *now);
        assert!(decision.history.now >= history.now, "the current time goes back");
        assert_eq!(decision.restart & decision.defer, 0);
        assert_eq!(decision.restart & decision.abandon, 0);
        assert_eq!(decision.defer & decision.abandon, 0);
        let all = decision.restart | decision.defer | decision.abandon;
        assert_eq!(all & !inside, 0, "a bit outside the task count");
        assert_eq!(all, faulted & inside);
        for (index, times) in log.iter_mut().enumerate() {
            if decision.restart & (1 << index) != 0 {
                times.push(decision.history.now);
            }
        }
        history = decision.history;
    }
    for (index, times) in log.iter().enumerate() {
        let n = usize::from(policy.restarts[index].times);
        if let Window::Seconds(seconds) = policy.restarts[index].window {
            for first in 0..times.len() {
                if let Some(last) = times.get(first + n) {
                    assert!(last - times[first] >= seconds, "more than N restarts in T");
                }
            }
        } else {
            assert!(times.len() <= n, "more than N restarts with an unbounded window");
        }
    }
});
