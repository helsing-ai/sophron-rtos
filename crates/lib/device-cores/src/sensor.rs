// @relation(SPH-LIB-DEV-014, SPH-LIB-DEV-039, SPH-LIB-DEV-062, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Uniform sensor bring-up contract (SPH-LIB-DEV-014), and one sample type for each kind of
//! sensor (SPH-LIB-DEV-039).
//!
//! Each field of a sample type is an `f32` in an SI unit, and its name states the unit, so a task
//! can copy it into a message field by field. A sample holds no time: the task that owns the part holds the clock and stamps each sample (SPH-LIB-DEV-001).
//! A three-axis sample holds the axes of the part, as its data sheet marks them, in the order X, Y,
//! Z (SPH-LIB-DEV-041). The task that knows the mounting rotates them into the body frame.
//!
//! # Saturation
//!
//! A raw count at the most negative or the most positive value of its format can be a value that
//! the part clipped (SPH-LIB-DEV-062). Each driver refuses such a sample with an error of its own,
//! `Saturated { channels }`. [`saturated_channels`] gives the `channels` mask: bit 0 is the first
//! channel of the sample, in the order that the driver documents.

use embedded_hal::delay::DelayNs;

/// Give the mask of the channels whose raw count is `format_min` or `format_max`, the limits of
/// the data format of the part (SPH-LIB-DEV-062).
///
/// Bit `n` of the mask is the channel at index `n` of `counts`. A channel at index 8 or above has
/// no bit; no sample of a driver of this crate has more than eight channels.
pub fn saturated_channels(counts: &[i32], format_min: i32, format_max: i32) -> u8 {
    // A plain loop with no iterator adapter, so that a Kani proof of a decode unwinds it quickly.
    let mut mask = 0u8;
    let mut bit = 1u8;
    for count in counts {
        let at_limit = *count == format_min || *count == format_max;
        if at_limit {
            mask |= bit;
        }
        // After bit 7 the shift gives zero, so a ninth channel sets no bit.
        bit = bit.wrapping_shl(1);
    }
    mask
}

/// The uniform part of every proxied sensor: identity probe and configuration.
///
/// `configure` takes a blocking [`DelayNs`] because device bring-up interleaves
/// waits between register writes (gyro start-up, OTP boot, magnetic reset, PMU
/// mode changes). The driver holds no time and no executor: in a Sophron task the
/// delay blocks in the kernel, so lower-priority tasks run while the driver waits.
///
/// Reading is intentionally *not* on this trait: the sampling models differ per
/// device (data-ready single-shot for the IMU, a FIFO with averaging for the
/// barometer), so each driver exposes its natural read as an inherent method
/// rather than forcing one signature. The platform glue owns the bus instance and
/// the read pacing.
pub trait Sensor {
    /// The error of the driver: a bus error, and each refusal of the driver, such as a wrong
    /// identity or a configuration that does not read back.
    type Error;

    /// Read the identity register of the part (for example WHO_AM_I or CHIP_ID) and give its raw
    /// value. A part with no identity register gives the value that its documentation states.
    fn probe(&mut self) -> Result<u8, Self::Error>;

    /// Check the identity of the part, apply the operating configuration, and read back each
    /// register that it wrote. It refuses a part with a different identity (SPH-LIB-DEV-031) and a
    /// register that does not hold the value that it wrote (SPH-LIB-DEV-032). It takes each wait
    /// of the bring-up from `delay` (SPH-LIB-DEV-014).
    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error>;
}

/// One accelerometer sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Accelerometer {
    /// The acceleration on the axes X, Y and Z of the part, in metres per second squared.
    pub acceleration_m_s2: [f32; 3],
}

/// One gyroscope sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gyroscope {
    /// The rotation rate about the axes X, Y and Z of the part, in radians per second.
    pub rotation_rad_s: [f32; 3],
}

/// One sample of an IMU: an accelerometer and a gyroscope that the part samples together.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Imu {
    /// The acceleration on the axes X, Y and Z of the part, in metres per second squared.
    pub acceleration_m_s2: [f32; 3],
    /// The rotation rate about the axes X, Y and Z of the part, in radians per second.
    pub rotation_rad_s: [f32; 3],
}

/// One magnetometer sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Magnetometer {
    /// The magnetic field on the axes X, Y and Z of the part, in microteslas.
    pub magnetic_field_microtesla: [f32; 3],
}

/// One barometer sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Barometer {
    /// The absolute pressure, in pascals.
    pub pressure_pascals: f32,
    /// The temperature of the part, in degrees Celsius.
    pub sensor_temperature_celsius: f32,
}

/// One sample of a differential pressure sensor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DifferentialPressure {
    /// The pressure difference between the two ports, in pascals.
    pub pressure_pascals: f32,
    /// The temperature of the part, in degrees Celsius.
    pub sensor_temperature_celsius: f32,
}

/// One power monitor sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Power {
    /// The bus voltage, in volts.
    pub voltage_volts: f32,
    /// The current through the shunt, in amperes.
    pub current_amps: f32,
}

/// One distance sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Distance {
    /// The distance to the target, in metres.
    pub distance_meters: f32,
}

/// One frame of a multizone distance sensor with `N` zones.
///
/// A zone that the part does not report as a valid measurement has `valid` false. Its distance is
/// the value that the part gave, and is not a measurement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DistanceArray<const N: usize> {
    /// The distance of each zone, in metres, in the zone order of the part.
    pub distance_meters: [f32; N],
    /// True for each zone that the part reports as a valid measurement.
    pub valid: [bool; N],
}

impl<const N: usize> Default for DistanceArray<N> {
    fn default() -> Self {
        Self {
            distance_meters: [0.0; N],
            valid: [false; N],
        }
    }
}

/// One hygrometer sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hygrometer {
    /// The relative humidity, in percent from 0 to 100.
    pub humidity_pct: f32,
    /// The temperature of the part, in degrees Celsius.
    pub sensor_temperature_celsius: f32,
}

/// One temperature sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Temperature {
    /// The temperature, in degrees Celsius.
    pub temperature_celsius: f32,
}

#[cfg(test)]
mod tests;
