// @relation(SPH-CHIP-L4-006, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The access of the start sequence to the registers of the chip. The target build gives the
//! volatile access of each register; a host test gives a model of the registers, so that the
//! sequence runs from each state that a bootloader can leave (SPH-CHIP-L4-006).

use hs_sophron_register::Register;

/// The word registers of the chip that the start sequence reads and writes.
pub trait Bus {
    /// Reads `register`.
    fn read(&mut self, register: Register<u32>) -> u32;

    /// Writes `value` to `register`.
    fn write(&mut self, register: Register<u32>, value: u32);

    /// Reads `register`, clears the bits of `clear`, sets the bits of `set`, and writes the result.
    fn modify(&mut self, register: Register<u32>, clear: u32, set: u32) {
        let value = (self.read(register) & !clear) | set;
        self.write(register, value);
    }
}

/// Reads `register` until `(value & mask) == expected`, for at most `polls` reads. Gives false when
/// the value does not come within the bound.
pub fn wait_for<B: Bus>(
    bus: &mut B,
    register: Register<u32>,
    mask: u32,
    expected: u32,
    polls: u32,
) -> bool {
    for _ in 0..polls {
        if bus.read(register) & mask == expected {
            return true;
        }
    }
    false
}
