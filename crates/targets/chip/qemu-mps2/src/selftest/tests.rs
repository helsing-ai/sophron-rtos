// @relation(SPH-PORT-091, SPH-SHIM-062, scope=file, role=Verifies)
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
