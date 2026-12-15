// @relation(DEMO-U5-IOT-007, DEMO-U5-IOT-008, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

fn text(mut line: Line) -> String {
    String::from_utf8(line.end().to_vec()).expect("ASCII")
}

fn readings() -> Readings {
    Readings {
        acceleration_m_s2: [0.12, -0.03, 9.8],
        rotation_rad_s: [0.0, 0.01, 0.0],
        magnetic_field_microtesla: [21.3, -4.05, -40.2],
        pressure_pascals: 101_325.0,
        barometer_celsius: 24.31,
        humidity_pct: 41.2,
        hygrometer_celsius: 25.1,
        samples: [512, 498, 125, 5],
        saturations: [0, 0, 0, 1],
    }
}

/// Each line of the sensor task has the form that the bench reads.
/// @relation(DEMO-U5-IOT-007, DEMO-U5-IOT-008, scope=function, role=Verifies)
#[test]
fn each_sensor_line_has_the_form_that_the_bench_reads() {
    let readings = readings();
    assert_eq!(
        text(imu_line(&readings)),
        "imu: n 512 sat 0 acc 0.12 -0.03 9.80 gyr 0.00 0.01 0.00\n"
    );
    assert_eq!(
        text(field_line(&readings)),
        "mag: n 498 sat 0 field 21.30 -4.05 -40.20\n"
    );
    assert_eq!(
        text(pressure_line(&readings)),
        "baro: n 125 sat 0 pa 101325.00 c 24.31\n"
    );
    assert_eq!(
        text(humidity_line(&readings)),
        "hum: n 5 sat 1 rh 41.20 c 25.10\n"
    );
}

/// The health line gives the word in four hexadecimal digits, the failures and the report flag.
/// @relation(DEMO-U5-IOT-007, DEMO-U5-IOT-008, scope=function, role=Verifies)
#[test]
fn the_health_line_gives_the_word_the_failures_and_the_report() {
    let facts = HealthFacts {
        word: 0x0304,
        failures: 2,
        reported: true,
    };
    assert_eq!(
        text(health_line(facts)),
        "health: sensors word 0x0304 failures 2 reported 1\n"
    );
    assert_eq!(
        text(health_line(HealthFacts::default())),
        "health: sensors word 0x0000 failures 0 reported 0\n"
    );
}

/// The blink line gives the count of periods.
/// @relation(DEMO-U5-IOT-008, scope=function, role=Verifies)
#[test]
fn the_blink_line_gives_the_periods() {
    assert_eq!(text(blink_line(12)), "blink: periods 12\n");
}
