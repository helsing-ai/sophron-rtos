// @relation(SPH-CHIP-S32K3-015, SPH-PORT-077, SPH-PORT-080, SPH-PORT-096, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Unique Chip Identifier of the S32K358 in the UTEST area (SPH-CHIP-S32K3-015). The S32K3
//! reference manual, table 202 (section 32.4.2), places the 8-byte UID that NXP programs at
//! 0x1B00_0040. The decision is here for the host tests; the read is in the target build only.

use crate::registers::reg;
use hs_sophron_register::Register;
use hs_sophron_task::DeviceId;

/// The address of the Unique Chip Identifier in the UTEST area (S32K3 reference manual, table 202).
pub const UTEST_UID: usize = 0x1B00_0040;
/// The two words of the UID. The manual gives no bit order inside the 8 bytes, so the word at the
/// lower address holds bits 0 to 31.
pub const UID_WORDS: [Register<u32>; 2] = [reg::<UTEST_UID, 0>(), reg::<UTEST_UID, 4>()];
/// The length of the UID in bits.
pub const UID_BITS: u8 = 64;

/// Gives the device ID of the two words of the UID, in address order, or `None` for an erased value
/// (SPH-PORT-080).
pub fn device_id_of(words: [u32; 2]) -> Option<DeviceId> {
    let [low, high] = words;
    DeviceId::new([low, high, 0, 0], UID_BITS)
}

#[cfg(test)]
mod tests;
