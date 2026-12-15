// @relation(SPH-CHIP-U5-002, SPH-CHIP-U5-023, SPH-PORT-085, SPH-PORT-086, SPH-PORT-095, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The RAM of the chip layer: the clocks that the memory preparation sets (SPH-CHIP-U5-002), and the
//! RAM of the start-up test (SPH-CHIP-U5-023). SRAM1, SRAM2 and SRAM3 hold the kernel data, the
//! reset stack and the task data on each board of the chip; SRAM4 holds no area, so the test does
//! not cover it. With the SRAM ECC off, no access width has a check code, so the test uses 32-bit
//! words. The addresses are the Secure aliases (RM0456, table 6).

use hs_sophron_shim_core::Ram;

/// The Secure alias of RCC_AHB1ENR (RM0456, section 11.8.29). RCC_AHB2ENR1 follows it at offset 4.
pub const RCC_AHB1ENR: u32 = 0x5602_0C88;
/// RCC_AHB1ENR.SRAM1EN, bit 31.
pub const AHB1ENR_SRAM1EN: u32 = 1 << 31;
/// RCC_AHB2ENR1.SRAM2EN, bit 30, and SRAM3EN, bit 31 (RM0456, section 11.8.30).
pub const AHB2ENR1_SRAM2EN_SRAM3EN: u32 = (1 << 30) | (1 << 31);
/// The offset of RCC_AHB2ENR1 from RCC_AHB1ENR.
pub const AHB2ENR1_OFFSET: u32 = 4;

/// SRAM1: 192 Kbytes (RM0456, table 33).
pub const SRAM1: Ram = Ram {
    base: 0x3000_0000,
    size: 0x0003_0000,
};
/// SRAM2: 64 Kbytes.
pub const SRAM2: Ram = Ram {
    base: 0x3003_0000,
    size: 0x0001_0000,
};
/// SRAM3: 512 Kbytes.
pub const SRAM3: Ram = Ram {
    base: 0x3004_0000,
    size: 0x0008_0000,
};

/// The RAMs of 32-bit words that the start-up test covers (SPH-CHIP-U5-023).
pub const TESTED_RAM: [Ram; 3] = [SRAM1, SRAM2, SRAM3];

#[cfg(test)]
mod tests;
