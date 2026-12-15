// @relation(SPH-LIB-DEV-020, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! ICP-10125 barometer driver (I2C).
//!
//! The part has no register map. Each access is a 16-bit command, sent high byte first, and each
//! data word that the part returns is two bytes followed by a CRC-8. The driver checks the CRC of
//! every word and returns an error, not a value, when a CRC is wrong.
//!
//! The pressure is a function of the raw pressure count, the raw temperature count and four
//! constants that the factory writes to the OTP memory. [`Icp10125::configure`] reads the
//! constants. [`unpack_otp`], [`decode_measurement`] and [`convert`] are pure, so a test or a proof
//! calls them without a bus.
//!
//! Each wait of the bring-up and of a measurement comes from the [`DelayNs`] that the caller gives
//! (SPH-LIB-DEV-014).
//!
//! # Identity and health
//!
//! [`Icp10125::configure`] reads the ID word first and refuses a part with another product ID
//! ([`Error::WrongIdentity`]). The part has no configuration register, so the driver reads nothing
//! back. [`Health::health`] reads the ID word again, with no wait. A part that gives a wrong ID, or
//! that has not been configured, fails the check ([`Error::ConfigurationLost`],
//! [`Error::NotConfigured`]). A part that does not answer gives [`Error::Bus`]. The owning task
//! calls `health` between two reads and not during a conversion.
//!
//! # Freshness
//!
//! [`Icp10125::read`] starts a conversion and waits for it. Each read is a new conversion, so each
//! sample is new, and the read returns a [`Barometer`] and not an `Option`. The call blocks for the
//! conversion time. The part has no FIFO.
//!
//! # Range
//!
//! [`Icp10125::read`] refuses a pressure outside [`PRESSURE_MIN_PA`] to [`PRESSURE_MAX_PA`], a
//! temperature outside [`TEMPERATURE_MIN_C`] to [`TEMPERATURE_MAX_C`], and a value that is not
//! finite ([`Error::OutOfRange`]). The measuring range of the part for each mode is not known and
//! needs the data sheet.
//!
//! # Saturation (SPH-LIB-DEV-062)
//!
//! The temperature count is a 16-bit unsigned value and the pressure count a 24-bit unsigned value,
//! as the words of a measurement give them. Neither count is a quantity that a zero gives as a
//! true measurement: a temperature count of 0 is -45 degrees Celsius, the lower end of the
//! conversion. [`Icp10125::read`] refuses a sample with [`Error::Saturated`] at these limits, and
//! the `channels` mask names each such channel:
//!
//! | Bit | Channel | Limits refused as a saturation |
//! | --- | --- | --- |
//! | 0 | Pressure count | 0 and 0xFFFFFF |
//! | 1 | Temperature count | 0 and 0xFFFF |
//!
//! The formats come from the C++ driver; the data sheet was not available to confirm them.
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The part has no register map. The driver sends these commands only, with the values of the C++
//! driver: read ID (0xEFC8), set OTP address (0xC595 with the address 0x0066 and its CRC), read OTP
//! (0xC7F7), soft reset (0x805D) and the four measurement commands of [`Mode`]. The data sheet was
//! not available to confirm the list.
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The driver applies no correction from samples. The four OTP constants are the factory
//! calibration of the part.
//!
//! # Self-test and data-ready (SPH-LIB-DEV-059, SPH-LIB-DEV-055)
//!
//! The data sheet was not available, so the driver gives no self-test and uses no data-ready pin.
//! The C++ driver has neither.
//!
//! # Blocking time
//!
//! - `configure` blocks for at most 10.2 ms: 0.2 ms after the reset and 10 ms after the OTP address.
//! - `read` blocks for at most 95 ms, in [`Mode::UltraLowNoise`]. The other modes block for 24, 7
//!   and 2 ms.
//! - `health` does not wait.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{saturated_channels, Barometer, Sensor};

/// Product ID that the low five bits of the second ID byte hold.
pub const PRODUCT_ID: u8 = 0x08;

/// The 7-bit bus address of the part.
pub const ADDRESS: u8 = 0x63;

const CMD_READ_ID: u16 = 0xEFC8;
const CMD_SET_ADDR: u16 = 0xC595;
const CMD_READ_OTP: u16 = 0xC7F7;
const CMD_MEAS_LP: u16 = 0x609C;
const CMD_MEAS_N: u16 = 0x6825;
const CMD_MEAS_LN: u16 = 0x70DF;
const CMD_MEAS_ULN: u16 = 0x7866;
const CMD_SOFT_RESET: u16 = 0x805D;

// The OTP address pointer (0x0066) and its CRC-8, sent after `CMD_SET_ADDR`.
const OTP_ADDRESS: [u8; 3] = [0x00, 0x66, 0x9C];

const CRC_INIT: u8 = 0xFF;
const CRC_POLY: u8 = 0x31;

const ID_MASK: u8 = 0x1F;
const RESET_WAIT_US: u32 = 200;
const OTP_SETUP_WAIT_MS: u32 = 10;

/// Number of OTP calibration constants.
pub const OTP_WORDS: usize = 4;
/// Bytes of one data word: two data bytes and a CRC-8.
pub const WORD_BYTES: usize = 3;
/// Bytes of one measurement read: three words.
pub const MEASUREMENT_BYTES: usize = 9;

// Constants of the pressure conversion.
const P_PA_CALIB: [f32; 3] = [45_000.0, 80_000.0, 105_000.0];
const LUT_LOWER: f32 = 3.5 * 1_048_576.0;
const LUT_UPPER: f32 = 11.5 * 1_048_576.0;
const QUADR_FACTOR: f32 = 1.0 / 16_777_216.0;
const OFFST_FACTOR: f32 = 2048.0;

/// Lowest pressure, in pascals, that a read accepts.
pub const PRESSURE_MIN_PA: f32 = 30_000.0;
/// Highest pressure, in pascals, that a read accepts.
pub const PRESSURE_MAX_PA: f32 = 120_000.0;
/// Lowest temperature, in degrees Celsius, that a read accepts. It is the lowest value of the
/// temperature count.
pub const TEMPERATURE_MIN_C: f32 = -45.0;
/// Highest temperature, in degrees Celsius, that a read accepts. It is the highest value of the
/// temperature count.
pub const TEMPERATURE_MAX_C: f32 = 130.0;

/// The measurement mode. A slower mode gives less noise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The low-power mode: a 2 ms conversion.
    LowPower,
    /// The normal mode: a 7 ms conversion.
    Normal,
    /// The low-noise mode: a 24 ms conversion.
    LowNoise,
    /// The ultra-low-noise mode: a 95 ms conversion.
    UltraLowNoise,
}

impl Mode {
    /// The 16-bit command that starts a measurement in this mode.
    pub const fn command(self) -> u16 {
        match self {
            Mode::LowPower => CMD_MEAS_LP,
            Mode::Normal => CMD_MEAS_N,
            Mode::LowNoise => CMD_MEAS_LN,
            Mode::UltraLowNoise => CMD_MEAS_ULN,
        }
    }

    /// The wait, in milliseconds, between the command and the read of the result.
    pub const fn conversion_ms(self) -> u32 {
        match self {
            Mode::LowPower => 2,
            Mode::Normal => 7,
            Mode::LowNoise => 24,
            Mode::UltraLowNoise => 95,
        }
    }
}

/// A data word whose CRC-8 does not match its data bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrcError;

/// Error of the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The bus failed.
    Bus(E),
    /// A word from the part had a wrong CRC-8.
    Crc,
    /// A measurement or a health check was requested before [`Icp10125::configure`] read the OTP
    /// constants.
    NotConfigured,
    /// The ID word of the part holds a product ID that the driver does not serve. The field is the
    /// product ID that the part gave.
    WrongIdentity(u8),
    /// The part did not give its product ID in a health check. The field is the value that it gave.
    ConfigurationLost(u8),
    /// A sample is outside the range of the part, or is not finite.
    OutOfRange,
    /// The OTP constants and the counts make a divisor of the pressure conversion zero, or give a
    /// pressure that is not finite.
    Conversion,
    /// A raw count is at a limit of its format.
    Saturated {
        /// One bit for each saturated channel: bit 0 is the pressure, bit 1 is the temperature.
        channels: u8,
    },
}

impl<E> From<CrcError> for Error<E> {
    fn from(_: CrcError) -> Self {
        Error::Crc
    }
}

/// The raw counts of one measurement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawCounts {
    /// 16-bit temperature count.
    pub temperature: u16,
    /// 24-bit pressure count.
    pub pressure: u32,
}

/// The CRC-8 of `data`: polynomial 0x31, initial value 0xFF, no reflection, no final XOR.
pub fn crc8(data: &[u8]) -> u8 {
    let mut crc = CRC_INIT;
    for &byte in data {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ CRC_POLY
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// Check the CRC-8 of one word and return its data bytes as a big-endian value.
pub fn check_word(word: &[u8; WORD_BYTES]) -> Result<u16, CrcError> {
    let [hi, lo, crc] = *word;
    if crc8(&[hi, lo]) == crc {
        Ok(u16::from_be_bytes([hi, lo]))
    } else {
        Err(CrcError)
    }
}

/// Unpack the four OTP words into the four calibration constants.
pub fn unpack_otp(words: &[[u8; WORD_BYTES]; OTP_WORDS]) -> Result<[u16; OTP_WORDS], CrcError> {
    let mut k = [0u16; OTP_WORDS];
    for (slot, word) in k.iter_mut().zip(words.iter()) {
        *slot = check_word(word)?;
    }
    Ok(k)
}

/// Split a measurement read into raw counts.
///
/// The words are: temperature, pressure high, pressure low. The pressure count takes the high word
/// and the first byte of the low word. The second byte of the low word is checked and dropped.
pub fn decode_measurement(raw: &[u8; MEASUREMENT_BYTES]) -> Result<RawCounts, CrcError> {
    let [t0, t1, t2, p0, p1, p2, p3, p4, p5] = *raw;
    let temperature = check_word(&[t0, t1, t2])?;
    let _ = check_word(&[p0, p1, p2])?;
    let _ = check_word(&[p3, p4, p5])?;
    let pressure = (u32::from(p0) << 16) | (u32::from(p1) << 8) | u32::from(p3);
    Ok(RawCounts {
        temperature,
        pressure,
    })
}

/// The highest pressure count, the upper limit of the 24-bit format.
const PRESSURE_FORMAT_MAX: i32 = 0x00FF_FFFF;

/// Give the mask of the raw counts at a limit of their format: bit 0 is the pressure, bit 1 is the
/// temperature.
pub fn saturated_counts(raw: RawCounts) -> u8 {
    let pressure = i32::try_from(raw.pressure).unwrap_or(i32::MAX);
    let pressure_mask = saturated_channels(&[pressure], 0, PRESSURE_FORMAT_MAX);
    let temperature_mask =
        saturated_channels(&[i32::from(raw.temperature)], 0, i32::from(u16::MAX));
    pressure_mask | temperature_mask.wrapping_shl(1)
}

/// Temperature in degrees Celsius from the raw temperature count.
pub fn temperature_c(raw_t: u16) -> f32 {
    -45.0 + 175.0 * f32::from(raw_t) / 65_536.0
}

/// Pressure in pascals from the raw counts and the OTP constants.
///
/// Three points of the pressure curve (`P_PA_CALIB`) fix the curve for the die temperature. A
/// corrupt OTP word can make a divisor zero, so the function gives `None` for a zero divisor and
/// for a result that is not finite.
pub fn pressure_pa(raw: RawCounts, k: &[u16; OTP_WORDS]) -> Option<f32> {
    let [k0, k1, k2, k3] = k.map(f32::from);
    let [p0, p1, p2] = P_PA_CALIB;
    let t = f32::from(raw.temperature) - 32_768.0;
    let tt = t * t;
    let s1 = LUT_LOWER + (k0 * tt) * QUADR_FACTOR;
    let s2 = OFFST_FACTOR * k3 + (k1 * tt) * QUADR_FACTOR;
    let s3 = LUT_UPPER + (k2 * tt) * QUADR_FACTOR;

    let c = divide(
        s1 * s2 * (p0 - p1) + s2 * s3 * (p1 - p2) + s3 * s1 * (p2 - p0),
        s3 * (p0 - p1) + s1 * (p1 - p2) + s2 * (p2 - p0),
    )?;
    let a = divide(p0 * s1 - p1 * s2 - (p1 - p0) * c, s1 - s2)?;
    let b = (p0 - a) * (s1 + c);
    // The pressure count has 24 bits, so the conversion to f32 is exact.
    let pressure = a + divide(b, c + raw.pressure as f32)?;
    pressure.is_finite().then_some(pressure)
}

/// `n / d`, or `None` when `d` is zero or the quotient is not finite.
fn divide(n: f32, d: f32) -> Option<f32> {
    if d == 0.0 {
        return None;
    }
    let q = n / d;
    q.is_finite().then_some(q)
}

/// Convert raw counts to a [`Barometer`], or `None` when the pressure conversion has no finite
/// result (see [`pressure_pa`]).
pub fn convert(raw: RawCounts, k: &[u16; OTP_WORDS]) -> Option<Barometer> {
    Some(Barometer {
        pressure_pascals: pressure_pa(raw, k)?,
        sensor_temperature_celsius: temperature_c(raw.temperature),
    })
}

/// True when the pressure and the temperature are finite and inside the accepted range.
pub fn in_range(pressure_pascals: f32, temperature_celsius: f32) -> bool {
    (PRESSURE_MIN_PA..=PRESSURE_MAX_PA).contains(&pressure_pascals)
        && (TEMPERATURE_MIN_C..=TEMPERATURE_MAX_C).contains(&temperature_celsius)
}

/// The ICP-10125 over a blocking `I2c` bus.
pub struct Icp10125<I2C> {
    i2c: I2C,
    constants: Option<[u16; OTP_WORDS]>,
    mode: Mode,
}

impl<I2C: I2c> Icp10125<I2C> {
    /// Wrap an owned I2C bus. No bus traffic until a probe, configure or read call. The mode is
    /// [`Mode::Normal`].
    pub fn new(i2c: I2C) -> Self {
        Self {
            i2c,
            constants: None,
            mode: Mode::Normal,
        }
    }

    /// Recover the underlying I2C bus.
    pub fn release(self) -> I2C {
        self.i2c
    }

    /// Select the measurement mode of the following reads.
    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
    }

    /// The OTP constants, once [`Icp10125::configure`] has read them.
    pub fn constants(&self) -> Option<[u16; OTP_WORDS]> {
        self.constants
    }

    fn send_command(&mut self, command: u16) -> Result<(), Error<I2C::Error>> {
        self.i2c
            .write(ADDRESS, &command.to_be_bytes())
            .map_err(Error::Bus)
    }

    fn read_word(&mut self, command: u16) -> Result<[u8; WORD_BYTES], Error<I2C::Error>> {
        self.send_command(command)?;
        let mut word = [0u8; WORD_BYTES];
        self.i2c.read(ADDRESS, &mut word).map_err(Error::Bus)?;
        Ok(word)
    }

    /// Start one measurement in the selected mode, wait for the conversion, and read the result.
    /// Each call is a new conversion, so the sample is always new.
    pub fn read<D: DelayNs>(&mut self, delay: &mut D) -> Result<Barometer, Error<I2C::Error>> {
        let constants = self.constants.ok_or(Error::NotConfigured)?;
        self.send_command(self.mode.command())?;
        delay.delay_ms(self.mode.conversion_ms());
        let mut raw = [0u8; MEASUREMENT_BYTES];
        self.i2c.read(ADDRESS, &mut raw).map_err(Error::Bus)?;
        let counts = decode_measurement(&raw)?;
        let channels = saturated_counts(counts);
        if channels != 0 {
            return Err(Error::Saturated { channels });
        }
        let sample = convert(counts, &constants).ok_or(Error::Conversion)?;
        if in_range(sample.pressure_pascals, sample.sensor_temperature_celsius) {
            Ok(sample)
        } else {
            Err(Error::OutOfRange)
        }
    }

    fn load_otp<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        let [a, b] = CMD_SET_ADDR.to_be_bytes();
        let [c, d, e] = OTP_ADDRESS;
        self.i2c
            .write(ADDRESS, &[a, b, c, d, e])
            .map_err(Error::Bus)?;
        delay.delay_ms(OTP_SETUP_WAIT_MS);
        let mut k = [0u16; OTP_WORDS];
        for slot in k.iter_mut() {
            // Check each word as it arrives, so a bad word stops the sequence at once.
            *slot = check_word(&self.read_word(CMD_READ_OTP)?)?;
        }
        self.constants = Some(k);
        Ok(())
    }
}

impl<I2C: I2c> Sensor for Icp10125<I2C> {
    type Error = Error<I2C::Error>;

    /// Read the ID word and return the low five bits of its second byte. The part gives
    /// [`PRODUCT_ID`].
    fn probe(&mut self) -> Result<u8, Self::Error> {
        let word = self.read_word(CMD_READ_ID)?;
        check_word(&word)?;
        let [_, lo, _] = word;
        Ok(lo & ID_MASK)
    }

    /// Check the identity, reset the part, then read and check the four OTP constants. The part
    /// has no configuration register, so nothing is read back.
    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.constants = None;
        let id = self.probe()?;
        if id != PRODUCT_ID {
            return Err(Error::WrongIdentity(id));
        }
        self.send_command(CMD_SOFT_RESET)?;
        delay.delay_us(RESET_WAIT_US);
        self.load_otp(delay)
    }
}

impl<I2C: I2c> Health for Icp10125<I2C> {
    type Error = Error<I2C::Error>;

    /// Read the ID word and check that the part still gives [`PRODUCT_ID`] after a configuration.
    /// The part has no configuration register, so the ID word is the only evidence that the part
    /// answers.
    fn health(&mut self) -> Result<(), Self::Error> {
        if self.constants.is_none() {
            return Err(Error::NotConfigured);
        }
        let id = self.probe()?;
        if id == PRODUCT_ID {
            Ok(())
        } else {
            Err(Error::ConfigurationLost(id))
        }
    }
}

#[cfg(kani)]
mod proofs;
#[cfg(test)]
mod tests;
