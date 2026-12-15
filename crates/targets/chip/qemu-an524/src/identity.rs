// @relation(SPH-PORT-099, SPH-PORT-058, SPH-CHIP-AN524-004, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The identity of the emulated machine (SPH-PORT-099): the CPUID of the processor and the SCC ID
//! register of the FPGA image. The decision is here for the host tests; the reads are in the target
//! build only.
//!
//! The values are those that QEMU gives (QEMU `hw/arm/mps2-tz.c`, `scc_id` of the machine class
//! mps3-an524, and `target/arm/tcg/cpu-v7m.c`, `midr` of the Cortex-M33). The Arm application note
//! AN524 is not in the local document set. QEMU models no other identity register of this machine,
//! so a machine with the same processor and the same FPGA image is the same to this check.

/// The SCC block of the FPGA image, Secure alias: the ID register is at offset 0xFFC (QEMU
/// `hw/arm/mps2-tz.c`, port 0 of `apb_ppcexp2`; `hw/misc/mps2-scc.c`).
pub const SCC_BASE: usize = 0x5130_0000;
/// The offset of the SCC ID register from [`SCC_BASE`].
pub const SCC_ID_OFFSET: usize = 0xFFC;

/// The bits of CPUID that name the processor: the implementer (31:24), the architecture (19:16) and
/// the part number (15:4). The variant and the revision are not compared.
pub const CPUID_MASK: u32 = 0xFF0F_FFF0;
/// The bits of the SCC ID that name the FPGA image: the implementer (31:24) and the part number
/// (15:4).
pub const SCC_ID_MASK: u32 = 0xFF00_FFF0;

/// The CPUID of a Cortex-M33, after [`CPUID_MASK`].
const CORTEX_M33: u32 = 0x410F_D210;
/// The SCC ID of the FPGA image AN524, after [`SCC_ID_MASK`].
const AN524: u32 = 0x4100_5240;

/// Tells whether `cpuid` and `scc_id` name the machine that the chip layer serves: a Cortex-M33 and
/// the FPGA image AN524 (SPH-PORT-058, SPH-PORT-099).
pub fn is_an524(cpuid: u32, scc_id: u32) -> bool {
    let same_processor = cpuid & CPUID_MASK == CORTEX_M33;
    let same_image = scc_id & SCC_ID_MASK == AN524;
    same_processor && same_image
}
