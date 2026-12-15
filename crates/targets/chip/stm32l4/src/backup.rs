// @relation(SPH-CHIP-L4-015, SPH-CHIP-L4-032, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The access to the backup domain: the chip layer sets PWR_CR1.DBP once at start, and enables the
//! APB clock of the RTC, so that the owner of the RTC block can write the backup registers
//! (SPH-CHIP-L4-015, SPH-CHIP-L4-032, SPH-PORT-106). The memory protection gives the RTC block to that
//! task only.
//!
//! The chip layer writes no bit of RCC_BDCR: BDRST would reset the backup domain and erase the backup
//! registers. Each bit is from RM0394 Rev 5.

use crate::bus::Bus;
use crate::clocks::APB1ENR1_PWREN;
use crate::registers::{PWR_CR1, RCC_APB1ENR1};

/// RCC_APB1ENR1.RTCAPBEN, bit 10: the clock of the RTC registers on the APB (RM0394, section 6.4.18).
pub const APB1ENR1_RTCAPBEN: u32 = 1 << 10;
/// PWR_CR1.DBP, bit 8: write access to the RTC and backup registers (RM0394, section 5.4.1).
pub const CR1_DBP: u32 = 1 << 8;

/// Opens the backup domain for write and gives the RTC registers their bus clock. The steps follow
/// RM0394, section 5.1.5: the clock of PWR, then DBP. The chip layer runs it once at start, before the
/// first task runs.
pub fn open_backup_domain<B: Bus>(bus: &mut B) {
    bus.modify(RCC_APB1ENR1, 0, APB1ENR1_PWREN | APB1ENR1_RTCAPBEN);
    // The read waits for the clock enable to take effect before the first access to PWR.
    let _ = bus.read(RCC_APB1ENR1);
    bus.modify(PWR_CR1, 0, CR1_DBP);
}

#[cfg(test)]
mod tests;
