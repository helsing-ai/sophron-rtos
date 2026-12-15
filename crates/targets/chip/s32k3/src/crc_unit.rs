// @relation(SPH-CHIP-S32K3-029, SPH-PORT-101, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The CRC-32C of SPH-BLD-049 with the CRC module of the S32K358 (S32K3 reference manual, chapter
//! 58; SPH-CHIP-S32K3-029). The values and the order of the writes are here, so that a host test runs
//! them on a model of the module; the register access is in the target build.
//!
//! The module takes the bytes of a write to DATA in big-endian order, the most significant byte first
//! (section 58.7.1.2). CRC-32C takes the bytes in their order in memory, so each word write holds the
//! first byte of the four in bits 31:24. A byte write before the first word boundary and after the
//! last one writes DATA\[LL\], and the module computes the CRC of the valid byte only (section
//! 58.3.3.1). CTRL\[TOT\] = 01b reflects the bits of each input byte, CTRL\[TOTR\] = 10b reflects the
//! result, and CTRL\[FXOR\] applies the final XOR on the read: the setting of CRC-32C in Table 330.
//!
//! The CRC module is a shared peripheral. The shim core uses it only in the image check at boot,
//! before the first task and before the chip layer enables the XRDC, and the chip layer gives it to
//! no task (SPH-PORT-101).

/// The polynomial of CRC-32C, which GPOLY takes in its normal form (section 58.7.1.3, Table 330).
pub const CRC_POLYNOMIAL: u32 = 0x1EDC_6F41;
/// The seed (Table 330).
pub const CRC_SEED: u32 = 0xFFFF_FFFF;
/// CTRL with the configuration of CRC-32C: TOT = 01b (bits 31:30), TOTR = 10b (bits 29:28), FXOR
/// (bit 26) and TCRC for a 32-bit CRC (bit 24), with WAS (bit 25) clear (section 58.7.1.4).
pub const CTRL_CRC32C: u32 = (0b01 << 30) | (0b10 << 28) | (1 << 26) | (1 << 24);
/// CTRL\[WAS\]: a write to DATA is the seed (section 58.7.1.4).
pub const CTRL_WAS: u32 = 1 << 25;

/// The program flash of the S32K358: 8 Mbytes from 0x0040_0000 (section 3.7). The images are in it.
pub const FLASH_START: u32 = 0x0040_0000;
/// The address after the last byte of the program flash.
pub const FLASH_END: u32 = 0x00C0_0000;

/// Tells whether the `length` bytes from `start` are a range of the program flash that is not
/// empty. The operation computes the CRC of such a range only, so that each read of it is a read of
/// the flash.
pub const fn in_flash(start: u32, length: u32) -> bool {
    let Some(end) = start.checked_add(length) else {
        return false;
    };
    let inside = start >= FLASH_START && end <= FLASH_END;
    inside && length > 0
}

/// The writes of one range: the bytes up to the first word boundary, the whole words, and the
/// bytes after the last word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitWrites {
    /// The number of byte writes before the first word.
    pub head: u32,
    /// The number of word writes.
    pub words: u32,
    /// The number of byte writes after the last word.
    pub tail: u32,
}

/// Gives the writes of the `length` bytes from `start`, so that each word write reads an aligned
/// word of memory.
pub const fn unit_writes(start: u32, length: u32) -> UnitWrites {
    let to_boundary = 4_u32.wrapping_sub(start & 3) & 3;
    let head = if to_boundary < length {
        to_boundary
    } else {
        length
    };
    let rest = length.saturating_sub(head);
    UnitWrites {
        head,
        words: rest >> 2,
        tail: rest & 3,
    }
}

/// Gives the value of a word write for the aligned word `memory` that a little-endian read gave: the
/// byte at the lowest address goes to bits 31:24, so that the module takes it first.
pub const fn data_word(memory: u32) -> u32 {
    memory.swap_bytes()
}

#[cfg(kani)]
mod proofs;
#[cfg(test)]
mod tests;
