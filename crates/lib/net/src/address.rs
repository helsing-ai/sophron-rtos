// @relation(SPH-LIB-NET-003, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A locally administered unicast MAC address from a device ID (SPH-LIB-NET-003).

use hs_sophron_task::DeviceId;

/// The offset basis of the 64-bit FNV-1a hash.
const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
/// The prime of the 64-bit FNV-1a hash.
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;
/// Bit 1 of the first byte: the address is locally administered (IEEE 802, section 8.2.2).
const LOCAL: u8 = 0b10;
/// Bit 0 of the first byte: a group address. A station address has it clear.
const GROUP: u8 = 0b01;

/// Gives a locally administered unicast MAC address from a device ID (SPH-LIB-NET-003). The address
/// is 46 bits of the 64-bit FNV-1a hash of the bytes of the ID and of its length, with bit 1 of the
/// first byte set and bit 0 clear. Two IDs that differ give two addresses that differ, except for
/// a hash collision in 46 bits.
pub fn mac_address(id: &DeviceId) -> [u8; 6] {
    let mut hash = FNV_OFFSET;
    for word in id.words() {
        for byte in word.to_le_bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
        }
    }
    hash = (hash ^ u64::from(id.bits())).wrapping_mul(FNV_PRIME);
    let [a, b, c, d, e, f, _, _] = hash.to_le_bytes();
    [(a | LOCAL) & !GROUP, b, c, d, e, f]
}

#[cfg(test)]
mod tests;
