// @relation(SPH-ARCH-V7M-005, SPH-STK-010, SPH-ARCH-V7M-006, SPH-SHIM-034, SPH-SHIM-035, SPH-ARCH-V7M-015, SPH-SHIM-059, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The encoding of a region record into the PMSAv7 registers (SPH-ARCH-V7M-005).
//!
//! RBAR holds the base, with the VALID bit and the region number. RASR holds the size as
//! `log2(size) - 1` in bits 1 to 5, the enable bit, the access permission in bits 24 to 26, the
//! execute-never bit 28, and the memory attributes TEX, S, C and B in bits 16 to 21.

use hs_sophron_table::{
    MPU_BACKGROUND_DISABLED, MPU_PMSAV8, REGION_DEVICE, REGION_EXECUTE, REGION_READ, REGION_SHARED,
    REGION_WRITE, RegionEntry,
};

/// Tells whether the MPU flags of an image table state the PMSAv7 rules with the default memory map
/// disabled, which this layer programs (SPH-ARCH-V7M-005).
pub fn accepts_pmsav7(mpu_flags: u8) -> bool {
    mpu_flags == MPU_BACKGROUND_DISABLED && mpu_flags & MPU_PMSAV8 == 0
}

/// The register values of one region of the memory protection unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MpuRegion {
    /// The value of RBAR: the base, the VALID bit and the region number.
    pub rbar: u32,
    /// The value of RASR: the attributes, the size and the enable bit.
    pub rasr: u32,
}

/// The smallest region size of PMSAv7.
const MIN_SIZE: u32 = 32;
/// RBAR.VALID: the region number field selects the region.
const RBAR_VALID: u32 = 1 << 4;
/// RASR.ENABLE.
const RASR_ENABLE: u32 = 1;
/// RASR.XN: execute never.
const RASR_XN: u32 = 1 << 28;
/// RASR.AP = 0b011: full access for privileged and unprivileged code.
const AP_READ_WRITE: u32 = 0b011 << 24;
/// RASR.AP = 0b010: privileged full access, unprivileged read only.
const AP_READ_ONLY: u32 = 0b010 << 24;
/// RASR.AP = 0b001: privileged full access, no unprivileged access.
const AP_PRIVILEGED: u32 = 0b001 << 24;
/// TEX = 0, C = 1, B = 0, S = 0: normal memory, write-through, not shareable.
const NORMAL: u32 = 1 << 17;
/// TEX = 0b001, C = 1, B = 1, S = 0: normal memory, write-back with read and write allocation, not
/// shareable (SPH-ARCH-V7M-015).
const NORMAL_WRITE_BACK: u32 = (0b001 << 19) | (1 << 17) | (1 << 16);
/// TEX = 0, C = 0, B = 1, S = 1: shareable device memory.
const DEVICE: u32 = (1 << 18) | (1 << 16);
/// TEX = 0b001, C = 0, B = 0, S = 1: normal memory, not cached, shareable (SPH-ARCH-V7M-006).
const SHARED: u32 = (0b001 << 19) | (1 << 18);

/// The cache policy of a region record that is normal memory and is not shared (SPH-ARCH-V7M-015).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CachePolicy {
    /// Write-through: TEX 000, C 1, B 0. The policy when the kernel image selects none.
    WriteThrough,
    /// Write-back with read and write allocation: TEX 001, C 1, B 1.
    WriteBack,
}

/// Encodes a region record into slot `slot` with the write-through policy. See
/// [`encode_region_with`].
pub fn encode_region(slot: u8, region: &RegionEntry) -> Option<MpuRegion> {
    encode_region_with(slot, region, CachePolicy::WriteThrough)
}

/// Encodes a region record into slot `slot`, with `policy` for normal memory that is not shared.
/// Gives `None` when the size is not a power of two of at least 32 bytes, the base is not a multiple
/// of the size, the slot is above 15, or the record asks for write access without read access,
/// which PMSAv7 cannot give.
pub fn encode_region_with(
    slot: u8,
    region: &RegionEntry,
    policy: CachePolicy,
) -> Option<MpuRegion> {
    let size = region.size;
    let size_ok = size.is_power_of_two() && size >= MIN_SIZE;
    let aligned = size_ok && region.base.checked_rem(size) == Some(0);
    let slot_ok = slot <= 15;
    let attributes = region.attributes;
    let readable = attributes & REGION_READ != 0;
    let writable = attributes & REGION_WRITE != 0;
    let valid_access = readable || !writable;
    if !(aligned && slot_ok && valid_access) {
        return None;
    }
    let size_field = size.trailing_zeros().saturating_sub(1) << 1;
    let rasr = RASR_ENABLE | size_field | access_bits(attributes) | memory_bits(attributes, policy);
    Some(MpuRegion {
        rbar: region.base | RBAR_VALID | u32::from(slot),
        rasr,
    })
}

fn access_bits(attributes: u32) -> u32 {
    let readable = attributes & REGION_READ != 0;
    let writable = attributes & REGION_WRITE != 0;
    let executable = attributes & REGION_EXECUTE != 0;
    let mut bits = AP_PRIVILEGED;
    if readable {
        bits = AP_READ_ONLY;
    }
    if readable && writable {
        bits = AP_READ_WRITE;
    }
    if !executable {
        bits |= RASR_XN;
    }
    bits
}

fn memory_bits(attributes: u32, policy: CachePolicy) -> u32 {
    let device = attributes & REGION_DEVICE != 0;
    if device {
        return DEVICE;
    }
    let shared = attributes & REGION_SHARED != 0;
    if shared {
        return SHARED;
    }
    if policy == CachePolicy::WriteBack {
        return NORMAL_WRITE_BACK;
    }
    NORMAL
}

/// Tells whether the registers `read` of slot `slot` hold the value that the layer programs for
/// `region` with `policy`: the encoding of the region, or a disabled slot for `None`
/// (SPH-SHIM-059). RBAR.VALID reads as zero and RBAR.REGION reads as the number in MPU_RNR (ARMv7-M
/// Architecture Reference Manual, chapter B3, MPU_RBAR; the manual is not in the local document set,
/// and QEMU `hw/intc/armv7m_nvic.c` reads the register in the same way), so the RBAR that is read is
/// the written RBAR without VALID. A region that the layer cannot encode is not programmed, so it
/// never holds.
pub fn holds_region(
    slot: u8,
    region: Option<&RegionEntry>,
    policy: CachePolicy,
    read: MpuRegion,
) -> bool {
    let Some(region) = region else {
        return read.rasr & RASR_ENABLE == 0;
    };
    let Some(written) = encode_region_with(slot, region, policy) else {
        return false;
    };
    let rbar_holds = read.rbar == written.rbar & !RBAR_VALID;
    let rasr_holds = read.rasr == written.rasr;
    rbar_holds && rasr_holds
}
