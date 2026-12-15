// @relation(SPH-CHIP-H7-047, SPH-PORT-099, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// The CPUID of the Cortex-M7 r1p2 and DBGMCU_IDC of each revision of ES0392 name the chip line.
/// @relation(SPH-CHIP-H7-047, SPH-PORT-099, scope=function, role=Verifies)
#[test]
fn each_revision_of_the_served_line_is_recognised() {
    for rev_id in [0x1001_u32, 0x1003, 0x2001, 0x2003] {
        assert!(is_stm32h74x(0x411F_C272, (rev_id << 16) | 0x450));
    }
    assert!(is_stm32h74x(0x410F_C270, 0x450));
}

/// Another chip line, another processor, and a DBGMCU_IDC that reads zero are refused. DEV_ID 0x480
/// and 0x483 are other STM32H7 lines.
/// @relation(SPH-CHIP-H7-047, SPH-PORT-099, scope=function, role=Verifies)
#[test]
fn another_chip_or_a_zero_read_is_refused() {
    assert!(!is_stm32h74x(0x411F_C272, 0x2003_0480));
    assert!(!is_stm32h74x(0x411F_C272, 0x2003_0483));
    assert!(!is_stm32h74x(0x410F_C241, 0x2003_0450), "a Cortex-M4");
    assert!(
        !is_stm32h74x(0x411F_C272, 0),
        "DBGMCU_IDC with a gated clock"
    );
    assert!(!is_stm32h74x(0, 0x2003_0450));
}

/// The debug clocks of D1 and D3 are set, and each other bit of DBGMCU_CR keeps its value.
/// @relation(SPH-CHIP-H7-047, scope=function, role=Verifies)
#[test]
fn the_debug_clocks_are_set_and_each_other_bit_is_kept() {
    for before in [0, 1, 0b111, 1 << 28 | 1 << 20, u32::MAX] {
        let after = with_debug_clocks(before);
        assert_eq!(after & DBGMCU_CR_DEBUG_CLOCKS, DBGMCU_CR_DEBUG_CLOCKS);
        assert_eq!(
            after & !DBGMCU_CR_DEBUG_CLOCKS,
            before & !DBGMCU_CR_DEBUG_CLOCKS
        );
    }
}
