// @relation(SPH-LIB-DEV-046, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the trimming block and the data block are fixed-size byte
// arrays, so a proof ranges over every possible one.
use super::*;

/// The trimming parse never panics for any 21 bytes, and each 16-bit coefficient is its two bytes,
/// least significant byte first, with the sign of data sheet table 23.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[kani::proof]
fn bmp388_parse_trimming_matches_the_layout() {
    let b: [u8; TRIM_BYTES] = kani::any();
    let t = parse_trimming(&b);
    assert_eq!(u32::from(t.t1), u32::from(b[0]) | (u32::from(b[1]) << 8));
    assert_eq!(t.t3 < 0, b[4] & 0x80 != 0);
    assert_eq!(t.p1 < 0, b[6] & 0x80 != 0);
    assert_eq!(u32::from(t.p5), u32::from(b[11]) | (u32::from(b[12]) << 8));
    assert_eq!(t.p9 < 0, b[18] & 0x80 != 0);
    assert_eq!(t.p11 < 0, b[20] & 0x80 != 0);
}

/// Every scaled coefficient is finite for any 21 bytes, so the compensation never starts from
/// infinity or NaN.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[kani::proof]
fn bmp388_scale_is_finite() {
    let b: [u8; TRIM_BYTES] = kani::any();
    let c = parse_trimming(&b).scale();
    let all = [
        c.t1, c.t2, c.t3, c.p1, c.p2, c.p3, c.p4, c.p5, c.p6, c.p7, c.p8, c.p9, c.p10, c.p11,
    ];
    for value in all {
        assert!(value.is_finite());
    }
}

/// The trimming CRC never panics for any 21 bytes.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(22)]
fn bmp388_trimming_crc_no_panic() {
    let b: [u8; TRIM_BYTES] = kani::any();
    let _ = trimming_crc(&b);
}

/// The raw counts are 24-bit for any six data bytes.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[kani::proof]
fn bmp388_decode_raw_in_range() {
    let d: [u8; DATA_BYTES] = kani::any();
    let (p, t) = decode_raw(&d);
    assert!(p <= 0x00FF_FFFF);
    assert!(t <= 0x00FF_FFFF);
}

/// The range check never panics for any pair of values, and accepts no value that is not finite.
/// @relation(SPH-LIB-DEV-036, SPH-LIB-DEV-046, scope=function, role=Verifies)
#[kani::proof]
fn bmp388_range_check_no_panic() {
    let sample = Barometer {
        pressure_pascals: kani::any(),
        sensor_temperature_celsius: kani::any(),
    };
    if is_in_range(&sample) {
        assert!(sample.pressure_pascals.is_finite());
        assert!(sample.sensor_temperature_celsius.is_finite());
    }
}
