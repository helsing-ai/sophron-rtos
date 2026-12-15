// @relation(SPH-PORT-099, SPH-PORT-058, SPH-CHIP-MPS2-003, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The identity of the emulated machine (SPH-PORT-099): the CPUID of the processor and the SCC ID
//! register of the FPGA image. The decision is here for the host tests; the reads are in the target
//! build only.
//!
//! The values are those that QEMU gives (QEMU `hw/arm/mps2.c`, `scc_id` of each machine class, and
//! `target/arm/tcg/cpu-v7m.c`, `midr` of each processor). The Arm application notes AN386 and AN500
//! are not in the local document set. QEMU models no other identity register of these machines, so
//! two machines with the same processor and the same FPGA image are the same to this check.

/// The SCC block of the FPGA image: the ID register is at offset 0xFFC (QEMU `hw/misc/mps2-scc.c`).
pub const SCC_BASE: usize = 0x4002_F000;
/// The offset of the SCC ID register from [`SCC_BASE`].
pub const SCC_ID_OFFSET: usize = 0xFFC;

/// The bits of CPUID that name the processor: the implementer (31:24), the architecture (19:16) and
/// the part number (15:4). The variant and the revision are not compared, so that a revision of the
/// processor model is the same variant.
pub const CPUID_MASK: u32 = 0xFF0F_FFF0;
/// The bits of the SCC ID that name the FPGA image: the implementer (31:24) and the part number
/// (15:4).
pub const SCC_ID_MASK: u32 = 0xFF00_FFF0;

/// A machine that the chip layer serves (SPH-PORT-058).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// mps2-an386: a Cortex-M4 and the FPGA image AN386.
    An386,
    /// mps2-an500: a Cortex-M7 and the FPGA image AN500.
    An500,
}

/// The processor and the FPGA image of each machine, after the masks.
const VARIANTS: [(Variant, u32, u32); 2] = [
    (Variant::An386, 0x410F_C240, 0x4100_3860),
    (Variant::An500, 0x410F_C270, 0x4100_5000),
];

/// Gives the machine that `cpuid` and `scc_id` name, or `None` when they name no machine that the
/// chip layer serves (SPH-PORT-099).
pub fn variant_of(cpuid: u32, scc_id: u32) -> Option<Variant> {
    let processor = cpuid & CPUID_MASK;
    let image = scc_id & SCC_ID_MASK;
    for (variant, cpu, scc) in VARIANTS {
        let same_processor = processor == cpu;
        let same_image = image == scc;
        if same_processor && same_image {
            return Some(variant);
        }
    }
    None
}
