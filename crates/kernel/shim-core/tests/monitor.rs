// @relation(SPH-DBG-060, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of what the shim core gives the system monitor (SPH-DBG-060). They run with the
//! `monitor` feature only.
#![cfg(feature = "monitor")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

mod support;

use hs_sophron_kernel::EventKind;
use hs_sophron_shim_core::{BootAreas, DeviceAreas, ShimCore, Trap};
use hs_sophron_task::{FaultKind, TaskIndex};
use support::{
    MODEL_TASK_AREAS, ModelArch, ModelChip, make_state, qm, recv_all, safety, set_call, table,
};

type Shim<'table> = ShimCore<'table, 'table, ModelArch, ModelChip>;

/// Boots a supervisor and a QM task, takes the boot event, and blocks the supervisor in a receive,
/// so that the QM task runs.
fn booted(bytes: &[u8]) -> Shim<'_> {
    let mut shim = ShimCore::boot(
        make_state(),
        bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ModelChip::new(),
    );
    let (event, outcome) = shim.take_last().expect("the boot event");
    match event.kind {
        EventKind::Boot { .. } => {}
        other @ (EventKind::Syscall { .. }
        | EventKind::Alarm
        | EventKind::Interrupt { .. }
        | EventKind::Fault { .. }) => panic!("the first event is {other:?}"),
    }
    assert_eq!(outcome.run, Some(TaskIndex(0)));
    assert!(shim.take_last().is_none(), "the event is taken one time");
    let (recv, outbox, inbox) = recv_all(0);
    set_call(shim.arch_mut(), 0, recv, outbox, inbox);
    shim.chip_mut().now_us += 1;
    shim.trap(Trap::Syscall);
    assert_eq!(shim.running(), Some(TaskIndex(1)));
    shim
}

/// @relation(SPH-DBG-060, scope=function, role=Verifies)
#[test]
fn the_shim_gives_the_last_event_and_its_outcome() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = booted(&bytes);
    let (event, _) = shim.take_last().expect("the receive event");
    match event.kind {
        EventKind::Syscall { task, .. } => assert_eq!(task, TaskIndex(0)),
        other @ (EventKind::Boot { .. }
        | EventKind::Alarm
        | EventKind::Interrupt { .. }
        | EventKind::Fault { .. }) => panic!("the event is {other:?}"),
    }
    shim.chip_mut().now_us += 1;
    shim.trap(Trap::TaskFault(Some(FaultKind::IllegalInstruction)));
    let (event, _) = shim.take_last().expect("the fault event");
    match event.kind {
        EventKind::Fault { task, kind } => {
            assert_eq!(task, TaskIndex(1));
            assert_eq!(kind, FaultKind::IllegalInstruction);
        }
        other @ (EventKind::Boot { .. }
        | EventKind::Syscall { .. }
        | EventKind::Alarm
        | EventKind::Interrupt { .. }) => panic!("the event is {other:?}"),
    }
}

/// @relation(SPH-DBG-060, scope=function, role=Verifies)
#[test]
fn the_shim_gives_the_wait_state_and_the_faults_of_the_kernel() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = booted(&bytes);
    let waiting = shim.snapshot();
    assert_eq!(
        waiting.receiving, 0b01,
        "the supervisor waits in its receive"
    );
    assert_eq!(waiting.runnable, 0b10, "the QM task runs");
    shim.chip_mut().now_us += 1;
    shim.trap(Trap::TaskFault(Some(FaultKind::IllegalInstruction)));
    let faulted = shim.snapshot();
    assert_eq!(
        faulted.faults.faults[1],
        Some(FaultKind::IllegalInstruction)
    );
    assert_eq!(
        faulted.runnable, 0b01,
        "the fault wakes the supervisor, and the QM task stops"
    );
}
