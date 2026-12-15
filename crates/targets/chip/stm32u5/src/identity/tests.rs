// @relation(SPH-CHIP-U5-022, SPH-PORT-099, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// The CPUID of the Cortex-M33 r0p4 and DBGMCU_IDCODE of each revision of ES0499 name the chip line.
/// A part of revision W reads 0x30016482.
/// @relation(SPH-CHIP-U5-022, SPH-PORT-099, scope=function, role=Verifies)
#[test]
fn each_revision_of_the_served_line_is_recognised() {
    for rev_id in [0x2001_u32, 0x3001, 0x3007] {
        assert!(is_stm32u575_585(0x410F_D214, (rev_id << 16) | 0x482));
    }
    assert!(
        is_stm32u575_585(0x410F_D214, 0x3001_6482),
        "a part of revision W"
    );
    assert!(is_stm32u575_585(0x410F_D210, 0x482));
}

/// Another chip line of the STM32U5 series, another processor, and an IDCODE that reads zero are
/// refused. DEV_ID 0x455, 0x476 and 0x481 are the other STM32U5 lines.
/// @relation(SPH-CHIP-U5-022, SPH-PORT-099, scope=function, role=Verifies)
#[test]
fn another_chip_or_a_zero_read_is_refused() {
    for other in [0x455_u32, 0x476, 0x481] {
        assert!(!is_stm32u575_585(0x410F_D214, 0x3001_0000 | other));
    }
    assert!(!is_stm32u575_585(0x410F_C241, 0x3001_6482), "a Cortex-M4");
    assert!(
        !is_stm32u575_585(0x410F_D214, 0),
        "an IDCODE that reads zero"
    );
    assert!(!is_stm32u575_585(0, 0x3001_6482));
}

/// DBGMCU_IDCODE is at the base of DBGMCU, where software reads it.
/// @relation(SPH-CHIP-U5-022, scope=function, role=Verifies)
#[test]
fn the_idcode_is_at_the_base_of_dbgmcu() {
    assert_eq!(DBGMCU_IDCODE, 0xE004_4000);
}
