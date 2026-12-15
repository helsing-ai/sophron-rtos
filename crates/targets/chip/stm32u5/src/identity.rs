// @relation(SPH-CHIP-U5-022, SPH-PORT-099, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The identity of the chip (SPH-CHIP-U5-022, SPH-PORT-099): the CPUID of the processor and
//! DBGMCU_IDCODE of the chip. The decision is here for the host tests; the reads are in the target
//! build only.
//!
//! DBGMCU_IDCODE.DEV_ID is 0x482 for the STM32U575 and the STM32U585 (RM0456, section 75.12.4). The
//! check refuses each other chip line. It does not tell the two variants apart; the image serves
//! both (SPH-CHIP-U5-001).

/// The address of DBGMCU_IDCODE, which software reads at the base of DBGMCU (RM0456, section
/// 75.12.4).
pub const DBGMCU_IDCODE: usize = 0xE004_4000;

/// The bits of CPUID that name the processor: the implementer (31:24), the architecture (19:16) and
/// the part number (15:4).
pub const CPUID_MASK: u32 = 0xFF0F_FFF0;
/// The CPUID of a Cortex-M33, after [`CPUID_MASK`]: implementer 0x41, part number 0xD21.
pub const CORTEX_M33: u32 = 0x410F_D210;
/// DBGMCU_IDCODE.DEV_ID, bits 11:0 (RM0456, section 75.12.4).
pub const DEV_ID_MASK: u32 = 0xFFF;
/// DEV_ID of the STM32U575 and the STM32U585 (RM0456, section 75.12.4).
pub const DEV_ID_STM32U575_585: u32 = 0x482;

/// Tells whether `cpuid` and `idcode` name the chip line that the chip layer serves: a Cortex-M33 and
/// DEV_ID 0x482 (SPH-CHIP-U5-022). The revision of the processor and REV_ID are not compared, so
/// that each revision of ES0499 runs.
pub fn is_stm32u575_585(cpuid: u32, idcode: u32) -> bool {
    let processor = cpuid & CPUID_MASK == CORTEX_M33;
    let line = idcode & DEV_ID_MASK == DEV_ID_STM32U575_585;
    processor && line
}

#[cfg(test)]
mod tests;
