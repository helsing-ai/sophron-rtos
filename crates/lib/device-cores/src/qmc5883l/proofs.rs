// @relation(SPH-LIB-DEV-026, SPH-LIB-DEV-036, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the six data bytes are a fixed-size flat
// structure, so a proof ranges over every possible input.
use super::*;

/// Decoding six bytes never panics for any bytes.
/// @relation(SPH-LIB-DEV-026, scope=function, role=Verifies)
#[kani::proof]
fn qmc5883l_decode_no_panic() {
    let data: [u8; 6] = kani::any();
    let _ = decode(&data);
}

/// An axis at a limit of the format never gives a sample, and any other input does.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn qmc5883l_decode_rejects_saturation() {
    let data: [u8; 6] = kani::any();
    let sat = |lo: u8, hi: u8| {
        let count = i16::from_le_bytes([lo, hi]);
        count == FORMAT_MIN || count == FORMAT_MAX
    };
    let hit = sat(data[0], data[1]) || sat(data[2], data[3]) || sat(data[4], data[5]);
    assert_eq!(decode(&data).is_err(), hit);
}

/// Decoding any bytes never panics, and a sample that it gives holds finite values only.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn qmc5883l_decode_gives_finite_values_only() {
    let data: [u8; 6] = kani::any();
    if let Ok(sample) = decode(&data) {
        assert!(sample
            .magnetic_field_microtesla
            .iter()
            .all(|v| v.is_finite()));
    }
}
