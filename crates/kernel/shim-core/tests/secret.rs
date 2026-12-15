// @relation(SPH-PORT-100, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the secret regions in the shim core: the safe state gets each region of the image table
//! with the secret attribute, and a table with a secret region that the safe state cannot clear
//! does not boot.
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
use hs_sophron_table::{REGION_DEVICE, REGION_SECRET, RegionEntry};
use hs_sophron_task::FaultKind;
use support::{
    Action, MODEL_TASK_AREAS, ModelArch, ModelChip, STACK_BYTES, make_state, qm, regions_of,
    safety, table, table_of,
};

/// The regions of a task whose data region is secret.
fn secret_regions_of(task: u8) -> Vec<RegionEntry> {
    let mut regions = regions_of(task).to_vec();
    regions[1].attributes |= REGION_SECRET;
    regions
}

/// @relation(SPH-PORT-100, scope=function, role=Verifies)
#[test]
fn the_safe_state_gets_each_secret_region_of_the_image_table() {
    let bytes = table_of(
        &[
            (safety(), regions_of(0).to_vec(), STACK_BYTES),
            (qm(), secret_regions_of(1), STACK_BYTES),
        ],
        &[],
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
    assert!(!shim.halted());
    shim.trap(Trap::TaskFault(Some(FaultKind::MemoryAccess)));
    assert!(shim.halted(), "a fault of the safety task 0");
    assert_eq!(shim.chip().secrets, [secret_regions_of(1)[1]]);
    assert_eq!(shim.chip().actions.last(), Some(&Action::SafeState));
}

/// @relation(SPH-PORT-100, scope=function, role=Verifies)
#[test]
fn with_no_secret_region_the_safe_state_gets_none() {
    let bytes = table(&[safety(), qm()], &[]);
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
    shim.trap(Trap::PrivilegedFault);
    assert!(shim.halted());
    assert!(shim.chip().secrets.is_empty());
}

/// @relation(SPH-PORT-100, scope=function, role=Verifies)
#[test]
fn a_secret_device_region_does_not_boot() {
    let mut task = regions_of(1).to_vec();
    task.push(RegionEntry {
        base: 0x4000_4000,
        size: 0x1000,
        attributes: hs_sophron_table::REGION_READ
            | hs_sophron_table::REGION_WRITE
            | REGION_DEVICE
            | REGION_SECRET,
    });
    let bytes = table_of(
        &[
            (safety(), regions_of(0).to_vec(), STACK_BYTES),
            (qm(), task, STACK_BYTES),
        ],
        &[],
    );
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
    assert!(shim.halted());
    assert!(
        !shim
            .arch()
            .actions
            .iter()
            .any(|action| matches!(action, Action::Select(Some(_)) | Action::Zero { .. })),
        "refused before any change"
    );
}

/// @relation(SPH-PORT-100, scope=function, role=Verifies)
#[test]
fn a_table_that_fails_the_image_check_gives_no_secret_region_to_the_safe_state() {
    let mut bytes = table_of(
        &[
            (safety(), regions_of(0).to_vec(), STACK_BYTES),
            (qm(), secret_regions_of(1), STACK_BYTES),
        ],
        &[],
    );
    let last = bytes.len() - 1;
    bytes[last] ^= 0x01;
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
    assert!(shim.halted());
    assert!(
        shim.chip().secrets.is_empty(),
        "no address of a refused table is written"
    );
}
