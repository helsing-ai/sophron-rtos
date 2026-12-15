// @relation(DEMO-U5-IOT-001, DEMO-U5-IOT-007, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// The readings go through their cell words unchanged, with the bit pattern of each `f32`, so the
/// console prints the values that the sensor task published.
/// @relation(DEMO-U5-IOT-007, scope=function, role=Verifies)
#[test]
fn the_readings_go_through_their_cell_words_unchanged() {
    let readings = Readings {
        acceleration_m_s2: [0.1, -9.81, f32::MIN_POSITIVE],
        rotation_rad_s: [-0.0, 34.9, -1e-9],
        magnetic_field_microtesla: [22.5, -40.0, 4915.0],
        pressure_pascals: 101_325.0,
        barometer_celsius: -12.34,
        humidity_pct: 45.5,
        hygrometer_celsius: 21.0,
        samples: [1, 2, 3, u32::MAX],
        saturations: [4, 0, 0, 7],
    };
    assert_eq!(Readings::from_words(&readings.to_words()), readings);
}
