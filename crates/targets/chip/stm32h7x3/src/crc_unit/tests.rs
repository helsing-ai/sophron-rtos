// @relation(SPH-CHIP-H7-045, SPH-PORT-101, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the CRC-32C of the general CRC unit, on a model of the unit that follows RM0433, chapter
//! 21: each write combines the data with CRC_DR from its most significant bit, after the reversal of
//! REV_IN.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "test arithmetic"
)]

use super::*;
use hs_sophron_table::crc32c;

/// Gives `value` with the bits of each byte in the reverse order, as REV_IN = 01 does.
const fn reverse_bytes(value: u32) -> u32 {
    value.reverse_bits().swap_bytes()
}

/// A model of the CRC unit with the configuration of the operation: CRC_DR, and one write of 8 or
/// 32 bits at a time (RM0433, section 21.3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct UnitModel {
    data: u32,
}

impl UnitModel {
    /// The unit after the writes of CRC_CR, CRC_POL and CRC_INIT.
    const fn configured() -> UnitModel {
        UnitModel { data: CRC_INITIAL }
    }

    /// Writes the byte `value` to CRC_DR.
    fn write_byte(&mut self, value: u8) {
        let reversed = value.reverse_bits();
        self.data = combine(self.data, u32::from(reversed) << 24, 8);
    }

    /// Writes the word `value` to CRC_DR.
    fn write_word(&mut self, value: u32) {
        self.data = combine(self.data, reverse_bytes(value), 32);
    }

    /// Reads CRC_DR, with REV_OUT.
    const fn read(&self) -> u32 {
        self.data.reverse_bits()
    }
}

/// Combines the `bits` most significant bits of `data` with the state `state`, one bit at a time from
/// the most significant bit, with the polynomial of CRC-32C.
fn combine(state: u32, data: u32, bits: u32) -> u32 {
    let mut state = state;
    let mut data = data;
    for _ in 0..bits {
        let feedback = (state ^ data) >> 31;
        state <<= 1;
        if feedback != 0 {
            state ^= CRC_POLYNOMIAL;
        }
        data <<= 1;
    }
    state
}

/// Gives the bytes of a test range: a function of the address, as a flash model.
fn bytes_at(start: u32, length: u32) -> Vec<u8> {
    (start..start + length)
        .map(|address| {
            let [a, b, c, d] = address.to_le_bytes();
            a ^ b.rotate_left(3) ^ c.rotate_left(5) ^ d ^ 0x5A
        })
        .collect()
}

/// Runs the writes of [`unit_writes`] on the model unit, and gives the CRC that the operation
/// gives: the read of CRC_DR with REV_OUT, XORed with 0xFFFFFFFF.
fn unit_crc(start: u32, bytes: &[u8]) -> u32 {
    let mut unit = UnitModel::configured();
    let length = bytes.len() as u32;
    let writes = unit_writes(start, length);
    let mut at = 0usize;
    for _ in 0..writes.head {
        unit.write_byte(bytes[at]);
        at += 1;
    }
    for _ in 0..writes.words {
        let word = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        unit.write_word(data_word(word));
        at += 4;
    }
    for _ in 0..writes.tail {
        unit.write_byte(bytes[at]);
        at += 1;
    }
    assert_eq!(at, bytes.len(), "the writes cover the range");
    finish(unit.read())
}

/// @relation(SPH-CHIP-H7-045, scope=function, role=Verifies)
#[test]
fn the_configuration_is_crc_32c_with_reflected_input_and_output() {
    assert_eq!(CRC_POLYNOMIAL, 0x1EDC_6F41);
    assert_eq!(CRC_INITIAL, 0xFFFF_FFFF);
    // RM0433, section 21.4.3: POLYSIZE = 00 (32 bits) in bits 4:3, REV_IN = 01 (by byte) in bits
    // 6:5, REV_OUT = 1 in bit 7.
    assert_eq!(CR_VALUE & (0b11 << 3), 0, "a 32-bit polynomial");
    assert_eq!(
        CR_VALUE & (0b11 << 5),
        0b01 << 5,
        "the input reversed by byte"
    );
    assert_eq!(CR_VALUE & (1 << 7), 1 << 7, "the output reversed");
    assert_eq!(CR_VALUE & 1, 0, "no reset bit: CRC_INIT loads CRC_DR");
}

/// The examples of RM0433, section 21.3.3, for the reversal of the input by byte and of the
/// output.
/// @relation(SPH-CHIP-H7-045, scope=function, role=Verifies)
#[test]
fn the_model_reverses_as_the_reference_manual_states() {
    assert_eq!(reverse_bytes(0x1A2B_3C4D), 0x58D4_3CB2);
    assert_eq!(0x1122_3344_u32.reverse_bits(), 0x22CC_4488);
}

/// The check value of CRC-32C, the CRC of the ASCII digits 1 to 9, is 0xE3069283.
/// @relation(SPH-CHIP-H7-045, SPH-PORT-101, scope=function, role=Verifies)
#[test]
fn the_unit_gives_the_check_value_of_crc_32c() {
    assert_eq!(unit_crc(0x0800_0000, b"123456789"), 0xE306_9283);
    assert_eq!(crc32c(b"123456789"), 0xE306_9283);
}

/// The unit gives the software CRC-32C for each range: each start alignment, each length from 1 to
/// 70 bytes, and longer ranges.
/// @relation(SPH-CHIP-H7-045, SPH-PORT-101, scope=function, role=Verifies)
#[test]
fn the_unit_gives_the_software_crc_for_each_range() {
    for start in 0x0800_0000..0x0800_0004 {
        for length in 1..=70 {
            let bytes = bytes_at(start, length);
            assert_eq!(
                unit_crc(start, &bytes),
                crc32c(&bytes),
                "start 0x{start:08x} length {length}"
            );
        }
        for length in [255, 256, 1023, 1024, 4099] {
            let bytes = bytes_at(start, length);
            assert_eq!(unit_crc(start, &bytes), crc32c(&bytes), "length {length}");
        }
    }
}

/// The writes start with the bytes up to a word boundary, then whole words, then the bytes that
/// remain; each byte of the range is in one write.
/// @relation(SPH-CHIP-H7-045, scope=function, role=Verifies)
#[test]
fn the_writes_cover_the_range_in_order() {
    assert_eq!(
        unit_writes(0x0800_0000, 8),
        UnitWrites {
            head: 0,
            words: 2,
            tail: 0
        }
    );
    assert_eq!(
        unit_writes(0x0800_0001, 8),
        UnitWrites {
            head: 3,
            words: 1,
            tail: 1
        }
    );
    assert_eq!(
        unit_writes(0x0800_0003, 1),
        UnitWrites {
            head: 1,
            words: 0,
            tail: 0
        }
    );
    assert_eq!(
        unit_writes(0x0800_0002, 1),
        UnitWrites {
            head: 1,
            words: 0,
            tail: 0
        }
    );
    assert_eq!(unit_writes(u32::MAX - 3, 4).head, 0);
}

/// For each start and each length, the writes cover each byte once, and each word write is aligned.
/// @relation(SPH-CHIP-H7-045, scope=function, role=Verifies)
#[test]
fn each_word_write_is_aligned() {
    for start in 0..8u32 {
        for length in 0..40u32 {
            let writes = unit_writes(start, length);
            assert_eq!(writes.head + 4 * writes.words + writes.tail, length);
            assert!(writes.head < 4 && writes.tail < 4);
            if writes.words > 0 || writes.tail > 0 {
                assert_eq!((start + writes.head) % 4, 0, "the words are aligned");
            }
        }
    }
}

/// The operation serves a range of the flash that is not empty, and no other range, at each bound.
/// @relation(SPH-CHIP-H7-045, SPH-PORT-101, scope=function, role=Verifies)
#[test]
fn the_operation_serves_only_a_range_of_the_flash() {
    assert!(in_flash(FLASH_START, 1));
    assert!(in_flash(FLASH_START, FLASH_END - FLASH_START));
    assert!(in_flash(FLASH_END - 1, 1));
    assert!(!in_flash(FLASH_START, 0), "an empty range");
    assert!(
        !in_flash(FLASH_START - 1, 2),
        "a range that starts before the flash"
    );
    assert!(
        !in_flash(FLASH_END - 1, 2),
        "a range that ends after the flash"
    );
    assert!(!in_flash(FLASH_END, 1));
    assert!(!in_flash(0x2000_0000, 4), "the DTCM");
    assert!(
        !in_flash(u32::MAX, 2),
        "a range past the end of the address space"
    );
}
