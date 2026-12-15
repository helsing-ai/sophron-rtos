// @relation(SPH-LIB-DEV-021, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the coefficient block and the result block are
// fixed-size byte arrays, so a proof ranges over every possible one.
use super::*;

/// The coefficient unpacking never panics for any 18 bytes.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[kani::proof]
fn dps310_unpack_no_panic() {
    let b: [u8; COEF_BYTES] = kani::any();
    let _ = unpack_coefficients(&b);
}

/// Each unpacked coefficient is inside the range of its bit width.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[kani::proof]
fn dps310_unpack_in_range() {
    let b: [u8; COEF_BYTES] = kani::any();
    let c = unpack_coefficients(&b);
    assert!((-2048..=2047).contains(&c.c0));
    assert!((-2048..=2047).contains(&c.c1));
    assert!((-524_288..=524_287).contains(&c.c00));
    assert!((-524_288..=524_287).contains(&c.c10));
    assert!((-32_768..=32_767).contains(&c.c01));
    assert!((-32_768..=32_767).contains(&c.c11));
    assert!((-32_768..=32_767).contains(&c.c20));
    assert!((-32_768..=32_767).contains(&c.c21));
    assert!((-32_768..=32_767).contains(&c.c30));
}

/// The 24-bit sign extension never panics and stays in range for any six result bytes.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[kani::proof]
fn dps310_decode_raw_in_range() {
    let d: [u8; RESULT_BYTES] = kani::any();
    let (p, t) = decode_raw(&d);
    assert!((-8_388_608..=8_388_607).contains(&p));
    assert!((-8_388_608..=8_388_607).contains(&t));
}

/// The sign extension keeps the value of a non-negative field and subtracts
/// 2^BITS from a field with its sign bit set.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[kani::proof]
fn dps310_sign_extend_12_matches_definition() {
    let raw: u32 = kani::any();
    kani::assume(raw < (1 << 12));
    let v = sign_extend::<12>(raw);
    if raw < (1 << 11) {
        assert_eq!(v, raw as i32);
    } else {
        assert_eq!(v, raw as i32 - (1 << 12));
    }
}

/// Every oversampling rate has a positive finite scale factor, so the division
/// in the compensation never produces infinity.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[kani::proof]
fn dps310_scale_factor_is_positive() {
    let osr = match kani::any::<u8>() % 8 {
        0 => Oversampling::X1,
        1 => Oversampling::X2,
        2 => Oversampling::X4,
        3 => Oversampling::X8,
        4 => Oversampling::X16,
        5 => Oversampling::X32,
        6 => Oversampling::X64,
        _ => Oversampling::X128,
    };
    assert!(osr.scale_factor() > 0.0);
}

/// The saturation mask names the pressure exactly when its raw count is a limit of the 24-bit
/// format, and sets no bit above the temperature.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn dps310_saturation_mask_names_each_limit() {
    let d: [u8; RESULT_BYTES] = kani::any();
    let (raw_p, raw_t) = decode_raw(&d);
    let mask = saturated_counts(raw_p, raw_t);
    assert_eq!(mask & 0b01 != 0, raw_p == -8_388_608 || raw_p == 8_388_607);
    assert_eq!(mask & 0b10 != 0, raw_t == -8_388_608 || raw_t == 8_388_607);
    assert_eq!(mask & !0b11, 0);
}

/// The range check never panics for any pair of values, and accepts no value
/// that is not finite.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn dps310_range_check_no_panic() {
    let sample = Barometer {
        pressure_pascals: kani::any(),
        sensor_temperature_celsius: kani::any(),
    };
    if is_in_range(&sample) {
        assert!(sample.pressure_pascals.is_finite());
        assert!(sample.sensor_temperature_celsius.is_finite());
    }
}
