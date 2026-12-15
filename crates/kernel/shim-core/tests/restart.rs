// @relation(SPH-SHIM-042, SPH-SHIM-043, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the memory that a restart sets to zero: the data region of the restarted task and each
//! region that it shares, and not a cell that it writes.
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
use hs_sophron_table::{REGION_READ, REGION_SHARED, REGION_WRITE, RegionEntry};
use hs_sophron_task::{FaultKind, Span, Syscall, TaskIndex};
use support::{
    Action, MEMORY_BASE, MODEL_TASK_AREAS, ModelArch, ModelChip, STACK_BYTES, data_base,
    make_state, qm, recv_all, regions_of, safety, set_call, table_of,
};

type Shim<'table> = ShimCore<'table, 'table, ModelArch, ModelChip>;

/// A cell that task 1 writes.
const CELL: RegionEntry = RegionEntry {
    base: MEMORY_BASE + 0x8000,
    size: 0x100,
    attributes: REGION_READ | REGION_WRITE,
};

/// A buffer that task 1 shares with task 2.
const SHARED: RegionEntry = RegionEntry {
    base: MEMORY_BASE + 0x9000,
    size: 0x200,
    attributes: REGION_READ | REGION_WRITE | REGION_SHARED,
};

/// A supervisor, a QM task with a cell and a shared buffer, and its QM peer.
fn system() -> Vec<u8> {
    let mut task = regions_of(1).to_vec();
    task.push(CELL);
    task.push(SHARED);
    let mut peer = regions_of(2).to_vec();
    peer.push(SHARED);
    table_of(
        &[
            (safety(), regions_of(0).to_vec(), STACK_BYTES),
            (qm(), task, STACK_BYTES),
            (qm(), peer, STACK_BYTES),
        ],
        &[],
    )
}

fn call(shim: &mut Shim<'_>, call: Syscall, outbox: Span, inbox: Span) {
    let task = shim.running().expect("a task runs").0;
    set_call(shim.arch_mut(), task, call, outbox, inbox);
    shim.chip_mut().now_us += 1;
    shim.trap(Trap::Syscall);
}

fn block(shim: &mut Shim<'_>) {
    let task = shim.running().expect("a task runs").0;
    let (recv, outbox, inbox) = recv_all(task);
    call(shim, recv, outbox, inbox);
}

/// Boots the system, writes a pattern into the memory of task 1, faults it, and restarts it. Gives
/// the shim and the index of the first action after the fault.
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
    assert!(!shim.halted());
    block(&mut shim);
    assert_eq!(shim.running(), Some(TaskIndex(1)));
    shim.arch_mut().write(data_base(1), &[0xAA; 64]);
    shim.arch_mut().write(CELL.base, &[0xBB; 16]);
    shim.arch_mut().write(SHARED.base, &[0xCC; 16]);
    shim.trap(Trap::TaskFault(Some(FaultKind::Panic)));
    let after_fault = shim.arch().actions.len();
    call(
        &mut shim,
        Syscall::Restart { task: TaskIndex(1) },
        Span::EMPTY,
        Span::EMPTY,
    );
    (shim, after_fault)
}

/// @relation(SPH-SHIM-042, scope=function, role=Verifies)
#[test]
fn a_restart_zeroes_the_data_region_and_the_stack_of_the_task() {
    let bytes = system();
    let (shim, after_fault) = restart_task_one(&bytes);
    assert_eq!(shim.arch().read(data_base(1), 64), &[0; 64]);
    let actions = &shim.arch().actions[after_fault..];
    let zero = actions
        .iter()
        .position(|a| matches!(a, Action::Zero { base, .. } if *base == data_base(1)))
        .expect("the data region is zeroed");
    let reset = actions
        .iter()
        .position(|a| matches!(a, Action::Reset { task: 1, .. }))
        .expect("the task is reset");
    assert!(zero < reset, "the zero comes before the entry point is set");
}

/// @relation(SPH-SHIM-042, scope=function, role=Verifies)
#[test]
fn a_restart_leaves_a_cell_of_the_task_unchanged() {
    let bytes = system();
    let (shim, _) = restart_task_one(&bytes);
    assert_eq!(shim.arch().read(CELL.base, 16), &[0xBB; 16]);
}

/// @relation(SPH-SHIM-043, scope=function, role=Verifies)
#[test]
fn a_restart_zeroes_a_buffer_that_the_task_shares() {
    let bytes = system();
    let (shim, after_fault) = restart_task_one(&bytes);
    assert_eq!(shim.arch().read(SHARED.base, 16), &[0; 16]);
    let actions = &shim.arch().actions[after_fault..];
    let zero = actions
        .iter()
        .position(|a| matches!(a, Action::Zero { base, .. } if *base == SHARED.base))
        .expect("the shared buffer is zeroed");
    let select = actions
        .iter()
        .position(|a| matches!(a, Action::Select(Some(_))))
        .expect("a task runs after the restart");
    assert!(zero < select, "the zero comes before any task runs");
}

/// @relation(SPH-SHIM-042, SPH-SHIM-004, scope=function, role=Verifies)
#[test]
fn a_restart_zeroes_no_memory_of_another_task() {
    let bytes = system();
    let (shim, after_fault) = restart_task_one(&bytes);
    for action in &shim.arch().actions[after_fault..] {
        let Action::Zero { base, .. } = action else {
            continue;
        };
        assert!(
            *base == data_base(1) || *base == SHARED.base,
            "zeroed 0x{base:08x}, which task 1 does not own or share"
        );
    }
}
