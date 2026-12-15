// @relation(SPH-LIB-DEV-023, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the six data bytes and the status byte
// are a fixed-size flat input, so a proof ranges over every possible input.
use super::*;

/// Decoding six bytes never panics for any bytes and any ST2 value.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[kani::proof]
fn ak09918c_decode_no_panic() {
    let data: [u8; 6] = kani::any();
    let st2: u8 = kani::any();
    let _ = decode(&data, st2);
}

/// A sample with the overflow bit set never gives a value. A sample with the
/// bit clear gives a value if and only if each count is inside the format and
/// at no limit of it.
/// @relation(SPH-LIB-DEV-023, SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn ak09918c_decode_rejects_the_overflow_bit() {
    let data: [u8; 6] = kani::any();
    let st2: u8 = kani::any();
    if st2 & ST2_HOFL != 0 {
        assert_eq!(decode(&data, st2), Err(DecodeError::Overflow));
    } else {
        let [x, y, z] = raw_axes(&data);
        let inside = |c: i16| c > FORMAT_MIN && c < FORMAT_MAX;
        assert_eq!(
            decode(&data, st2).is_ok(),
            inside(x) && inside(y) && inside(z)
        );
    }
}

/// A decoded axis is finite and inside the measuring range of the part.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[kani::proof]
fn ak09918c_decode_gives_finite_bounded_values() {
    let data: [u8; 6] = kani::any();
    if let Ok(sample) = decode(&data, 0) {
        for axis in sample.magnetic_field_microtesla {
            assert!(axis.is_finite());
            assert!(axis.abs() <= 32752.0 * MICROTESLA_PER_COUNT);
        }
    }
}

/// The identity byte equals the expected value only when both bytes match.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[kani::proof]
fn ak09918c_identity_byte_matches_only_the_pair() {
    let wia1: u8 = kani::any();
    let wia2: u8 = kani::any();
    let both = wia1 == CHIP_ID_VALUE && wia2 == DEVICE_ID_VALUE;
    assert_eq!(identity_byte(wia1, wia2) == CHIP_ID_VALUE, both);
}

/// The self-test judgement never panics for any bytes.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[kani::proof]
fn ak09918c_self_test_judgement_no_panic() {
    let data: [u8; 6] = kani::any();
    let _ = self_test_passes(&data);
}

/// The range check never panics, and accepts exactly the counts in range.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn ak09918c_range_check_no_panic() {
    let counts: i16 = kani::any();
    assert_eq!(count_in_range(counts), (-32752..=32752).contains(&counts));
}
