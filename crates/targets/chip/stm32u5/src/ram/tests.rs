// @relation(SPH-CHIP-U5-002, SPH-CHIP-U5-023, SPH-PORT-085, SPH-PORT-086, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::arithmetic_side_effects,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;

/// The tested RAM is SRAM1, SRAM2 and SRAM3, end to end, and holds the kernel data and the task data
/// of the B-U585I-IOT02A: 0x3000_0000 to 0x3001_0000, and 0x3001_0000 to 0x300C_0000.
/// @relation(SPH-CHIP-U5-023, SPH-PORT-085, SPH-PORT-086, scope=function, role=Verifies)
#[test]
fn the_tested_ram_is_sram1_to_sram3() {
    let [sram1, sram2, sram3] = TESTED_RAM;
    assert_eq!((sram1.base, sram1.size), (0x3000_0000, 192 * 1024));
    assert_eq!((sram2.base, sram2.size), (0x3003_0000, 64 * 1024));
    assert_eq!((sram3.base, sram3.size), (0x3004_0000, 512 * 1024));
    assert_eq!(sram1.base + sram1.size, sram2.base);
    assert_eq!(sram2.base + sram2.size, sram3.base);
    assert_eq!(sram3.base + sram3.size, 0x300C_0000);
    for ram in TESTED_RAM {
        assert_eq!((ram.base % 4, ram.size % 4), (0, 0), "32-bit words");
    }
}

/// The preparation sets SRAM1EN in RCC_AHB1ENR and SRAM2EN and SRAM3EN in RCC_AHB2ENR1, at their
/// Secure aliases (RM0456, sections 11.8.29 and 11.8.30).
/// @relation(SPH-CHIP-U5-002, scope=function, role=Verifies)
#[test]
fn the_preparation_sets_the_clock_of_each_sram() {
    assert_eq!(RCC_AHB1ENR, 0x5602_0C00 + 0x88);
    assert_eq!(RCC_AHB1ENR + AHB2ENR1_OFFSET, 0x5602_0C00 + 0x8C);
    assert_eq!(AHB1ENR_SRAM1EN, 0x8000_0000);
    assert_eq!(AHB2ENR1_SRAM2EN_SRAM3EN, 0xC000_0000);
}
