// @relation(SPH-CHIP-U5-027, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The VDDIO2 independent I/O supply of PG2 to PG15 (SPH-CHIP-U5-027). After reset these pins are
//! logically and electrically isolated, and IO2SV of PWR_SVMCR removes the isolation (RM0456,
//! section 10.4.5). A pin in isolation reads zero, so an interrupt line on it gives no edge and no
//! fault.
//!
//! When a task uses one of these pins, the chip layer enables the VDDIO2 monitor, waits for
//! VDDIO2RDY with a bound, and then sets IO2SV (RM0456, section 10.6.3). The sequence holds for a
//! board that connects VDDIO2 to VDD, where VDDIO2RDY is set when the monitor starts, and for a board
//! that supplies it separately, so the chip layer needs no statement of the board.

use crate::pins::Pin;

/// PWR_SVMCR.IO2SV: the VDDIO2 supply is valid, and the isolation of its pins ends (RM0456, section
/// 10.10.5).
pub const SVMCR_IO2SV: u32 = 1 << 29;
/// PWR_SVMCR.IO2VMEN: the VDDIO2 voltage monitor is on.
pub const SVMCR_IO2VMEN: u32 = 1 << 25;
/// PWR_SVMSR.VDDIO2RDY: VDDIO2 is above the threshold of its monitor (RM0456, section 10.10.16).
pub const SVMSR_VDDIO2RDY: u32 = 1 << 25;
/// The reads of PWR_SVMSR before the wait for VDDIO2RDY gives up. RM0456 gives no time for the
/// wake-up of the monitor or for the supply; at 160 MHz this bound is more than 10 ms.
pub const VDDIO2_POLLS: u32 = 400_000;

/// The index of GPIOG, and the first of its pins on VDDIO2.
const GPIOG: u8 = 6;
const FIRST_VDDIO2_PIN: u32 = 2;
const LAST_PIN: u32 = 15;

/// Tells whether a pin is a VDDIO2 pin: PG2 to PG15.
pub const fn is_vddio2_pin(pin: Pin) -> bool {
    pin.port == GPIOG && pin.number >= FIRST_VDDIO2_PIN && pin.number <= LAST_PIN
}

/// Tells whether one of `pins` is a VDDIO2 pin.
pub fn uses_vddio2(pins: &[Pin]) -> bool {
    for pin in pins {
        if is_vddio2_pin(*pin) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests;
