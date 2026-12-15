// @relation(SPH-PORT-085, SPH-PORT-086, SPH-CHIP-H7-009, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The RAM that the chip layer declares for the start-up test (SPH-PORT-085): the DTCM and the AXI
//! SRAM, which hold the kernel data, the reset stack and the task data on each board of the chip.
//! RM0433, section 2.4, places the DTCM at 0x2000_0000 (128 Kbytes) and the AXI SRAM at 0x2400_0000
//! (512 Kbytes). The AXI SRAM holds an ECC code over 64-bit words (RM0433, section 3.2), so it is
//! tested with 64-bit accesses; the DTCM with 32-bit accesses.
//!
//! The chip layer keeps one word over a reset: the request word of the safe state at the base of the
//! DTCM. Only a debug build acts on it, and the reset handler reads and clears it before the test,
//! so the test covers it too (SPH-CHIP-H7-009, SPH-PORT-086). The AHB SRAM1 to SRAM4, the ITCM and
//! the backup SRAM are not in a board declaration and hold no kernel or task data, so the test does
//! not cover them.

use hs_sophron_shim_core::Ram;

/// The DTCM.
pub const DTCM: Ram = Ram {
    base: 0x2000_0000,
    size: 0x0002_0000,
};

/// The AXI SRAM.
pub const AXI_SRAM: Ram = Ram {
    base: 0x2400_0000,
    size: 0x0008_0000,
};

/// The RAMs of 32-bit words that the start-up test covers.
pub const TESTED_WORDS: [Ram; 1] = [DTCM];
/// The RAMs of 64-bit words that the start-up test covers.
pub const TESTED_DOUBLES: [Ram; 1] = [AXI_SRAM];

#[cfg(test)]
mod tests;
