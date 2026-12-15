// @relation(SPH-LIB-DEV-022, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the result block is a fixed-size byte
// array, so a proof ranges over every possible block.
use super::*;

/// The decode never panics for any five result bytes.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[kani::proof]
fn ilps22qs_decode_no_panic() {
    let d: [u8; RESULT_BYTES] = kani::any();
    let _ = decode_sample(&d);
}

/// The decoded values are finite and inside the range of the counts: 24-bit
/// pressure at 4096 counts per hectopascal, 16-bit temperature at 100 counts
/// per degree.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[kani::proof]
fn ilps22qs_decode_in_range() {
    let d: [u8; RESULT_BYTES] = kani::any();
    let s = decode_sample(&d);
    assert!(s.pressure_pascals.is_finite());
    assert!(s.sensor_temperature_celsius.is_finite());
    assert!(s.pressure_pascals >= -204_800.1 && s.pressure_pascals <= 204_800.1);
    assert!(s.sensor_temperature_celsius >= -327.69 && s.sensor_temperature_celsius <= 327.68);
}

/// The sign of the pressure follows bit 23 of the count.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[kani::proof]
fn ilps22qs_pressure_sign_follows_bit_23() {
    let d: [u8; RESULT_BYTES] = kani::any();
    let s = decode_sample(&d);
    if d[2] & 0x80 != 0 {
        assert!(s.pressure_pascals <= 0.0);
    } else {
        assert!(s.pressure_pascals >= 0.0);
    }
}

/// The saturation mask names the pressure exactly when its 24-bit count is at a limit of the
/// format, and the temperature exactly when its 16-bit count is at a limit of the format.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn ilps22qs_saturation_mask_names_each_limit() {
    let d: [u8; RESULT_BYTES] = kani::any();
    let mask = saturated_channels_of(&d);
    let pressure_at_limit = (d[0] == 0xFF && d[1] == 0xFF && d[2] == 0x7F)
        || (d[0] == 0x00 && d[1] == 0x00 && d[2] == 0x80);
    let temperature_at_limit = (d[3] == 0xFF && d[4] == 0x7F) || (d[3] == 0x00 && d[4] == 0x80);
    assert_eq!(mask & 0b01 != 0, pressure_at_limit);
    assert_eq!(mask & 0b10 != 0, temperature_at_limit);
    assert_eq!(mask & !0b11, 0);
}

/// The status byte reports data ready only when both bits are set.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[kani::proof]
fn ilps22qs_data_ready_needs_both_bits() {
    let status: u8 = kani::any();
    assert_eq!(data_ready(status), status & 0x01 != 0 && status & 0x02 != 0);
}

/// The range check never panics for any pair of values.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn ilps22qs_range_check_no_panic() {
    let pressure: f32 = kani::any();
    let temperature: f32 = kani::any();
    let _ = is_in_range(pressure, temperature);
}

/// The range check accepts only finite values inside the range of the counts.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn ilps22qs_range_check_accepts_only_finite_in_range() {
    let pressure: f32 = kani::any();
    let temperature: f32 = kani::any();
    if is_in_range(pressure, temperature) {
        assert!(pressure.is_finite() && temperature.is_finite());
        assert!(pressure >= 0.0 && pressure <= 204_800.1);
    }
}
