// @relation(DEMO-U5-IOT-001, DEMO-U5-IOT-007, DEMO-U5-IOT-008, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The console lines of the values that the safety tasks publish (DEMO-U5-IOT-001, DEMO-U5-IOT-007).
//! The bench reads them (DEMO-U5-IOT-008), so their form is fixed:
//!
//! ```text
//! imu: n 512 sat 0 acc 0.12 -0.03 9.80 gyr 0.00 0.01 0.00
//! mag: n 498 sat 0 field 21.30 -4.05 -40.20
//! baro: n 125 sat 0 pa 101325.00 c 24.31
//! hum: n 5 sat 0 rh 41.20 c 25.10
//! health: sensors word 0x0000 failures 0 reported 1
//! blink: periods 12
//! ```

use crate::line::Line;
use crate::samples::Readings;

/// The index of each part in the counts of [`Readings`].
const IMU: usize = 0;
const MAGNETOMETER: usize = 1;
const BAROMETER: usize = 2;
const HYGROMETER: usize = 3;

/// The facts of the health record of the sensor task that the console prints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HealthFacts {
    /// The last health word.
    pub word: u16,
    /// The number of failures that the task reported.
    pub failures: u32,
    /// True after the first report.
    pub reported: bool,
}

/// Starts the line of one part with its counts.
fn counted(name: &str, readings: &Readings, part: usize) -> Line {
    let samples = readings.samples.get(part).copied().unwrap_or(0);
    let saturations = readings.saturations.get(part).copied().unwrap_or(0);
    let mut line = Line::new(name);
    line.text(": n ")
        .decimal(samples)
        .text(" sat ")
        .decimal(saturations);
    line
}

/// Adds three values, each after a space.
fn three(line: &mut Line, values: [f32; 3]) {
    for value in values {
        line.byte(b' ').fixed(value);
    }
}

/// Gives the line of the IMU.
pub fn imu_line(readings: &Readings) -> Line {
    let mut line = counted("imu", readings, IMU);
    line.text(" acc");
    three(&mut line, readings.acceleration_m_s2);
    line.text(" gyr");
    three(&mut line, readings.rotation_rad_s);
    line
}

/// Gives the line of the magnetometer.
pub fn field_line(readings: &Readings) -> Line {
    let mut line = counted("mag", readings, MAGNETOMETER);
    line.text(" field");
    three(&mut line, readings.magnetic_field_microtesla);
    line
}

/// Gives the line of the barometer.
pub fn pressure_line(readings: &Readings) -> Line {
    let mut line = counted("baro", readings, BAROMETER);
    line.text(" pa ").fixed(readings.pressure_pascals);
    line.text(" c ").fixed(readings.barometer_celsius);
    line
}

/// Gives the line of the hygrometer.
pub fn humidity_line(readings: &Readings) -> Line {
    let mut line = counted("hum", readings, HYGROMETER);
    line.text(" rh ").fixed(readings.humidity_pct);
    line.text(" c ").fixed(readings.hygrometer_celsius);
    line
}

/// Gives the line of the health record of the sensor task.
pub fn health_line(facts: HealthFacts) -> Line {
    let mut line = Line::new("health: sensors word ");
    line.hex_word(facts.word);
    line.text(" failures ").decimal(facts.failures);
    line.text(" reported ").decimal(u32::from(facts.reported));
    line
}

/// Gives the line of the blink count.
pub fn blink_line(periods: u32) -> Line {
    let mut line = Line::new("blink: periods ");
    line.decimal(periods);
    line
}

#[cfg(test)]
mod tests;
