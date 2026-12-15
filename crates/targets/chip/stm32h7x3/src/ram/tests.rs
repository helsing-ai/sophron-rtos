// @relation(SPH-PORT-085, SPH-PORT-086, SPH-CHIP-H7-009, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::arithmetic_side_effects,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;

/// The tested RAM holds the request word, the kernel data, the reset stack and the task data of the
/// NUCLEO-H753ZI: the request word at 0x2000_0000, kernel data from 0x2001_0000 to 0x2002_0000, task
/// data from 0x2400_0000 to 0x2408_0000. Each 64-bit RAM is aligned to 8 bytes.
/// @relation(SPH-PORT-085, SPH-PORT-086, SPH-CHIP-H7-009, scope=function, role=Verifies)
#[test]
fn the_tested_ram_holds_the_request_word_and_the_kernel_and_task_data() {
    let [dtcm] = TESTED_WORDS;
    let [axi] = TESTED_DOUBLES;
    let inside = |ram: Ram, start: u32, end: u32| start >= ram.base && end <= ram.base + ram.size;
    assert!(inside(dtcm, 0x2000_0000, 0x2000_0004), "the request word");
    assert!(inside(dtcm, 0x2001_0000, 0x2002_0000));
    assert!(inside(axi, 0x2400_0000, 0x2408_0000));
    assert_eq!((axi.base % 8, axi.size % 8), (0, 0));
}
