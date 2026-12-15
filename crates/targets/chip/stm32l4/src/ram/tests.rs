// @relation(SPH-CHIP-L4-002, SPH-CHIP-L4-003, SPH-CHIP-L4-018, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::indexing_slicing,
    reason = "test arithmetic"
)]
use super::*;
use hs_sophron_shim_core::{RamAccess, RamPass, reset_window, test_rams};
use std::collections::BTreeMap;

/// The RAM of the test is the SRAM less the bootloader record region: from 0x2000_0100 to 0x2000_FFFF
/// (SPH-CHIP-L4-018, SPH-CHIP-L4-003).
/// @relation(SPH-CHIP-L4-003, SPH-CHIP-L4-018, scope=function, role=Verifies)
#[test]
fn the_tested_ram_is_the_sram_above_the_comms_area() {
    let [ram] = TESTED_RAM;
    assert_eq!(ram.base, 0x2000_0100);
    assert_eq!(ram.base + ram.size, 0x2001_0000);
    assert_eq!(ram.base, BOOT_RECORDS.base + BOOT_RECORDS.size);
    assert_eq!(SRAM.base + SRAM.size, ram.base + ram.size);
    assert!(!overlaps_boot_records(ram.base, ram.size));
}

/// A word model of the SRAM that records each address that the test reads or writes.
struct Recording {
    words: BTreeMap<u32, u64>,
    touched: Vec<u32>,
}

impl RamAccess for Recording {
    const WIDTH: u32 = 4;
    const ONES: u64 = 0xFFFF_FFFF;

    fn write(&mut self, address: u32, ones: bool) {
        self.touched.push(address);
        self.words
            .insert(address, if ones { Self::ONES } else { 0 });
    }

    fn read(&mut self, address: u32) -> u64 {
        self.touched.push(address);
        self.words.get(&address).copied().unwrap_or(0)
    }
}

/// Both passes of the start-up test touch no word of the bootloader record region, and together they cover each
/// word from 0x2000_0100 to 0x2000_FFFF (SPH-CHIP-L4-003, SPH-CHIP-L4-018).
/// @relation(SPH-CHIP-L4-003, SPH-CHIP-L4-018, scope=function, role=Verifies)
#[test]
fn the_start_up_test_never_touches_the_comms_area() {
    let mut access = Recording {
        words: BTreeMap::new(),
        touched: Vec::new(),
    };
    let window = reset_window(0x2000_8A00);
    let outside = test_rams(&TESTED_RAM, window, RamPass::OutsideWindow, &mut access);
    let inside = test_rams(&TESTED_RAM, window, RamPass::Window, &mut access);
    assert_eq!((outside, inside), (Ok(()), Ok(())));
    let lowest = access.touched.iter().min().copied();
    assert_eq!(lowest, Some(0x2000_0100));
    let in_records = access.touched.iter().any(|&address| address < 0x2000_0100);
    assert!(
        !in_records,
        "a word of the bootloader record region was touched"
    );
    let words = usize::try_from(TESTED_RAM[0].size / 4).unwrap_or(0);
    assert_eq!(access.words.len(), words, "each word tested");
}

/// The memory preparation reads one word of each SRAM1 instance and writes one word of the SRAM2
/// instance, one access in each 16 KB instance and none in the bootloader record region. The write
/// goes to SRAM2, the one SRAM with a parity check, as ES0318 2.2.14 asks for an instance with parity
/// (SPH-CHIP-L4-002). The RAM test covers the written word, so a lost write has no effect.
/// @relation(SPH-CHIP-L4-002, SPH-CHIP-L4-003, scope=function, role=Verifies)
#[test]
fn one_word_of_each_sram_instance_is_accessed_first() {
    let mut instances = Vec::new();
    for address in FIRST_READS.iter().copied().chain([FIRST_WRITE]) {
        assert!(!overlaps_boot_records(address, 4), "{address:#x}");
        assert_eq!(address % 4, 0, "{address:#x} is a word");
        assert!((SRAM.base..SRAM.base + SRAM.size).contains(&address));
        instances.push((address - SRAM.base) / INSTANCE_BYTES);
    }
    assert_eq!(instances, [0, 1, 2, 3], "one access in each instance");
    assert_eq!(SRAM.size / INSTANCE_BYTES, 4, "four instances of 16 KB");
    assert_eq!(FIRST_WRITE, SRAM2_ALIAS, "the write goes to SRAM2");
    let [ram] = TESTED_RAM;
    assert!((ram.base..ram.base + ram.size).contains(&FIRST_WRITE));
}

/// The overlap check finds each range that reaches into the bootloader record region, and no other.
/// @relation(SPH-CHIP-L4-003, scope=function, role=Verifies)
#[test]
fn a_range_into_the_comms_area_overlaps_it() {
    assert!(overlaps_boot_records(0x2000_0000, 4));
    assert!(overlaps_boot_records(0x2000_00FC, 8));
    assert!(overlaps_boot_records(0x1FFF_FFF0, 0x20));
    assert!(
        overlaps_boot_records(0xFFFF_FFF0, 0x20),
        "a range that wraps"
    );
    assert!(!overlaps_boot_records(0x2000_0100, 0x100));
    assert!(!overlaps_boot_records(0x1FFF_FF00, 0x100));
    assert!(!overlaps_boot_records(0x2000_0000, 0), "an empty range");
}
