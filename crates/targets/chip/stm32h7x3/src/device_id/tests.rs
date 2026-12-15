// @relation(SPH-CHIP-H7-031, SPH-PORT-077, SPH-PORT-080, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::expect_used,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;

/// The words of RM0433, section 61.1, at 0x1FF1_E800, 0x1FF1_E804 and 0x1FF1_E808.
/// @relation(SPH-CHIP-H7-031, scope=function, role=Verifies)
#[test]
fn the_id_is_the_three_words_of_the_register_in_address_order() {
    assert_eq!(
        UID_WORDS.map(Register::address),
        [0x1FF1_E800, 0x1FF1_E804, 0x1FF1_E808]
    );
    let id = device_id_of([0x0012_0034, 0x3456_7801, 0x4142_4344]).expect("a programmed ID");
    assert_eq!(id.bits(), 96);
    assert_eq!(id.words(), [0x0012_0034, 0x3456_7801, 0x4142_4344, 0]);
}

/// @relation(SPH-PORT-077, SPH-PORT-080, scope=function, role=Verifies)
#[test]
fn an_erased_register_gives_none() {
    assert_eq!(device_id_of([0; 3]), None);
    assert_eq!(device_id_of([u32::MAX; 3]), None);
}
