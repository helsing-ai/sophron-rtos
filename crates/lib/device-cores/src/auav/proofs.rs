// @relation(SPH-LIB-DEV-070, SPH-LIB-DEV-071, SPH-LIB-DEV-072, SPH-LIB-DEV-076, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): a data read is seven bytes, a status is one byte and the
// coefficients are ten words, so a proof ranges over every possible input.
use super::*;

/// The decode of a data read never panics, and each count is a 24-bit value.
/// @relation(SPH-LIB-DEV-070, scope=function, role=Verifies)
#[kani::proof]
fn auav_decode_no_panic() {
    let bytes: [u8; DATA_READ_BYTES] = kani::any();
    let raw = decode(&bytes);
    assert_eq!(raw.status, bytes[0]);
    assert!(raw.pressure <= 0xFF_FFFF);
    assert!(raw.temperature <= 0xFF_FFFF);
}

/// A status byte is ready only when it is the good status of the channel, and busy only when it is
/// the good status with bit 5 set. Each other byte is a fault that keeps the byte.
/// @relation(SPH-LIB-DEV-071, scope=function, role=Verifies)
#[kani::proof]
fn auav_classify_accepts_only_the_good_status() {
    let channel: Channel = kani::any();
    let status: u8 = kani::any();
    let good = channel.good_status();
    let result = classify(channel, status);
    assert_eq!(result == Ok(Status::Ready), status == good);
    assert_eq!(result == Ok(Status::Busy), status == good | STATUS_BUSY);
    if let Err(fault) = result {
        assert_eq!(fault.status, status);
    }
}

/// The assembly of the coefficients never panics, and each coefficient comes from its words and
/// bytes of table 2: A to D each from a high and a low word, TC50H and TC50L from the high and the
/// low byte of the ninth word, and Es from the low byte of the tenth word.
/// @relation(SPH-LIB-DEV-072, scope=function, role=Verifies)
#[kani::proof]
fn auav_coefficients_take_each_word_of_table_2() {
    let words: [u16; COEFFICIENT_WORDS] = kani::any();
    let c = Coefficients::from_words(&words);
    let pair = |high: u16, low: u16| (u32::from(high) << 16) | u32::from(low);
    assert_eq!(c.a as u32, pair(words[0], words[1]));
    assert_eq!(c.b as u32, pair(words[2], words[3]));
    assert_eq!(c.c as u32, pair(words[4], words[5]));
    assert_eq!(c.d as u32, pair(words[6], words[7]));
    assert_eq!(c.tc50h as u8, (words[8] >> 8) as u8);
    assert_eq!(c.tc50l as u8, words[8] as u8);
    assert_eq!(c.es as u8, words[9] as u8);
}

/// The saturation mask names the pressure exactly when its count is 0 or 0xFFFFFF, and the
/// temperature exactly when its count is 0 or 0xFFFFFF.
/// @relation(SPH-LIB-DEV-076, scope=function, role=Verifies)
#[kani::proof]
fn auav_saturation_mask_names_each_limit() {
    let bytes: [u8; DATA_READ_BYTES] = kani::any();
    let raw = decode(&bytes);
    let mask = saturated_counts(&raw);
    assert_eq!(
        mask & SATURATED_PRESSURE != 0,
        raw.pressure == 0 || raw.pressure == 0xFF_FFFF
    );
    assert_eq!(
        mask & SATURATED_TEMPERATURE != 0,
        raw.temperature == 0 || raw.temperature == 0xFF_FFFF
    );
    assert_eq!(mask & !(SATURATED_PRESSURE | SATURATED_TEMPERATURE), 0);
}

/// The range check never panics, and a sample that passes has a finite temperature and a pressure
/// inside the limits of its channel.
/// @relation(SPH-LIB-DEV-076, scope=function, role=Verifies)
#[kani::proof]
fn auav_check_accepts_only_bounded_values() {
    let channel: Channel = kani::any();
    let pressure: f32 = kani::any();
    let temperature: f32 = kani::any();
    let sample = Sample::new(channel, pressure, temperature);
    if check(channel, sample).is_ok() {
        let (low, high) = pressure_limits_pascals(channel);
        assert!(pressure >= low && pressure <= high);
        assert!(temperature.is_finite());
    }
}

/// The conversion of a data read never panics for any counts and any coefficients.
/// @relation(SPH-LIB-DEV-070, scope=function, role=Verifies)
#[kani::proof]
fn auav_convert_no_panic() {
    let channel: Channel = kani::any();
    let coefficients: Coefficients = kani::any();
    let bytes: [u8; DATA_READ_BYTES] = kani::any();
    let _ = convert(channel, &coefficients, &decode(&bytes));
}
