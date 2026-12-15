// @relation(SPH-CHIP-U5-025, SPH-PORT-101, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The CRC-32C of SPH-BLD-049 with the CRC calculation unit of the STM32U5 (RM0456, chapter
//! 24; SPH-CHIP-U5-025). The values and the order of the writes are here, so that a host test runs
//! them on a model of the unit; the register access is in the target build.
//!
//! The unit combines each write with CRC_DR from the most significant bit of the data, after the
//! reversal that REV_IN selects (RM0456, section 24.3.3). CRC-32C takes the bytes in their order in
//! memory, each from its least significant bit. So each word write holds the first byte of the four
//! in bits 31:24, and REV_IN reverses the bits of each byte. A byte write before the first word
//! boundary and after the last one takes one byte, right-aligned. REV_OUT reverses the result, and
//! the operation applies the final XOR, which the unit does not have.
//!
//! The CRC unit is a shared peripheral. The shim core uses it only in the image check at boot,
//! before the first task, and the chip layer gives it to no task (SPH-PORT-101).

/// The polynomial of CRC-32C, which CRC_POL takes in its normal form (RM0456, section 24.4.5).
pub const CRC_POLYNOMIAL: u32 = 0x1EDC_6F41;
/// The initial value, which a write of CRC_INIT also loads into CRC_DR (RM0456, section 24.3.3).
pub const CRC_INITIAL: u32 = 0xFFFF_FFFF;
/// CRC_CR: POLYSIZE = 00 for 32 bits, REV_IN = 01 for a reversal by byte, REV_OUT = 1 (RM0456,
/// section 24.4.3).
pub const CR_VALUE: u32 = (0b01 << 5) | (1 << 7);

/// The flash of the STM32U575 and STM32U585 at its Secure alias: 2 Mbytes from 0x0C00_0000 (RM0456,
/// table 52; SPH-CHIP-U5-003).
pub const FLASH_START: u32 = 0x0C00_0000;
/// The address after the last byte of the flash.
pub const FLASH_END: u32 = 0x0C20_0000;

/// Tells whether the `length` bytes from `start` are a range of the flash that is not empty. The
/// operation computes the CRC of such a range only, so that each read of it is a read of the flash.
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
/// byte at the lowest address goes to bits 31:24, so that the unit takes it first.
pub const fn data_word(memory: u32) -> u32 {
    memory.swap_bytes()
}

/// Gives the CRC-32C from the value of CRC_DR after the last write: the final XOR, which the unit
/// does not apply (SPH-CHIP-U5-025).
pub const fn finish(register: u32) -> u32 {
    !register
}

#[cfg(kani)]
mod proofs;
#[cfg(test)]
mod tests;
