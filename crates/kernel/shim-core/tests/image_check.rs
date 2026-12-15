// @relation(SPH-SHIM-058, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the image check at boot: the CRC-32C of the image table, of the kernel image and of each
//! task image against the image table.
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

use hs_sophron_shim_core::{BootAreas, DeviceAreas, ShimCore};
use hs_sophron_table::{KernelImage, Table, TaskImage, seal};
use support::{
    Action, KERNEL_LENGTH, KERNEL_START, MODEL_TASK_AREAS, ModelArch, ModelChip, TASK_IMAGE_LENGTH,
    code_base, flash_byte, make_state, qm, safety, table,
};

fn boot(bytes: &[u8], arch: ModelArch) -> ShimCore<'_, '_, ModelArch, ModelChip> {
    ShimCore::boot(
        make_state(),
        bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        arch,
        ModelChip::new(),
    )
}

/// The safe state came before any change of memory and before the first task.
fn refused_before_any_change(shim: &ShimCore<'_, '_, ModelArch, ModelChip>) -> bool {
    let arch_changed = shim.arch().actions.iter().any(|action| {
        matches!(
            action,
            Action::Zero { .. } | Action::Reset { .. } | Action::Select(Some(_))
        )
    });
    let chip = &shim.chip().actions;
    shim.halted() && !arch_changed && !chip.iter().any(|a| matches!(a, Action::Prepare(_)))
}

/// The model flash with one byte at `address` changed.
fn flash_with_one_change(address: u32) -> ModelArch {
    let mut arch = ModelArch::new(8);
    arch.flash.insert(address, flash_byte(address) ^ 0x01);
    arch
}

/// Gives the table with its image part sealed again with these records.
fn resealed(kernel: KernelImage, tasks: &[TaskImage]) -> Vec<u8> {
    let mut bytes = table(&[safety(), qm()], &[]);
    seal(&mut bytes, &kernel, tasks).expect("the table seals");
    bytes
}

/// The image records of [`table`] for the two tasks.
fn task_images() -> Vec<TaskImage> {
    let bytes = table(&[safety(), qm()], &[]);
    let parsed = Table::parse(&bytes).expect("a test table");
    (0..2).map(|i| parsed.task_image(i).unwrap()).collect()
}

fn kernel_image() -> KernelImage {
    let bytes = table(&[safety(), qm()], &[]);
    Table::parse(&bytes).unwrap().kernel_image().unwrap()
}

/// @relation(SPH-SHIM-058, scope=function, role=Verifies)
#[test]
fn intact_images_boot() {
    let bytes = table(&[safety(), qm()], &[]);
    let shim = boot(&bytes, ModelArch::new(8));
    assert!(!shim.halted());
    assert!(
        shim.arch()
            .actions
            .iter()
            .any(|a| matches!(a, Action::Select(Some(_)))),
        "a task runs"
    );
}

/// @relation(SPH-SHIM-058, scope=function, role=Verifies)
#[test]
fn a_changed_byte_of_the_kernel_image_enters_the_safe_state() {
    let bytes = table(&[safety(), qm()], &[]);
    for address in [
        KERNEL_START,
        KERNEL_START + 0x41,
        KERNEL_START + KERNEL_LENGTH - 1,
    ] {
        let shim = boot(&bytes, flash_with_one_change(address));
        assert!(refused_before_any_change(&shim), "0x{address:08x}");
    }
    let past = boot(&bytes, flash_with_one_change(KERNEL_START + KERNEL_LENGTH));
    assert!(
        !past.halted(),
        "a byte after the kernel image is not part of it"
    );
}

/// @relation(SPH-SHIM-058, scope=function, role=Verifies)
#[test]
fn a_changed_byte_of_a_task_image_enters_the_safe_state() {
    let bytes = table(&[safety(), qm()], &[]);
    for task in 0..2u8 {
        for offset in [0, 0x3F, 0x40, TASK_IMAGE_LENGTH - 1] {
            let shim = boot(&bytes, flash_with_one_change(code_base(task) + offset));
            assert!(
                refused_before_any_change(&shim),
                "task {task} offset {offset}"
            );
        }
    }
    let past = boot(
        &bytes,
        flash_with_one_change(code_base(1) + TASK_IMAGE_LENGTH),
    );
    assert!(
        !past.halted(),
        "a byte of the code region after the image is not part of it"
    );
}

/// @relation(SPH-SHIM-058, scope=function, role=Verifies)
#[test]
fn a_changed_byte_of_the_image_table_enters_the_safe_state() {
    let good = table(&[safety(), qm()], &[]);
    // A byte of a record that the parser accepts with any value: the budget of task 0.
    let budget = hs_sophron_table::HEADER_LEN + 24;
    let mut bytes = good.clone();
    bytes[budget] ^= 0x01;
    assert!(Table::parse(&bytes).is_ok(), "the change parses");
    assert!(refused_before_any_change(&boot(&bytes, ModelArch::new(8))));
    let mut crc = good;
    let last = crc.len() - 1;
    crc[last] ^= 0x80;
    assert!(refused_before_any_change(&boot(&crc, ModelArch::new(8))));
}

/// @relation(SPH-SHIM-058, scope=function, role=Verifies)
#[test]
fn a_table_that_the_build_did_not_seal_enters_the_safe_state() {
    let zero_kernel = KernelImage {
        length: 0,
        crc: hs_sophron_table::crc32c(&[]),
        ..kernel_image()
    };
    let bytes = resealed(zero_kernel, &task_images());
    assert!(refused_before_any_change(&boot(&bytes, ModelArch::new(8))));
    let mut tasks = task_images();
    tasks[1] = TaskImage {
        length: 0,
        crc: hs_sophron_table::crc32c(&[]),
    };
    let bytes = resealed(kernel_image(), &tasks);
    assert!(refused_before_any_change(&boot(&bytes, ModelArch::new(8))));
}

/// @relation(SPH-SHIM-058, scope=function, role=Verifies)
#[test]
fn a_task_image_longer_than_its_code_region_enters_the_safe_state() {
    let mut tasks = task_images();
    // The code region of each test task is 0x1000 bytes.
    tasks[0].length = 0x1001;
    let bytes = resealed(kernel_image(), &tasks);
    assert!(refused_before_any_change(&boot(&bytes, ModelArch::new(8))));
}

/// @relation(SPH-SHIM-058, scope=function, role=Verifies)
#[test]
fn a_kernel_image_past_the_end_of_the_address_space_enters_the_safe_state() {
    let wrapped = KernelImage {
        start: 0xFFFF_FF00,
        length: 0x200,
        crc: 0,
    };
    let bytes = resealed(wrapped, &task_images());
    assert!(refused_before_any_change(&boot(&bytes, ModelArch::new(8))));
}
