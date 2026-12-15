// @relation(SPH-SUP-001, SPH-SUP-003, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the supervisor task loop against a scripted task interface.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_supervisor::{Policy, RestartPolicy, Window, run};
use hs_sophron_task::{FaultKind, FaultRecord, MAX_TASKS, Sys, Syscall, SyscallReturn, TaskIndex};
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

const FAULT_BIT: u32 = 1 << 31;
const TIMER_BIT: u32 = 1 << 0;

/// One wake of the supervisor: the bits that the receive gives, the time, and the fault record.
struct Wake {
    bits: u32,
    seconds: u64,
    record: FaultRecord,
}

/// Gives one wake for each receive, records the restarts, the timer deadlines and the logs, and
/// ends the loop with a panic when the script is empty.
#[derive(Default)]
struct Record {
    wakes: Vec<Wake>,
    current: Option<Wake>,
    restarts: Vec<(u64, TaskIndex)>,
    deadlines: Vec<u64>,
    logs: Vec<(&'static str, i64)>,
}

/// A port needs no exclusive access (SPH-PORT-015), so the record is behind a `RefCell` of the test.
/// The task and its timer handle each hold a copy of the port, as the start code gives them.
#[derive(Clone)]
struct Script {
    record: Rc<RefCell<Record>>,
}

impl Sys for Script {
    fn syscall(&self, call: Syscall, _outbox: &[u8], _inbox: &mut [u8]) -> SyscallReturn {
        let mut record = self.record.borrow_mut();
        if let Syscall::Recv { mask, .. } = call {
            assert!(!record.wakes.is_empty(), "script complete");
            let wake = record.wakes.remove(0);
            let bits = wake.bits & mask;
            record.current = Some(wake);
            return SyscallReturn::Notified(bits);
        }
        if let Syscall::Now = call {
            let seconds = record.current.as_ref().unwrap().seconds;
            return SyscallReturn::Now(seconds * 1_000_000);
        }
        if let Syscall::Faults { part } = call {
            return SyscallReturn::Faults(record.current.as_ref().unwrap().record.part(part));
        }
        if let Syscall::Restart { task } = call {
            let seconds = record.current.as_ref().unwrap().seconds;
            record.restarts.push((seconds, task));
            return SyscallReturn::Done;
        }
        if let Syscall::SetTimer { deadline_us, bits } = call {
            assert_eq!(bits, TIMER_BIT);
            record.deadlines.push(deadline_us);
            return SyscallReturn::Done;
        }
        if let Syscall::ClearTimer = call {
            return SyscallReturn::Done;
        }
        panic!("unexpected call {call:?}");
    }

    fn log(&self, label: &'static str, value: i64) {
        self.record.borrow_mut().logs.push((label, value));
    }
}

fn faulted(index: usize) -> FaultRecord {
    let mut record = FaultRecord::CLEAR;
    record.faults[index] = Some(FaultKind::BudgetOverrun);
    record
}

fn policy(task: usize, restart: RestartPolicy) -> Policy {
    let mut restarts = [RestartPolicy::NEVER; MAX_TASKS];
    restarts[task] = restart;
    Policy {
        fault_bits: FAULT_BIT,
        task_count: 3,
        restarts,
    }
}

fn run_script(policy: &Policy, wakes: Vec<Wake>) -> Record {
    let script = Script {
        record: Rc::new(RefCell::new(Record {
            wakes,
            ..Record::default()
        })),
    };
    let timer = hs_sophron_task::Timer::from_start_code(script.clone(), TIMER_BIT);
    let ended = catch_unwind(AssertUnwindSafe(|| run(&script, timer, policy)));
    assert!(ended.is_err(), "the loop ends only when the script panics");
    script.record.take()
}

/// @relation(SPH-SUP-001, SPH-SUP-003, scope=function, role=Verifies)
#[test]
fn loop_restarts_until_the_limit_then_abandons_once() {
    let limit = RestartPolicy {
        times: 2,
        window: Window::Unbounded,
    };
    let wakes = (0..4)
        .map(|seconds| Wake {
            bits: FAULT_BIT,
            seconds,
            record: faulted(2),
        })
        .collect();
    let record = run_script(&policy(2, limit), wakes);
    assert_eq!(record.restarts, [(0, TaskIndex(2)), (1, TaskIndex(2))]);
    let abandons: Vec<_> = record
        .logs
        .iter()
        .filter(|log| log.0 == "abandon")
        .collect();
    assert_eq!(
        abandons,
        [&("abandon", 2)],
        "a stopped task is reported once"
    );
    assert!(record.deadlines.is_empty(), "a limit arms no timer");
}

/// @relation(SPH-SUP-003, scope=function, role=Verifies)
#[test]
fn loop_arms_the_timer_for_a_deferred_restart_and_restarts_when_it_fires() {
    let rate = RestartPolicy {
        times: 1,
        window: Window::Seconds(10),
    };
    let wakes = vec![
        Wake {
            bits: FAULT_BIT,
            seconds: 100,
            record: faulted(2),
        },
        Wake {
            bits: FAULT_BIT,
            seconds: 101,
            record: faulted(2),
        },
        Wake {
            bits: TIMER_BIT,
            seconds: 111,
            record: faulted(2),
        },
    ];
    let record = run_script(&policy(2, rate), wakes);
    assert_eq!(record.restarts, [(100, TaskIndex(2)), (111, TaskIndex(2))]);
    assert_eq!(
        record.deadlines,
        [111_000_000],
        "the timer is armed at the end of the window"
    );
}
