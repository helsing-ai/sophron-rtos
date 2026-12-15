// @relation(SPH-LIB-DEV-023, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The AK09918C magnetometer (SPH-LIB-DEV-023).
//!
//! The driver checks the identity, resets the part, sets a continuous
//! measurement mode and decodes each sample into a [`Magnetometer`] in
//! microteslas.
//!
//! Each axis is a little-endian two's complement value of 0.15 microtesla per
//! count. [`decode`] returns the axes in the order X, Y, Z.
//!
//! The part sets the magnetic overflow bit HOFL in ST2 when the data registers
//! are not valid. [`decode`] and [`Ak09918c::read`] return
//! [`DecodeError::Overflow`] or [`Error::Overflow`] for such a sample, because
//! an overflowed sample is not a measurement. HOFL names no axis.
//!
//! # Saturation and range
//!
//! The data format of each axis is -32752 (0x8010) to 32752 (0x7FF0) in the
//! 16-bit register (data sheet 016014242-E-00, table 11.3). A count at either
//! limit can be a clipped value. [`decode`] and [`Ak09918c::read`] refuse it
//! with [`DecodeError::Saturated`] or [`Error::Saturated`], whose `channels`
//! mask names each such axis: bit 0 is X, bit 1 is Y, bit 2 is Z
//! (SPH-LIB-DEV-062). A count outside the format gives
//! [`DecodeError::OutOfRange`] or [`Error::OutOfRange`] (SPH-LIB-DEV-036), also
//! when another axis is saturated.
//!
//! [`Ak09918c::read`] reads ST1 one time. It gives `Ok(None)` when DRDY is
//! clear, and never waits for a sample. The part has no FIFO.
//!
//! Axes: the axis marking of the part is not known. The data sheet
//! 016014242-E-00 does not draw it. The driver gives the register order X, Y,
//! Z with no sign change. It rotates nothing.
//!
//! Worst-case blocking time:
//!
//! | Function | Time | Sum |
//! | --- | --- | --- |
//! | `configure` | 220 ms | reset 10 ms and 10 waits of 10 ms, then 100 ms and 10 ms for the mode |
//! | `read` | 0 ms | one ST1 read, no wait |
//! | `self_test` | 230 ms | 100 ms, 10 ms, 10 waits of 1 ms, then 100 ms and 10 ms for the restore |
//!
//! The part needs a read of ST2 at the end of each sample. [`Ak09918c::read`]
//! does it, because ST2 releases the protection of the data registers.
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes these registers only, each documented as read/write in
//! the register map of the data sheet (table 11.2):
//!
//! | Register | Address | Values |
//! | --- | --- | --- |
//! | CNTL2 | 0x31 | 0x00 power-down, 0x02, 0x04, 0x06 or 0x08 continuous mode, 0x10 self-test |
//! | CNTL3 | 0x32 | 0x01, the soft reset |
//!
//! Bits 7 to 5 of CNTL2 and bits 7 to 1 of CNTL3 are 0 (table 11.2). Each
//! value of CNTL2 is a mode code that section 11.3.8 permits. The driver does
//! not access the test registers TS1 and TS2.
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The driver applies no correction. The part has no user offset register.
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! [`Ak09918c::self_test`] runs the sequence of section 9.4.4.1: power-down,
//! self-test mode, a poll of DRDY, and a read of the data. It refuses a
//! result outside the criteria of section 9.4.4.2, X and Y from -200 to 200
//! counts and Z from -1000 to -150 counts, and a result with HOFL set, with
//! [`Error::SelfTestFailed`]. After the test it sets the mode that `configure`
//! wrote, through power-down, and reads it back, also when the test fails.
//! The data sheet names no condition of the part for the test.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! The part has no data-ready pin: its pins are VDD, VSS, SCL and SDA
//! (section 5). The DRDY bit of ST1 is the only data-ready signal, and
//! [`Ak09918c::read`] reads it.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{saturated_channels, Magnetometer, Sensor};

/// 7-bit bus address of the part.
pub const ADDRESS: u8 = 0x0C;

/// Value of the company ID register WIA1. [`Sensor::probe`] returns it when
/// WIA1 and WIA2 both match.
pub const CHIP_ID_VALUE: u8 = 0x48;
/// Value of the device ID register WIA2.
pub const DEVICE_ID_VALUE: u8 = 0x0C;

const REG_WIA1: u8 = 0x00;
const REG_WIA2: u8 = 0x01;
const REG_ST1: u8 = 0x10;
const REG_HXL: u8 = 0x11;
const REG_ST2: u8 = 0x18;
const REG_CNTL2: u8 = 0x31;
const REG_CNTL3: u8 = 0x32;

/// ST1 bit: a sample is ready.
pub const ST1_DRDY: u8 = 0x01;
/// ST1 bit: the part skipped at least one sample before the current one.
pub const ST1_DOR: u8 = 0x02;
/// ST2 bit: the magnetic sensor overflowed and the data registers are not valid.
pub const ST2_HOFL: u8 = 0x08;

const CNTL3_SRST: u8 = 0x01;
const MODE_POWER_DOWN: u8 = 0x00;
const MODE_SELF_TEST: u8 = 0x10;

// Waits of the bring-up, in milliseconds.
const RESET_WAIT_MS: u32 = 10;
const MODE_CHANGE_WAIT_MS: u32 = 100;
const MODE_START_WAIT_MS: u32 = 10;
const SELF_TEST_POLL_WAIT_MS: u32 = 1;

// Reads of a status bit before the driver gives up. Each count includes the
// first read.
const RESET_POLLS: u32 = 11;
const SELF_TEST_POLLS: u32 = 11;

const MICROTESLA_PER_COUNT: f32 = 0.15;

// Measuring range of the data registers, in counts.
const MAX_COUNT: i16 = 32752;

// Bits of CNTL2 that hold the operation mode.
const CNTL2_MODE_MASK: u8 = 0x1F;

// The limits of the data format of each axis, in counts (table 11.3).
const FORMAT_MIN: i16 = -MAX_COUNT;
const FORMAT_MAX: i16 = MAX_COUNT;

/// Continuous measurement mode of the part (register CNTL2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Continuous measurement at 10 Hz.
    Continuous10Hz,
    /// Continuous measurement at 20 Hz.
    Continuous20Hz,
    /// Continuous measurement at 50 Hz.
    Continuous50Hz,
    /// Continuous measurement at 100 Hz. This is the mode that `configure` sets.
    Continuous100Hz,
}

impl Mode {
    /// The value of register CNTL2 for this mode.
    pub const fn register_value(self) -> u8 {
        match self {
            Mode::Continuous10Hz => 0x02,
            Mode::Continuous20Hz => 0x04,
            Mode::Continuous50Hz => 0x06,
            Mode::Continuous100Hz => 0x08,
        }
    }
}

/// The reason that a sample does not decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// ST2 has the overflow bit [`ST2_HOFL`].
    Overflow,
    /// At least one axis is at a limit of the data format, -32752 or 32752.
    Saturated {
        /// One bit for each saturated axis: bit 0 is X, bit 1 is Y, bit 2 is Z.
        channels: u8,
    },
    /// A count is outside the measuring range of the part.
    OutOfRange,
}

/// The reason that an operation of the driver fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The bus failed.
    Bus(E),
    /// A status bit did not come in the allowed number of reads.
    NotReady,
    /// The soft reset bit did not clear in the allowed number of reads.
    ResetTimeout,
    /// The part reports a magnetic overflow.
    Overflow,
    /// At least one axis is at a limit of the data format, -32752 or 32752.
    Saturated {
        /// One bit for each saturated axis: bit 0 is X, bit 1 is Y, bit 2 is Z.
        channels: u8,
    },
    /// A count is outside the measuring range of the part.
    OutOfRange,
    /// WIA1 and WIA2 are not the identity of the AK09918C.
    WrongIdentity,
    /// CNTL2 does not hold the mode that the driver wrote.
    ReadBackMismatch,
    /// CNTL2 differs from the mode that `configure` wrote.
    ConfigurationLost,
    /// `health` or `self_test` ran before a successful `configure`.
    NotConfigured,
    /// The self-test result is outside the limits.
    SelfTestFailed,
}

/// Decode the six data bytes into microteslas.
///
/// `data` holds the registers HXL to HZH. `st2` is the value of register ST2
/// that the part gave after the data. A count outside -32752 to 32752 gives
/// [`DecodeError::OutOfRange`], and a count at -32752 or 32752 gives
/// [`DecodeError::Saturated`].
pub fn decode(data: &[u8; 6], st2: u8) -> Result<Magnetometer, DecodeError> {
    if st2 & ST2_HOFL != 0 {
        return Err(DecodeError::Overflow);
    }
    let axes = raw_axes(data);
    if axes.iter().any(|&counts| !count_in_range(counts)) {
        return Err(DecodeError::OutOfRange);
    }
    let channels = saturated_channels(
        &axes.map(i32::from),
        i32::from(FORMAT_MIN),
        i32::from(FORMAT_MAX),
    );
    if channels != 0 {
        return Err(DecodeError::Saturated { channels });
    }
    let [x, y, z] = axes;
    let to_microtesla = |counts: i16| f32::from(counts) * MICROTESLA_PER_COUNT;
    Ok(Magnetometer {
        magnetic_field_microtesla: [to_microtesla(x), to_microtesla(y), to_microtesla(z)],
    })
}

/// Give true if a count is inside the measuring range of the part.
const fn count_in_range(counts: i16) -> bool {
    counts >= -MAX_COUNT && counts <= MAX_COUNT
}

/// Give true if ST1 shows that the part skipped a sample.
pub const fn data_overrun(st1: u8) -> bool {
    st1 & ST1_DOR != 0
}

fn raw_axes(data: &[u8; 6]) -> [i16; 3] {
    [
        i16::from_le_bytes([data[0], data[1]]),
        i16::from_le_bytes([data[2], data[3]]),
        i16::from_le_bytes([data[4], data[5]]),
    ]
}

/// Judge the raw self-test data. The limits are in counts.
fn self_test_passes(data: &[u8; 6]) -> bool {
    let [x, y, z] = raw_axes(data);
    (-200..=200).contains(&x) && (-200..=200).contains(&y) && (-1000..=-150).contains(&z)
}

/// Reduce the two identity bytes to the one byte that [`Sensor::probe`] returns.
/// The result equals [`CHIP_ID_VALUE`] only if both bytes match.
fn identity_byte(wia1: u8, wia2: u8) -> u8 {
    if wia1 != CHIP_ID_VALUE {
        wia1
    } else if wia2 != DEVICE_ID_VALUE {
        // A mismatch must never look like a match.
        0x00
    } else {
        CHIP_ID_VALUE
    }
}

/// AK09918C over a blocking `I2c` bus.
pub struct Ak09918c<I2C> {
    i2c: I2C,
    // The mode that the last successful `set_mode` wrote and read back.
    configured_mode: Option<Mode>,
}

impl<I2C: I2c> Ak09918c<I2C> {
    /// Wrap an owned I2C bus.
    pub fn new(i2c: I2C) -> Self {
        Self {
            i2c,
            configured_mode: None,
        }
    }

    /// Recover the underlying I2C bus.
    pub fn release(self) -> I2C {
        self.i2c
    }

    /// Reset the part and wait until the part clears the reset bit.
    ///
    /// The part goes to power-down mode.
    pub fn reset<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.write_reg(REG_CNTL3, CNTL3_SRST)?;
        delay.delay_ms(RESET_WAIT_MS);
        for poll in 0..RESET_POLLS {
            if self.read_reg(REG_CNTL3)? & CNTL3_SRST == 0 {
                return Ok(());
            }
            if poll.saturating_add(1) < RESET_POLLS {
                delay.delay_ms(RESET_WAIT_MS);
            }
        }
        Err(Error::ResetTimeout)
    }

    /// Go through power-down mode, start a continuous mode and read CNTL2 back.
    ///
    /// The part needs a power-down before each mode change. The result is
    /// [`Error::ReadBackMismatch`] if CNTL2 does not hold the mode.
    pub fn set_mode<D: DelayNs>(
        &mut self,
        mode: Mode,
        delay: &mut D,
    ) -> Result<(), Error<I2C::Error>> {
        self.write_reg(REG_CNTL2, MODE_POWER_DOWN)?;
        delay.delay_ms(MODE_CHANGE_WAIT_MS);
        self.write_reg(REG_CNTL2, mode.register_value())?;
        delay.delay_ms(MODE_START_WAIT_MS);
        self.configured_mode = None;
        if self.read_mode_bits()? != mode.register_value() {
            return Err(Error::ReadBackMismatch);
        }
        self.configured_mode = Some(mode);
        Ok(())
    }

    /// Run the internal self-test, then restore the mode that `configure` wrote.
    ///
    /// The result is [`Error::NotConfigured`] before `configure`, and
    /// [`Error::SelfTestFailed`] if a raw axis is outside its limit, X and Y
    /// from -200 to 200 and Z from -1000 to -150, or if ST2 has HOFL. The
    /// function sets the mode of `configure` again after the test, also when the
    /// test fails, and gives [`Error::ReadBackMismatch`] if it does not read
    /// back.
    pub fn self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        let mode = self.configured_mode.ok_or(Error::NotConfigured)?;
        let outcome = self.run_self_test(delay);
        self.set_mode(mode, delay)?;
        outcome
    }

    // The sequence of section 9.4.4.1. The part goes to power-down by itself
    // after the measurement.
    fn run_self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.write_reg(REG_CNTL2, MODE_POWER_DOWN)?;
        delay.delay_ms(MODE_CHANGE_WAIT_MS);
        self.write_reg(REG_CNTL2, MODE_SELF_TEST)?;
        delay.delay_ms(MODE_START_WAIT_MS);
        self.wait_ready(SELF_TEST_POLLS, SELF_TEST_POLL_WAIT_MS, delay)?;
        let (data, st2) = self.read_data()?;
        let overflowed = st2 & ST2_HOFL != 0;
        if overflowed || !self_test_passes(&data) {
            return Err(Error::SelfTestFailed);
        }
        Ok(())
    }

    /// Read one sample if the part has one.
    ///
    /// The result is `Ok(None)` when DRDY in ST1 is clear. The read never
    /// waits. It reads ST2 after the data, which ends the sample. It does not
    /// read DOR, so a skipped sample is not reported.
    pub fn read(&mut self) -> Result<Option<Magnetometer>, Error<I2C::Error>> {
        if self.read_reg(REG_ST1)? & ST1_DRDY == 0 {
            return Ok(None);
        }
        let (data, st2) = self.read_data()?;
        let decoded = decode(&data, st2);
        if let Err(DecodeError::Saturated { channels }) = decoded {
            return Err(Error::Saturated { channels });
        }
        if decoded == Err(DecodeError::Overflow) {
            return Err(Error::Overflow);
        }
        let Ok(sample) = decoded else {
            return Err(Error::OutOfRange);
        };
        Ok(Some(sample))
    }

    fn read_mode_bits(&mut self) -> Result<u8, Error<I2C::Error>> {
        Ok(self.read_reg(REG_CNTL2)? & CNTL2_MODE_MASK)
    }

    fn wait_ready<D: DelayNs>(
        &mut self,
        polls: u32,
        wait_ms: u32,
        delay: &mut D,
    ) -> Result<(), Error<I2C::Error>> {
        for poll in 0..polls {
            if self.read_reg(REG_ST1)? & ST1_DRDY != 0 {
                return Ok(());
            }
            if poll.saturating_add(1) < polls {
                delay.delay_ms(wait_ms);
            }
        }
        Err(Error::NotReady)
    }

    // The ST2 read ends the sample and releases the data registers.
    fn read_data(&mut self) -> Result<([u8; 6], u8), Error<I2C::Error>> {
        let mut data = [0u8; 6];
        self.i2c
            .write_read(ADDRESS, &[REG_HXL], &mut data)
            .map_err(Error::Bus)?;
        let st2 = self.read_reg(REG_ST2)?;
        Ok((data, st2))
    }

    fn write_reg(&mut self, reg: u8, val: u8) -> Result<(), Error<I2C::Error>> {
        self.i2c.write(ADDRESS, &[reg, val]).map_err(Error::Bus)
    }

    fn read_reg(&mut self, reg: u8) -> Result<u8, Error<I2C::Error>> {
        let mut val = [0u8; 1];
        self.i2c
            .write_read(ADDRESS, &[reg], &mut val)
            .map_err(Error::Bus)?;
        Ok(val[0])
    }
}

impl<I2C: I2c> Sensor for Ak09918c<I2C> {
    type Error = Error<I2C::Error>;

    /// Read WIA1 and WIA2. The result is [`CHIP_ID_VALUE`] only if WIA1 is
    /// 0x48 and WIA2 is 0x0C. Otherwise it is WIA1 if WIA1 differs, or 0x00.
    fn probe(&mut self) -> Result<u8, Self::Error> {
        let wia1 = self.read_reg(REG_WIA1)?;
        let wia2 = self.read_reg(REG_WIA2)?;
        Ok(identity_byte(wia1, wia2))
    }

    /// Check the identity, reset the part and start continuous measurement at
    /// 100 Hz.
    ///
    /// The result is [`Error::WrongIdentity`] for another part, and
    /// [`Error::ReadBackMismatch`] if CNTL2 does not read back. The self-test
    /// is a separate method, [`Ak09918c::self_test`], that the caller runs
    /// after `configure` if it needs the test.
    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        if self.probe()? != CHIP_ID_VALUE {
            return Err(Error::WrongIdentity);
        }
        self.reset(delay)?;
        self.set_mode(Mode::Continuous100Hz, delay)
    }
}

impl<I2C: I2c> Health for Ak09918c<I2C> {
    type Error = Error<I2C::Error>;

    /// Read CNTL2 and compare it with the mode that `configure` wrote.
    ///
    /// It reads no other register. It does not read ST2, because that read
    /// ends a sample.
    fn health(&mut self) -> Result<(), Self::Error> {
        let mode = self.configured_mode.ok_or(Error::NotConfigured)?;
        if self.read_mode_bits()? != mode.register_value() {
            return Err(Error::ConfigurationLost);
        }
        Ok(())
    }
}

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
