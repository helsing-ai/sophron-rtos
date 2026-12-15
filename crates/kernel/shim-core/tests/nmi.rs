// @relation(SPH-SHIM-081, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the trap of the non-maskable interrupt in the shim core (SPH-SHIM-081): a double flash
//! error in the data of the running task lets the task continue, and each other report commands the
//! safe state.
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
use hs_sophron_table::{REGION_READ, REGION_WRITE, RegionEntry};
use support::{
    Action, CODE_BASE, KERNEL_LENGTH, KERNEL_START, MODEL_TASK_AREAS, ModelArch, ModelChip,
    STACK_BYTES, TASK_IMAGE_LENGTH, code_base, data_base, make_state, qm, recv_all, regions_of,
    safety, set_call, table_of,
};

type Shim<'table> = ShimCore<'table, 'table, ModelArch, ModelChip>;

/// The flash area that task 1 writes in the field: one region of its own, outside each image.
const STORE_BASE: u32 = CODE_BASE + 0x8_0000;
const STORE_SIZE: u32 = 0x1000;

/// A system of a supervisor and a QM task 1, with the store region of task 1 after its two regions.
fn store_table() -> Vec<u8> {
    let mut regions = regions_of(1).to_vec();
    regions.push(RegionEntry {
        base: STORE_BASE,
        size: STORE_SIZE,
        attributes: REGION_READ | REGION_WRITE,
    });
    table_of(
        &[
            (safety(), regions_of(0).to_vec(), STACK_BYTES),
            (qm(), regions, STACK_BYTES),
        ],
        &[],
    )
}

/// Boots the store system and lets task 1 run, as the task whose read raised the interrupt.
fn running_task_one(bytes: &[u8]) -> Shim<'_> {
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
    // The supervisor runs first; its wait for a notification lets task 1 run.
    let (call, outbox, inbox) = recv_all(0);
    set_call(shim.arch_mut(), 0, call, outbox, inbox);
    shim.trap(Trap::Syscall);
    assert_eq!(shim.running().map(|task| task.0), Some(1));
    shim
}

/// Gives the result of the trap of the non-maskable interrupt with a report of `address`.
fn after_nmi(address: Option<u32>) -> Shim<'static> {
    let bytes: &'static [u8] = Box::leak(store_table().into_boxed_slice());
    let mut shim = running_task_one(bytes);
    shim.chip_mut().nmi_address = address;
    shim.trap(Trap::Nmi);
    shim
}

/// A double flash error in a region of the running task, outside each image and the table, lets the
/// task continue, and the shim core gives the kernel core no event.
/// @relation(SPH-SHIM-081, scope=function, role=Verifies)
#[test]
fn a_double_error_in_the_data_of_the_running_task_continues() {
    let shim = after_nmi(Some(STORE_BASE + 0x40));
    assert!(!shim.halted());
    assert_eq!(shim.running().map(|task| task.0), Some(1));
    assert!(shim.chip().actions.contains(&Action::NmiReport));
}

/// A report with no address, for example a failure of the external oscillator, commands the safe
/// state.
/// @relation(SPH-SHIM-081, scope=function, role=Verifies)
#[test]
fn a_report_with_no_address_commands_the_safe_state() {
    assert!(after_nmi(None).halted());
}

/// A double error in an image, in the code region of the running task or in the kernel image,
/// commands the safe state, though the code region is a region of the task.
/// @relation(SPH-SHIM-081, scope=function, role=Verifies)
#[test]
fn a_double_error_in_an_image_commands_the_safe_state() {
    assert!(
        after_nmi(Some(code_base(1))).halted(),
        "the image of the task"
    );
    assert!(
        after_nmi(Some(code_base(1) + TASK_IMAGE_LENGTH - 16)).halted(),
        "the last word of the image of the task"
    );
    assert!(after_nmi(Some(KERNEL_START)).halted(), "the kernel image");
    assert!(
        after_nmi(Some(KERNEL_START + KERNEL_LENGTH - 16)).halted(),
        "the last word of the kernel image"
    );
}

/// A double error outside each region of the running task commands the safe state: the read of
/// another task cannot have caused it, and only the task that reads its data checks it.
/// @relation(SPH-SHIM-081, scope=function, role=Verifies)
#[test]
fn a_double_error_outside_the_regions_of_the_running_task_commands_the_safe_state() {
    assert!(
        after_nmi(Some(data_base(0))).halted(),
        "a region of another task"
    );
    assert!(
        after_nmi(Some(STORE_BASE + STORE_SIZE)).halted(),
        "after the store region"
    );
    assert!(
        after_nmi(Some(STORE_BASE - 16)).halted(),
        "before the store region"
    );
}

/// A double error at an address of another task commands the safe state: the running supervisor
/// owns no region that holds the store region of task 1.
/// @relation(SPH-SHIM-081, scope=function, role=Verifies)
#[test]
fn a_double_error_in_the_store_of_another_task_commands_the_safe_state() {
    let bytes = store_table();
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
    shim.chip_mut().nmi_address = Some(STORE_BASE);
    assert_eq!(shim.running().map(|task| task.0), Some(0));
    shim.trap(Trap::Nmi);
    assert!(shim.halted());
}

/// The non-maskable interrupt with no running task commands the safe state: no read of a task
/// raised it. The one task of the system waits, so the processor is idle.
/// @relation(SPH-SHIM-081, scope=function, role=Verifies)
#[test]
fn a_double_error_with_no_running_task_commands_the_safe_state() {
    let mut regions = regions_of(0).to_vec();
    regions.push(RegionEntry {
        base: STORE_BASE,
        size: STORE_SIZE,
        attributes: REGION_READ | REGION_WRITE,
    });
    let bytes = table_of(&[(safety(), regions, STACK_BYTES)], &[]);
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
    let (call, outbox, inbox) = recv_all(0);
    set_call(shim.arch_mut(), 0, call, outbox, inbox);
    shim.trap(Trap::Syscall);
    assert_eq!(shim.running(), None, "the supervisor waits");
    assert!(!shim.halted());
    shim.chip_mut().nmi_address = Some(STORE_BASE);
    shim.trap(Trap::Nmi);
    assert!(shim.halted());
}

/// The decision alone: an address in a region of the task and in an image, the table included, does
/// not continue; an address that only a region of the task holds does (SPH-SHIM-081).
/// @relation(SPH-SHIM-081, scope=function, role=Verifies)
#[test]
fn the_decision_refuses_each_image_area_and_each_address_outside_the_task() {
    use hs_sophron_shim_core::{Area, continues_after_flash_error};
    let regions = [RegionEntry {
        base: 0x0800_0000,
        size: 0x1_0000,
        attributes: REGION_READ | REGION_WRITE,
    }];
    // An image, then the image table.
    let images = [
        Area {
            base: 0x0800_0000,
            size: 0x100,
        },
        Area {
            base: 0x0800_8000,
            size: 0x40,
        },
    ];
    let cases: [(Option<u32>, bool, &str); 10] = [
        (Some(0x0800_4000), true, "the data of the task"),
        (Some(0x0800_0100), true, "after the image"),
        (Some(0x0800_00F0), false, "in the image"),
        (Some(0x0800_8000), false, "in the table"),
        (Some(0x0800_803F), false, "the last byte of the table"),
        (Some(0x0800_8040), true, "after the table"),
        (Some(0x0801_0000), false, "after the region"),
        (Some(0x07FF_FFFF), false, "before the region"),
        (Some(u32::MAX), false, "the end of the address space"),
        (None, false, "no address"),
    ];
    for (address, continues, case) in cases {
        assert_eq!(
            continues_after_flash_error(address, &regions, &images),
            continues,
            "{case}"
        );
    }
    assert!(
        !continues_after_flash_error(Some(0x0800_4000), &[], &images),
        "no region"
    );
}
