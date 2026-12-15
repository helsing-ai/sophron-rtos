// @relation(SPH-ARCH-V8M-006, SPH-ARCH-V8M-007, SPH-ARCH-V8M-019, SPH-STK-010, SPH-SHIM-034, SPH-SHIM-035, SPH-SHIM-059, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The encoding of a region record into the PMSAv8 registers (SPH-ARCH-V8M-006).
//!
//! RBAR holds the base, the shareability in bits 3 and 4, the access permission in bits 1 and 2 and
//! the execute-never bit 0. RLAR holds the limit, which is the base of the last 32-byte granule of
//! the region, the attribute index in bits 1 to 3 and the enable bit 0. The attribute index selects
//! a memory type in MAIR0.

use hs_sophron_table::{
    MPU_BACKGROUND_DISABLED, MPU_PMSAV8, REGION_DEVICE, REGION_EXECUTE, REGION_READ, REGION_WRITE,
    RegionEntry,
};

/// The register values of one region of the memory protection unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MpuRegion {
    /// The value of RBAR: the base, the shareability, the access and the execute-never bit.
    pub rbar: u32,
    /// The value of RLAR: the limit, the attribute index and the enable bit.
    pub rlar: u32,
}

/// The granule of PMSAv8: each base and each limit is a multiple of 32 bytes.
const GRANULE: u32 = 32;
/// The bits of RBAR and RLAR below the address.
const ADDRESS_MASK: u32 = !(GRANULE - 1);
/// RBAR.XN: execute never.
const RBAR_XN: u32 = 1;
/// RBAR.AP = 0b01: read and write, privileged and unprivileged.
const AP_READ_WRITE: u32 = 0b01 << 1;
/// RBAR.AP = 0b11: read only, privileged and unprivileged.
const AP_READ_ONLY: u32 = 0b11 << 1;
/// RBAR.AP = 0b00: read and write, privileged only.
const AP_PRIVILEGED: u32 = 0b00 << 1;
/// RLAR.EN.
const RLAR_ENABLE: u32 = 1;

/// The attribute index of normal memory.
pub const ATTR_NORMAL: u32 = 0;
/// The attribute index of device memory.
pub const ATTR_DEVICE: u32 = 1;
/// The attribute index of task code with the write-through policy (SPH-ARCH-V8M-019).
pub const ATTR_CODE_WRITE_THROUGH: u32 = 2;
/// MAIR attribute 0x44: normal memory, outer and inner not cached (ARMv8-M Architecture Reference
/// Manual, D1.2.100).
const MAIR_NORMAL_NOT_CACHED: u32 = 0x44;
/// MAIR attribute 0x00: device-nGnRnE memory.
const MAIR_DEVICE: u32 = 0x00;
/// MAIR attribute 0xAA: normal memory, outer and inner write-through, read allocation, no write
/// allocation, non-transient.
const MAIR_WRITE_THROUGH_READ_ALLOCATE: u32 = 0xAA;
/// MAIR0: the attribute of each index, one byte for each index from bit 0. Index 2 is in MAIR0 for
/// each policy, so that the register does not depend on the policy and the read-back compares one
/// value; a region uses it only with the write-through policy.
pub const MAIR0: u32 = MAIR_NORMAL_NOT_CACHED
    | (MAIR_DEVICE << (8 * ATTR_DEVICE))
    | (MAIR_WRITE_THROUGH_READ_ALLOCATE << (8 * ATTR_CODE_WRITE_THROUGH));

/// The cache policy of a region record that is normal memory, executable and not writable: task code
/// (SPH-ARCH-V8M-019).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CachePolicy {
    /// Not cached: attribute index 0, MAIR 0x44. The policy when the kernel image selects none.
    NotCached,
    /// Write-through with read allocation: attribute index 2, MAIR 0xAA.
    WriteThrough,
}

/// Tells whether the MPU flags of an image table state the PMSAv8 rules with the default memory map
/// disabled, which this layer programs (SPH-ARCH-V8M-006).
pub fn accepts_pmsav8(mpu_flags: u8) -> bool {
    mpu_flags == MPU_BACKGROUND_DISABLED | MPU_PMSAV8
}

/// Encodes a region record with the policy [`CachePolicy::NotCached`]. See [`encode_region_with`].
pub fn encode_region(region: &RegionEntry) -> Option<MpuRegion> {
    encode_region_with(region, CachePolicy::NotCached)
}

/// Encodes a region record, with `policy` for task code (SPH-ARCH-V8M-019). Gives `None` when the
/// base or the size is not a multiple of 32 bytes, the size is zero, the region passes the top of the
/// address space, or the record asks for write access without read access, which PMSAv8 cannot give.
pub fn encode_region_with(region: &RegionEntry, policy: CachePolicy) -> Option<MpuRegion> {
    let size = region.size;
    let aligned = region.base & !ADDRESS_MASK == 0 && size & !ADDRESS_MASK == 0;
    let attributes = region.attributes;
    let readable = attributes & REGION_READ != 0;
    let writable = attributes & REGION_WRITE != 0;
    let valid_access = readable || !writable;
    if !(aligned && size >= GRANULE && valid_access) {
        return None;
    }
    let Some(span) = size.checked_sub(GRANULE) else {
        return None;
    };
    let Some(last) = region.base.checked_add(span) else {
        return None;
    };
    let rbar = region.base | access_bits(attributes);
    let rlar = last | (attribute_index(attributes, policy) << 1) | RLAR_ENABLE;
    Some(MpuRegion { rbar, rlar })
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
        bits |= RBAR_XN;
    }
    bits
}

fn attribute_index(attributes: u32, policy: CachePolicy) -> u32 {
    let device = attributes & REGION_DEVICE != 0;
    if device {
        return ATTR_DEVICE;
    }
    let executable = attributes & REGION_EXECUTE != 0;
    let writable = attributes & REGION_WRITE != 0;
    let code = executable && !writable;
    if code && policy == CachePolicy::WriteThrough {
        return ATTR_CODE_WRITE_THROUGH;
    }
    ATTR_NORMAL
}

/// Tells whether the registers `read` of one slot hold the value that the layer programs for
/// `region` with the policy [`CachePolicy::NotCached`]. See [`holds_region_with`].
pub fn holds_region(region: Option<&RegionEntry>, read: MpuRegion) -> bool {
    holds_region_with(region, CachePolicy::NotCached, read)
}

/// Tells whether the registers `read` of one slot hold the value that the layer programs for
/// `region` with `policy`: its encoding, or a disabled slot for `None` (SPH-SHIM-059). PMSAv8
/// MPU_RBAR and MPU_RLAR read back each bit that the layer writes (PM0264, sections 4.5.13 and
/// 4.5.15). A region that the layer cannot encode is not programmed, so it never holds.
pub fn holds_region_with(
    region: Option<&RegionEntry>,
    policy: CachePolicy,
    read: MpuRegion,
) -> bool {
    let Some(region) = region else {
        return read.rlar & RLAR_ENABLE == 0;
    };
    let Some(written) = encode_region_with(region, policy) else {
        return false;
    };
    read == written
}
