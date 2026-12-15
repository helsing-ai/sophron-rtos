// @relation(SPH-PORT-112, SPH-PORT-115, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the statement of the hardware safety mechanisms of the STM32H7.

use super::{FAULT_PATH_BOUND_US, SAFETY_MECHANISMS};
use hs_sophron_shim_core::{MechanismTest, mechanisms_are_complete};

/// Each mechanism that the chip layer enables is stated, with no start-up test and the reason, and
/// with no fault pin.
/// @relation(SPH-PORT-112, SPH-PORT-115, scope=function, role=Verifies)
#[test]
fn each_mechanism_states_its_faults_reaction_reason_and_time() {
    assert!(mechanisms_are_complete(&SAFETY_MECHANISMS));
    for mechanism in SAFETY_MECHANISMS {
        assert!(
            matches!(mechanism.test, MechanismTest::None(_)),
            "the STM32H7 has no injection: {mechanism:?}"
        );
        assert_eq!(mechanism.pin_signal_us, None, "no fault pin");
        assert_eq!(mechanism.fault_path_us, FAULT_PATH_BOUND_US);
    }
    let [ramecc, flash, css] = SAFETY_MECHANISMS;
    assert!(ramecc.reaction.contains("SPH-CHIP-H7-043"));
    assert!(flash.reaction.contains("SPH-CHIP-H7-044"));
    assert!(css.reaction.contains("SPH-CHIP-H7-046"));
}
