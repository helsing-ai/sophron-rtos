// @relation(SPH-KRN-006, SPH-KRN-010, SPH-KRN-020, SPH-KRN-021, SPH-KRN-022, SPH-KRN-001, SPH-STK-012, SPH-STK-041, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of scheduling, time, timers and the shim contract.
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

use hs_sophron_kernel::{ContractViolation, Event, EventKind, HaltReason, Kernel, Outcome};
use hs_sophron_task::{Syscall, SyscallReturn};
use support::{BOOT, Harness, notified, qm, safety, table, task};

/// @relation(SPH-KRN-010, scope=function, role=Verifies)
#[test]
fn blocked_tasks_give_way_in_priority_order() {
    let mut harness = Harness::boot(&[safety(0), safety(1), qm(2)], &[]);
    assert_eq!(harness.running(), Some(0));
    harness.block();
    assert_eq!(harness.running(), Some(1));
    harness.block();
    assert_eq!(harness.running(), Some(2));
    harness.block();
    assert_eq!(harness.running(), None);
}

/// @relation(SPH-KRN-010, SPH-KRN-021, scope=function, role=Verifies)
#[test]
fn timer_preempts_a_lower_priority_task() {
    let mut harness = Harness::boot(&[safety(0), qm(1).budget(100_000)], &[]);
    harness.call(Syscall::SetTimer {
        deadline_us: 500,
        bits: 0b100,
    });
    assert_eq!(harness.last.result, Some(SyscallReturn::Done));
    harness.call(Syscall::Recv {
        mask: 0b100,
        accept_requests: false,
    });
    assert_eq!(harness.running(), Some(1));
    assert_eq!(harness.last.alarm_us, Some(500));
    harness.alarm();
    assert_eq!(harness.running(), Some(0));
    assert_eq!(harness.last.result, notified(0b100));
}

/// @relation(SPH-KRN-021, scope=function, role=Verifies)
#[test]
fn rearming_replaces_and_clearing_disarms() {
    let mut harness = Harness::boot(&[safety(0)], &[]);
    harness.call(Syscall::SetTimer {
        deadline_us: 900,
        bits: 1,
    });
    harness.call(Syscall::SetTimer {
        deadline_us: 400,
        bits: 1,
    });
    harness.block();
    assert_eq!(harness.last.alarm_us, Some(400));
    harness.alarm();
    assert_eq!(harness.last.result, notified(1));
    harness.call(Syscall::SetTimer {
        deadline_us: 2_000,
        bits: 1,
    });
    harness.call(Syscall::ClearTimer);
    harness.block();
    assert_eq!(harness.last.alarm_us, None);
}

/// @relation(SPH-KRN-021, scope=function, role=Verifies)
#[test]
fn deadline_in_the_past_fires_at_once() {
    let mut harness = Harness::boot(&[safety(0)], &[]);
    harness.event(100, EventKind::Alarm);
    harness.call(Syscall::SetTimer {
        deadline_us: 50,
        bits: 2,
    });
    let outcome = harness.call(Syscall::Recv {
        mask: 2,
        accept_requests: false,
    });
    assert_eq!(outcome.result, notified(2));
}

/// @relation(SPH-KRN-020, scope=function, role=Verifies)
#[test]
fn now_returns_the_event_time() {
    let mut harness = Harness::boot(&[safety(0)], &[]);
    harness.event(41, EventKind::Alarm);
    let outcome = harness.call(Syscall::Now);
    assert_eq!(outcome.result, Some(SyscallReturn::Now(42)));
}

/// @relation(SPH-KRN-022, scope=function, role=Verifies)
#[test]
fn alarm_is_the_earlier_of_timer_and_budget() {
    let mut harness = Harness::boot(&[safety(0), qm(1).budget(300)], &[]);
    harness.call(Syscall::SetTimer {
        deadline_us: 10_000,
        bits: 1,
    });
    harness.block();
    assert_eq!(harness.running(), Some(1));
    assert_eq!(harness.last.alarm_us, Some(harness.time_us + 301));
}

fn halted_by(kernel: &Kernel, violation: ContractViolation) {
    assert_eq!(kernel.halt_reason(), Some(HaltReason::Contract(violation)));
}

/// @relation(SPH-KRN-006, scope=function, role=Verifies)
#[test]
fn event_before_boot_halts() {
    let mut kernel: Kernel = Kernel::INITIAL;
    kernel.load(&table(&[safety(0)], &[]));
    let outcome = kernel.step(Event {
        time_us: 0,
        kind: EventKind::Alarm,
    });
    assert_eq!(outcome, Outcome::SAFE);
    halted_by(&kernel, ContractViolation::EventBeforeBoot);
}

/// @relation(SPH-KRN-006, scope=function, role=Verifies)
#[test]
fn second_boot_halts() {
    let mut harness = Harness::boot(&[safety(0)], &[]);
    assert_eq!(harness.event(1, BOOT), Outcome::SAFE);
    halted_by(&harness.kernel, ContractViolation::SecondBoot);
}

/// @relation(SPH-KRN-006, scope=function, role=Verifies)
#[test]
fn time_going_back_halts() {
    let mut harness = Harness::boot(&[safety(0)], &[]);
    harness.event(10, EventKind::Alarm);
    let outcome = harness.kernel.step(Event {
        time_us: 9,
        kind: EventKind::Alarm,
    });
    assert_eq!(outcome, Outcome::SAFE);
    halted_by(&harness.kernel, ContractViolation::TimeWentBack);
}

/// @relation(SPH-KRN-006, scope=function, role=Verifies)
#[test]
fn call_from_a_task_that_is_not_running_halts() {
    let mut harness = Harness::boot(&[safety(0), safety(1)], &[]);
    harness.event(
        1,
        EventKind::Syscall {
            task: task(1),
            call: Syscall::Now,
        },
    );
    halted_by(&harness.kernel, ContractViolation::WrongTask);
}

/// @relation(SPH-KRN-006, scope=function, role=Verifies)
#[test]
fn unknown_or_masked_interrupt_halts() {
    let mut unknown = Harness::boot(&[safety(0)], &[(4, 0, 1)]);
    unknown.irq(9);
    halted_by(&unknown.kernel, ContractViolation::UnknownIrq);
    let mut masked = Harness::boot(&[safety(0)], &[(4, 0, 1)]);
    masked.irq(4);
    halted_by(&masked.kernel, ContractViolation::MaskedIrq);
}

/// @relation(SPH-KRN-062, scope=function, role=Verifies)
#[test]
fn halted_kernel_stays_halted() {
    let mut harness = Harness::boot(&[safety(0)], &[]);
    harness.event(1, BOOT);
    assert_eq!(harness.event(1, EventKind::Alarm), Outcome::SAFE);
    assert_eq!(harness.event(1, EventKind::Alarm), Outcome::SAFE);
}
