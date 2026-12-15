// @relation(SPH-ARCH-V7M-014, SPH-SHIM-047, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The decisions of the cache operation (SPH-ARCH-V7M-014): which cache is enabled, and the set and
//! way words of the data cache invalidation (ARMv7-M Architecture Reference Manual, B2.2). The
//! values are here for the host tests; the register writes are in the target build only.

/// CCR.DC: the data cache is enabled.
pub const CCR_DC: u32 = 1 << 16;
/// CCR.IC: the instruction cache is enabled.
pub const CCR_IC: u32 = 1 << 17;

/// The caches that the cache operation invalidates and enables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheEnables {
    /// The instruction cache exists and is disabled.
    pub instruction: bool,
    /// The data cache exists and is disabled.
    pub data: bool,
}

/// Gives the caches to invalidate and enable: each level 1 cache that CLIDR states and that CCR shows
/// disabled. Ctype1, CLIDR bits 0 to 2, is 1 for an instruction cache only, 2 for a data cache only,
/// 3 for both, and 4 for one unified cache.
pub const fn caches_to_enable(clidr: u32, ccr: u32) -> CacheEnables {
    let kind = clidr & 0b111;
    let has_instruction = kind == 1 || kind == 3;
    let has_data = kind == 2 || kind == 3 || kind == 4;
    CacheEnables {
        instruction: has_instruction && ccr & CCR_IC == 0,
        data: has_data && ccr & CCR_DC == 0,
    }
}

/// The geometry of the level 1 data cache, from CCSIDR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheGeometry {
    /// The number of sets minus one.
    pub last_set: u32,
    /// The number of ways minus one.
    pub last_way: u32,
    /// The bit of the set in a DCISW word: log2 of the line size in bytes.
    pub set_shift: u32,
}

impl CacheGeometry {
    /// Decodes CCSIDR: NumSets in bits 13 to 27, Associativity in bits 3 to 12, and LineSize in
    /// bits 0 to 2 as log2 of the words in a line, minus 2.
    pub const fn from_ccsidr(ccsidr: u32) -> CacheGeometry {
        CacheGeometry {
            last_set: (ccsidr >> 13) & 0x7FFF,
            last_way: (ccsidr >> 3) & 0x3FF,
            set_shift: (ccsidr & 0b111).saturating_add(4),
        }
    }

    /// Gives the word of DCISW for one set and one way: the way in the top bits, which its count
    /// needs, and the set from `set_shift`.
    pub const fn set_way_word(&self, set: u32, way: u32) -> u32 {
        let way_word = shifted(way, self.last_way.leading_zeros());
        let set_word = shifted(set, self.set_shift);
        way_word | set_word
    }
}

/// Gives `value` shifted left by `shift` bits, or zero when the shift is 32 or more: a cache of one
/// way has no way bits.
const fn shifted(value: u32, shift: u32) -> u32 {
    if shift >= u32::BITS {
        return 0;
    }
    value << shift
}

#[cfg(test)]
mod tests;
