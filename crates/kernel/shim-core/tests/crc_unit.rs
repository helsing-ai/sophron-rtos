// @relation(SPH-PORT-101, SPH-SHIM-058, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the CRC unit of a chip in the image check at boot: the shim core computes the CRC of the
//! kernel image and of each task image with the operation of the chip layer when the chip gives one,
//! and in software when it does not.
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

use hs_sophron_shim_core::{BootAreas, DeviceAreas, ShimCore};
use std::collections::BTreeMap;
use support::{
    Action, KERNEL_LENGTH, KERNEL_START, MODEL_TASK_AREAS, ModelArch, ModelChip, code_base,
    flash_byte, make_state, qm, safety, table,
};

/// The ranges that the CRC unit computed, in order.
fn unit_ranges(chip: &ModelChip) -> Vec<(u32, u32)> {
    chip.actions
        .iter()
        .filter_map(|action| match action {
            Action::ChipCrc { start, length } => Some((*start, *length)),
            _ => None,
        })
        .collect()
}

/// Tells whether the architecture layer read a byte of the image that starts at `start`.
fn read_from(arch: &ModelArch, start: u32) -> bool {
    arch.actions
        .iter()
        .any(|action| matches!(action, Action::Read { address, .. } if *address == start))
}

/// @relation(SPH-PORT-101, SPH-SHIM-058, scope=function, role=Verifies)
#[test]
fn a_chip_with_a_crc_unit_computes_the_crc_of_each_image() {
    let bytes = table(&[safety(), qm()], &[]);
    let shim = ShimCore::boot(
        make_state(),
        &bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ModelChip::with_crc_unit(BTreeMap::new()),
    );
    assert!(!shim.halted(), "intact images boot");
    let ranges = unit_ranges(shim.chip());
    assert_eq!(ranges.len(), 3, "the kernel image and two task images");
    assert_eq!(ranges[0], (KERNEL_START, KERNEL_LENGTH));
    assert_eq!(ranges[1].0, code_base(0));
    assert_eq!(ranges[2].0, code_base(1));
    for (start, _) in ranges {
        assert!(
            !read_from(shim.arch(), start),
            "no software CRC of 0x{start:08x}"
        );
    }
}

/// @relation(SPH-PORT-101, SPH-SHIM-058, scope=function, role=Verifies)
#[test]
fn a_chip_without_a_crc_unit_computes_the_crc_in_software() {
    let bytes = table(&[safety(), qm()], &[]);
    let shim = ShimCore::boot(
        make_state(),
        &bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ModelChip::new(),
    );
    assert!(!shim.halted());
    assert!(unit_ranges(shim.chip()).is_empty());
    assert!(read_from(shim.arch(), KERNEL_START));
    assert!(read_from(shim.arch(), code_base(0)));
    assert!(read_from(shim.arch(), code_base(1)));
}

/// The result of the unit decides the check: a changed byte that the unit reads, and a unit that
/// gives a wrong value, each enter the safe state before the first task.
/// @relation(SPH-PORT-101, SPH-SHIM-058, scope=function, role=Verifies)
#[test]
fn the_crc_of_the_unit_decides_the_image_check() {
    let bytes = table(&[safety(), qm()], &[]);
    for address in [KERNEL_START + 7, code_base(1) + 0x40] {
        let mut flash = BTreeMap::new();
        flash.insert(address, flash_byte(address) ^ 0x10);
        let shim = ShimCore::boot(
            make_state(),
            &bytes,
            &BootAreas {
                memory: &MODEL_TASK_AREAS,
                board: DeviceAreas::NONE,
            },
            ModelArch::new(8),
            ModelChip::with_crc_unit(flash),
        );
        assert!(shim.halted(), "0x{address:08x}");
        assert!(
            !shim
                .chip()
                .actions
                .iter()
                .any(|a| matches!(a, Action::Prepare(_))),
            "no peripheral is prepared"
        );
    }
    let mut wrong = ModelChip::with_crc_unit(BTreeMap::new());
    wrong.crc_offset = 1;
    let shim = ShimCore::boot(
        make_state(),
        &bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        wrong,
    );
    assert!(shim.halted(), "a unit that computes a wrong value");
}
