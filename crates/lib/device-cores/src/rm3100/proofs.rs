// @relation(SPH-LIB-DEV-077, SPH-LIB-DEV-078, SPH-LIB-DEV-079, SPH-LIB-DEV-080, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the result block is nine bytes, and HSHAKE and BIST are
// one byte each, so a proof ranges over every possible input.
use super::*;

/// Unpacking the result registers never panics, and each count is inside the 24-bit format.
/// @relation(SPH-LIB-DEV-077, scope=function, role=Verifies)
#[kani::proof]
fn rm3100_unpack_in_range() {
    let data: [u8; RESULTS_LEN] = kani::any();
    let counts = unpack(&data);
    for count in counts {
        assert!((COUNTS_MIN..=COUNTS_MAX).contains(&count));
    }
}

/// The decode never panics. A sample that it gives is finite and inside ±800 µT on each axis, and
/// a count at a limit of the format never gives a sample.
/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[kani::proof]
fn rm3100_decode_accepts_only_bounded_values() {
    let data: [u8; RESULTS_LEN] = kani::any();
    let counts = unpack(&data);
    let result = decode(&data);
    let saturated = counts.iter().any(|c| *c == COUNTS_MIN || *c == COUNTS_MAX);
    if saturated {
        assert!(matches!(result, Err(DecodeError::Saturated { .. })));
    }
    if let Ok(sample) = result {
        for value in sample.magnetic_field_microtesla {
            assert!(value.is_finite());
            assert!(value.abs() <= MAX_FIELD_MICROTESLA as f32);
        }
    }
}

/// The saturation mask names exactly the axes whose count is at a limit of the 24-bit format.
/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[kani::proof]
fn rm3100_saturation_mask_names_each_axis() {
    let data: [u8; RESULTS_LEN] = kani::any();
    let counts = unpack(&data);
    if let Err(DecodeError::Saturated { channels }) = decode(&data) {
        for (bit, count) in [AXIS_X, AXIS_Y, AXIS_Z].into_iter().zip(counts) {
            let at_limit = count == COUNTS_MIN || count == COUNTS_MAX;
            assert_eq!(channels & bit != 0, at_limit);
        }
        assert_eq!(channels & !(AXIS_X | AXIS_Y | AXIS_Z), 0);
    }
}

/// HSHAKE passes only with bit 7 clear, bit 3 set, bit 2 clear, and DRC1 and DRC0 set.
/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[kani::proof]
fn rm3100_handshake_check_follows_the_layout() {
    let handshake: u8 = kani::any();
    let expected = handshake & 0x80 == 0
        && handshake & 0x08 != 0
        && handshake & 0x04 == 0
        && handshake & 0x02 != 0
        && handshake & 0x01 != 0;
    assert_eq!(handshake_is_valid(handshake), expected);
}

/// The self-test judgement passes only with STE set and the OK bit of each axis set.
/// @relation(SPH-LIB-DEV-080, scope=function, role=Verifies)
#[kani::proof]
fn rm3100_self_test_judgement_needs_each_axis() {
    let bist: u8 = kani::any();
    let passes = bist & BIST_STE != 0 && bist & BIST_OK_MASK == BIST_OK_MASK;
    assert_eq!(check_bist::<()>(bist).is_ok(), passes);
}
