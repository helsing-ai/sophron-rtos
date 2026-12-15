// @relation(SPH-CHIP-U5-021, SPH-PORT-077, SPH-PORT-080, SPH-PORT-096, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The unique device ID of the STM32U5 (SPH-CHIP-U5-021). RM0456, section 76.1 (Unique device
//! ID register, 96 bits), places it in the read-only system memory of the flash. The decision is here for the host
//! tests; the read is in the target build only.

use crate::registers::reg;
use hs_sophron_register::Register;
use hs_sophron_task::DeviceId;

/// The base of the unique device ID register (RM0456, section 76.1).
pub const UID_BASE: usize = 0x0BFA_0700;
/// The words of the ID: offset 0x00 holds bits 0 to 31, offset 0x04 bits 32 to 63 and offset 0x08
/// bits 64 to 95.
pub const UID_WORDS: [Register<u32>; 3] = [
    reg::<UID_BASE, 0x00>(),
    reg::<UID_BASE, 0x04>(),
    reg::<UID_BASE, 0x08>(),
];
/// The length of the ID in bits.
pub const UID_BITS: u8 = 96;

/// Gives the device ID of the three words of the unique device ID register, in address order, or
/// `None` for an erased value (SPH-PORT-080).
pub fn device_id_of(words: [u32; 3]) -> Option<DeviceId> {
    let [low, middle, high] = words;
    DeviceId::new([low, middle, high, 0], UID_BITS)
}

#[cfg(test)]
mod tests;
