// @relation(SPH-PORT-099, SPH-PORT-058, SPH-CHIP-RP2350-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The identity of the chip (SPH-PORT-099): the CPUID of core 0 and SYSINFO_CHIP_ID of the chip. The
//! decision is here for the host tests; the reads are in the target build only.
//!
//! SYSINFO_CHIP_ID holds a JEDEC JEP-106 identifier: the revision in bits 31:28, the part 0x0004 in
//! bits 27:12, the manufacturer 0x493 in bits 11:1 and a stop bit 1 in bit 0 (RP2350 datasheet,
//! section 12.15.1, table 1425). The RP2350A and the RP2350B have the same part (SPH-CHIP-RP2350-001);
//! the package is in SYSINFO_PACKAGE_SEL, which the chip layer does not need, because it serves both
//! packages with one image (SPH-PORT-058). The revision is not compared. Core 0 is a Cortex-M33
//! (SPH-CHIP-RP2350-001; RP2350 datasheet, section 3.7.5, table 206).

/// SYSINFO (RP2350 datasheet, section 12.15.1.2). CHIP_ID is at offset 0.
pub const SYSINFO_BASE: usize = 0x4000_0000;

/// The bits of CPUID that name the processor: the implementer (31:24), the architecture (19:16) and
/// the part number (15:4).
pub const CPUID_MASK: u32 = 0xFF0F_FFF0;
/// The CPUID of a Cortex-M33, after [`CPUID_MASK`]: implementer 0x41, part number 0xD21.
pub const CORTEX_M33: u32 = 0x410F_D210;
/// The bits of CHIP_ID that name the part: the part, the manufacturer and the stop bit.
pub const CHIP_ID_PART_MASK: u32 = 0x0FFF_FFFF;
/// CHIP_ID of the RP2350 after [`CHIP_ID_PART_MASK`]: part 0x0004, manufacturer 0x493, stop bit.
pub const RP2350: u32 = (0x0004 << 12) | (0x493 << 1) | 1;

/// Tells whether `cpuid` and `chip_id` name the chip that the chip layer serves: a Cortex-M33 as
/// core 0 of an RP2350 (SPH-PORT-099).
pub fn is_rp2350(cpuid: u32, chip_id: u32) -> bool {
    let processor = cpuid & CPUID_MASK == CORTEX_M33;
    let part = chip_id & CHIP_ID_PART_MASK == RP2350;
    processor && part
}

#[cfg(test)]
mod tests;
