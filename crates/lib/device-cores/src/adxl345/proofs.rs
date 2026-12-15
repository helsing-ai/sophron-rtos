// @relation(SPH-LIB-DEV-029, SPH-LIB-DEV-059, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): a sample is a fixed-size flat byte structure, so a proof
// ranges over every possible one.
use super::*;

/// The decode never panics for any six bytes, and each axis is finite.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[kani::proof]
fn adxl345_decode_no_panic_and_finite() {
    let raw: [u8; SAMPLE_BYTES] = kani::any();
    let s = decode(&raw);
    assert!(s.acceleration_m_s2.iter().all(|a| a.is_finite()));
}

/// Each decoded axis stays inside the range of an `i16` count times the scale.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[kani::proof]
fn adxl345_decode_is_bounded() {
    let raw: [u8; SAMPLE_BYTES] = kani::any();
    let s = decode(&raw);
    let limit = 32768.0 * SCALE_MPS2_PER_COUNT;
    assert!(s
        .acceleration_m_s2
        .iter()
        .all(|a| *a >= -limit && *a <= limit));
}

/// The decode keeps the sign of the count: a set top bit of an axis gives a negative value.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[kani::proof]
fn adxl345_decode_keeps_sign() {
    let raw: [u8; SAMPLE_BYTES] = kani::any();
    let s = decode(&raw);
    assert_eq!(s.acceleration_m_s2[0] < 0.0, raw[1] & 0x80 != 0);
    assert_eq!(s.acceleration_m_s2[1] < 0.0, raw[3] & 0x80 != 0);
    assert_eq!(s.acceleration_m_s2[2] < 0.0, raw[5] & 0x80 != 0);
}

/// The saturation mask names the X axis exactly when its count is a limit of the 13-bit format, and
/// sets no bit above Z.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn adxl345_saturation_mask_names_each_limit() {
    let raw: [u8; SAMPLE_BYTES] = kani::any();
    let mask = saturated_axes(&raw);
    let x = i16::from_le_bytes([raw[0], raw[1]]);
    assert_eq!(mask & 0b001 != 0, x == COUNT_MIN || x == COUNT_MAX);
    assert_eq!(mask & !0b111, 0);
}

/// The self-test judgement never panics for any two averages.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[kani::proof]
fn adxl345_self_test_judgement_no_panic() {
    let off: [i32; 3] = kani::any();
    let on: [i32; 3] = kani::any();
    let _ = self_test_passes(off, on);
}

/// The range check never panics for any six bytes, and it accepts only counts of 13 bits.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn adxl345_range_check_no_panic() {
    let raw: [u8; SAMPLE_BYTES] = kani::any();
    if counts_in_range(&raw) {
        for i in 0..3 {
            let count = i16::from_le_bytes([raw[2 * i], raw[2 * i + 1]]);
            assert!((COUNT_MIN..=COUNT_MAX).contains(&count));
        }
    }
}
