// @relation(SPH-PORT-099, SPH-PORT-058, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// The reset value of CHIP_ID in the datasheet, with each revision, and the CPUID of the Cortex-M33
/// of the datasheet, name the chip.
/// @relation(SPH-PORT-099, SPH-PORT-058, scope=function, role=Verifies)
#[test]
fn the_served_chip_is_recognised() {
    assert_eq!(RP2350, 0x0000_4927);
    for revision in 0..16_u32 {
        assert!(is_rp2350(0x411F_D210, (revision << 28) | RP2350));
    }
}

/// Another part, another manufacturer, a RISC-V core 0 that gives no CPUID, and a zero read are
/// refused. The RP2040 has part 0x0002.
/// @relation(SPH-PORT-099, scope=function, role=Verifies)
#[test]
fn another_chip_is_refused() {
    assert!(!is_rp2350(0x411F_D210, (0x0002 << 12) | (0x493 << 1) | 1));
    assert!(!is_rp2350(0x411F_D210, (0x0004 << 12) | (0x020 << 1) | 1));
    assert!(!is_rp2350(0x411F_D210, (0x0004 << 12) | (0x493 << 1)));
    assert!(!is_rp2350(0x410F_C240, 0x3000_4927), "a Cortex-M4");
    assert!(!is_rp2350(0, 0x3000_4927));
    assert!(!is_rp2350(0x411F_D210, 0));
}
