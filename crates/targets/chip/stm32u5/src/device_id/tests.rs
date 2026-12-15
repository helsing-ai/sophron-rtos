// @relation(SPH-CHIP-U5-021, SPH-PORT-077, SPH-PORT-080, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::expect_used,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;

/// The words of RM0456, section 76.1, at 0x0BFA_0700, 0x0BFA_0704 and 0x0BFA_0708, with the values
/// that one part reads.
/// @relation(SPH-CHIP-U5-021, scope=function, role=Verifies)
#[test]
fn the_id_is_the_three_words_of_the_register_in_address_order() {
    assert_eq!(
        UID_WORDS.map(Register::address),
        [0x0BFA_0700, 0x0BFA_0704, 0x0BFA_0708]
    );
    let id = device_id_of([0x0036_002E, 0x4231_5004, 0x2030_3241]).expect("a programmed ID");
    assert_eq!(id.bits(), 96);
    assert_eq!(id.words(), [0x0036_002E, 0x4231_5004, 0x2030_3241, 0]);
}

/// @relation(SPH-PORT-077, SPH-PORT-080, scope=function, role=Verifies)
#[test]
fn an_erased_register_gives_none() {
    assert_eq!(device_id_of([0; 3]), None);
    assert_eq!(device_id_of([u32::MAX; 3]), None);
}
