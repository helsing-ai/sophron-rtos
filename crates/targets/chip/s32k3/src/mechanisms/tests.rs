// @relation(SPH-PORT-112, SPH-PORT-115, SPH-CHIP-S32K3-039, SPH-CHIP-S32K3-043, SPH-CHIP-S32K3-046, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the statement of the hardware safety mechanisms of the S32K358.

use super::{EOUT_BOUND_US, FAULT_PATH_BOUND_US, SAFE_STATE_EOUT_BOUND_US, SAFETY_MECHANISMS};
use crate::selftest::ERRORS_BOUND_US;
use hs_sophron_shim_core::{MechanismTest, mechanisms_are_complete};

/// Each mechanism states its faults, its reaction, its test or the reason for none, and both times.
/// Each that reports through the FCCU states the time to EOUT; CMU_0 reaches EOUT through the safe
/// state, and CMU_3 and CMU_4 report through the step of the clock monitors, with no fault interrupt
/// and no pin of their own.
/// @relation(SPH-PORT-112, SPH-PORT-115, SPH-CHIP-S32K3-043, SPH-CHIP-S32K3-046, scope=function, role=Verifies)
#[test]
fn each_mechanism_states_its_test_and_both_times() {
    assert!(mechanisms_are_complete(&SAFETY_MECHANISMS));
    let times: Vec<_> = SAFETY_MECHANISMS
        .iter()
        .map(|mechanism| (mechanism.fault_path_us, mechanism.pin_signal_us))
        .collect();
    let fccu = (FAULT_PATH_BOUND_US, Some(EOUT_BOUND_US));
    assert_eq!(
        times,
        [
            fccu,
            fccu,
            fccu,
            fccu,
            fccu,
            fccu,
            fccu,
            fccu,
            (FAULT_PATH_BOUND_US, Some(SAFE_STATE_EOUT_BOUND_US)),
            (ERRORS_BOUND_US, None),
        ]
    );
    let untested: Vec<_> = SAFETY_MECHANISMS
        .iter()
        .filter(|mechanism| matches!(mechanism.test, MechanismTest::None(_)))
        .map(|mechanism| mechanism.name)
        .collect();
    assert_eq!(
        untested,
        [
            "the ECC, the EDC after ECC and the address encode check of the flash",
            "the end-to-end EDC checks and the XBIC monitors of the paths of the other bus masters",
            "the go/no-go monitors of the supplies and the overvoltage monitor of the pads",
        ]
    );
    assert!(
        !SAFETY_MECHANISMS
            .iter()
            .any(|mechanism| mechanism.name.contains("cache")),
        "the caches are off, so their ECC is no mechanism of the list"
    );
}

/// The time to EOUT is NCF_TO, 240 000 periods of FIRC, at the slowest FIRC of 45.6 MHz, rounded up
/// (SPH-CHIP-S32K3-039). Through the safe state, the path to the safe-state operation comes first
/// (SPH-CHIP-S32K3-043).
/// @relation(SPH-CHIP-S32K3-039, SPH-CHIP-S32K3-043, SPH-PORT-115, scope=function, role=Verifies)
#[test]
fn the_time_to_eout_is_the_alarm_timeout_at_the_slowest_firc() {
    let periods = 240_000_u64;
    let slowest_hz = 45_600_000_u64;
    let microseconds = (periods * 1_000_000).div_ceil(slowest_hz);
    assert_eq!(microseconds, u64::from(EOUT_BOUND_US));
    assert_eq!(
        SAFE_STATE_EOUT_BOUND_US,
        FAULT_PATH_BOUND_US + EOUT_BOUND_US
    );
}
