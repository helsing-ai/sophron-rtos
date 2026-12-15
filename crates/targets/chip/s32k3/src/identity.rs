// @relation(SPH-PORT-099, SPH-PORT-058, SPH-CHIP-S32K3-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The identity of the chip (SPH-PORT-099): the CPUID of the processor and SIUL2_MIDR1 of the chip.
//! The decision is here for the host tests; the reads are in the target build only.
//!
//! SIUL2_MIDR1 holds the product line letter in bits 31:26 (0x0B for K) and the part number in bits
//! 25:16, 0x166 for the S32K358 (S32K3 reference manual, section 10.6.2). The chip layer serves the
//! S32K358 only (SPH-CHIP-S32K3-001), so the check refuses each other part number. The major and
//! minor mask revisions in bits 7:0 are not compared, so that each mask set is served.

/// The base of SIUL2 (S32K3 reference manual, section 10.6.1). MIDR1 is at offset 0x4.
pub const SIUL2_BASE: usize = 0x4029_0000;
/// The offset of MIDR1 from [`SIUL2_BASE`].
pub const MIDR1_OFFSET: usize = 0x4;

/// The bits of CPUID that name the processor: the implementer (31:24), the architecture (19:16) and
/// the part number (15:4).
pub const CPUID_MASK: u32 = 0xFF0F_FFF0;
/// The CPUID of a Cortex-M7, after [`CPUID_MASK`]: implementer 0x41, part number 0xC27. The cores of
/// the S32K358 are r1p2 (S32K3 reference manual, section 7.6.3.4).
pub const CORTEX_M7: u32 = 0x410F_C270;
/// The bits of MIDR1 that name the part: the product line letter and the part number.
pub const MIDR1_PART_MASK: u32 = 0xFFFF_0000;
/// MIDR1 of the S32K358 after [`MIDR1_PART_MASK`]: letter 0x0B (K) and part number 0x166.
pub const S32K358: u32 = (0x0B << 26) | (0x166 << 16);

/// Tells whether `cpuid` and `midr1` name the chip that the chip layer serves: a Cortex-M7 in an
/// S32K358 (SPH-PORT-099).
pub fn is_s32k358(cpuid: u32, midr1: u32) -> bool {
    let processor = cpuid & CPUID_MASK == CORTEX_M7;
    let part = midr1 & MIDR1_PART_MASK == S32K358;
    processor && part
}

#[cfg(test)]
mod tests;
