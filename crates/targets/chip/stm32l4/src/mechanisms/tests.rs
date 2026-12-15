// @relation(SPH-PORT-112, SPH-PORT-115, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the statement of the hardware safety mechanisms of the STM32L431.

use super::{FAULT_PATH_BOUND_US, SAFETY_MECHANISMS};
use hs_sophron_shim_core::{MechanismTest, mechanisms_are_complete};

/// The flash ECC is stated, with no start-up test and the reason, and with no fault pin.
/// @relation(SPH-PORT-112, SPH-PORT-115, scope=function, role=Verifies)
#[test]
fn the_flash_ecc_states_its_faults_reaction_reason_and_time() {
    assert!(mechanisms_are_complete(&SAFETY_MECHANISMS));
    let [flash] = SAFETY_MECHANISMS;
    assert!(matches!(flash.test, MechanismTest::None(_)), "{flash:?}");
    assert_eq!(flash.pin_signal_us, None, "no fault pin");
    assert_eq!(flash.fault_path_us, FAULT_PATH_BOUND_US);
    assert!(flash.reaction.contains("SPH-SHIM-081"));
}
