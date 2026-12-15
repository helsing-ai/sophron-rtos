// @relation(SPH-LIB-DEV-027, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! MS4525DO differential pressure sensor driver (I2C).
//!
//! The part has no registers. A read returns four bytes: two status bits, a
//! 14-bit pressure and an 11-bit temperature. The decode of those bytes is a
//! pure function, so the tests and the proofs call it without a bus.
//!
//! # Identity, read-back and axes
//!
//! The part has no identity register, so `configure` has no identity to refuse
//! (SPH-LIB-DEV-031). The probe gives the two status bits of one read. The part
//! has no register that the driver writes, so there is nothing to read back
//! (SPH-LIB-DEV-032). The part measures one pressure, not three axes, so the
//! driver rotates nothing (SPH-LIB-DEV-041).
//!
//! # Freshness
//!
//! The part reports a new sample in the status bits. A read gives
//! `Ok(Some(sample))` for status 0. Status 2 is the part saying that it has no
//! new sample since the last read, so a read gives `Ok(None)`. This is how a
//! stale sample reaches the caller (SPH-LIB-DEV-027): the driver reports it as
//! "no new sample" and never gives it as a measurement (SPH-LIB-DEV-034). A
//! fault (status 3) and a reserved status (status 1) are errors.
//!
//! # Health
//!
//! The part holds no configuration, and a read changes its state: the next read
//! gives status 2 until a new conversion. A `health` that reads the part would
//! take a sample from the read path. So `health` makes no bus access
//! (SPH-LIB-DEV-033). It refuses a driver that is not configured, and it reports
//! the fault or reserved status of the last read. A later read with status 0 or
//! 2 clears that report.
//!
//! # Range and saturation
//!
//! A read refuses a pressure count outside the output range of the output type,
//! and a value that is not finite, with [`Error::OutOfRange`] (SPH-LIB-DEV-036).
//! The ranges are 1638 to 14746 counts for type A and 819 to 15564 counts for
//! type B. They are the 10 % to 90 % and 5 % to 95 % points of 16383 counts,
//! rounded outwards. The pressure range is a function of the ordering options,
//! so the count range holds for each of them.
//!
//! The pressure count is a 14-bit value, 0 to 16383, and the temperature count
//! is an 11-bit value, 0 to 2047 (data sheet 07/2023, page 5). A count at a
//! limit of its format can be a clipped value. A read refuses a new sample with
//! such a count with [`Error::Saturated`], whose `channels` mask names each such
//! channel: bit 0 is the pressure, bit 1 is the temperature (SPH-LIB-DEV-062). A
//! pressure count outside the output range and inside the format wins, with
//! [`Error::OutOfRange`].
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The part has no register, and the driver writes nothing to it: each access
//! is a read of four bytes.
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The driver applies no correction. The transfer function is the one of the
//! data sheet for the output type, the pressure type and the range that the
//! caller orders.
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! The data sheet describes no self-test, so the driver gives none.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! The part has an INT pin, an I2C interrupt, on pin 5 of the pin styles other
//! than "L" (data sheet page 7). The data sheet does not describe the signal, its
//! drive or its polarity, and has no register to configure it. The driver does
//! not use the pin, and reads the status bits.
//!
//! # Blocking time
//!
//! The figures assume an I2C bus at 100 kHz and no clock stretching
//! (SPH-LIB-DEV-037). A read of four bytes takes 5 bytes of 9 clocks each, so
//! about 0.5 ms with the start and stop conditions.
//!
//! | Function | Worst-case blocking time |
//! | --- | --- |
//! | `read_sample` | 0.5 ms: one read |
//! | `configure` | 8.9 ms: 8.4 ms start-up wait, plus 0.5 ms for one read |
//!
//! The part has no FIFO.
//!
//! # Output
//!
//! The read gives the differential pressure and the temperature of the part as
//! [`DifferentialPressure`]. The driver gives no airspeed (SPH-LIB-DEV-039).
//!
//! The caller gives the output type and the pressure range. The part is
//! ordered with both, and the driver cannot read them back.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{saturated_channels, DifferentialPressure, Sensor};

/// Valid I2C addresses. The address is an ordering option of the part.
pub const VALID_ADDRESSES: [u8; 5] = [0x28, 0x36, 0x46, 0x48, 0x51];
/// Default I2C address.
pub const ADDRESS_DEFAULT: u8 = 0x28;
/// Length of one read.
pub const READ_BYTES: usize = 4;

/// Pascals in one pound per square inch.
const PSI_TO_PASCAL: f32 = 6894.757;
/// Largest 14-bit count.
const COUNTS_14BIT: f32 = 16383.0;
/// Largest 11-bit count.
const COUNTS_11BIT: f32 = 2047.0;
/// Time from power on to the first valid sample, in microseconds.
const STARTUP_TIME_US: u32 = 8_400;
/// Output range of the pressure count for type A, rounded outwards.
const COUNT_RANGE_A: (u16, u16) = (1638, 14746);
/// Output range of the pressure count for type B, rounded outwards.
const COUNT_RANGE_B: (u16, u16) = (819, 15564);
/// The highest pressure count, the upper limit of the 14-bit format.
const PRESSURE_FORMAT_MAX: i32 = 16_383;
/// The highest temperature count, the upper limit of the 11-bit format.
const TEMPERATURE_FORMAT_MAX: i32 = 2_047;

/// The status of a sample, from the two status bits of the first byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Status {
    /// 0: normal operation, new data.
    Normal,
    /// 1: reserved, or the part is in command mode.
    Reserved,
    /// 2: the data were read before.
    Stale,
    /// 3: the part reports a fault.
    Fault,
}

impl Status {
    /// The status of the two status bits. Other bits of `bits` are ignored.
    pub const fn from_bits(bits: u8) -> Self {
        match bits & 0x03 {
            0 => Status::Normal,
            1 => Status::Reserved,
            2 => Status::Stale,
            _ => Status::Fault,
        }
    }

    /// The value of the two status bits.
    pub const fn bits(self) -> u8 {
        match self {
            Status::Normal => 0,
            Status::Reserved => 1,
            Status::Stale => 2,
            Status::Fault => 3,
        }
    }
}

/// How the part scales the pressure to counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum OutputType {
    /// 10 % to 90 % of the count range.
    A,
    /// 5 % to 95 % of the count range.
    B,
}

/// The pressure that the part measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum PressureType {
    /// From minus the range to plus the range. An airspeed sensor uses this.
    Differential,
    /// From zero to plus the range.
    Gauge,
    /// From zero to plus the range, against vacuum.
    Absolute,
    /// From minus 15 psi to plus the range.
    Compound,
    /// From minus 15 psi to zero.
    Vacuum,
}

/// Full-scale pressure of the part, in psi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum PressureRange {
    /// 1 psi.
    Psi1,
    /// 2 psi.
    Psi2,
    /// 5 psi.
    Psi5,
    /// 15 psi.
    Psi15,
    /// 30 psi.
    Psi30,
    /// 50 psi.
    Psi50,
    /// 100 psi.
    Psi100,
    /// 150 psi.
    Psi150,
}

impl PressureRange {
    /// The range for a value in psi, or `None` for a value that the part is
    /// not ordered with. Zero gives `None`.
    pub const fn from_psi(psi: u16) -> Option<Self> {
        match psi {
            1 => Some(PressureRange::Psi1),
            2 => Some(PressureRange::Psi2),
            5 => Some(PressureRange::Psi5),
            15 => Some(PressureRange::Psi15),
            30 => Some(PressureRange::Psi30),
            50 => Some(PressureRange::Psi50),
            100 => Some(PressureRange::Psi100),
            150 => Some(PressureRange::Psi150),
            _ => None,
        }
    }

    /// The range in psi. The value is never zero.
    pub const fn psi(self) -> f32 {
        match self {
            PressureRange::Psi1 => 1.0,
            PressureRange::Psi2 => 2.0,
            PressureRange::Psi5 => 5.0,
            PressureRange::Psi15 => 15.0,
            PressureRange::Psi30 => 30.0,
            PressureRange::Psi50 => 50.0,
            PressureRange::Psi100 => 100.0,
            PressureRange::Psi150 => 150.0,
        }
    }
}

/// A configuration that the driver refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// The range is zero or not one that the part is ordered with.
    UnsupportedRange(u16),
    /// The address is not one of [`VALID_ADDRESSES`].
    UnsupportedAddress(u8),
}

/// The ordering options of the part. The fields are private, so each
/// `Config` holds a non-zero range and a valid address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    address: u8,
    output_type: OutputType,
    pressure_type: PressureType,
    range: PressureRange,
}

impl Config {
    /// Build a configuration. `range_psi` of zero, or of a value that the
    /// part is not ordered with, gives an error. The same holds for an
    /// address outside [`VALID_ADDRESSES`].
    pub fn new(
        address: u8,
        output_type: OutputType,
        pressure_type: PressureType,
        range_psi: u16,
    ) -> Result<Self, ConfigError> {
        if !VALID_ADDRESSES.contains(&address) {
            return Err(ConfigError::UnsupportedAddress(address));
        }
        let range =
            PressureRange::from_psi(range_psi).ok_or(ConfigError::UnsupportedRange(range_psi))?;
        Ok(Self {
            address,
            output_type,
            pressure_type,
            range,
        })
    }

    /// The 7-bit I2C address of the part.
    pub const fn address(&self) -> u8 {
        self.address
    }
}

impl Default for Config {
    /// Address 0x28, output type A, differential pressure, 1 psi.
    fn default() -> Self {
        Self {
            address: ADDRESS_DEFAULT,
            output_type: OutputType::A,
            pressure_type: PressureType::Differential,
            range: PressureRange::Psi1,
        }
    }
}

/// A status that gives no sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    /// Status 1: reserved, or command mode.
    Reserved,
    /// Status 3: the part reports a fault.
    Fault,
}

/// Failure of an MS4525DO operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The I2C bus failed.
    Bus(E),
    /// The part answered with a status that gives no sample.
    Status(Condition),
    /// A sample read or a health check came before `configure`.
    NotConfigured,
    /// The pressure count is outside the output range of the part, or a value is not finite.
    OutOfRange,
    /// A count is at a limit of its format.
    Saturated {
        /// One bit for each saturated channel: bit 0 is the pressure, bit 1 is the temperature.
        channels: u8,
    },
}

/// The decoded bytes of one read, with no judgement of the status.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decoded {
    /// The status bits of the read.
    pub status: Status,
    /// The 14-bit pressure count.
    pub raw_pressure: u16,
    /// The 11-bit temperature count.
    pub raw_temperature: u16,
    /// The pressure and the temperature that the counts give.
    pub sample: DifferentialPressure,
}

/// The pressure in pascals for a 14-bit count.
///
/// The count range of the output type maps to the pressure range of the
/// pressure type. A count outside that range extrapolates, as the part does
/// at the ends of its scale. The range is never zero, so the divisor is never
/// zero.
pub fn convert_pressure(config: &Config, counts: u16) -> f32 {
    let (min_percent, max_percent) = match config.output_type {
        OutputType::A => (0.10_f32, 0.90_f32),
        OutputType::B => (0.05_f32, 0.95_f32),
    };
    let counts_min = COUNTS_14BIT * min_percent;
    let counts_max = COUNTS_14BIT * max_percent;
    let range = config.range.psi();
    let fraction = (f32::from(counts) - counts_min) / (counts_max - counts_min);
    let psi = match config.pressure_type {
        PressureType::Differential => -range + (2.0 * range) * fraction,
        PressureType::Gauge | PressureType::Absolute => range * fraction,
        PressureType::Compound => -15.0 + (15.0 + range) * fraction,
        // The output is inversely proportional to the pressure: 0 psi at the
        // low count and minus 15 psi at the high count (data sheet page 6).
        PressureType::Vacuum => -15.0 * fraction,
    };
    psi * PSI_TO_PASCAL
}

/// The temperature in degrees Celsius for an 11-bit count.
pub fn convert_temperature(counts: u16) -> f32 {
    -50.0 + (200.0 * f32::from(counts) / COUNTS_11BIT)
}

/// Decode the four bytes of a read. The function is pure and never fails: the
/// caller decides what the status means.
pub fn decode(config: &Config, bytes: &[u8; READ_BYTES]) -> Decoded {
    let status = Status::from_bits(bytes[0] >> 6);
    let raw_pressure = (u16::from(bytes[0] & 0x3F) << 8) | u16::from(bytes[1]);
    let raw_temp = ((u16::from(bytes[2]) << 3) | u16::from(bytes[3] >> 5)) & 0x07FF;
    Decoded {
        status,
        raw_pressure,
        raw_temperature: raw_temp,
        sample: DifferentialPressure {
            pressure_pascals: convert_pressure(config, raw_pressure),
            sensor_temperature_celsius: convert_temperature(raw_temp),
        },
    }
}

/// Give the decoded bytes their meaning: status 0 is a new sample, status 2 is
/// no new sample, and status 1 or 3 is a condition.
pub fn classify(decoded: Decoded) -> Result<Option<DifferentialPressure>, Condition> {
    match decoded.status {
        Status::Normal => Ok(Some(decoded.sample)),
        Status::Stale => Ok(None),
        Status::Reserved => Err(Condition::Reserved),
        Status::Fault => Err(Condition::Fault),
    }
}

/// Give the mask of the channels of a decoded read whose count is at a limit of
/// its format: bit 0 is the pressure, bit 1 is the temperature.
pub fn saturated_channels_of(decoded: &Decoded) -> u8 {
    let pressure = saturated_channels(&[i32::from(decoded.raw_pressure)], 0, PRESSURE_FORMAT_MAX);
    let temperature = saturated_channels(
        &[i32::from(decoded.raw_temperature)],
        0,
        TEMPERATURE_FORMAT_MAX,
    );
    pressure | temperature.wrapping_shl(1)
}

/// Whether the pressure count of a decoded read is outside the output range of
/// the output type and inside the format, which is a fault and not a clipped
/// value.
fn pressure_count_fault(config: &Config, decoded: &Decoded) -> bool {
    let at_limit =
        decoded.raw_pressure == 0 || i32::from(decoded.raw_pressure) == PRESSURE_FORMAT_MAX;
    !at_limit && !count_in_output_range(config, decoded.raw_pressure)
}

/// Whether a pressure count is inside the output range of the output type.
fn count_in_output_range(config: &Config, raw_pressure: u16) -> bool {
    let (low, high) = if let OutputType::A = config.output_type {
        COUNT_RANGE_A
    } else {
        COUNT_RANGE_B
    };
    (low..=high).contains(&raw_pressure)
}

/// Whether a decoded read is inside the measuring range of the part for the
/// output type of `config`, and each value is finite.
pub fn is_in_range(config: &Config, decoded: &Decoded) -> bool {
    count_in_output_range(config, decoded.raw_pressure)
        && decoded.sample.pressure_pascals.is_finite()
        && decoded.sample.sensor_temperature_celsius.is_finite()
}

/// MS4525DO over a blocking `I2c` bus.
pub struct Ms4525do<I2C> {
    i2c: I2C,
    config: Config,
    configured: bool,
    last_condition: Option<Condition>,
}

impl<I2C: I2c> Ms4525do<I2C> {
    /// Wrap an owned bus. No bus traffic until a read or configure call.
    pub fn new(i2c: I2C, config: Config) -> Self {
        Self {
            i2c,
            config,
            configured: false,
            last_condition: None,
        }
    }

    /// Recover the bus.
    pub fn release(self) -> I2C {
        self.i2c
    }

    fn read_bytes(&mut self) -> Result<[u8; READ_BYTES], Error<I2C::Error>> {
        let mut bytes = [0u8; READ_BYTES];
        self.i2c
            .read(self.config.address, &mut bytes)
            .map_err(Error::Bus)?;
        Ok(bytes)
    }

    /// Read one sample. Status 0 gives `Some`, and status 2 gives `None`
    /// because the part has no new sample. A reserved status or a fault gives
    /// `Error::Status`. A pressure count outside the output range gives
    /// `Error::OutOfRange`, and a count at a limit of its format gives
    /// `Error::Saturated`.
    pub fn read_sample(&mut self) -> Result<Option<DifferentialPressure>, Error<I2C::Error>> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        let bytes = self.read_bytes()?;
        let decoded = decode(&self.config, &bytes);
        let sample = classify(decoded).map_err(|condition| {
            self.last_condition = Some(condition);
            Error::Status(condition)
        })?;
        self.last_condition = None;
        let Some(sample) = sample else {
            return Ok(None);
        };
        if pressure_count_fault(&self.config, &decoded) {
            return Err(Error::OutOfRange);
        }
        let channels = saturated_channels_of(&decoded);
        if channels != 0 {
            return Err(Error::Saturated { channels });
        }
        if !is_in_range(&self.config, &decoded) {
            return Err(Error::OutOfRange);
        }
        Ok(Some(sample))
    }
}

impl<I2C: I2c> Sensor for Ms4525do<I2C> {
    type Error = Error<I2C::Error>;

    /// The part has no identity register. The probe reads one sample and
    /// returns its two status bits (0 to 3). It does not judge them.
    fn probe(&mut self) -> Result<u8, Self::Error> {
        let bytes = self.read_bytes()?;
        Ok(Status::from_bits(bytes[0] >> 6).bits())
    }

    /// Wait for the start-up time of the part, then read once to prove that
    /// the part answers. The status of that read is not judged: the part
    /// can answer with a stale status before the first conversion.
    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.configured = false;
        self.last_condition = None;
        delay.delay_us(STARTUP_TIME_US);
        self.read_bytes()?;
        self.configured = true;
        Ok(())
    }
}

impl<I2C: I2c> Health for Ms4525do<I2C> {
    type Error = Error<I2C::Error>;

    /// The part holds no configuration and a read changes its state, so the
    /// check makes no bus access. It refuses a driver that is not configured,
    /// and it reports the fault or reserved status of the last read.
    fn health(&mut self) -> Result<(), Self::Error> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        match self.last_condition {
            Some(condition) => Err(Error::Status(condition)),
            None => Ok(()),
        }
    }
}

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
