// @relation(SPH-PORT-091, SPH-SHIM-062, SPH-CHIP-RP2350-027, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the self-test steps of the chip layer.

use super::{CRC_PART_BOUND_US, CRC_PART_BYTES, SELF_TEST_STEPS};
use hs_sophron_shim_core::{AnnexTable, StepKind, chip_steps_are_valid};

/// @relation(SPH-PORT-091, SPH-SHIM-062, scope=function, role=Verifies)
#[test]
fn each_step_states_its_part_technique_table_and_bound() {
    assert!(chip_steps_are_valid(&SELF_TEST_STEPS));
    for step in SELF_TEST_STEPS {
        assert!(step.is_complete(), "{step:?}");
    }
    let [crc] = SELF_TEST_STEPS;
    assert_eq!(
        crc.kind,
        StepKind::ImageCrc {
            part_bytes: CRC_PART_BYTES
        }
    );
    assert_eq!(crc.table, AnnexTable::A5);
    assert_eq!(crc.bound_us, CRC_PART_BOUND_US);
}

/// The step list holds only the image CRC step, so no memory error step: the RP2350 has no RAM error
/// detection (SPH-CHIP-RP2350-027).
/// @relation(SPH-CHIP-RP2350-027, scope=function, role=Verifies)
#[test]
fn the_step_list_holds_no_memory_error_step() {
    for step in SELF_TEST_STEPS {
        assert!(
            matches!(step.kind, StepKind::ImageCrc { .. }),
            "only the image CRC step: {step:?}"
        );
    }
}

/// No `Chip` implementation of the chip layer gives a CRC operation or runs a step of its own, so the
/// defaults of the trait hold: no CRC unit, and each chip step fails (SPH-CHIP-RP2350-027).
/// @relation(SPH-CHIP-RP2350-027, scope=function, role=Verifies)
#[test]
fn the_chip_layer_gives_no_crc_operation() {
    let target = include_str!("../target.rs");
    assert!(target.contains("impl<P: Processor> Chip for Rp2350<P>"));
    assert!(target.contains("impl Chip for Rp2350Core1"));
    for operation in ["fn crc32c_of", "fn run_chip_step"] {
        assert!(!target.contains(operation), "{operation} in target.rs");
    }
}
