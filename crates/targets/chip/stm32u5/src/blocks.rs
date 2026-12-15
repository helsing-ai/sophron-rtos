// @relation(SPH-CHIP-U5-008, SPH-STK-010, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The block attributes of SRAM1 to SRAM3 in MPCBB1 to MPCBB3 (SPH-CHIP-U5-008). Each block of 512
//! bytes stays Secure. A block in the task data area becomes unprivileged; each other block stays
//! privileged. The values are here for the host tests; the register access is in the target build.
//! RM0456, section 5.4.4 and table 33, gives the blocks and the super-blocks.

use crate::ram::TESTED_RAM;
use hs_sophron_shim_core::{Area, Ram};

/// The size of a block of an MPCBB in bytes.
pub const BLOCK_BYTES: u32 = 512;
/// The number of blocks of a super-block: one bit of each MPCBB_SECCFGRx and MPCBB_PRIVCFGRx.
pub const BLOCKS_PER_SUPER_BLOCK: u32 = 32;
/// The size of a super-block in bytes.
pub const SUPER_BLOCK_BYTES: u32 = BLOCK_BYTES * BLOCKS_PER_SUPER_BLOCK;

/// The SRAM of each of MPCBB1 to MPCBB3, in order.
pub const MPCBB_RAMS: [Ram; 3] = TESTED_RAM;

/// Gives the number of super-blocks of `ram`.
pub const fn super_blocks(ram: Ram) -> u32 {
    let Some(count) = ram.size.checked_div(SUPER_BLOCK_BYTES) else {
        return 0;
    };
    count
}

/// Gives MPCBB_PRIVCFGRx of super-block `index` of `ram`: a bit set for each privileged block, and a
/// bit clear for each block that lies entirely in `task_data` (SPH-CHIP-U5-008). A block that lies
/// only partly in the area stays privileged, so that no byte outside the area becomes unprivileged.
pub fn privilege_word(ram: Ram, index: u32, task_data: Area) -> u32 {
    let first = u64::from(ram.base)
        .saturating_add(u64::from(index).saturating_mul(u64::from(SUPER_BLOCK_BYTES)));
    let area_start = u64::from(task_data.base);
    let area_end = area_start.saturating_add(u64::from(task_data.size));
    let mut word = u32::MAX;
    for block in 0..BLOCKS_PER_SUPER_BLOCK {
        let start = first.saturating_add(u64::from(block).saturating_mul(u64::from(BLOCK_BYTES)));
        let end = start.saturating_add(u64::from(BLOCK_BYTES));
        let inside = start >= area_start && end <= area_end;
        if inside {
            word &= !(1_u32.checked_shl(block).unwrap_or(0));
        }
    }
    word
}

/// MPCBB_SECCFGRx of each super-block: each block Secure (SPH-CHIP-U5-008).
pub const SECURE_WORD: u32 = u32::MAX;

/// Gives MPCBB_CFGLOCKR1 and MPCBB_CFGLOCKR2 for `ram`: a bit set for each super-block that the chip
/// layer configured, which is each super-block of the SRAM (SPH-CHIP-U5-008, RM0456, sections 5.8.2
/// and 5.8.3).
pub const fn lock_words(ram: Ram) -> (u32, u32) {
    let count = super_blocks(ram);
    let low = mask_of(if count > 32 { 32 } else { count });
    let high = mask_of(count.saturating_sub(32));
    (low, high)
}

/// Gives a word with the `count` low bits set, for a count of at most 32.
const fn mask_of(count: u32) -> u32 {
    if count >= 32 {
        return u32::MAX;
    }
    let Some(bit) = 1_u32.checked_shl(count) else {
        return u32::MAX;
    };
    bit.wrapping_sub(1)
}

#[cfg(test)]
mod tests;
