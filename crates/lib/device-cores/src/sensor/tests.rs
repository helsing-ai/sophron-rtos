#![allow(
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "test code; a test checks each sample type in sequence"
)]
use super::*;

/// Each sample type holds the fields that SPH-LIB-DEV-039 names, and a default sample is zero in
/// each field.
/// @relation(SPH-LIB-DEV-039, scope=function, role=Verifies)
#[test]
fn each_sample_type_holds_the_message_fields_and_defaults_to_zero() {
    assert_eq!(
        Accelerometer::default(),
        Accelerometer {
            acceleration_m_s2: [0.0; 3]
        }
    );
    assert_eq!(
        Gyroscope::default(),
        Gyroscope {
            rotation_rad_s: [0.0; 3]
        }
    );
    assert_eq!(
        Imu::default(),
        Imu {
            acceleration_m_s2: [0.0; 3],
            rotation_rad_s: [0.0; 3],
        }
    );
    assert_eq!(
        Magnetometer::default(),
        Magnetometer {
            magnetic_field_microtesla: [0.0; 3]
        }
    );
    assert_eq!(
        Barometer::default(),
        Barometer {
            pressure_pascals: 0.0,
            sensor_temperature_celsius: 0.0,
        }
    );
    assert_eq!(
        DifferentialPressure::default(),
        DifferentialPressure {
            pressure_pascals: 0.0,
            sensor_temperature_celsius: 0.0,
        }
    );
    assert_eq!(
        Power::default(),
        Power {
            voltage_volts: 0.0,
            current_amps: 0.0,
        }
    );
    assert_eq!(
        Distance::default(),
        Distance {
            distance_meters: 0.0
        }
    );
    assert_eq!(
        Hygrometer::default(),
        Hygrometer {
            humidity_pct: 0.0,
            sensor_temperature_celsius: 0.0,
        }
    );
    assert_eq!(
        Temperature::default(),
        Temperature {
            temperature_celsius: 0.0
        }
    );
}

/// A default multizone frame holds no valid zone, so a frame that the driver did not fill is not
/// taken for a measurement.
/// @relation(SPH-LIB-DEV-039, scope=function, role=Verifies)
#[test]
fn a_default_multizone_frame_holds_no_valid_zone() {
    let frame = DistanceArray::<64>::default();
    assert!(frame.valid.iter().all(|valid| !valid));
    assert!(frame.distance_meters.iter().all(|d| *d == 0.0));
}

/// A sample type holds no time: each type is only its measured values.
/// @relation(SPH-LIB-DEV-039, scope=function, role=Verifies)
#[test]
fn a_sample_type_holds_no_time() {
    use core::mem::size_of;
    assert_eq!(size_of::<Accelerometer>(), 3 * size_of::<f32>());
    assert_eq!(size_of::<Gyroscope>(), 3 * size_of::<f32>());
    assert_eq!(size_of::<Imu>(), 6 * size_of::<f32>());
    assert_eq!(size_of::<Magnetometer>(), 3 * size_of::<f32>());
    assert_eq!(size_of::<Barometer>(), 2 * size_of::<f32>());
    assert_eq!(size_of::<DifferentialPressure>(), 2 * size_of::<f32>());
    assert_eq!(size_of::<Power>(), 2 * size_of::<f32>());
    assert_eq!(size_of::<Distance>(), size_of::<f32>());
    assert_eq!(size_of::<Hygrometer>(), 2 * size_of::<f32>());
    assert_eq!(size_of::<Temperature>(), size_of::<f32>());
    assert_eq!(
        size_of::<DistanceArray<16>>(),
        16 * size_of::<f32>() + 16 * size_of::<bool>()
    );
}

/// Each channel at the lowest or the highest count of its format has its bit in the mask, in the
/// order of the sample, and a channel inside the format has none.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn saturated_channels_names_each_channel_at_a_format_limit() {
    assert_eq!(saturated_channels(&[0, 1, -1], -2048, 2047), 0);
    assert_eq!(saturated_channels(&[-2048, 0, 0], -2048, 2047), 0b001);
    assert_eq!(saturated_channels(&[0, 2047, 0], -2048, 2047), 0b010);
    assert_eq!(saturated_channels(&[2047, 0, -2048], -2048, 2047), 0b101);
    assert_eq!(saturated_channels(&[-2047, 2046, 0], -2048, 2047), 0);
}

/// A channel at index 8 or above has no bit, and does not change the bits of the first eight.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn saturated_channels_ignores_a_ninth_channel() {
    let mut counts = [1i32; 9];
    counts[7] = 255;
    counts[8] = 255;
    assert_eq!(saturated_channels(&counts, 0, 255), 0x80);
}
