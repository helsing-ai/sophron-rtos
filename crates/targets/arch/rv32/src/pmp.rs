// @relation(SPH-ARCH-RV32-005, SPH-STK-010, SPH-SHIM-034, SPH-SHIM-059, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The encoding of a region record into a region of the RISC-V physical memory protection unit in
//! NAPOT mode (SPH-ARCH-RV32-005).
//!
//! A NAPOT region is a power-of-two size of at least 8 bytes on its own alignment. Its address
//! register holds `(base | (size / 2 - 1)) >> 2`: the trailing ones below the base give the size. Its
//! configuration byte holds the lock bit 7, the address mode in bits 3 and 4 (3 for NAPOT), and the
//! read, write and execute bits. The standard order is R in bit 0, W in bit 1 and X in bit 2. The
//! Hazard3 core of the RP2350 swaps R and X (erratum RP2350-E6), so the encoding takes the bit order
//! of the hart.

use hs_sophron_table::{
    MPU_BACKGROUND_DISABLED, MPU_NAPOT, REGION_EXECUTE, REGION_READ, REGION_WRITE, RegionEntry,
};

/// The order of the read, write and execute bits in a configuration byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BitOrder {
    /// The order of the RISC-V privileged architecture: R bit 0, W bit 1, X bit 2.
    Standard,
    /// The order of the Hazard3 core of the RP2350: X bit 0, W bit 1, R bit 2 (erratum RP2350-E6).
    ReadExecuteSwapped,
}

/// The register values of one region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PmpRegion {
    /// The value of the address register.
    pub address: u32,
    /// The configuration byte.
    pub config: u8,
}

/// The smallest region of the unit that the layer serves: its granule of 32 bytes.
pub const GRANULE: u32 = 32;
/// The configuration byte of a region that is off.
pub const OFF: u8 = 0;
/// The address mode NAPOT in bits 3 and 4 of a configuration byte.
const NAPOT_MODE: u8 = 0b11 << 3;
/// The bits of an address register below the granule: with a granule of 32 bytes they give no
/// address, and the hart decides their value on a read.
pub const GRANULE_BITS: u32 = 0b11;

/// Tells whether the MPU flags of an image table state the NAPOT rules with the default memory map
/// disabled, which this layer programs (SPH-ARCH-RV32-005).
pub fn accepts_napot(mpu_flags: u8) -> bool {
    mpu_flags == MPU_BACKGROUND_DISABLED | MPU_NAPOT
}

/// Encodes a region record for a hart of bit order `order`. Gives `None` when the size is not a power
/// of two of at least [`GRANULE`] bytes, or the base is not aligned to the size. The region is not
/// locked, so it applies to user mode only.
pub fn encode_region(region: &RegionEntry, order: BitOrder) -> Option<PmpRegion> {
    let size = region.size;
    let shaped = size.is_power_of_two() && size >= GRANULE;
    if !shaped {
        return None;
    }
    let Some(mask) = size.checked_sub(1) else {
        return None;
    };
    if region.base & mask != 0 {
        return None;
    }
    let ones = mask >> 1;
    let address = (region.base | ones) >> 2;
    Some(PmpRegion {
        address,
        config: NAPOT_MODE | access_bits(region.attributes, order),
    })
}

/// Gives the read, write and execute bits of a configuration byte for the access of a record.
fn access_bits(attributes: u32, order: BitOrder) -> u8 {
    let read = attributes & REGION_READ != 0;
    let write = attributes & REGION_WRITE != 0;
    let execute = attributes & REGION_EXECUTE != 0;
    let (read_bit, execute_bit) = if order == BitOrder::Standard {
        (1, 1 << 2)
    } else {
        (1 << 2, 1)
    };
    let mut bits = 0;
    if read {
        bits |= read_bit;
    }
    if write {
        bits |= 1 << 1;
    }
    if execute {
        bits |= execute_bit;
    }
    bits
}

/// The windows of the hardwired regions of the Hazard3 core of the RP2350 that give user mode access:
/// the boot ROM, the peripherals and the SIO (RP2350 datasheet, Table 408).
pub const HARDWIRED_WINDOWS: [(u32, u32); 3] = [
    (0x0000_0000, 0x1000_0000),
    (0x4000_0000, 0x2000_0000),
    (0xd000_0000, 0x1000_0000),
];
/// The number of dynamic regions of the unit.
pub const DYNAMIC_REGIONS: u8 = 8;
/// The number of dynamic regions that cover the hardwired windows.
pub const COVERS: u8 = 3;
/// The number of dynamic regions that a task can use: the regions below the covers
/// (SPH-ARCH-RV32-005).
pub const TASK_REGIONS: u8 = DYNAMIC_REGIONS - COVERS;

/// Gives the regions of no access that cover the hardwired windows, in the order of the windows. A
/// cover sits at dynamic region `TASK_REGIONS + n`, above each region of a task and below the
/// hardwired regions, so it closes a window to user mode where no region of the task opens it
/// (SPH-ARCH-RV32-005).
pub fn covers() -> [PmpRegion; 3] {
    let mut covers = [PmpRegion {
        address: 0,
        config: OFF,
    }; 3];
    for (cover, (base, size)) in covers.iter_mut().zip(HARDWIRED_WINDOWS.iter()) {
        let ones = (size >> 1).saturating_sub(1);
        *cover = PmpRegion {
            address: (base | ones) >> 2,
            config: NAPOT_MODE,
        };
    }
    covers
}

/// Gives the base and the size that the address register of a NAPOT region describes. The inverse of
/// the encoding, for the tests and the proofs.
pub fn decode_napot(address: u32) -> (u64, u64) {
    let ones = address.trailing_ones();
    let size = 8_u64 << ones;
    let base = (u64::from(address) << 2) & !size.saturating_sub(1);
    (base, size)
}

/// The physical memory protection registers of the dynamic regions, as the hart gives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PmpRead {
    /// pmpcfg0 and pmpcfg1: the configuration byte of dynamic region `n` is byte `n % 4` of word
    /// `n / 4`.
    pub config: [u32; 2],
    /// pmpaddr0 to pmpaddr7.
    pub address: [u32; DYNAMIC_REGIONS_USIZE],
}

/// [`DYNAMIC_REGIONS`] as an index bound.
pub const DYNAMIC_REGIONS_USIZE: usize = 8;

/// Gives the configuration byte of dynamic region `slot` from pmpcfg0 and pmpcfg1, or `None` past
/// the last dynamic region.
fn config_byte(config: [u32; 2], slot: usize) -> Option<u8> {
    let Some(word) = config.get(slot.checked_div(4).unwrap_or(usize::MAX)) else {
        return None;
    };
    let shift = u32::try_from(slot.checked_rem(4).unwrap_or(0))
        .unwrap_or(0)
        .saturating_mul(8);
    let Ok(byte) = u8::try_from(word.checked_shr(shift).unwrap_or(0) & 0xFF) else {
        return None;
    };
    Some(byte)
}

/// Tells whether one dynamic region holds `expected`: the configuration byte and, for a region that
/// is on, the address register above its granule bits. The address of a region that is off is not
/// used, so it is not compared.
fn holds_slot(read: &PmpRead, slot: usize, expected: PmpRegion) -> bool {
    let (Some(config), Some(address)) = (config_byte(read.config, slot), read.address.get(slot))
    else {
        return false;
    };
    if expected.config == OFF {
        return config == OFF;
    }
    let config_holds = config == expected.config;
    let address_holds = *address & !GRANULE_BITS == expected.address & !GRANULE_BITS;
    config_holds && address_holds
}

/// Tells whether the dynamic regions `read` hold the value that the layer programs for `regions`
/// on a hart of bit order `order`: each region of `regions` in its slot below the covers, each other
/// slot below the covers off, and each cover of a hardwired window in its slot (SPH-SHIM-059). With
/// a granule of 32 bytes, the two low bits of an address register give no address. The RP2350
/// datasheet, section 3.8.3.1, states that they read as ones in NAPOT mode; the Hazard3 core of the
/// RP2350 reads them as zero. The comparison therefore leaves them out. A region that the layer
/// cannot encode is not programmed, so it never holds.
pub fn holds_regions(regions: &[RegionEntry], order: BitOrder, read: &PmpRead) -> bool {
    if regions.len() > usize::from(TASK_REGIONS) {
        return false;
    }
    for slot in 0..usize::from(TASK_REGIONS) {
        let mut expected = PmpRegion {
            address: 0,
            config: OFF,
        };
        if let Some(region) = regions.get(slot) {
            let Some(encoded) = encode_region(region, order) else {
                return false;
            };
            expected = encoded;
        }
        if !holds_slot(read, slot, expected) {
            return false;
        }
    }
    for (offset, cover) in covers().iter().enumerate() {
        let slot = usize::from(TASK_REGIONS).saturating_add(offset);
        if !holds_slot(read, slot, *cover) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests;
