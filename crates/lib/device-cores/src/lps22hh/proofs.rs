// @relation(SPH-LIB-DEV-052, SPH-LIB-DEV-036, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the output bytes are fixed-size arrays, so a proof ranges
// over every possible value.
use super::*;

/// The decode never panics, gives finite values, and the pressure count keeps the sign of bit 23.
/// @relation(SPH-LIB-DEV-052, scope=function, role=Verifies)
#[kani::proof]
fn lps22hh_decode_is_finite_and_signed() {
    let temperature: [u8; 2] = kani::any();
    let pressure: [u8; 3] = kani::any();
    let counts = counts_of(&temperature, &pressure);
    let sample = decode_sample(&counts);
    assert!(sample.pressure_pascals.is_finite());
    assert!(sample.sensor_temperature_celsius.is_finite());
    let [_, _, high] = pressure;
    assert_eq!(counts.pressure < 0, high & 0x80 != 0);
    assert!((PRESSURE_FORMAT_MIN..=PRESSURE_FORMAT_MAX).contains(&counts.pressure));
}

/// A channel is saturated exactly when its count is at a limit of its format, and a value in range
/// is never saturated.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn lps22hh_saturation_and_range_are_apart() {
    let temperature: [u8; 2] = kani::any();
    let pressure: [u8; 3] = kani::any();
    let counts = counts_of(&temperature, &pressure);
    let channels = saturated_channels(&counts);
    let pressure_limit =
        counts.pressure == PRESSURE_FORMAT_MAX || counts.pressure == PRESSURE_FORMAT_MIN;
    let temperature_limit = counts.temperature == i16::MAX || counts.temperature == i16::MIN;
    assert_eq!(channels & 1 != 0, pressure_limit);
    assert_eq!(channels & 2 != 0, temperature_limit);
    if is_in_range(&counts) {
        assert_eq!(channels, 0);
        let sample = decode_sample(&counts);
        assert!(sample.pressure_pascals >= 26_000.0 && sample.pressure_pascals <= 126_000.0);
    }
}
