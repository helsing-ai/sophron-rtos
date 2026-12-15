// @relation(SPH-PORT-099, SPH-PORT-058, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// MIDR1 of the S32K358 with each mask revision, and the CPUID of the Cortex-M7 r1p2, name the chip.
/// @relation(SPH-PORT-099, SPH-PORT-058, scope=function, role=Verifies)
#[test]
fn the_served_chip_is_recognised() {
    assert_eq!(S32K358, 0x2D66_0000);
    assert!(is_s32k358(0x411F_C272, 0x2D66_0001));
    assert!(is_s32k358(0x410F_C270, 0x2D66_0000));
}

/// Another part number of the family, another letter, another processor, and a zero read are
/// refused: the S32K344 (0x158), the S32K388 (0x184), and a Cortex-M4.
/// @relation(SPH-PORT-099, scope=function, role=Verifies)
#[test]
fn another_chip_is_refused() {
    assert!(!is_s32k358(0x411F_C272, (0x0B << 26) | (0x158 << 16)));
    assert!(!is_s32k358(0x411F_C272, (0x0B << 26) | (0x184 << 16)));
    assert!(!is_s32k358(0x411F_C272, (0x0C << 26) | (0x166 << 16)));
    assert!(!is_s32k358(0x410F_C241, 0x2D66_0001));
    assert!(!is_s32k358(0x411F_C272, 0));
}
