// @relation(SPH-CHIP-RP2350-002, SPH-BLD-032, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The IMAGE_DEF block of the boot ROM (RP2350 datasheet, section 5.9.5.1, the smallest Arm
//! IMAGE_DEF). The kernel linker script places the section `.sophron.boot_block` after the image
//! metadata record, in the first 4 KiB of flash (SPH-BLD-032). The block has no entry point item, so
//! the boot ROM takes the stack pointer and the reset vector from the vector table at the base of
//! the image.

/// PICOBIN_BLOCK_MARKER_START; the item IMAGE_TYPE: an executable, Secure, for Arm, for the
/// RP2350; the item LAST with the size of the block in words; a relative link of 0, so that the
/// block loop holds this block only; PICOBIN_BLOCK_MARKER_END.
pub const IMAGE_DEF: [u32; 5] = [
    0xffff_ded3,
    0x1021_0142,
    0x0000_01ff,
    0x0000_0000,
    0xab12_3579,
];
