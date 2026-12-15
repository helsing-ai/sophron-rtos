// @relation(SPH-LIB-DEV-047, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the data block and the trim block are fixed-size byte
// arrays, so a proof ranges over every possible input.
use super::*;

/// Unpacking the data registers never panics, and each value stays inside its bit width.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[kani::proof]
fn bmm150_unpack_in_range() {
    let data: [u8; DATA_LEN] = kani::any();
    let raw = unpack(&data);
    assert!((-4096..=4095).contains(&raw.x));
    assert!((-4096..=4095).contains(&raw.y));
    assert!((-16384..=16383).contains(&raw.z));
    assert!(raw.rhall <= 16383);
}

/// Unpacking the trim registers never panics, and gives a trim only when no divisor is zero.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[kani::proof]
fn bmm150_trim_refuses_a_zero_divisor() {
    let bytes: [u8; TRIM_LEN] = kani::any();
    if let Some(trim) = Trim::from_registers(&bytes) {
        assert!(trim.xyz1 != 0 && trim.z1 != 0 && trim.z2 != 0);
        assert!(trim.xyz1 <= 0x7FFF);
    }
}

/// A raw sample with an overflow code, the overflow flag or a zero RHALL never passes the check.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[kani::proof]
fn bmm150_check_raw_refuses_overflow_and_zero_rhall() {
    let data: [u8; DATA_LEN] = kani::any();
    let raw = unpack(&data);
    let refused = raw.x == OVERFLOW_XY
        || raw.y == OVERFLOW_XY
        || raw.z == OVERFLOW_Z
        || data[8] & STATUS_OVERFLOW != 0
        || raw.rhall == 0;
    assert_eq!(check_raw(&raw, data[8]).is_err(), refused);
}

/// The field check never panics, and a value that passes is finite and inside the range.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[kani::proof]
fn bmm150_check_field_accepts_only_bounded_values() {
    let field: [f32; 3] = kani::any();
    if check_field(field).is_ok() {
        assert!(field.iter().all(|v| v.is_finite()));
        assert!(field[0].abs() <= MAX_XY_MICROTESLA);
        assert!(field[1].abs() <= MAX_XY_MICROTESLA);
        assert!(field[2].abs() <= MAX_Z_MICROTESLA);
    }
}

/// The self-test judgement never panics, and passes only when the result bit of each axis is set.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[kani::proof]
fn bmm150_self_test_judgement_needs_each_axis() {
    let results: [u8; 5] = kani::any();
    let each = results[0] & 1 != 0 && results[2] & 1 != 0 && results[4] & 1 != 0;
    assert_eq!(self_test_passes(&results), each);
}
