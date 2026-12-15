// @relation(SPH-SHIM-055, SPH-SHIM-056, SPH-SHIM-049, SPH-KRN-063, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the interrupt state at a restart: no interrupt that the earlier run of a task left
//! pending reaches the restarted task.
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
use hs_sophron_task::{FaultKind, Span, Syscall, SyscallReturn, TaskIndex, decode_return};
use support::{
    Action, DIVIDED_LINE, MODEL_TASK_AREAS, ModelArch, ModelChip, make_state, qm, recv_all, safety,
    set_call, table,
};

type Shim<'table> = ShimCore<'table, 'table, ModelArch, ModelChip>;

/// The notification bit of the source that task 1 owns.
const SOURCE_BIT: u32 = 0b10;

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

/// Gives the notification bits of each result that task `task` got after action `from`.
fn notifications_since(shim: &Shim<'_>, task: u8, from: usize) -> Vec<u32> {
    shim.arch().actions[from..]
        .iter()
        .filter_map(|action| {
            let Action::Result(to, words) = action else {
                return None;
            };
            if *to != task {
                return None;
            }
            match decode_return(words) {
                Some(SyscallReturn::Notified(bits)) => Some(bits),
                _ => None,
            }
        })
        .collect()
}

/// @relation(SPH-SHIM-055, SPH-SHIM-049, SPH-KRN-063, scope=function, role=Verifies)
#[test]
fn a_held_source_of_the_earlier_run_does_not_reach_the_restarted_task() {
    // Task 1 owns source 64 of the divided line.
    let bytes = table(&[safety(), qm()], &[(64, 1, SOURCE_BIT)]);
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
    // The source fires: task 1 gets it, and the kernel masks the source.
    shim.chip_mut().pending = 0b01;
    shim.trap(Trap::Interrupt(DIVIDED_LINE));
    assert_eq!(shim.running(), Some(TaskIndex(1)));
    // The source fires again while it is masked: the shim core holds it.
    shim.chip_mut().pending = 0b01;
    shim.trap(Trap::Interrupt(DIVIDED_LINE));
    // Task 1 faults before it unmasks the source, and the supervisor restarts it.
    shim.trap(Trap::TaskFault(Some(FaultKind::Panic)));
    assert_eq!(shim.running(), Some(TaskIndex(0)), "the supervisor runs");
    call(&mut shim, Syscall::Restart { task: TaskIndex(1) });
    block(&mut shim);
    assert_eq!(
        shim.running(),
        Some(TaskIndex(1)),
        "the restarted task runs"
    );
    let restarted = shim.arch().actions.len();
    // The restarted task unmasks its source and waits. No source fired after the restart.
    call(&mut shim, Syscall::UnmaskIrq { irq: 64 });
    block(&mut shim);
    assert_eq!(
        notifications_since(&shim, 1, restarted),
        Vec::<u32>::new(),
        "the restarted task got a notification of its earlier run"
    );
    assert_eq!(shim.running(), None, "the restarted task waits");
}

/// The interrupt line that task 1 owns.
const LINE: u8 = 9;

/// Boots a supervisor and a QM task 1, lets task 1 run, faults it and restarts it. Gives the shim and
/// the index of the first action of the restart.
fn restart_task_one(bytes: &[u8]) -> (Shim<'_>, usize) {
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
    block(&mut shim);
    assert_eq!(shim.running(), Some(TaskIndex(1)));
    shim.trap(Trap::TaskFault(Some(FaultKind::Panic)));
    let from = shim.arch().actions.len();
    let chip_from = shim.chip().actions.len();
    call(&mut shim, Syscall::Restart { task: TaskIndex(1) });
    assert!(!shim.halted());
    shim.chip_mut().actions.drain(..chip_from);
    (shim, from)
}

/// @relation(SPH-SHIM-055, SPH-SHIM-056, scope=function, role=Verifies)
#[test]
fn a_restart_clears_each_interrupt_line_of_the_task_in_both_controllers() {
    let bytes = table(&[safety(), qm(), qm()], &[(LINE, 1, 0b1), (12, 2, 0b1)]);
    let (shim, from) = restart_task_one(&bytes);
    let arch = &shim.arch().actions[from..];
    assert!(arch.contains(&Action::ClearPending(LINE)));
    assert!(
        !arch.contains(&Action::ClearPending(12)),
        "an interrupt of another task keeps its pending state"
    );
    let chip = &shim.chip().actions;
    let reset = chip
        .iter()
        .position(|a| *a == Action::ResetPeripherals(1))
        .expect("the peripherals are reset");
    let acknowledge = chip
        .iter()
        .position(|a| *a == Action::Acknowledge(LINE))
        .expect("the shared controller is cleared");
    assert!(
        reset < acknowledge,
        "the clear follows the peripheral reset"
    );
    assert!(!chip.contains(&Action::Acknowledge(12)));
    let clear = arch
        .iter()
        .position(|a| *a == Action::ClearPending(LINE))
        .unwrap();
    let select = arch
        .iter()
        .position(|a| matches!(a, Action::Select(Some(_))))
        .expect("a task runs after the restart");
    assert!(clear < select, "the clear comes before any task runs");
}

/// @relation(SPH-SHIM-055, scope=function, role=Verifies)
#[test]
fn a_restart_reads_the_line_of_a_source_of_the_task_and_clears_it() {
    let bytes = table(&[safety(), qm()], &[(64, 1, SOURCE_BIT)]);
    let (shim, from) = restart_task_one(&bytes);
    assert!(
        shim.chip()
            .actions
            .contains(&Action::ReadSources(DIVIDED_LINE)),
        "the chip layer reads and clears the sources of the line"
    );
    assert!(
        shim.arch().actions[from..].contains(&Action::ClearPending(DIVIDED_LINE)),
        "the processor controller clears the line"
    );
}

/// @relation(SPH-SHIM-055, SPH-SHIM-049, scope=function, role=Verifies)
#[test]
fn a_restart_keeps_a_source_of_another_task_that_the_clear_reads() {
    // Task 1 owns source 64 and task 2 owns source 65, on one line.
    let bytes = table(
        &[safety(), qm(), qm()],
        &[(64, 1, SOURCE_BIT), (65, 2, 0b100)],
    );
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
    assert_eq!(shim.running(), Some(TaskIndex(2)));
    call(&mut shim, Syscall::UnmaskIrq { irq: 65 });
    block(&mut shim);
    // Source 64 wakes task 1, which faults; the supervisor runs.
    shim.chip_mut().pending = 0b01;
    shim.trap(Trap::Interrupt(DIVIDED_LINE));
    assert_eq!(shim.running(), Some(TaskIndex(1)));
    shim.trap(Trap::TaskFault(Some(FaultKind::Panic)));
    assert_eq!(shim.running(), Some(TaskIndex(0)));
    // Both sources are pending in the hardware while the supervisor restarts task 1.
    shim.chip_mut().pending = 0b11;
    call(&mut shim, Syscall::Restart { task: TaskIndex(1) });
    let restarted = shim.arch().actions.len();
    block(&mut shim);
    assert_eq!(
        shim.running(),
        Some(TaskIndex(1)),
        "the restarted task runs"
    );
    block(&mut shim);
    assert_eq!(
        notifications_since(&shim, 1, restarted),
        Vec::<u32>::new(),
        "the source of the restarted task is dropped"
    );
    assert_eq!(shim.running(), Some(TaskIndex(2)));
    assert_eq!(
        notifications_since(&shim, 2, restarted),
        vec![0b100],
        "the source of task 2 that the clear read reaches task 2"
    );
}
