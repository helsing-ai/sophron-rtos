// @relation(SPH-LIB-DEV-056, SPH-LIB-DEV-057, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A scan of an I2C bus for bring-up (SPH-LIB-DEV-056), and its comparison with the addresses that
//! a board declares (SPH-LIB-DEV-057).
//!
//! [`scan`] probes each 7-bit address from [`FIRST_ADDRESS`] to [`LAST_ADDRESS`] one time, in order.
//! The I2C-bus specification (NXP UM10204, section 3.1.12) reserves the addresses below and above
//! that range. The probe is a write of zero bytes, except at 0x30 to 0x37 and 0x50 to 0x5F, where it
//! is a read of one byte: a write of zero bytes can change the state of some EEPROMs and of some
//! write-only parts at those addresses. The `i2cdetect` tool of Linux makes the same choice.
//!
//! An address acknowledged when its probe gives no error. Each error, a refused address or a fault
//! of the bus, is not an acknowledgement, and the scan goes on with the next address. A scan makes
//! one transaction for each address, so its time is that of 112 short transactions on the bus.
//!
//! The scan is for a bring-up system. A product system declares its devices and drives them.

use embedded_hal::i2c::I2c;

/// The first address that a scan probes.
pub const FIRST_ADDRESS: u8 = 0x08;
/// The last address that a scan probes.
pub const LAST_ADDRESS: u8 = 0x77;
/// The largest 7-bit address.
const MAX_ADDRESS: u8 = 0x7F;

/// A set of 7-bit addresses: bit `n` set holds address `n`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Addresses(u128);

impl Addresses {
    /// The set with no address.
    pub const EMPTY: Addresses = Addresses(0);

    /// Adds `address` to the set. An address above 0x7F is not a 7-bit address and changes nothing.
    pub fn insert(&mut self, address: u8) {
        self.0 |= bit(address);
    }

    /// Tells whether the set holds `address`.
    pub fn contains(&self, address: u8) -> bool {
        self.0 & bit(address) != 0
    }

    /// Gives each address of the set, from the lowest.
    pub fn addresses(&self) -> impl Iterator<Item = u8> + '_ {
        (0..=MAX_ADDRESS).filter(move |address| self.contains(*address))
    }
}

/// The bit of `address` in a set, or no bit for a value above 0x7F.
fn bit(address: u8) -> u128 {
    if address > MAX_ADDRESS {
        return 0;
    }
    1_u128.checked_shl(u32::from(address)).unwrap_or(0)
}

/// Tells whether the probe of `address` is a read of one byte, rather than a write of zero bytes.
pub fn reads_to_probe(address: u8) -> bool {
    (0x30..=0x37).contains(&address) || (0x50..=0x5F).contains(&address)
}

/// Probes each address from [`FIRST_ADDRESS`] to [`LAST_ADDRESS`] one time, and gives the addresses
/// that acknowledged.
pub fn scan<I: I2c>(bus: &mut I) -> Addresses {
    let mut found = Addresses::EMPTY;
    for address in FIRST_ADDRESS..=LAST_ADDRESS {
        if probe(bus, address) {
            found.insert(address);
        }
    }
    found
}

/// Probes one address, and tells whether it acknowledged.
fn probe<I: I2c>(bus: &mut I, address: u8) -> bool {
    if reads_to_probe(address) {
        let mut byte = [0_u8; 1];
        return bus.read(address, &mut byte).is_ok();
    }
    bus.write(address, &[]).is_ok()
}

/// The differences between a scan and the addresses that a board declares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Differences {
    /// Each declared address that did not acknowledge.
    pub missing: Addresses,
    /// Each address that acknowledged and is not declared.
    pub unexpected: Addresses,
    /// True when a declared address is above 0x7F, so that no device can answer it.
    pub invalid_declared: bool,
}

impl Differences {
    /// Tells whether the scan and the declaration agree.
    pub fn is_empty(&self) -> bool {
        self.missing == Addresses::EMPTY
            && self.unexpected == Addresses::EMPTY
            && !self.invalid_declared
    }
}

/// Compares the addresses that a scan `found` with the `declared` addresses.
pub fn compare(found: &Addresses, declared: &[u8]) -> Differences {
    let mut expected = Addresses::EMPTY;
    let mut invalid_declared = false;
    for &address in declared {
        invalid_declared |= address > MAX_ADDRESS;
        expected.insert(address);
    }
    Differences {
        missing: Addresses(expected.0 & !found.0),
        unexpected: Addresses(found.0 & !expected.0),
        invalid_declared,
    }
}

#[cfg(kani)]
mod proofs;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
