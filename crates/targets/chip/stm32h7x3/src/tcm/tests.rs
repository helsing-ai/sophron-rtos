// @relation(SPH-CHIP-H7-049, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// The memory preparation writes the DTCM control register of the Cortex-M7 with the writable bits
/// of the reset value of the STM32H743, 0x43 (SZ is read-only). `check-reset-entry.sh`
/// shows that the linked preparation writes this value to this register.
/// @relation(SPH-CHIP-H7-049, scope=function, role=Verifies)
#[test]
fn the_preparation_enables_the_dtcm_as_a_reset_does() {
    assert_eq!(
        DTCMCR, 0xE000_EF94,
        "CM7_DTCMCR, Cortex-M7 Devices Generic User Guide 4.9.1"
    );
    // The reset value, and EN, RMW and RETEN, the writable bits below the read-only size field.
    const RESET_VALUE: u32 = 0x43;
    const WRITABLE: u32 = 0b111;
    assert_eq!(
        DTCMCR_VALUE,
        RESET_VALUE & WRITABLE,
        "EN and RMW set, RETEN clear"
    );
}
