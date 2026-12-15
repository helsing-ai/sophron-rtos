// @relation(SPH-KRN-023, SPH-KRN-024, SPH-KRN-030, SPH-KRN-031, SPH-STK-030, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of notifications, receive and interrupts.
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

use hs_sophron_kernel::EventKind;
use hs_sophron_task::{FaultKind, FaultRecord, Syscall, SyscallReturn};
use support::{FAULT_BIT, Harness, notified, qm, safety, task};

/// @relation(SPH-KRN-023, scope=function, role=Verifies)
#[test]
fn post_wakes_a_receiver_waiting_on_the_bits() {
    let mut harness = Harness::boot(&[safety(0), safety(1).posts(0b01)], &[]);
    harness.call(Syscall::Recv {
        mask: 0b110,
        accept_requests: false,
    });
    assert_eq!(harness.running(), Some(1));
    let outcome = harness.call(Syscall::Post {
        to: task(0),
        bits: 0b010,
    });
    assert_eq!(outcome.run, Some(task(0)));
    assert_eq!(outcome.result, notified(0b010));
}

/// @relation(SPH-KRN-023, SPH-KRN-024, scope=function, role=Verifies)
#[test]
fn bits_outside_the_mask_stay_pending() {
    let mut harness = Harness::boot(&[safety(0), safety(1).posts(0b01)], &[]);
    harness.call(Syscall::Recv {
        mask: 0b001,
        accept_requests: false,
    });
    let outcome = harness.call(Syscall::Post {
        to: task(0),
        bits: 0b100,
    });
    assert_eq!(outcome.run, Some(task(1)), "the receiver does not wake");
    assert_eq!(outcome.result, Some(SyscallReturn::Done));
    harness.call(Syscall::Post {
        to: task(0),
        bits: 0b001,
    });
    assert_eq!(harness.last.result, notified(0b001));
    let outcome = harness.call(Syscall::Recv {
        mask: 0b100,
        accept_requests: false,
    });
    assert_eq!(
        outcome.result,
        notified(0b100),
        "pending bits return at once"
    );
}

/// @relation(SPH-KRN-023, SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn post_without_permission_faults_the_caller() {
    let mut harness = Harness::boot(&[safety(0), qm(1)], &[]);
    harness.block();
    harness.call(Syscall::Post {
        to: task(0),
        bits: 1,
    });
    assert_eq!(
        harness.running(),
        Some(0),
        "the supervisor gets the fault report"
    );
    assert_eq!(harness.last.result, notified(FAULT_BIT));
}

/// @relation(SPH-KRN-024, scope=function, role=Verifies)
#[test]
fn notification_is_returned_before_a_waiting_request() {
    let mut harness = Harness::boot(&[safety(0).posts(0b10), safety(1), qm(2).sends(0b10)], &[]);
    harness.call(Syscall::Post {
        to: task(1),
        bits: 0b1,
    });
    harness.block();
    assert_eq!(harness.running(), Some(1));
    let outcome = harness.call(Syscall::Recv {
        mask: 0b1,
        accept_requests: true,
    });
    assert_eq!(outcome.result, notified(0b1));
}

/// @relation(SPH-KRN-030, SPH-KRN-031, scope=function, role=Verifies)
#[test]
fn interrupt_posts_to_the_owner_and_stays_masked_until_unmasked() {
    let mut harness = Harness::boot(&[safety(0), qm(1)], &[(9, 1, 0b1000)]);
    harness.block();
    harness.call(Syscall::UnmaskIrq { irq: 9 });
    assert_eq!(harness.last.masked_irqs & 1, 0);
    harness.call(Syscall::Recv {
        mask: 0b1000,
        accept_requests: false,
    });
    assert_eq!(harness.running(), None);
    let outcome = harness.irq(9);
    assert_eq!(outcome.run, Some(task(1)));
    assert_eq!(outcome.result, notified(0b1000));
    assert_eq!(outcome.masked_irqs & 1, 1, "delivery masks the interrupt");
    harness.call(Syscall::UnmaskIrq { irq: 9 });
    assert_eq!(harness.last.masked_irqs & 1, 0);
}

/// @relation(SPH-KRN-030, SPH-KRN-051, scope=function, role=Verifies)
#[test]
fn interrupt_in_the_step_of_a_budget_overrun_reaches_its_owner() {
    let mut harness = Harness::boot(&[safety(0), qm(1).budget(200), qm(2)], &[(9, 2, 0b1000)]);
    harness.block();
    harness.call(Syscall::SetTimer {
        deadline_us: 50,
        bits: 1,
    });
    harness.block();
    assert_eq!(harness.running(), Some(2));
    harness.call(Syscall::UnmaskIrq { irq: 9 });
    harness.call(Syscall::Recv {
        mask: 0b1000,
        accept_requests: false,
    });
    assert_eq!(harness.alarm().run, Some(task(1)));
    let outcome = harness.event(300, EventKind::Interrupt { irq: 9 });
    assert_eq!(
        outcome.run,
        Some(task(0)),
        "the supervisor gets the overrun report"
    );
    assert_eq!(outcome.masked_irqs & 1, 1, "delivery masks the interrupt");
    let outcome = harness.block();
    assert_eq!(outcome.run, Some(task(2)));
    assert_eq!(outcome.result, notified(0b1000));
}

/// @relation(SPH-KRN-031, SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn unmask_by_a_task_that_is_not_the_owner_faults_it() {
    let mut harness = Harness::boot(&[safety(0), qm(1), qm(2)], &[(9, 1, 1)]);
    harness.run_until(2);
    harness.call(Syscall::UnmaskIrq { irq: 9 });
    let record = fault_record_after_report(&mut harness);
    assert_eq!(record.faults[2], Some(FaultKind::SyscallViolation));
    let mut unknown = Harness::boot(&[safety(0), qm(1)], &[]);
    unknown.block();
    unknown.call(Syscall::UnmaskIrq { irq: 3 });
    let record = fault_record_after_report(&mut unknown);
    assert_eq!(record.faults[1], Some(FaultKind::SyscallViolation));
}

/// Reads the fault record from the supervisor, which runs after a fault report.
fn fault_record_after_report(harness: &mut Harness) -> FaultRecord {
    assert_eq!(harness.running(), Some(0));
    let outcome = harness.call(Syscall::Faults { part: 0 });
    let Some(SyscallReturn::Faults(part)) = outcome.result else {
        panic!("fault record expected, got {outcome:?}");
    };
    let mut record = FaultRecord::CLEAR;
    record.apply(0, &part);
    record
}
