// @relation(SPH-LIB-DEV-026, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The QMC5883L magnetometer (SPH-LIB-DEV-026).
//!
//! The driver configures the part for continuous measurement at the +/-2 G range and gives each
//! sample as a [`Magnetometer`] in microteslas (SPH-LIB-DEV-040).
//!
//! # Axes
//!
//! The data registers hold the axes in the order X, Y, Z, each with the least significant byte
//! first. The axis marking of the part: not known, needs the data sheet. The copy of the data sheet
//! that the port used does not state it. The driver rotates nothing (SPH-LIB-DEV-041).
//!
//! # Blocking time (SPH-LIB-DEV-037)
//!
//! No function waits on a delay. Each function blocks only for its bus transfers. The figures
//! assume an I2C clock of 100 kHz, and 9 bit times for each byte on the wire, the address bytes
//! included, so 90 us for each byte. A faster bus gives a proportionally shorter time.
//!
//! | Function | Bytes on the wire | Worst-case blocking time |
//! | --- | --- | --- |
//! | `configure` | 4 (identity) + 3 * 3 (writes) + 6 (read-back) = 19 | 1.8 ms |
//! | `read` | 4 (status) + 9 (data) = 13 | 1.2 ms |
//! | `health` | 6 | 0.6 ms |
//!
//! The part has no FIFO.
//!
//! # Identity, configuration and health
//!
//! [`Sensor::configure`] reads the chip identity register first. It gives [`Error::WrongPart`] and
//! writes nothing if the register does not hold [`CHIP_ID_VALUE`] (SPH-LIB-DEV-031). The identity
//! is weak: a bus with no part on it can also read 0xFF. After its writes, `configure` reads back
//! the set/reset period register, control 1 and control 2, and gives
//! [`Error::ReadBackMismatch`] for a difference (SPH-LIB-DEV-032). [`Health::health`] repeats the
//! compare and gives [`Error::ConfigurationLost`] for a difference (SPH-LIB-DEV-033). A reset of
//! the part restores control 1 to zero, so `health` detects it.
//!
//! # Freshness
//!
//! [`Qmc5883l::read`] reads the status register once. It gives `Ok(None)` when the DRDY bit is
//! clear (SPH-LIB-DEV-034). The data sheet that the port used does not say whether a data read
//! clears DRDY. A read that is faster than the 100 Hz output rate can then give the same sample
//! twice.
//!
//! # Range and saturation
//!
//! The range of the configuration is +/-2 G, which is +/-24000 counts at 12000 counts per gauss.
//! The data sheet (section 9.2.1) says that an axis saturates at -32768 and 32767, the limits of
//! the 16-bit format. [`decode`] refuses a sample with an axis at either limit with
//! [`DecodeError::Saturated`], and [`Qmc5883l::read`] with [`Error::Saturated`]. The `channels`
//! mask names each such axis: bit 0 is X, bit 1 is Y, bit 2 is Z (SPH-LIB-DEV-062). The driver
//! accepts each other count of the format, because the data sheet does not state the range of a
//! valid measurement for this configuration (SPH-LIB-DEV-036). A scaled value that is not finite
//! gives [`Error::NotFinite`].
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes these registers only, each documented as read/write in the register map of
//! the data sheet (table 13):
//!
//! | Register | Address | Value |
//! | --- | --- | --- |
//! | Set/reset period | 0x0B | 0x01, the value that the data sheet recommends (section 9.2.5) |
//! | Control 1 | 0x09 | 0x09: continuous mode, 100 Hz, +/-2 G, oversampling 512 |
//! | Control 2 | 0x0A | 0x00: no soft reset, no pointer roll-over, interrupt pin on |
//!
//! Bits 5 to 1 of control 2 are read-only, and the driver writes them as zero.
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The driver applies no correction. The part compensates offset and temperature by itself in
//! continuous mode, and its gains are calibrated in the factory (section 6.2.1).
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! The data sheet describes no self-test, so the driver gives none.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! `configure` writes INT_ENB = 0 in control 2, which turns on the DRDY pin (pin 15). The pin is
//! low by default and goes high when a sample is ready. It drives both levels (table 2, VOH and
//! VOL of INT), so it is push-pull and active high. The signal is a level: it stays high until the
//! host reads a data register (pin table, section 6.2.1.3). The part has no pulse mode.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{saturated_channels, Magnetometer, Sensor};

/// 7-bit bus address of the part.
pub const ADDRESS: u8 = 0x0D;

/// Value of the chip identity register that [`Sensor::probe`] returns.
pub const CHIP_ID_VALUE: u8 = 0xFF;

/// The lowest count of the data format. An axis at this count is saturated.
pub const FORMAT_MIN: i16 = i16::MIN;

/// The highest count of the data format. An axis at this count is saturated.
pub const FORMAT_MAX: i16 = i16::MAX;

/// Counts per gauss at the +/-2 G range that `configure` sets.
pub const COUNTS_PER_GAUSS: f32 = 12_000.0;

const REG_DATA_X_LSB: u8 = 0x00;
const REG_STATUS: u8 = 0x06;
const REG_CONTROL1: u8 = 0x09;
const REG_CONTROL2: u8 = 0x0A;
const REG_SET_RESET: u8 = 0x0B;
const REG_CHIP_ID: u8 = 0x0D;

const SET_RESET_PERIOD: u8 = 0x01;
// Continuous mode 0x01, 100 Hz 0x08, range +/-2 G 0x00, oversampling 512 0x00.
const CONTROL1_CONTINUOUS_100HZ_2G_OSR512: u8 = 0x01 | 0x08;
// No soft reset, no pointer roll-over, INT_ENB clear (C++ value).
const CONTROL2_PLAIN: u8 = 0x00;
const STATUS_DRDY: u8 = 0x01;

const GAUSS_TO_MICROTESLA: f32 = 100.0;

/// The configuration that `configure` writes, in the order of the registers 0x09, 0x0A, 0x0B.
const CONFIGURATION: [u8; 3] = [
    CONTROL1_CONTINUOUS_100HZ_2G_OSR512,
    CONTROL2_PLAIN,
    SET_RESET_PERIOD,
];

/// The reason that a sample does not decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// At least one axis is at [`FORMAT_MIN`] or [`FORMAT_MAX`].
    Saturated {
        /// One bit for each saturated axis: bit 0 is X, bit 1 is Y, bit 2 is Z.
        channels: u8,
    },
    /// The scale gives a value that is not finite.
    NotFinite,
}

/// The reason that a function of the driver fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The bus failed.
    Bus(E),
    /// The chip identity register does not hold [`CHIP_ID_VALUE`].
    WrongPart,
    /// A register that `configure` wrote does not read back with the value that it wrote.
    ReadBackMismatch,
    /// A function that needs a configured part ran before `configure` succeeded.
    NotConfigured,
    /// A configuration register does not hold the value that `configure` wrote.
    ConfigurationLost,
    /// At least one axis is at [`FORMAT_MIN`] or [`FORMAT_MAX`].
    Saturated {
        /// One bit for each saturated axis: bit 0 is X, bit 1 is Y, bit 2 is Z.
        channels: u8,
    },
    /// The scale gives a value that is not finite.
    NotFinite,
}

impl<E> From<DecodeError> for Error<E> {
    fn from(error: DecodeError) -> Self {
        if let DecodeError::Saturated { channels } = error {
            return Error::Saturated { channels };
        }
        Error::NotFinite
    }
}

/// Decode the six data bytes, in the register order X, Y, Z, into microteslas.
///
/// Each axis is a little-endian two's complement value at [`COUNTS_PER_GAUSS`]. One gauss is 100
/// microteslas.
pub fn decode(data: &[u8; 6]) -> Result<Magnetometer, DecodeError> {
    let x = i16::from_le_bytes([data[0], data[1]]);
    let y = i16::from_le_bytes([data[2], data[3]]);
    let z = i16::from_le_bytes([data[4], data[5]]);
    let channels = saturated_channels(
        &[i32::from(x), i32::from(y), i32::from(z)],
        i32::from(FORMAT_MIN),
        i32::from(FORMAT_MAX),
    );
    if channels != 0 {
        return Err(DecodeError::Saturated { channels });
    }
    let to_microtesla = |counts: i16| f32::from(counts) / COUNTS_PER_GAUSS * GAUSS_TO_MICROTESLA;
    let field = [to_microtesla(x), to_microtesla(y), to_microtesla(z)];
    if !field.iter().all(|v| v.is_finite()) {
        return Err(DecodeError::NotFinite);
    }
    Ok(Magnetometer {
        magnetic_field_microtesla: field,
    })
}

/// QMC5883L over a blocking `I2c` bus.
pub struct Qmc5883l<I2C> {
    i2c: I2C,
    // True after `configure` succeeded. `health` compares against what `configure` wrote.
    configured: bool,
}

impl<I2C: I2c> Qmc5883l<I2C> {
    /// Wrap an owned I2C bus.
    pub fn new(i2c: I2C) -> Self {
        Self {
            i2c,
            configured: false,
        }
    }

    /// Recover the underlying I2C bus.
    pub fn release(self) -> I2C {
        self.i2c
    }

    /// Read the status register once. Give `Ok(None)` when the part has no new sample. Otherwise
    /// read the six data bytes and decode them.
    pub fn read(&mut self) -> Result<Option<Magnetometer>, Error<I2C::Error>> {
        let mut status = [0u8; 1];
        self.i2c
            .write_read(ADDRESS, &[REG_STATUS], &mut status)
            .map_err(Error::Bus)?;
        if status[0] & STATUS_DRDY == 0 {
            return Ok(None);
        }
        let mut data = [0u8; 6];
        self.i2c
            .write_read(ADDRESS, &[REG_DATA_X_LSB], &mut data)
            .map_err(Error::Bus)?;
        let sample = decode(&data)?;
        Ok(Some(sample))
    }

    fn write_reg(&mut self, reg: u8, val: u8) -> Result<(), I2C::Error> {
        self.i2c.write(ADDRESS, &[reg, val])
    }

    // Read control 1, control 2 and the set/reset period register in one burst.
    fn read_configuration(&mut self) -> Result<[u8; 3], I2C::Error> {
        let mut config = [0u8; 3];
        self.i2c.write_read(ADDRESS, &[REG_CONTROL1], &mut config)?;
        Ok(config)
    }
}

impl<I2C: I2c> Sensor for Qmc5883l<I2C> {
    type Error = Error<I2C::Error>;

    /// Read the chip identity register. [`Sensor::configure`] compares the result with
    /// [`CHIP_ID_VALUE`].
    fn probe(&mut self) -> Result<u8, Self::Error> {
        let mut id = [0u8; 1];
        self.i2c
            .write_read(ADDRESS, &[REG_CHIP_ID], &mut id)
            .map_err(Error::Bus)?;
        Ok(id[0])
    }

    /// Check the chip identity, start continuous measurement at 100 Hz, range +/-2 G,
    /// oversampling 512, and read back the three registers that it wrote.
    ///
    /// The function gives [`Error::WrongPart`] before any write if the identity differs. It gives
    /// [`Error::ReadBackMismatch`] if a register does not hold what it wrote. The part needs no
    /// wait, so `delay` is not used.
    fn configure<D: DelayNs>(&mut self, _delay: &mut D) -> Result<(), Self::Error> {
        self.configured = false;
        if self.probe()? != CHIP_ID_VALUE {
            return Err(Error::WrongPart);
        }
        self.write_reg(REG_SET_RESET, SET_RESET_PERIOD)
            .map_err(Error::Bus)?;
        self.write_reg(REG_CONTROL1, CONTROL1_CONTINUOUS_100HZ_2G_OSR512)
            .map_err(Error::Bus)?;
        self.write_reg(REG_CONTROL2, CONTROL2_PLAIN)
            .map_err(Error::Bus)?;
        if self.read_configuration().map_err(Error::Bus)? != CONFIGURATION {
            return Err(Error::ReadBackMismatch);
        }
        self.configured = true;
        Ok(())
    }
}

impl<I2C: I2c> Health for Qmc5883l<I2C> {
    type Error = Error<I2C::Error>;

    /// Read the three configuration registers and compare them with the values that `configure`
    /// wrote. It gives [`Error::NotConfigured`] before `configure`.
    fn health(&mut self) -> Result<(), Self::Error> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        if self.read_configuration().map_err(Error::Bus)? != CONFIGURATION {
            return Err(Error::ConfigurationLost);
        }
        Ok(())
    }
}

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
