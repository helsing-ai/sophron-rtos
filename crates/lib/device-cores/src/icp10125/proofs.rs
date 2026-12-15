// @relation(SPH-LIB-DEV-020, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the CRC, the OTP unpacking and the measurement decode take
// fixed-size byte arrays, so a proof ranges over every possible input.
use super::*;

/// The CRC-8 of any two bytes is computed without a panic.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[kani::proof]
fn icp10125_crc8_no_panic() {
    let data: [u8; 2] = kani::any();
    let _ = crc8(&data);
}

/// A word passes the check exactly when its CRC byte is the CRC-8 of its data bytes.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[kani::proof]
fn icp10125_check_word_accepts_only_matching_crc() {
    let word: [u8; WORD_BYTES] = kani::any();
    let ok = check_word(&word).is_ok();
    assert_eq!(ok, crc8(&[word[0], word[1]]) == word[2]);
}

/// The OTP unpacking never panics for any four words.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[kani::proof]
fn icp10125_unpack_otp_no_panic() {
    let words: [[u8; WORD_BYTES]; OTP_WORDS] = kani::any();
    let _ = unpack_otp(&words);
}

/// The measurement decode never panics, and the pressure count has at most 24 bits.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[kani::proof]
fn icp10125_decode_measurement_no_panic() {
    let raw: [u8; MEASUREMENT_BYTES] = kani::any();
    if let Ok(counts) = decode_measurement(&raw) {
        assert!(counts.pressure <= 0x00FF_FFFF);
    }
}

/// The range check never panics, for any pressure and any temperature, including NaN.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn icp10125_in_range_no_panic() {
    let pressure: f32 = kani::any();
    let temperature: f32 = kani::any();
    if in_range(pressure, temperature) {
        assert!(pressure.is_finite() && temperature.is_finite());
    }
}
