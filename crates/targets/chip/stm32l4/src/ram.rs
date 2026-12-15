// @relation(SPH-CHIP-L4-002, SPH-CHIP-L4-003, SPH-CHIP-L4-018, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The RAM of the chip layer: the bootloader record region, the RAM of the start-up test, and the
//! words that the memory preparation reads before the first write to each SRAM instance.
//!
//! The STM32L431 has 48 KB of SRAM1 at 0x2000_0000 and 16 KB of SRAM2, also mapped at 0x2000_C000
//! and contiguous with SRAM1 (DS11453, section 3.5). The first 256 bytes hold the bootloader record
//! region, which the start-up test, the kernel data and the task data do not touch (SPH-CHIP-L4-003). With no
//! ECC on the SRAM, no access width has a check code, so the test uses 32-bit words.

use hs_sophron_shim_core::Ram;

/// The bootloader record region: 0x2000_0000 to 0x2000_00FF (SPH-CHIP-L4-003).
pub const BOOT_RECORDS: Ram = Ram {
    base: 0x2000_0000,
    size: 0x0000_0100,
};

/// The SRAM of the STM32L431 at its contiguous alias: SRAM1 and SRAM2 (DS11453, section 3.5).
pub const SRAM: Ram = Ram {
    base: 0x2000_0000,
    size: 0x0001_0000,
};

/// The RAM of the start-up test: the SRAM less the bootloader record region (SPH-CHIP-L4-018).
pub const TESTED_RAM: [Ram; 1] = [Ram {
    base: 0x2000_0100,
    size: 0x0000_FF00,
}];

/// The size of an SRAM instance in the sense of erratum 2.2.14 of ES0318.
pub const INSTANCE_BYTES: u32 = 0x4000;

/// The alias of SRAM2 that follows SRAM1 without a gap (DS11453, section 3.5). Only SRAM2 has a
/// parity check (RM0394, section 2.4.1).
pub const SRAM2_ALIAS: u32 = 0x2000_C000;

/// The word that the memory preparation reads in each 16 KB SRAM1 instance before any other access
/// to it (SPH-CHIP-L4-002). The first instance is read above the bootloader record region, so that
/// the read stays out of it (SPH-CHIP-L4-003).
pub const FIRST_READS: [u32; 3] = [0x2000_0100, 0x2000_4000, 0x2000_8000];

/// The word that the memory preparation writes in the SRAM2 instance before any other access to it.
/// A read of an SRAM2 word that no write has set raises a parity error when the option byte enables
/// the parity check, so ES0318 2.2.14 asks for a dummy write there (SPH-CHIP-L4-002). The start-up
/// RAM test writes the word again before it reads it.
pub const FIRST_WRITE: u32 = SRAM2_ALIAS;

/// Tells whether the range `[base, base + size)` overlaps the bootloader record region (SPH-CHIP-L4-003). A range that
/// passes the end of the address space overlaps it.
pub const fn overlaps_boot_records(base: u32, size: u32) -> bool {
    let Some(end) = base.checked_add(size) else {
        return true;
    };
    let records_end = BOOT_RECORDS.base.saturating_add(BOOT_RECORDS.size);
    size > 0 && base < records_end && end > BOOT_RECORDS.base
}

#[cfg(test)]
mod tests;
