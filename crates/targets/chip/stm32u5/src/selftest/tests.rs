// @relation(SPH-PORT-091, SPH-SHIM-062, SPH-CHIP-U5-024, SPH-PORT-087, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the self-test steps of the chip layer.

use super::*;
use hs_sophron_shim_core::chip_steps_are_valid;

/// @relation(SPH-PORT-091, SPH-SHIM-062, scope=function, role=Verifies)
#[test]
fn each_step_states_its_part_technique_table_and_bound() {
    assert!(chip_steps_are_valid(&SELF_TEST_STEPS));
    for step in SELF_TEST_STEPS {
        assert!(step.is_complete(), "{step:?}");
    }
    let [crc, flash] = SELF_TEST_STEPS;
    assert_eq!(
        crc.kind,
        StepKind::ImageCrc {
            part_bytes: CRC_PART_BYTES
        }
    );
    assert_eq!(crc.table, AnnexTable::A5);
    assert_eq!(crc.bound_us, CRC_PART_BOUND_US);
    assert_eq!(flash.kind, StepKind::Chip(FLASH_ERRORS_STEP));
    assert_eq!(flash.table, AnnexTable::A5);
}

/// The step fails when ECCC was set, and clears ECCC with a write of ECCC alone, so that ECCD, which
/// the NMI reports, and ECCIE keep their values (RM0456, section 7.9.11).
/// @relation(SPH-CHIP-U5-024, SPH-PORT-087, scope=function, role=Verifies)
#[test]
fn the_step_clears_eccc_and_fails_when_it_was_set() {
    assert!(no_corrected_error(0));
    assert!(
        no_corrected_error(ECCR_ECCD | 0x1234),
        "ECCD is the NMI, not the step"
    );
    assert!(!no_corrected_error(ECCR_ECCC));
    assert!(!no_corrected_error(ECCR_ECCC | ECCR_ECCD | ECCR_ECCIE));
    assert_eq!(
        eccc_clear(ECCR_ECCC | ECCR_ECCD | ECCR_ECCIE | 0x0F_FFFF),
        ECCR_ECCC
    );
    assert_eq!(eccc_clear(ECCR_ECCD), 0, "a write of 0 to ECCD keeps it");
    assert_eq!(
        (ECCR_ECCC, ECCR_ECCD, ECCR_ECCIE),
        (1 << 30, 1 << 31, 1 << 24)
    );
}
