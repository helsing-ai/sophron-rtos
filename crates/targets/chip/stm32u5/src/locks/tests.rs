// @relation(SPH-CHIP-U5-009, SPH-CHIP-U5-010, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// LOCKSAU and LOCKSVTAIRCR are set, and LOCKSMPU is not (SPH-CHIP-U5-010).
/// @relation(SPH-CHIP-U5-010, scope=function, role=Verifies)
#[test]
fn the_sau_vtor_and_aircr_are_locked_and_the_mpu_is_not() {
    assert_eq!(CSLCKR_VALUE & CSLCKR_LOCKSAU, 1 << 2);
    assert_eq!(CSLCKR_VALUE & CSLCKR_LOCKSVTAIRCR, 1);
    assert_eq!(CSLCKR_VALUE & CSLCKR_LOCKSMPU, 0);
    assert_eq!(CSLCKR_LOCKSMPU, 1 << 1);
}

/// The lock of each TZSC is bit 0 of its control register (SPH-CHIP-U5-009).
/// @relation(SPH-CHIP-U5-009, scope=function, role=Verifies)
#[test]
fn the_lock_of_each_tzsc_is_bit_0() {
    assert_eq!(TZSC_CR_LCK, 1);
}
