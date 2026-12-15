// @relation(SPH-CHIP-H7-047, SPH-PORT-099, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The identity of the chip (SPH-CHIP-H7-047, SPH-PORT-099): the CPUID of the processor and
//! DBGMCU_IDC of the chip. The decision is here for the host tests; the reads are in the target build
//! only.
//!
//! DBGMCU_IDC.DEV_ID is 0x450 for the STM32H742, the STM32H743/753 and the STM32H750 (RM0433,
//! section 60.5.8). The check refuses each other chip line. It does not tell those variants apart;
//! the image serves the STM32H743 and the STM32H753 (SPH-CHIP-H7-001).

/// The processor address of DBGMCU (RM0433, section 60.5.8): DBGMCU_IDC at offset 0x000, DBGMCU_CR at
/// offset 0x004.
pub const DBGMCU_BASE: usize = 0x5C00_1000;
/// DBGMCU_CR.D3DBGCKEN (bit 22) and D1DBGCKEN (bit 21): the clocks of the debug components of D3 and
/// D1 (RM0433, section 60.5.8). The reset handler sets both before it reads DBGMCU_IDC.
pub const DBGMCU_CR_DEBUG_CLOCKS: u32 = (1 << 22) | (1 << 21);

/// The bits of CPUID that name the processor: the implementer (31:24), the architecture (19:16) and
/// the part number (15:4).
pub const CPUID_MASK: u32 = 0xFF0F_FFF0;
/// The CPUID of a Cortex-M7, after [`CPUID_MASK`]: implementer 0x41, part number 0xC27.
pub const CORTEX_M7: u32 = 0x410F_C270;
/// DBGMCU_IDC.DEV_ID, bits 11:0 (RM0433, section 60.5.8).
pub const DEV_ID_MASK: u32 = 0xFFF;
/// DEV_ID of the STM32H742, the STM32H743/753 and the STM32H750 (RM0433, section 60.5.8).
pub const DEV_ID_STM32H74X: u32 = 0x450;

/// Gives the value of DBGMCU_CR from its value `cr` with the debug clocks of D1 and D3 enabled, and
/// each other bit kept (SPH-CHIP-H7-047).
pub const fn with_debug_clocks(cr: u32) -> u32 {
    cr | DBGMCU_CR_DEBUG_CLOCKS
}

/// Tells whether `cpuid` and `idc` name the chip line that the chip layer serves: a Cortex-M7 and
/// DEV_ID 0x450 (SPH-CHIP-H7-047). The revision of the processor and REV_ID are not compared, so that
/// each revision of ES0392 runs.
pub fn is_stm32h74x(cpuid: u32, idc: u32) -> bool {
    let processor = cpuid & CPUID_MASK == CORTEX_M7;
    let line = idc & DEV_ID_MASK == DEV_ID_STM32H74X;
    processor && line
}

#[cfg(test)]
mod tests;
