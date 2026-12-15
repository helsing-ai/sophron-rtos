// @relation(SPH-PORT-091, SPH-SHIM-062, SPH-CHIP-S32K3-025, SPH-CHIP-S32K3-046, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the self-test steps of the chip layer.

use super::{
    CLOCK_MONITORS_STEP, CRC_PART_BOUND_US, CRC_PART_BYTES, FLASH_ERRORS_STEP, RAM_ERRORS_STEP,
    SELF_TEST_STEPS,
};
use hs_sophron_shim_core::{AnnexTable, StepKind, chip_steps_are_valid};

/// @relation(SPH-PORT-091, SPH-SHIM-062, scope=function, role=Verifies)
#[test]
fn each_step_states_its_part_technique_table_and_bound() {
    assert!(chip_steps_are_valid(&SELF_TEST_STEPS));
    for step in SELF_TEST_STEPS {
        assert!(step.is_complete(), "{step:?}");
    }
    let [crc, _, _, _] = SELF_TEST_STEPS;
    assert_eq!(
        crc.kind,
        StepKind::ImageCrc {
            part_bytes: CRC_PART_BYTES
        }
    );
    assert_eq!(crc.table, AnnexTable::A5);
    assert_eq!(crc.bound_us, CRC_PART_BOUND_US);
}

/// The steps of the corrected errors of the RAM and of the flash follow the image CRC step
/// (SPH-PORT-087).
/// @relation(SPH-CHIP-S32K3-025, scope=function, role=Verifies)
#[test]
fn the_steps_of_the_corrected_errors_follow_the_crc_step() {
    let [_, ram, flash, _] = SELF_TEST_STEPS;
    assert_eq!(ram.kind, StepKind::Chip(RAM_ERRORS_STEP));
    assert_eq!(ram.table, AnnexTable::A6);
    assert_eq!(flash.kind, StepKind::Chip(FLASH_ERRORS_STEP));
    assert_eq!(flash.table, AnnexTable::A5);
}

/// The step of the clock monitors comes last, under Table A.11 of IEC 61508-2, the clock
/// (SPH-CHIP-S32K3-046).
/// @relation(SPH-CHIP-S32K3-046, SPH-PORT-091, scope=function, role=Verifies)
#[test]
fn the_step_of_the_clock_monitors_comes_last() {
    let [_, _, _, clocks] = SELF_TEST_STEPS;
    assert_eq!(clocks.kind, StepKind::Chip(CLOCK_MONITORS_STEP));
    assert_eq!(clocks.table, AnnexTable::A11);
    assert!(clocks.technique.contains("A.9.5"));
}
