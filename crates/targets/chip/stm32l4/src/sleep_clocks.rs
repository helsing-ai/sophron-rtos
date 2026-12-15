// @relation(SPH-CHIP-L4-013, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The sleep-mode clock enables of RCC (SPH-CHIP-L4-013). A peripheral has its clock in Sleep mode only
//! when its run-mode enable and its sleep-mode enable are both 1 (RM0394, sections 6.4.21 to 6.4.26).
//! Earlier code can clear sleep-mode enables before it starts the image, so the chip layer writes each register
//! with its reset value. The run-mode enable is then the only switch of each peripheral clock.

use crate::bus::Bus;
use crate::registers::{RCC, reg};
use hs_sophron_register::Register;

/// RCC_AHB1SMENR (RM0394, section 6.4.21; reset value from table 32).
const RCC_AHB1SMENR: Register<u32> = reg::<RCC, 0x68>();
/// RCC_AHB2SMENR (RM0394, section 6.4.22).
const RCC_AHB2SMENR: Register<u32> = reg::<RCC, 0x6C>();
/// RCC_AHB3SMENR (RM0394, section 6.4.23).
const RCC_AHB3SMENR: Register<u32> = reg::<RCC, 0x70>();
/// RCC_APB1SMENR1 (RM0394, section 6.4.24).
const RCC_APB1SMENR1: Register<u32> = reg::<RCC, 0x78>();
/// RCC_APB1SMENR2 (RM0394, section 6.4.25).
const RCC_APB1SMENR2: Register<u32> = reg::<RCC, 0x7C>();
/// RCC_APB2SMENR (RM0394, section 6.4.26; reset value from its bit map, because the value that the
/// section states sets reserved bits).
const RCC_APB2SMENR: Register<u32> = reg::<RCC, 0x80>();

/// Each sleep-mode clock enable register with its reset value.
pub const SLEEP_CLOCK_RESETS: [(Register<u32>, u32); 6] = [
    (RCC_AHB1SMENR, 0x0001_1303),
    (RCC_AHB2SMENR, 0x0005_229F),
    (RCC_AHB3SMENR, 0x0000_0100),
    (RCC_APB1SMENR1, 0xF7E6_CE31),
    (RCC_APB1SMENR2, 0x0000_0025),
    (RCC_APB2SMENR, 0x0023_5C01),
];

/// Writes each sleep-mode clock enable register with its reset value (SPH-CHIP-L4-013).
pub fn restore_sleep_clocks<B: Bus>(bus: &mut B) {
    for (register, value) in SLEEP_CLOCK_RESETS {
        bus.write(register, value);
    }
}

#[cfg(test)]
mod tests;
