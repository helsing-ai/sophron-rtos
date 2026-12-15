// @relation(SPH-LIB-DEV-024, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the nine data bytes are a fixed-size flat
// structure, so a proof ranges over every possible input.
use super::*;

/// The 20-bit assembly stays in range for any bytes.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[kani::proof]
fn mmc5616wa_assemble_raw_stays_in_twenty_bits() {
    let raw = assemble_raw(kani::any(), kani::any(), kani::any());
    assert!((0..=0xF_FFFF).contains(&raw));
}

/// The signed count stays between minus and plus the midpoint for any 20-bit value.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[kani::proof]
fn mmc5616wa_centred_counts_stay_in_range() {
    let raw: i32 = kani::any();
    kani::assume((0..=0xF_FFFF).contains(&raw));
    let counts = centred_counts(raw);
    assert!((-MIDPOINT..MIDPOINT).contains(&counts));
}

/// Decoding nine bytes never panics, and each axis is finite and inside the range of the part.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[kani::proof]
fn mmc5616wa_decode_is_finite_and_in_range() {
    let data: [u8; BURST_LEN] = kani::any();
    let limit = counts_to_microtesla(MIDPOINT);
    for axis in decode(&data).magnetic_field_microtesla {
        assert!(axis.is_finite());
        assert!(axis >= -limit && axis <= limit);
    }
}

/// The temperature conversion is inside the range of the register.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[kani::proof]
fn mmc5616wa_decode_temperature_is_in_range() {
    let t = decode_temperature(kani::any());
    assert!((-75.0..=130.0).contains(&t));
}

/// The saturation mask names the X axis exactly when its raw value is 0 or the highest value of
/// the format, and sets no bit above Z.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn mmc5616wa_saturation_mask_names_each_limit() {
    let data: [u8; BURST_LEN] = kani::any();
    let mask = saturated_axes(&data);
    let x = assemble_raw(data[0], data[1], data[6]);
    assert_eq!(mask & 0b001 != 0, x == 0 || x == RAW_MAX);
    assert_eq!(mask & !0b111, 0);
}

/// The bandwidth register value fits the two bandwidth bits and leaves the reset bit clear.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[kani::proof]
fn mmc5616wa_bandwidth_value_never_resets() {
    let bandwidth: Bandwidth = kani::any();
    let value = bandwidth.register_value();
    assert!(value <= 0x03);
    assert!(value & CTRL1_SW_RESET == 0);
}

/// The range check never panics for any sample, and a sample that it accepts is finite and inside
/// the range.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn mmc5616wa_range_check_never_panics() {
    let sample = Magnetometer {
        magnetic_field_microtesla: [kani::any(), kani::any(), kani::any()],
    };
    if is_in_range(&sample) {
        for axis in sample.magnetic_field_microtesla {
            assert!(axis.is_finite());
            assert!(axis.abs() <= FIELD_RANGE_MICROTESLA);
        }
    }
}
