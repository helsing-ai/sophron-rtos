// @relation(SPH-CHIP-U5-008, SPH-STK-010, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::arithmetic_side_effects,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;

/// The task data area of the B-U585I-IOT02A: the rest of SRAM1, then SRAM2 and SRAM3.
const TASK_DATA: Area = Area {
    base: 0x3001_0000,
    size: 0x000B_0000,
};

/// SRAM1 has 12 super-blocks, SRAM2 4 and SRAM3 32 (RM0456, table 33).
/// @relation(SPH-CHIP-U5-008, scope=function, role=Verifies)
#[test]
fn each_sram_has_the_super_blocks_of_rm0456() {
    let counts = MPCBB_RAMS.map(super_blocks);
    assert_eq!(counts, [12, 4, 32]);
    assert_eq!(SUPER_BLOCK_BYTES, 16 * 1024);
}

/// The kernel data, the first 64 KiB of SRAM1, stays privileged; each block of the task data area
/// becomes unprivileged.
/// @relation(SPH-CHIP-U5-008, SPH-STK-010, scope=function, role=Verifies)
#[test]
fn only_the_task_data_area_is_unprivileged() {
    let [sram1, sram2, sram3] = MPCBB_RAMS;
    for index in 0..4 {
        assert_eq!(
            privilege_word(sram1, index, TASK_DATA),
            u32::MAX,
            "kernel data, super-block {index}"
        );
    }
    for index in 4..12 {
        assert_eq!(
            privilege_word(sram1, index, TASK_DATA),
            0,
            "SRAM1 super-block {index}"
        );
    }
    for index in 0..4 {
        assert_eq!(
            privilege_word(sram2, index, TASK_DATA),
            0,
            "SRAM2 super-block {index}"
        );
    }
    for index in 0..32 {
        assert_eq!(
            privilege_word(sram3, index, TASK_DATA),
            0,
            "SRAM3 super-block {index}"
        );
    }
}

/// A block that lies partly in the area stays privileged, and the boundary falls between blocks.
/// @relation(SPH-CHIP-U5-008, scope=function, role=Verifies)
#[test]
fn a_block_partly_outside_the_area_stays_privileged() {
    let [sram1, _, _] = MPCBB_RAMS;
    // From the middle of block 1 of super-block 0 to the end of block 3.
    let area = Area {
        base: 0x3000_0300,
        size: 0x0000_0500,
    };
    assert_eq!(privilege_word(sram1, 0, area), !(1 << 2 | 1 << 3));
    let none = Area {
        base: 0x2000_0000,
        size: 0x1000,
    };
    assert_eq!(privilege_word(sram1, 0, none), u32::MAX);
}

/// Each block is Secure, and each super-block of each SRAM is locked: SRAM1 locks 12, SRAM2 4 and
/// SRAM3 32 super-blocks, each in CFGLOCKR1.
/// @relation(SPH-CHIP-U5-008, scope=function, role=Verifies)
#[test]
fn each_block_is_secure_and_each_super_block_is_locked() {
    assert_eq!(SECURE_WORD, u32::MAX);
    let [sram1, sram2, sram3] = MPCBB_RAMS;
    assert_eq!(lock_words(sram1), (0xFFF, 0));
    assert_eq!(lock_words(sram2), (0xF, 0));
    assert_eq!(lock_words(sram3), (u32::MAX, 0));
    let large = Ram {
        base: 0x3000_0000,
        size: 52 * SUPER_BLOCK_BYTES,
    };
    assert_eq!(
        lock_words(large),
        (u32::MAX, 0xF_FFFF),
        "52 super-blocks of a larger part"
    );
}
