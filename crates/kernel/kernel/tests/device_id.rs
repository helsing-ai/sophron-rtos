// @relation(SPH-KRN-083, SPH-KRN-084, SPH-KRN-085, SPH-STK-034, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the device ID system call.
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

use hs_sophron_task::{DeviceId, Syscall, SyscallReturn};
use support::{Harness, qm, safety, table};

fn id() -> DeviceId {
    DeviceId::new([0x0012_0034, 0x3456_7801, 0x4142_4344, 0], 96).expect("a 96-bit ID")
}

/// @relation(SPH-KRN-083, SPH-KRN-085, scope=function, role=Verifies)
#[test]
fn the_call_gives_the_id_of_the_boot_event() {
    let mut harness = Harness::boot_with_id(&table(&[safety(0)], &[]), Some(id()));
    let outcome = harness.call(Syscall::DeviceId);
    assert_eq!(outcome.run, Some(support::task(0)));
    assert_eq!(outcome.result, Some(SyscallReturn::DeviceId(Some(id()))));
    let again = harness.call(Syscall::DeviceId);
    assert_eq!(again.result, outcome.result, "each call gives the same ID");
}

/// @relation(SPH-KRN-083, scope=function, role=Verifies)
#[test]
fn the_call_gives_none_when_the_boot_event_carried_none() {
    let mut harness = Harness::boot(&[safety(0)], &[]);
    let outcome = harness.call(Syscall::DeviceId);
    assert_eq!(outcome.result, Some(SyscallReturn::DeviceId(None)));
}

/// Each task of each band gets the ID with no grant: the test table grants nothing, and only task
/// 0 is the supervisor. A call that the kernel refused would fault the task, so the task would not
/// run on with the result.
/// @relation(SPH-KRN-084, scope=function, role=Verifies)
#[test]
fn each_task_makes_the_call_with_no_grant() {
    let bytes = table(&[safety(0), safety(1), qm(2)], &[]);
    let mut harness = Harness::boot_with_id(&bytes, Some(id()));
    for index in 0..3 {
        assert_eq!(harness.running(), Some(index));
        let outcome = harness.call(Syscall::DeviceId);
        assert_eq!(outcome.result, Some(SyscallReturn::DeviceId(Some(id()))));
        assert_eq!(harness.running(), Some(index), "the call does not block");
        harness.block();
    }
    assert_eq!(harness.kernel.halt_reason(), None);
}
