// @relation(SPH-SHIM-025, SPH-SHIM-048, SPH-SHIM-049, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of one trap of a divided line that gives more than one source event, when the outcome of
//! an earlier event of the same trap changes the state: the safe state, or a mask of a later source.
//! The model chip divides line 28 into sources 64 to 71.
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

use hs_sophron_shim_core::{BootAreas, DeviceAreas, ShimCore, Trap};
use hs_sophron_task::{Span, Syscall, TaskIndex};
use support::{
    Action, DIVIDED_LINE, MODEL_TASK_AREAS, ModelArch, ModelChip, make_state, qm, recv_all, safety,
    set_call, table,
};

type Shim<'table> = ShimCore<'table, 'table, ModelArch, ModelChip>;

/// Task 1 owns source 64 (record 0); task 2 owns source 65 (record 1).
const IRQS: [(u8, u8, u32); 2] = [(64, 1, 0b10), (65, 2, 0b100)];

/// More than the budget of each task of a test table.
const PAST_THE_BUDGET_US: u64 = 20_000;

fn call(shim: &mut Shim<'_>, call: Syscall) {
    let task = shim.running().expect("a task runs").0;
    set_call(shim.arch_mut(), task, call, Span::EMPTY, Span::EMPTY);
    shim.chip_mut().now_us += 1;
    shim.trap(Trap::Syscall);
}

fn block(shim: &mut Shim<'_>) {
    let task = shim.running().expect("a task runs").0;
    let (recv, outbox, inbox) = recv_all(task);
    set_call(shim.arch_mut(), task, recv, outbox, inbox);
    shim.chip_mut().now_us += 1;
    shim.trap(Trap::Syscall);
}

fn safe_states(shim: &Shim<'_>) -> usize {
    shim.chip()
        .actions
        .iter()
        .filter(|action| **action == Action::SafeState)
        .count()
}

/// The first source event of a trap reaches the kernel core while a safety task runs past its
/// budget, so its outcome commands the safe state. The shim core then gives no event of the second
/// source, and enters the safe state one time only (SPH-SHIM-025).
/// @relation(SPH-SHIM-025, SPH-SHIM-048, scope=function, role=Verifies)
#[test]
fn no_source_event_follows_the_safe_state_in_the_same_trap() {
    let bytes = table(&[safety(), qm(), qm()], &IRQS);
    let mut shim = ShimCore::boot(
        make_state(),
        &bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ModelChip::new(),
    );
    call(
        &mut shim,
        Syscall::SetTimer {
            deadline_us: 10,
            bits: 1,
        },
    );
    call(
        &mut shim,
        Syscall::Recv {
            mask: 1,
            accept_requests: false,
        },
    );
    call(&mut shim, Syscall::UnmaskIrq { irq: 64 });
    block(&mut shim);
    call(&mut shim, Syscall::UnmaskIrq { irq: 65 });
    block(&mut shim);
    assert_eq!(shim.running(), None, "each task waits");
    shim.chip_mut().now_us = 10;
    shim.trap(Trap::Alarm);
    assert_eq!(shim.running(), Some(TaskIndex(0)), "the timer wakes task 0");
    shim.chip_mut().now_us += PAST_THE_BUDGET_US;
    shim.chip_mut().pending = 0b11;
    shim.trap(Trap::Interrupt(DIVIDED_LINE));
    assert!(shim.halted(), "the overrun of the safety task");
    assert!(shim.chip().safe);
    assert_eq!(
        safe_states(&shim),
        1,
        "no second event reaches the kernel core: {:?}",
        shim.chip().actions
    );
    assert_eq!(shim.running(), None);
}

/// The first source event of a trap reaches the kernel core while the owner of the second source
/// runs past its budget. The kernel core stops the owner and masks its source, so the shim core
/// holds the second source and does not give it: the kernel core never sees a masked interrupt
/// (SPH-SHIM-049).
/// @relation(SPH-SHIM-048, SPH-SHIM-049, scope=function, role=Verifies)
#[test]
fn a_source_that_an_earlier_event_of_the_trap_masks_is_held() {
    let bytes = table(&[safety(), qm(), qm()], &IRQS);
    let mut shim = ShimCore::boot(
        make_state(),
        &bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ModelChip::new(),
    );
    block(&mut shim);
    call(&mut shim, Syscall::UnmaskIrq { irq: 64 });
    block(&mut shim);
    call(&mut shim, Syscall::UnmaskIrq { irq: 65 });
    assert_eq!(shim.running(), Some(TaskIndex(2)), "the owner of source 65");
    shim.chip_mut().now_us += PAST_THE_BUDGET_US;
    shim.chip_mut().pending = 0b11;
    shim.trap(Trap::Interrupt(DIVIDED_LINE));
    assert!(
        !shim.halted(),
        "an event of the masked source would be a contract violation"
    );
    assert_eq!(
        shim.running(),
        Some(TaskIndex(0)),
        "the supervisor gets the fault of task 2"
    );
}
