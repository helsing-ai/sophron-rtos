// @relation(SPH-PORT-112, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the statement of the hardware safety mechanisms of the MPS2 machines.

use super::SAFETY_MECHANISMS;
use hs_sophron_shim_core::mechanisms_are_complete;

/// @relation(SPH-PORT-112, scope=function, role=Verifies)
#[test]
fn the_chip_layer_states_that_it_enables_no_mechanism() {
    assert!(SAFETY_MECHANISMS.is_empty());
    assert!(mechanisms_are_complete(&SAFETY_MECHANISMS));
}
