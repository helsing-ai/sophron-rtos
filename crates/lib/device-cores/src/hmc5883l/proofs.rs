// @relation(SPH-LIB-DEV-025, SPH-LIB-DEV-036, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the six data bytes are a fixed-size flat
// structure, so a proof ranges over every possible input.
use super::*;

/// Decoding six bytes never panics for any bytes at the default gain.
/// @relation(SPH-LIB-DEV-025, scope=function, role=Verifies)
#[kani::proof]
fn hmc5883l_decode_no_panic() {
    let data: [u8; 6] = kani::any();
    let _ = decode(&data, Gain::Ga1_3.counts_per_gauss());
}

/// An axis at a format limit or at the overflow value never gives a sample.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn hmc5883l_decode_rejects_saturation() {
    let data: [u8; 6] = kani::any();
    let saturated = |hi: u8, lo: u8| {
        let count = i16::from_be_bytes([hi, lo]);
        count == OVERFLOW_VALUE || count == MIN_COUNT || count == MAX_COUNT
    };
    let hit =
        saturated(data[0], data[1]) || saturated(data[2], data[3]) || saturated(data[4], data[5]);
    if hit {
        assert!(decode(&data, 1090.0).is_err());
    }
}

/// The range check never panics, and a count outside the register range never gives a sample.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn hmc5883l_range_check_no_panic() {
    let counts: [i16; 3] = kani::any();
    let result = check_counts(counts);
    let outside = counts.iter().any(|c| *c < MIN_COUNT || *c > MAX_COUNT);
    if outside {
        assert!(result.is_err());
    }
}

/// Decoding at each gain of the part never panics and never gives a value that is not finite.
/// The scale is always the counts per gauss of a gain, so the proof ranges over each gain.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn hmc5883l_decode_gives_finite_values_only() {
    let data: [u8; 6] = kani::any();
    let gain: Gain = kani::any();
    if let Ok(sample) = decode(&data, gain.counts_per_gauss()) {
        assert!(sample
            .magnetic_field_microtesla
            .iter()
            .all(|v| v.is_finite()));
    }
}

/// The identity byte equals the expected value only when all three bytes match.
/// @relation(SPH-LIB-DEV-025, scope=function, role=Verifies)
#[kani::proof]
fn hmc5883l_identity_byte_matches_only_h43() {
    let id: [u8; 3] = kani::any();
    let all = id == [0x48, 0x34, 0x33];
    assert_eq!(identity_byte(id) == CHIP_ID_VALUE, all);
}
