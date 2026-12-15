// @relation(SPH-PORT-085, SPH-PORT-086, SPH-CHIP-RP2350-018, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The RAM that the chip layer declares for the start-up test (SPH-PORT-085): the SRAM of the chip,
//! 520 KB from 0x2000_0000, SRAM0 to SRAM9 (RP2350 datasheet, section 4.2). It holds the kernel data
//! and the task data of both cores, and SRAM8, which the two cores share. Core 0 runs the test while
//! core 1 is held in reset, so no code of core 1 uses the SRAM during the test. The SRAM has no ECC,
//! so each word is 32 bits. The boot RAM of the boot ROM, at 0x400E_0000, is not in a board
//! declaration and holds no kernel or task data, so the test does not cover it.

use crate::domain::{BUS_CORE0, BUS_SP, PASSWORD, sram};
use hs_sophron_shim_core::Ram;

/// The number of SRAM banks: SRAM0 to SRAM9.
pub const SRAM_BANKS: u32 = 10;

/// Gives the ACCESSCTRL write that opens SRAM bank `bank` to Secure privileged code of core 0, from
/// its value `value`, and keeps each other bit: the offset of the bus register and the value with
/// the password (RP2350 datasheet, section 10.6, tables 952 to 961). A reset of core 0 does not
/// reset ACCESSCTRL, so the domain of core 1 of the earlier run can still close SRAM4 to SRAM7 to
/// core 0. Core 1 is held in reset while the bank is open, and core 0 sets the domain of core 1
/// again before it starts core 1 (SPH-CHIP-RP2350-013).
pub const fn open_to_core0(bank: u32, value: u32) -> (u32, u32) {
    (sram(bank), PASSWORD | (value & 0xFF) | BUS_CORE0 | BUS_SP)
}

/// SRAM0 to SRAM9.
pub const SRAM: Ram = Ram {
    base: 0x2000_0000,
    size: 0x0008_2000,
};

/// The RAMs that the start-up test of core 0 covers.
pub const TESTED_RAM: [Ram; 1] = [SRAM];
