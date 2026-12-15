// @relation(SPH-KRN-050, SPH-KRN-051, SPH-KRN-060, SPH-KRN-061, SPH-KRN-062, SPH-KRN-063, SPH-KRN-064, SPH-KRN-070, SPH-KRN-080, SPH-KRN-081, SPH-STK-020, SPH-STK-021, SPH-STK-022, SPH-STK-052, SPH-SHIM-060, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of budgets, faults and restart.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

mod support;

use hs_sophron_kernel::{EventKind, HaltReason, Outcome};
use hs_sophron_table::{GRANT_FAULT_REPORT, GRANT_SELF_TEST, GRANT_TASK_STATE};
use hs_sophron_task::{
    FAULT_PART_TASKS, FAULT_PARTS, FaultKind, Syscall, SyscallReturn, TaskIndex, TaskStatus,
};
use support::{FAULT_BIT, Harness, notified, qm, safety, task, unclaimed};

fn faults(harness: &mut Harness) -> [Option<FaultKind>; FAULT_PART_TASKS] {
    let outcome = harness.call(Syscall::Faults { part: 0 });
    let Some(SyscallReturn::Faults(record)) = outcome.result else {
        panic!("fault record expected, got {outcome:?}");
    };
    record.kinds
}

/// @relation(SPH-KRN-050, SPH-KRN-051, scope=function, role=Verifies)
#[test]
fn qm_overrun_is_a_fault_reported_to_the_supervisor() {
    let mut harness = Harness::boot(&[safety(0), qm(1).budget(200)], &[]);
    harness.block();
    assert_eq!(harness.running(), Some(1));
    let outcome = harness.alarm();
    assert_eq!(outcome.run, Some(task(0)));
    assert_eq!(outcome.result, notified(FAULT_BIT));
    assert_eq!(faults(&mut harness)[1], Some(FaultKind::BudgetOverrun));
}

/// @relation(SPH-KRN-050, scope=function, role=Verifies)
#[test]
fn time_at_exactly_the_budget_is_not_an_overrun() {
    let mut harness = Harness::boot(&[safety(0), qm(1).budget(200)], &[]);
    harness.block();
    harness.event(200, EventKind::Alarm);
    assert_eq!(harness.running(), Some(1));
    harness.event(1, EventKind::Alarm);
    assert_eq!(harness.running(), Some(0), "201 µs is an overrun");
}

/// @relation(SPH-KRN-050, scope=function, role=Verifies)
#[test]
fn preempted_time_is_not_charged() {
    let mut harness = Harness::boot(&[safety(0).budget(10_000), qm(1).budget(300)], &[]);
    harness.call(Syscall::SetTimer {
        deadline_us: 200,
        bits: 1,
    });
    harness.call(Syscall::Recv {
        mask: 1,
        accept_requests: false,
    });
    assert_eq!(harness.running(), Some(1));
    harness.alarm();
    assert_eq!(harness.running(), Some(0), "the timer preempts the QM task");
    harness.event(5_000, EventKind::Alarm);
    harness.call(Syscall::Recv {
        mask: 1,
        accept_requests: false,
    });
    assert_eq!(
        harness.running(),
        Some(1),
        "5 ms of preemption is not charged"
    );
    assert_eq!(harness.kernel.halt_reason(), None);
}

/// @relation(SPH-KRN-050, scope=function, role=Verifies)
#[test]
fn receive_starts_a_new_activation() {
    let mut harness = Harness::boot(&[safety(0).posts(0b10), qm(1).budget(100)], &[]);
    harness.call(Syscall::SetTimer {
        deadline_us: 80,
        bits: 1,
    });
    harness.call(Syscall::Recv {
        mask: 1,
        accept_requests: false,
    });
    harness.alarm();
    harness.call(Syscall::Post {
        to: task(1),
        bits: 1,
    });
    harness.call(Syscall::Recv {
        mask: 1,
        accept_requests: false,
    });
    assert_eq!(harness.running(), Some(1));
    harness.call(Syscall::Recv {
        mask: 1,
        accept_requests: false,
    });
    harness.event(90, EventKind::Alarm);
    assert_eq!(harness.kernel.halt_reason(), None);
}

/// @relation(SPH-KRN-051, SPH-KRN-062, scope=function, role=Verifies)
#[test]
fn safety_overrun_commands_the_safe_state() {
    let mut harness = Harness::boot(&[safety(0).budget(100)], &[]);
    let outcome = harness.alarm();
    assert_eq!(outcome, Outcome::SAFE);
    assert_eq!(
        harness.kernel.halt_reason(),
        Some(HaltReason::SafetyFault {
            task: task(0),
            kind: FaultKind::BudgetOverrun
        })
    );
}

/// @relation(SPH-KRN-060, SPH-KRN-062, scope=function, role=Verifies)
#[test]
fn every_safety_fault_kind_commands_the_safe_state() {
    for kind in [
        FaultKind::MemoryAccess,
        FaultKind::IllegalInstruction,
        FaultKind::Panic,
    ] {
        let mut harness = Harness::boot(&[safety(0)], &[]);
        assert_eq!(harness.fault(kind), Outcome::SAFE);
    }
    let mut harness = Harness::boot(&[safety(0)], &[]);
    assert_eq!(harness.call(Syscall::Panic), Outcome::SAFE);
}

/// @relation(SPH-KRN-061, scope=function, role=Verifies)
#[test]
fn qm_fault_stops_the_task_and_leaves_others_alone() {
    let mut harness = Harness::boot(&[safety(0), safety(1), qm(2), qm(3)], &[(4, 2, 1)]);
    harness.run_until(2);
    harness.call(Syscall::UnmaskIrq { irq: 4 });
    harness.call(Syscall::SetTimer {
        deadline_us: 9_000,
        bits: 1,
    });
    harness.fault(FaultKind::MemoryAccess);
    assert_eq!(harness.last.masked_irqs & 1, 1, "its interrupt is masked");
    let supervisor_budget_alarm = harness.time_us + 1_001;
    assert_eq!(
        harness.last.alarm_us,
        Some(supervisor_budget_alarm),
        "its timer at 9000 µs is disarmed; only the supervisor budget alarm remains"
    );
    assert_eq!(faults(&mut harness)[2], Some(FaultKind::MemoryAccess));
    harness.block();
    assert_eq!(harness.running(), Some(3), "the other QM task runs");
    assert_eq!(harness.kernel.halt_reason(), None);
}

/// @relation(SPH-KRN-061, scope=function, role=Verifies)
#[test]
fn stopped_task_ignores_posts() {
    let mut harness = Harness::boot(&[safety(0).posts(0b10), qm(1)], &[]);
    harness.block();
    harness.fault(FaultKind::Panic);
    harness.call(Syscall::Post {
        to: task(1),
        bits: 1,
    });
    harness.block();
    assert_eq!(harness.running(), None, "the stopped task does not run");
}

/// @relation(SPH-KRN-063, scope=function, role=Verifies)
#[test]
fn restart_returns_the_task_to_boot_state_with_a_new_generation() {
    let mut harness = Harness::boot(&[safety(0), safety(1), qm(2).sends(0b10)], &[]);
    harness.run_until(2);
    harness.fault(FaultKind::Panic);
    let outcome = harness.call(Syscall::Restart { task: task(2) });
    assert_eq!(outcome.reset, 0b100);
    assert_eq!(outcome.result, Some(SyscallReturn::Done));
    assert_eq!(
        faults(&mut harness)[2],
        None,
        "the restart clears the record"
    );
    harness.block();
    assert_eq!(harness.running(), Some(2));
    assert_eq!(
        harness.last.result, None,
        "the task starts from its entry point"
    );
    let outcome = harness.call(Syscall::Send {
        to: task(1),
        op: 0,
        len: 0,
        reply_capacity: 0,
    });
    let Some(SyscallReturn::Request(request)) = outcome.result else {
        panic!("request expected");
    };
    assert_eq!(request.sender.generation, 1);
}

/// @relation(SPH-KRN-041, SPH-KRN-063, scope=function, role=Verifies)
#[test]
fn reply_to_an_old_generation_is_discarded() {
    let mut harness = Harness::boot(&[safety(0).posts(0b10), safety(1), qm(2).sends(0b10)], &[]);
    harness.call(Syscall::SetTimer {
        deadline_us: 100,
        bits: 1,
    });
    harness.call(Syscall::Recv {
        mask: 1,
        accept_requests: false,
    });
    harness.call(Syscall::Recv {
        mask: 0,
        accept_requests: true,
    });
    let outcome = harness.call(Syscall::Send {
        to: task(1),
        op: 0,
        len: 0,
        reply_capacity: 0,
    });
    let Some(SyscallReturn::Request(old)) = outcome.result else {
        panic!("request expected, got {outcome:?}");
    };
    harness.call(Syscall::Recv {
        mask: 1,
        accept_requests: false,
    });
    assert_eq!(harness.running(), None, "the client waits for the reply");
    harness.event(100, EventKind::Alarm);
    assert_eq!(harness.running(), Some(0));
    harness.call(Syscall::Restart { task: task(2) });
    harness.call(Syscall::Post {
        to: task(1),
        bits: 1,
    });
    harness.call(Syscall::Recv {
        mask: 1,
        accept_requests: false,
    });
    assert_eq!(harness.running(), Some(1));
    let outcome = harness.call(Syscall::Reply {
        to: old.sender,
        code: 0,
        len: 0,
    });
    assert_eq!(outcome.result, Some(SyscallReturn::ReplyDiscarded));
    let _ = TaskIndex(0);
}

/// @relation(SPH-KRN-063, SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn restart_of_a_safety_task_faults_the_supervisor() {
    let mut harness = Harness::boot(&[safety(0), safety(1)], &[]);
    assert_eq!(
        harness.call(Syscall::Restart { task: task(1) }),
        Outcome::SAFE
    );
}

/// @relation(SPH-KRN-063, SPH-KRN-064, SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn supervisor_calls_from_another_task_fault_it() {
    let mut harness = Harness::boot(&[safety(0), qm(1)], &[]);
    harness.block();
    harness.call(Syscall::Faults { part: 0 });
    assert_eq!(harness.running(), Some(0));
    assert_eq!(harness.last.result, notified(FAULT_BIT));
    assert_eq!(faults(&mut harness)[1], Some(FaultKind::SyscallViolation));
    harness.call(Syscall::Restart { task: task(1) });
    harness.block();
    harness.call(Syscall::Restart { task: task(1) });
    assert_eq!(harness.running(), Some(0));
    assert_eq!(faults(&mut harness)[1], Some(FaultKind::SyscallViolation));
}

/// @relation(SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn restart_of_a_task_outside_the_table_faults_the_supervisor() {
    let mut harness = Harness::boot(&[safety(0), qm(1)], &[]);
    assert_eq!(
        harness.call(Syscall::Restart { task: task(9) }),
        Outcome::SAFE
    );
}

const REPORT: u8 = GRANT_FAULT_REPORT;
const STATE: u8 = GRANT_TASK_STATE;

/// @relation(SPH-KRN-080, SPH-KRN-061, scope=function, role=Verifies)
#[test]
fn a_fault_report_stops_a_qm_task_and_tells_the_supervisor() {
    let mut harness = Harness::boot(&[safety(0), safety(1).grants(REPORT), qm(2)], &[]);
    harness.run_until(1);
    let outcome = harness.call(Syscall::ReportFault { task: task(2) });
    assert_eq!(outcome.run, Some(task(0)), "the supervisor runs");
    assert_eq!(outcome.result, notified(FAULT_BIT));
    assert_eq!(faults(&mut harness)[2], Some(FaultKind::Reported));
    harness.block();
    assert_eq!(harness.running(), Some(1), "the reporter continues");
    assert_eq!(harness.last.result, Some(SyscallReturn::Done));
}

/// @relation(SPH-KRN-080, SPH-KRN-062, scope=function, role=Verifies)
#[test]
fn a_fault_report_of_a_safety_task_commands_the_safe_state() {
    let mut harness = Harness::boot(&[safety(0), safety(1).grants(REPORT), safety(2)], &[]);
    harness.run_until(1);
    assert_eq!(
        harness.call(Syscall::ReportFault { task: task(2) }),
        Outcome::SAFE
    );
    assert_eq!(
        harness.kernel.halt_reason(),
        Some(HaltReason::SafetyFault {
            task: task(2),
            kind: FaultKind::Reported
        })
    );
}

/// The running task arms its timer at `deadline_us` and waits for it, so that it runs again then.
fn wake_at(harness: &mut Harness, deadline_us: u64) {
    harness.call(Syscall::SetTimer {
        deadline_us,
        bits: 1,
    });
    harness.call(Syscall::Recv {
        mask: 1,
        accept_requests: false,
    });
}

/// @relation(SPH-KRN-080, scope=function, role=Verifies)
#[test]
fn a_fault_report_of_a_stopped_task_changes_nothing() {
    let reporter = safety(1).grants(REPORT).posts(0b001);
    let mut harness = Harness::boot(&[safety(0), reporter, qm(2)], &[]);
    harness.block();
    wake_at(&mut harness, 5_000);
    assert_eq!(harness.running(), Some(2));
    harness.fault(FaultKind::Panic);
    harness.block();
    harness.alarm();
    assert_eq!(harness.running(), Some(1));
    let outcome = harness.call(Syscall::ReportFault { task: task(2) });
    assert_eq!(outcome.result, Some(SyscallReturn::Done));
    assert_eq!(outcome.run, Some(task(1)), "the supervisor is not told");
    let outcome = harness.call(Syscall::Post {
        to: task(0),
        bits: 1,
    });
    assert_eq!(outcome.result, notified(1), "no new fault bit");
    assert_eq!(
        faults(&mut harness)[2],
        Some(FaultKind::Panic),
        "the first fault stays"
    );
}

/// @relation(SPH-KRN-080, SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn a_fault_report_without_the_grant_of_itself_or_outside_the_table_is_a_violation() {
    let cases = [
        (STATE, 2, "without the grant"),
        (REPORT, 1, "of the caller"),
        (REPORT, 9, "outside the table"),
    ];
    for (grants, target, case) in cases {
        let mut harness = Harness::boot(&[safety(0), safety(1).grants(grants), qm(2)], &[]);
        harness.run_until(1);
        let outcome = harness.call(Syscall::ReportFault { task: task(target) });
        assert_eq!(outcome, Outcome::SAFE, "{case}: the safety caller faults");
        assert_eq!(
            harness.kernel.halt_reason(),
            Some(HaltReason::SafetyFault {
                task: task(1),
                kind: FaultKind::SyscallViolation
            }),
            "{case}"
        );
    }
}

/// @relation(SPH-KRN-081, scope=function, role=Verifies)
#[test]
fn the_task_state_query_gives_stopped_and_the_generation() {
    let mut harness = Harness::boot(&[safety(0), safety(1).grants(STATE), qm(2)], &[]);
    harness.block();
    wake_at(&mut harness, 5_000);
    harness.fault(FaultKind::Panic);
    harness.call(Syscall::Restart { task: task(2) });
    harness.block();
    assert_eq!(harness.running(), Some(2), "the restarted task runs");
    harness.fault(FaultKind::Panic);
    harness.block();
    harness.alarm();
    assert_eq!(harness.running(), Some(1));
    let outcome = harness.call(Syscall::TaskState { task: task(2) });
    assert_eq!(
        outcome.result,
        Some(SyscallReturn::TaskState(TaskStatus {
            stopped: true,
            generation: 1
        }))
    );
    let outcome = harness.call(Syscall::TaskState { task: task(0) });
    assert_eq!(
        outcome.result,
        Some(SyscallReturn::TaskState(TaskStatus {
            stopped: false,
            generation: 0
        }))
    );
}

/// @relation(SPH-KRN-081, SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn a_task_state_query_without_the_grant_or_outside_the_table_is_a_violation() {
    for (grants, target, case) in [(0, 2, "without the grant"), (STATE, 9, "outside the table")] {
        let mut harness = Harness::boot(&[safety(0), qm(1).grants(grants), qm(2)], &[]);
        harness.run_until(1);
        let outcome = harness.call(Syscall::TaskState { task: task(target) });
        assert_eq!(outcome.run, Some(task(0)), "{case}: the supervisor runs");
        assert_eq!(
            faults(&mut harness)[1],
            Some(FaultKind::SyscallViolation),
            "{case}"
        );
    }
}

/// @relation(SPH-KRN-061, SPH-STK-021, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn an_unclaimed_fault_stops_the_task_and_leaves_others_alone() {
    let mut harness = Harness::boot(&[safety(0), qm(1), unclaimed(2), unclaimed(3)], &[]);
    harness.run_until(2);
    harness.fault(FaultKind::BudgetOverrun);
    assert_eq!(harness.running(), Some(0), "the supervisor runs");
    assert_eq!(harness.last.result, notified(FAULT_BIT));
    assert_eq!(faults(&mut harness)[2], Some(FaultKind::BudgetOverrun));
    assert_eq!(harness.kernel.halt_reason(), None, "no safe state");
    harness.block();
    assert_eq!(
        harness.running(),
        Some(3),
        "the other unclaimed task runs; the QM task blocked before task 2 ran"
    );
}

/// @relation(SPH-KRN-063, SPH-STK-021, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn the_supervisor_restarts_an_unclaimed_task() {
    let mut harness = Harness::boot(&[safety(0), unclaimed(1)], &[]);
    harness.run_until(1);
    harness.fault(FaultKind::Panic);
    let outcome = harness.call(Syscall::Restart { task: task(1) });
    assert_eq!(outcome.reset, 0b10);
    assert_eq!(outcome.result, Some(SyscallReturn::Done));
    harness.block();
    assert_eq!(harness.running(), Some(1), "the task starts again");
}

/// @relation(SPH-KRN-080, SPH-KRN-061, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn a_fault_report_stops_an_unclaimed_task_and_tells_the_supervisor() {
    let mut harness = Harness::boot(&[safety(0), safety(1).grants(REPORT), unclaimed(2)], &[]);
    harness.run_until(1);
    let outcome = harness.call(Syscall::ReportFault { task: task(2) });
    assert_eq!(outcome.run, Some(task(0)), "the supervisor runs");
    assert_eq!(faults(&mut harness)[2], Some(FaultKind::Reported));
    assert_eq!(harness.kernel.halt_reason(), None, "no safe state");
}

/// @relation(SPH-SHIM-060, scope=function, role=Verifies)
#[test]
fn a_self_test_call_with_the_grant_completes_with_the_grant_for_the_shim() {
    let mut harness = Harness::boot(&[safety(0), safety(1).grants(GRANT_SELF_TEST), qm(2)], &[]);
    harness.run_until(1);
    let outcome = harness.call(Syscall::SelfTest);
    assert_eq!(outcome.run, Some(task(1)), "the caller continues");
    assert_eq!(outcome.result, Some(SyscallReturn::SelfTestGranted));
    assert!(!outcome.safe_state);
}

/// @relation(SPH-SHIM-060, SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn a_self_test_call_without_the_grant_is_a_violation() {
    let mut harness = Harness::boot(&[safety(0), qm(1).grants(STATE), qm(2)], &[]);
    harness.run_until(1);
    let outcome = harness.call(Syscall::SelfTest);
    assert_eq!(outcome.run, Some(task(0)), "the supervisor runs");
    assert_eq!(faults(&mut harness)[1], Some(FaultKind::SyscallViolation));
    let mut safety_caller = Harness::boot(&[safety(0), safety(1), qm(2)], &[]);
    safety_caller.run_until(1);
    assert_eq!(
        safety_caller.call(Syscall::SelfTest),
        Outcome::SAFE,
        "a safety task without the grant commands the safe state"
    );
}

/// A fault query for a part past the task capacity names no task, so it faults the supervisor
/// (SPH-KRN-064).
/// @relation(SPH-KRN-064, SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn a_fault_query_past_the_task_capacity_is_a_violation() {
    let mut harness = Harness::boot(&[safety(0), qm(1)], &[]);
    let outcome = harness.call(Syscall::Faults { part: FAULT_PARTS });
    assert_eq!(
        outcome,
        Outcome::SAFE,
        "the supervisor is a safety task, so its violation commands the safe state"
    );
}
