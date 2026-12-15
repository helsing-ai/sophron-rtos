// @relation(SPH-CHIP-RP2350-024, SPH-CHIP-RP2350-025, SPH-CHIP-RP2350-026, SPH-PORT-077, SPH-PORT-078, SPH-PORT-080, SPH-PORT-096, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The chip ID of the RP2350 in OTP (SPH-CHIP-RP2350-024). The RP2350 datasheet, table 1481, places
//! the rows CHIPID0 to CHIPID3 at rows 0x000 to 0x003. The decision is here for the host tests; the
//! read is in the target build only.

use crate::registers::reg;
use hs_sophron_register::Register;
use hs_sophron_task::DeviceId;

/// OTP_DATA_GUARDED_BASE: the guarded ECC read alias of OTP (RP2350 datasheet, section 13.1). A read
/// that fails gives a bus fault, never a wrong value (section 13.1.1).
pub const OTP_DATA_GUARDED_BASE: usize = 0x4013_8000;
/// The two words of the ID. Through an ECC alias the rows are two bytes apart, so one word holds two
/// rows, the even row in bits 0 to 15 (section 13.10): the first word holds CHIPID0 and CHIPID1, and
/// the second word CHIPID2 and CHIPID3.
pub const CHIPID_WORDS: [Register<u32>; 2] = [
    reg::<OTP_DATA_GUARDED_BASE, 0>(),
    reg::<OTP_DATA_GUARDED_BASE, 4>(),
];
/// The length of the ID in bits.
pub const CHIPID_BITS: u8 = 64;
/// The device ID that the chip layer of core 1 gives: none, because the domain of core 1 does not
/// include OTP, and ACCESSCTRL refuses Non-secure access to OTP from reset (SPH-CHIP-RP2350-025).
pub const CORE1_DEVICE_ID: Option<DeviceId> = None;

/// Gives the device ID of the two words of the rows CHIPID0 to CHIPID3, in address order, or `None`
/// for an unprogrammed value (SPH-PORT-080).
pub fn device_id_of(words: [u32; 2]) -> Option<DeviceId> {
    let [low, high] = words;
    DeviceId::new([low, high, 0, 0], CHIPID_BITS)
}

#[cfg(test)]
mod tests;
