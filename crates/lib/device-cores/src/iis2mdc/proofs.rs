// @relation(SPH-LIB-DEV-050, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the result block is a fixed-size byte array, so a proof
// ranges over every possible block.
use super::*;

/// The decode never panics for any result block, and gives finite values within the format.
/// @relation(SPH-LIB-DEV-050, scope=function, role=Verifies)
#[kani::proof]
fn iis2mdc_decode_is_finite() {
    let d: [u8; RESULT_BYTES] = kani::any();
    let sample = decode_sample(&counts_of(&d));
    for value in sample.magnetic_field_microtesla {
        assert!(value.is_finite() && value.abs() <= 4915.3);
    }
}

/// An axis is saturated exactly when its count is at a limit of the 16-bit format.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn iis2mdc_saturation_names_exactly_the_limit_counts() {
    let counts: [i16; 3] = kani::any();
    let channels = saturated_channels(&counts);
    let [x, y, z] = counts;
    assert_eq!(channels & 1 != 0, x == i16::MAX || x == i16::MIN);
    assert_eq!(channels & 2 != 0, y == i16::MAX || y == i16::MIN);
    assert_eq!(channels & 4 != 0, z == i16::MAX || z == i16::MIN);
    assert_eq!(channels & !7, 0);
}
