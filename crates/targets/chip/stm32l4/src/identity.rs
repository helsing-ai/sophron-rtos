// @relation(SPH-CHIP-L4-007, SPH-CHIP-L4-008, SPH-CHIP-L4-019, SPH-CHIP-L4-020, SPH-CHIP-L4-034, SPH-CHIP-L4-009, SPH-CHIP-L4-012, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The identity of the chip (SPH-CHIP-L4-007) and its unique device ID (SPH-CHIP-L4-019), and the variant of
//! the emulated machine that QEMU `b-l475e-iot01a` gives (SPH-CHIP-L4-008, SPH-CHIP-L4-020). The decisions are
//! here for the host tests; the reads are in the target build only.
//!
//! The kernel image of a board selects the variant. The image of the STM32L431 never accepts the
//! identity of the emulated machine.

use crate::clocks::{ALL_CHECKS, Checks};
use hs_sophron_task::DeviceId;

/// The address of DBGMCU_IDCODE, which software reads with no debugger connected (RM0394, section
/// 47.6.1).
pub const DBGMCU_IDCODE: usize = 0xE004_2000;
/// The bits of CPUID that name the processor: the implementer (31:24), the architecture (19:16) and
/// the part number (15:4). The variant and the revision are not compared.
pub const CPUID_MASK: u32 = 0xFF0F_FFF0;
/// The CPUID of a Cortex-M4 after [`CPUID_MASK`]: implementer 0x41, part number 0xC24.
pub const CORTEX_M4: u32 = 0x410F_C240;
/// DBGMCU_IDCODE.DEV_ID, bits 11:0 (RM0394, section 47.6.1).
pub const DEV_ID_MASK: u32 = 0xFFF;
/// DEV_ID of the STM32L43xxx and STM32L44xxx lines (RM0394, section 47.6.1).
pub const DEV_ID_STM32L43X_44X: u32 = 0x435;

/// The base of the unique device ID: three words (RM0394, section 48.1).
pub const UID_BASE: usize = 0x1FFF_7590;
/// The length of the unique device ID in bits.
pub const UID_BITS: u8 = 96;

/// The address of the factory calibration of VREFINT: 16 bits at 0x1FFF_75AA to 0x1FFF_75AB, in the
/// factory data that a task can read (DS11453, table 9; SPH-CHIP-L4-034).
pub const VREFINT_CAL: usize = 0x1FFF_75AA;

/// A chip that the chip layer serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// The STM32L431 (SPH-CHIP-L4-007).
    Stm32l431,
    /// The emulated machine QEMU `b-l475e-iot01a`, which models no DBGMCU and no unique ID
    /// (SPH-CHIP-L4-008, SPH-CHIP-L4-020).
    Emulated,
}

/// Tells whether `cpuid` and `idcode` name the chip of `variant` (SPH-CHIP-L4-007, SPH-CHIP-L4-008). The
/// revision of the processor and REV_ID are not compared, so that each silicon revision runs.
pub fn identity_holds(variant: Variant, cpuid: u32, idcode: u32) -> bool {
    let processor = cpuid & CPUID_MASK == CORTEX_M4;
    let line = if let Variant::Stm32l431 = variant {
        idcode & DEV_ID_MASK == DEV_ID_STM32L43X_44X
    } else {
        idcode == 0
    };
    processor && line
}

/// Tells whether the chip of `variant` holds a unique device ID that the processor can read
/// (SPH-CHIP-L4-019, SPH-CHIP-L4-020).
pub fn has_device_id(variant: Variant) -> bool {
    variant == Variant::Stm32l431
}

/// Gives the waits of the clock setting of `variant`: each for the STM32L431, and none of the two
/// that the emulator cannot satisfy for the emulated machine, which models no flash interface and
/// does not set HSERDY while the PLL source is the HSE (SPH-CHIP-L4-009, SPH-CHIP-L4-012).
pub fn clock_checks(variant: Variant) -> Checks {
    if let Variant::Stm32l431 = variant {
        return ALL_CHECKS;
    }
    Checks {
        wait_states: false,
        hse_ready: false,
    }
}

/// Gives the calibration of VREFINT from the aligned word at 0x1FFF_75A8, which a task reads in the
/// factory data: its upper half-word, at 0x1FFF_75AA in the little-endian order of the processor
/// (DS11453, table 9; SPH-CHIP-L4-034).
pub fn vrefint_of(word: u32) -> u16 {
    let [_, _, low, high] = word.to_le_bytes();
    u16::from_le_bytes([low, high])
}

/// Gives the device ID of the three words of the unique device ID, in address order, or `None` for
/// an erased value: each bit 0 or each bit 1 (SPH-CHIP-L4-019, SPH-PORT-080).
pub fn device_id_of(words: [u32; 3]) -> Option<DeviceId> {
    let [low, middle, high] = words;
    DeviceId::new([low, middle, high, 0], UID_BITS)
}

#[cfg(test)]
mod tests;
