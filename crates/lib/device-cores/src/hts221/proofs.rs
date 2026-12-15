// @relation(SPH-LIB-DEV-053, SPH-LIB-DEV-054, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the calibration and the outputs are fixed-size byte
// arrays, so a proof ranges over every possible value.
use super::*;

/// The calibration read never panics, and gives a calibration only when its two output counts of
/// each quantity differ.
/// @relation(SPH-LIB-DEV-054, scope=function, role=Verifies)
#[kani::proof]
fn hts221_calibration_has_distinct_points() {
    let bytes: [u8; CALIBRATION_BYTES] = kani::any();
    if let Some(calibration) = calibration_of(&bytes) {
        assert_ne!(calibration.t0_out, calibration.t1_out);
        assert_ne!(calibration.h0_t0_out, calibration.h1_t0_out);
        assert!(calibration.t0_degc_x8 < 1024 && calibration.t1_degc_x8 < 1024);
    }
}

/// With a calibration of distinct points, the decode never panics, gives a finite temperature, and
/// gives a humidity from 0 to 100 %rH.
/// @relation(SPH-LIB-DEV-053, SPH-LIB-DEV-054, scope=function, role=Verifies)
#[kani::proof]
fn hts221_decode_is_finite_and_clipped() {
    let bytes: [u8; CALIBRATION_BYTES] = kani::any();
    let output: [u8; RESULT_BYTES] = kani::any();
    let Some(calibration) = calibration_of(&bytes) else {
        return;
    };
    let sample = decode_sample(&calibration, &counts_of(&output));
    assert!(sample.sensor_temperature_celsius.is_finite());
    assert!(sample.humidity_pct >= 0.0 && sample.humidity_pct <= 100.0);
}

/// A channel is saturated exactly when its count is at a limit of the 16-bit format.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn hts221_saturation_names_exactly_the_limit_counts() {
    let output: [u8; RESULT_BYTES] = kani::any();
    let counts = counts_of(&output);
    let channels = saturated_channels(&counts);
    let at_limit = |count: i16| count == i16::MAX || count == i16::MIN;
    assert_eq!(channels & 1 != 0, at_limit(counts.humidity));
    assert_eq!(channels & 2 != 0, at_limit(counts.temperature));
    assert_eq!(channels & !3, 0);
}
