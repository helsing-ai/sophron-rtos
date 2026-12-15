// @relation(SPH-CHIP-RP2350-024, SPH-CHIP-RP2350-025, SPH-CHIP-RP2350-026, SPH-PORT-077, SPH-PORT-078, SPH-PORT-080, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;

/// The rows CHIPID0 to CHIPID3 through OTP_DATA_GUARDED_BASE: CHIPID0 in bits 0 to 15 of the first
/// word, CHIPID3 in bits 16 to 31 of the second word (RP2350 datasheet, sections 13.1 and 13.10).
/// @relation(SPH-CHIP-RP2350-024, SPH-CHIP-RP2350-026, scope=function, role=Verifies)
#[test]
fn the_id_is_the_four_chipid_rows_through_the_guarded_ecc_alias() {
    assert_eq!(
        CHIPID_WORDS.map(Register::address),
        [0x4013_8000, 0x4013_8004]
    );
    let chipid = [0x1111_u32, 0x2222, 0x3333, 0x4444];
    let words = [chipid[0] | (chipid[1] << 16), chipid[2] | (chipid[3] << 16)];
    let id = device_id_of(words).expect("a programmed ID");
    assert_eq!(id.bits(), 64);
    assert_eq!(id.words(), [0x2222_1111, 0x4444_3333, 0, 0]);
}

/// An OTP row with no programmed bit reads as zero; an all-ones value is no ID either.
/// @relation(SPH-PORT-077, SPH-PORT-080, scope=function, role=Verifies)
#[test]
fn unprogrammed_rows_give_none() {
    assert_eq!(device_id_of([0, 0]), None);
    assert_eq!(device_id_of([u32::MAX, u32::MAX]), None);
}

/// Core 1 cannot reach OTP, so its chip layer gives none.
/// @relation(SPH-CHIP-RP2350-025, SPH-PORT-078, scope=function, role=Verifies)
#[test]
fn core_1_gives_no_device_id() {
    assert_eq!(CORE1_DEVICE_ID, None);
}
