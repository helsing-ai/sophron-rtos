// @relation(SPH-PORT-063, SPH-SHIM-046, SPH-SHIM-050, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the boot steps that the shim core asks of the chip and the architecture layer: the
//! preparation of the task peripherals with the region records of the image, and the enable of the
//! alarm interrupt.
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
use hs_sophron_table::{REGION_DEVICE, REGION_READ, REGION_WRITE, RegionEntry};
use hs_sophron_task::{DeviceId, Span, Syscall, SyscallReturn, decode_return};
use support::{
    Action, MODEL_ALARM_IRQ, MODEL_TASK_AREAS, ModelArch, ModelChip, STACK_BYTES, make_state, qm,
    regions_of, safety, set_call, table_of,
};

const UART: RegionEntry = RegionEntry {
    base: 0x4000_4000,
    size: 0x1000,
    attributes: REGION_READ | REGION_WRITE | REGION_DEVICE,
};

/// @relation(SPH-PORT-063, scope=function, role=Verifies)
#[test]
fn the_shim_core_prepares_the_peripherals_once_with_each_region_before_the_first_task() {
    let mut task = regions_of(1).to_vec();
    task.push(UART);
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
    assert!(!shim.halted());
    let prepared: Vec<_> = shim
        .chip()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::Prepare(regions) => Some(regions.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(prepared.len(), 1, "one preparation");
    assert!(
        prepared[0].contains(&UART),
        "the preparation sees the device region"
    );
    assert_eq!(prepared[0].len(), 5, "each region of the image table");
}

/// @relation(SPH-PORT-063, scope=function, role=Verifies)
#[test]
fn a_table_that_does_not_parse_prepares_nothing() {
    let shim = ShimCore::boot(
        make_state(),
        &[0u8; 8],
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
            .chip()
            .actions
            .iter()
            .any(|action| matches!(action, Action::Prepare(_))),
        "no peripheral is opened for an image that the kernel refuses"
    );
}

/// @relation(SPH-SHIM-046, scope=function, role=Verifies)
#[test]
fn the_shim_core_enables_the_alarm_interrupt_of_the_chip() {
    let bytes = table_of(&[(safety(), regions_of(0).to_vec(), STACK_BYTES)], &[]);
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
    let actions = &shim.arch().actions;
    let enable = actions
        .iter()
        .position(|action| *action == Action::Irq(MODEL_ALARM_IRQ, true))
        .expect("the alarm interrupt is enabled");
    let first_select = actions
        .iter()
        .position(|action| matches!(action, Action::Select(Some(_))))
        .expect("a task runs");
    assert!(
        enable < first_select,
        "the alarm is enabled before the first task runs"
    );
}

/// The device ID of the model chip for the tests of SPH-SHIM-050.
fn model_id() -> DeviceId {
    DeviceId::new([0xCAFE_0001, 0x0000_BEEF, 0, 0], 64).expect("a 64-bit ID")
}

/// @relation(SPH-SHIM-050, scope=function, role=Verifies)
#[test]
fn the_shim_core_reads_the_device_id_once_before_it_prepares_the_peripherals() {
    let bytes = table_of(&[(safety(), regions_of(0).to_vec(), STACK_BYTES)], &[]);
    let mut chip = ModelChip::new();
    chip.device_id = Some(model_id());
    let mut shim = ShimCore::boot(
        make_state(),
        &bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        chip,
    );
    assert!(!shim.halted());
    let actions = &shim.chip().actions;
    let reads: Vec<_> = actions
        .iter()
        .enumerate()
        .filter(|(_, action)| **action == Action::ReadDeviceId)
        .map(|(index, _)| index)
        .collect();
    let prepare = actions
        .iter()
        .position(|action| matches!(action, Action::Prepare(_)))
        .expect("the peripherals are prepared");
    assert_eq!(reads.len(), 1, "one read of the device ID");
    assert!(reads[0] < prepare, "the read comes before the preparation");
    set_call(
        shim.arch_mut(),
        0,
        Syscall::DeviceId,
        Span::EMPTY,
        Span::EMPTY,
    );
    shim.chip_mut().now_us += 1;
    shim.trap(Trap::Syscall);
    let result = shim.arch().actions.iter().rev().find_map(|action| {
        let Action::Result(0, words) = action else {
            return None;
        };
        decode_return(words)
    });
    assert_eq!(
        result,
        Some(SyscallReturn::DeviceId(Some(model_id()))),
        "the kernel core gives the ID that the boot event carried"
    );
    let reads = shim
        .chip()
        .actions
        .iter()
        .filter(|action| **action == Action::ReadDeviceId)
        .count();
    assert_eq!(reads, 1, "the call does not read the chip again");
}

/// @relation(SPH-SHIM-050, scope=function, role=Verifies)
#[test]
fn a_table_that_does_not_parse_reads_no_device_id() {
    let shim = ShimCore::boot(
        make_state(),
        &[0u8; 8],
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ModelChip::new(),
    );
    assert!(shim.halted());
    assert!(!shim.chip().actions.contains(&Action::ReadDeviceId));
}
