// @relation(SPH-CHIP-S32K3-029, SPH-PORT-101, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the CRC-32C of the CRC module, on a model of the module that follows the S32K3
//! reference manual, chapter 58: each write gives its bytes most significant byte first, CTRL\[TOT\]
//! reflects each input byte, CTRL\[TOTR\] reflects the result and CTRL\[FXOR\] complements it.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "test arithmetic"
)]

use super::*;
use hs_sophron_table::crc32c;

/// A model of the CRC module with the configuration of the operation (section 58.3).
struct ModuleModel {
    data: u32,
}

impl ModuleModel {
    /// The module after the writes of CTRL with WAS, GPOLY and the seed.
    fn seeded() -> ModuleModel {
        assert_eq!(CTRL_CRC32C & CTRL_WAS, 0);
        ModuleModel { data: CRC_SEED }
    }

    /// Takes one byte, after the transpose of CTRL\[TOT\] = 01b: the bits of the byte reflected.
    fn take(&mut self, byte: u8) {
        let mut data = u32::from(byte.reverse_bits()) << 24;
        for _ in 0..8 {
            let feedback = (self.data ^ data) >> 31;
            self.data <<= 1;
            if feedback != 0 {
                self.data ^= CRC_POLYNOMIAL;
            }
            data <<= 1;
        }
    }

    /// Writes DATA\[LL\]: the module computes the CRC of the valid byte only (section 58.3.3.1).
    fn write_byte(&mut self, value: u8) {
        self.take(value);
    }

    /// Writes DATA: the bytes in big-endian order, HU first (section 58.7.1.2).
    fn write_word(&mut self, value: u32) {
        for byte in value.to_be_bytes() {
            self.take(byte);
        }
    }

    /// Reads DATA with CTRL\[TOTR\] = 10b, which reflects the 32 bits, and CTRL\[FXOR\].
    fn read(&self) -> u32 {
        !self.data.reverse_bits()
    }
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

/// Runs the writes of [`unit_writes`] on the model module, and gives the read of DATA.
fn module_crc(start: u32, bytes: &[u8]) -> u32 {
    let mut module = ModuleModel::seeded();
    let writes = unit_writes(start, bytes.len() as u32);
    let mut at = 0usize;
    for _ in 0..writes.head {
        module.write_byte(bytes[at]);
        at += 1;
    }
    for _ in 0..writes.words {
        let word = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        module.write_word(data_word(word));
        at += 4;
    }
    for _ in 0..writes.tail {
        module.write_byte(bytes[at]);
        at += 1;
    }
    assert_eq!(at, bytes.len(), "the writes cover the range");
    module.read()
}

/// CTRL holds the setting of CRC-32C of Table 330: TOT = 1h, TOTR = 2h, FXOR = 1h, and a 32-bit
/// CRC.
/// @relation(SPH-CHIP-S32K3-029, scope=function, role=Verifies)
#[test]
fn the_configuration_is_the_crc_32c_row_of_table_330() {
    assert_eq!(CRC_POLYNOMIAL, 0x1EDC_6F41);
    assert_eq!(CRC_SEED, 0xFFFF_FFFF);
    assert_eq!(CTRL_CRC32C >> 30, 0b01, "TOT");
    assert_eq!((CTRL_CRC32C >> 28) & 0b11, 0b10, "TOTR");
    assert_eq!((CTRL_CRC32C >> 26) & 1, 1, "FXOR");
    assert_eq!((CTRL_CRC32C >> 24) & 1, 1, "TCRC: 32 bits");
    assert_eq!(CTRL_WAS, 1 << 25);
    assert_eq!(CTRL_CRC32C & 0x00FF_FFFF, 0, "no reserved bit");
}

/// The check value of CRC-32C, the CRC of the ASCII digits 1 to 9, is 0xE3069283.
/// @relation(SPH-CHIP-S32K3-029, SPH-PORT-101, scope=function, role=Verifies)
#[test]
fn the_module_gives_the_check_value_of_crc_32c() {
    assert_eq!(module_crc(FLASH_START, b"123456789"), 0xE306_9283);
    assert_eq!(crc32c(b"123456789"), 0xE306_9283);
}

/// The module gives the software CRC-32C for each range: each start alignment, each length from 1
/// to 70 bytes, and longer ranges.
/// @relation(SPH-CHIP-S32K3-029, SPH-PORT-101, scope=function, role=Verifies)
#[test]
fn the_module_gives_the_software_crc_for_each_range() {
    for start in FLASH_START..FLASH_START + 4 {
        for length in 1..=70 {
            let bytes = bytes_at(start, length);
            assert_eq!(
                module_crc(start, &bytes),
                crc32c(&bytes),
                "start 0x{start:08x} length {length}"
            );
        }
        for length in [255, 256, 1023, 1024, 4099] {
            let bytes = bytes_at(start, length);
            assert_eq!(module_crc(start, &bytes), crc32c(&bytes), "length {length}");
        }
    }
}

/// For each start and each length, the writes cover each byte once, and each word write is aligned.
/// @relation(SPH-CHIP-S32K3-029, scope=function, role=Verifies)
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

/// The operation serves a range of the program flash that is not empty, and no other range, at each
/// bound.
/// @relation(SPH-CHIP-S32K3-029, SPH-PORT-101, scope=function, role=Verifies)
#[test]
fn the_operation_serves_only_a_range_of_the_program_flash() {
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
    assert!(!in_flash(0x1000_0000, 4), "the data flash");
    assert!(
        !in_flash(u32::MAX, 2),
        "a range past the end of the address space"
    );
}
