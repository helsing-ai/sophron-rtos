// @relation(SPH-LIB-DEV-049, SPH-LIB-DEV-036, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the result block is a fixed-size byte array, so a proof
// ranges over every possible block.
use super::*;

/// The decode never panics for any result block, and gives finite values within the full scale of
/// the counts.
/// @relation(SPH-LIB-DEV-049, scope=function, role=Verifies)
#[kani::proof]
fn ism330dhcx_decode_is_finite() {
    let d: [u8; RESULT_BYTES] = kani::any();
    let counts = counts_of(&d);
    let sample = decode_sample(&counts);
    for value in sample.acceleration_m_s2 {
        assert!(value.is_finite() && value.abs() <= 157.0);
    }
    for value in sample.rotation_rad_s {
        assert!(value.is_finite() && value.abs() <= 40.1);
    }
    assert!(temperature_of(counts.temperature).is_finite());
}

/// A channel is saturated exactly when its count is at a limit of the 16-bit format.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn ism330dhcx_saturation_names_exactly_the_limit_counts() {
    let accel: [i16; 3] = kani::any();
    let gyro: [i16; 3] = kani::any();
    let channels = saturated_channels(&Counts {
        temperature: 0,
        gyro,
        accel,
    });
    let at_limit = |count: i16| count == i16::MAX || count == i16::MIN;
    let [ax, ay, az] = accel;
    let [gx, gy, gz] = gyro;
    assert_eq!(channels & 0x01 != 0, at_limit(ax));
    assert_eq!(channels & 0x02 != 0, at_limit(ay));
    assert_eq!(channels & 0x04 != 0, at_limit(az));
    assert_eq!(channels & 0x08 != 0, at_limit(gx));
    assert_eq!(channels & 0x10 != 0, at_limit(gy));
    assert_eq!(channels & 0x20 != 0, at_limit(gz));
    assert_eq!(channels & 0xC0, 0);
}

/// The range check accepts a rate only inside ±2000 dps.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn ism330dhcx_range_holds_each_rate_inside_the_full_scale() {
    let d: [u8; RESULT_BYTES] = kani::any();
    let counts = counts_of(&d);
    if is_in_range(&counts) {
        for count in counts.gyro {
            assert!(f32::from(count).abs() * GYRO_DPS_PER_COUNT <= 2000.0);
        }
    }
}

/// The status byte reports a sample only when both new-data bits are set.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[kani::proof]
fn ism330dhcx_data_ready_needs_both_bits() {
    let status: u8 = kani::any();
    assert_eq!(data_ready(status), status & 0x01 != 0 && status & 0x02 != 0);
}
