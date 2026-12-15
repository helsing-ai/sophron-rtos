// @relation(DEMO-U5-IOT-001, DEMO-U5-IOT-007, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The value that the sensor task writes to one cell, and the console task reads: the latest sample
//! of each part, and the number of samples and of saturated samples of each part (SPH-LIB-DEV-062).
//!
//! The value is one cell, because each cell is a memory protection region of each task that uses
//! it, and the console task has few regions left. The value is plain: an `f32` goes into a cell word
//! as its bit pattern, so the reader gets the same value that the writer published.

use hs_sophron_port::Plain;

/// The cell words of [`Readings`]: 13 values and two counts of each part.
pub const READING_WORDS: usize = 21;

/// The number of parts on the sensor bus, in the order IMU, magnetometer, barometer, hygrometer.
pub const PARTS: usize = 4;

/// The latest sample of each part, and the counts of each part.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Readings {
    /// The acceleration on the axes X, Y and Z of the IMU, in metres per second squared.
    pub acceleration_m_s2: [f32; 3],
    /// The rotation rate about the axes X, Y and Z of the IMU, in radians per second.
    pub rotation_rad_s: [f32; 3],
    /// The magnetic field on the axes X, Y and Z of the magnetometer, in microteslas.
    pub magnetic_field_microtesla: [f32; 3],
    /// The pressure of the barometer, in pascals.
    pub pressure_pascals: f32,
    /// The temperature of the barometer, in degrees Celsius.
    pub barometer_celsius: f32,
    /// The relative humidity of the hygrometer, in percent.
    pub humidity_pct: f32,
    /// The temperature of the hygrometer, in degrees Celsius.
    pub hygrometer_celsius: f32,
    /// The number of samples that the task read from each part.
    pub samples: [u32; PARTS],
    /// The number of saturated samples of each part.
    pub saturations: [u32; PARTS],
}

fn word(value: f32) -> u32 {
    value.to_bits()
}

fn value(word: u32) -> f32 {
    f32::from_bits(word)
}

impl Plain<READING_WORDS> for Readings {
    fn to_words(&self) -> [u32; READING_WORDS] {
        let [ax, ay, az] = self.acceleration_m_s2;
        let [gx, gy, gz] = self.rotation_rad_s;
        let [mx, my, mz] = self.magnetic_field_microtesla;
        let [s0, s1, s2, s3] = self.samples;
        let [t0, t1, t2, t3] = self.saturations;
        [
            word(ax),
            word(ay),
            word(az),
            word(gx),
            word(gy),
            word(gz),
            word(mx),
            word(my),
            word(mz),
            word(self.pressure_pascals),
            word(self.barometer_celsius),
            word(self.humidity_pct),
            word(self.hygrometer_celsius),
            s0,
            s1,
            s2,
            s3,
            t0,
            t1,
            t2,
            t3,
        ]
    }

    fn from_words(words: &[u32; READING_WORDS]) -> Self {
        let [
            ax,
            ay,
            az,
            gx,
            gy,
            gz,
            mx,
            my,
            mz,
            p,
            pt,
            h,
            ht,
            s0,
            s1,
            s2,
            s3,
            t0,
            t1,
            t2,
            t3,
        ] = *words;
        Readings {
            acceleration_m_s2: [value(ax), value(ay), value(az)],
            rotation_rad_s: [value(gx), value(gy), value(gz)],
            magnetic_field_microtesla: [value(mx), value(my), value(mz)],
            pressure_pascals: value(p),
            barometer_celsius: value(pt),
            humidity_pct: value(h),
            hygrometer_celsius: value(ht),
            samples: [s0, s1, s2, s3],
            saturations: [t0, t1, t2, t3],
        }
    }
}

#[cfg(test)]
mod tests;
