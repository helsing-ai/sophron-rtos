// @relation(SPH-PORT-091, SPH-SHIM-061, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the self-test steps of the architecture layer.

use super::{READ_BACK_BOUND_US, SELF_TEST_STEPS};
use hs_sophron_shim_core::{AnnexTable, StepKind, arch_steps_are_valid};

/// @relation(SPH-PORT-091, SPH-SHIM-061, scope=function, role=Verifies)
#[test]
fn the_read_back_step_states_its_part_technique_table_and_bound() {
    assert!(arch_steps_are_valid(&SELF_TEST_STEPS));
    let [read_back] = SELF_TEST_STEPS;
    assert!(read_back.is_complete(), "{read_back:?}");
    assert_eq!(read_back.kind, StepKind::MpuReadBack);
    assert_eq!(read_back.table, AnnexTable::A8);
    assert_eq!(read_back.bound_us, READ_BACK_BOUND_US);
}
