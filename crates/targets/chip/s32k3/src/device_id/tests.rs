// @relation(SPH-CHIP-S32K3-015, SPH-PORT-077, SPH-PORT-080, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::expect_used,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;

/// The UID at 0x1B00_0040 to 0x1B00_0047 (S32K3 reference manual, table 202), in address order.
/// @relation(SPH-CHIP-S32K3-015, scope=function, role=Verifies)
#[test]
fn the_id_is_the_two_words_of_the_utest_uid_in_address_order() {
    assert_eq!(UID_WORDS.map(Register::address), [0x1B00_0040, 0x1B00_0044]);
    let id = device_id_of([0x8765_4321, 0x0000_00A5]).expect("a programmed UID");
    assert_eq!(id.bits(), 64);
    assert_eq!(id.words(), [0x8765_4321, 0x0000_00A5, 0, 0]);
}

/// An erased flash memory reads as each bit 1 (section 21.5.1.3).
/// @relation(SPH-PORT-077, SPH-PORT-080, scope=function, role=Verifies)
#[test]
fn an_erased_uid_gives_none() {
    assert_eq!(device_id_of([u32::MAX, u32::MAX]), None);
    assert_eq!(device_id_of([0, 0]), None);
}
