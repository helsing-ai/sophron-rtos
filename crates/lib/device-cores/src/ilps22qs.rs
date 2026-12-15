// @relation(SPH-LIB-DEV-022, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! ILPS22QS barometer driver (I2C).
//!
//! `configure` reads WHO_AM_I and refuses a part that is not an ILPS22QS. It
//! then resets the part, waits for the boot flag to clear with a bounded poll,
//! and writes the data rate, the averaging, the low-pass filter and the
//! full-scale mode. At the end it reads back CTRL_REG1 and CTRL_REG2 and
//! refuses a difference. The compare of CTRL_REG2 covers bits 6 to 3 only: the
//! part changes bit 2 (SWRESET) by itself, and it is not known whether bit 7
//! and bits 1 and 0 change by themselves. This needs the data sheet.
//!
//! `read_sample` reads the status register. When both new-data bits are set,
//! it reads the two temperature bytes (0x2B, 0x2C), then the three pressure
//! bytes (0x28 to 0x2A). BDU is set, and the data sheet (DS13431, CTRL_REG2
//! note 1) states that PRESS_OUT_H (0x2A) must be the last address read for
//! BDU to work, so the pressure read comes last (SPH-LIB-DEV-035). It gives
//! `None` when the part has no new pressure and temperature pair.
//!
//! A pressure count at -2^23 or 2^23 - 1, the limits of its 24-bit format, or a
//! temperature count at -2^15 or 2^15 - 1, the limits of its 16-bit format, can
//! be a clipped value. `read_sample` refuses such a sample with
//! [`Error::Saturated`], whose `channels` mask names each such channel: bit 0
//! is the pressure, bit 1 is the temperature (SPH-LIB-DEV-062). It refuses a
//! sample that is not finite or is outside the range of the counts with
//! [`Error::OutOfRange`] (SPH-LIB-DEV-036): the pressure count is 0 to
//! 2^23 - 1, which is a refusal of the sign bit, and the temperature count is a
//! full 16-bit count. A range fault wins over a saturation of the other
//! channel.
//!
//! `health` reads CTRL_REG1 and CTRL_REG2, writes nothing and does not wait.
//! It refuses a configuration that differs from the one that `configure` wrote.
//!
//! Worst-case blocking time, from the delays of the driver:
//!
//! - `configure`: 130 ms. This is 10 ms after the reset write, 10 ms for each
//!   of the 10 waits between the 11 boot flag reads, 10 ms after the boot poll
//!   and 10 ms after the last write. The time of the bus transfers adds to it.
//! - `read_sample`: 0 ms of delay. It makes two bus transfers.
//! - `health`: 0 ms of delay. It makes two bus transfers.
//!
//! The driver writes no FIFO register and reads no FIFO. The FIFO is in bypass
//! mode at reset (FIFO_CTRL default 00h, DS13431 table 19 and table 25).
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes these registers only, each R/W in the register map of the
//! data sheet (DS13431, table 19):
//!
//! | Register | Address | Values |
//! | --- | --- | --- |
//! | CTRL_REG1 | 0x10 | 0x25: 25 Hz, 128 samples averaged |
//! | CTRL_REG2 | 0x11 | SWRESET with the other bits kept, then BDU, then BDU, EN_LPFP and LFPF_CFG with FS_MODE clear |
//!
//! Bit 7 of CTRL_REG1 is 0 (section 9.6). Bit 1 of CTRL_REG2 has no function
//! and the driver writes it as 0 (section 9.7). The driver writes no reserved
//! register, no register loaded at boot, and not RPDS, the pressure offset
//! registers.
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The driver applies no correction. It writes neither RPDS_L nor RPDS_H, the
//! user offset of the pressure output (section 9.20), nor AUTOZERO or AUTOREFP.
//! The low-pass filter of the part is a filter of the data sheet.
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! The data sheet DS13431 describes no self-test, so the driver gives none.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! The part has no interrupt pin: its pins are Vdd_IO, SCL, RES, SDA, two
//! analog inputs, CS, two grounds and VDD (DS13431, table 1). The STATUS
//! register is the only data-ready signal, and `read_sample` reads it.
//!
//! The decode of the result bytes is a pure function: the tests and the proofs
//! call it without a bus.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{saturated_channels, Barometer, Sensor};

/// Value of the WHO_AM_I register of the ILPS22QS.
pub const WHO_AM_I_VALUE: u8 = 0xB4;
/// The only I2C address that the part answers on.
pub const ADDRESS: u8 = 0x5C;

const REG_WHO_AM_I: u8 = 0x0F;
const REG_CTRL_REG1: u8 = 0x10;
const REG_CTRL_REG2: u8 = 0x11;
const REG_INT_SOURCE: u8 = 0x24;
const REG_STATUS: u8 = 0x27;
const REG_PRESS_OUT_XL: u8 = 0x28;
const REG_TEMP_OUT_L: u8 = 0x2B;

const CTRL_REG1_ODR_25HZ: u8 = 0x20;
const CTRL_REG1_AVG_128: u8 = 0x05;
const CTRL_REG2_SWRESET: u8 = 0x04;
const CTRL_REG2_BDU: u8 = 0x08;
const CTRL_REG2_EN_LPFP: u8 = 0x10;
const CTRL_REG2_LFPF_ODR9: u8 = 0x20;
const CTRL_REG2_FS_MODE: u8 = 0x40;
const INT_SOURCE_BOOT_ON: u8 = 0x80;
const STATUS_P_DA: u8 = 0x01;
const STATUS_T_DA: u8 = 0x02;

/// Length of the pressure and temperature result block.
pub const RESULT_BYTES: usize = 5;
/// Length of the pressure part of the result block.
const PRESSURE_BYTES: usize = 3;
/// Length of the temperature part of the result block.
const TEMPERATURE_BYTES: usize = 2;

/// The limits of the 24-bit pressure format, in counts.
const PRESSURE_FORMAT_MIN: i32 = -8_388_608;
const PRESSURE_FORMAT_MAX: i32 = 8_388_607;

/// Wait after the reset write, between boot flag reads, and after each
/// start-up step that the part needs time to apply.
const SETTLE_MS: u32 = 10;
/// Number of INT_SOURCE reads before the boot poll gives up.
const BOOT_POLLS: u32 = 11;

/// Counts per hectopascal in full-scale mode 1 (FS_MODE clear).
const PRESSURE_LSB_PER_HPA: f32 = 4096.0;
/// Pascals per hectopascal.
const PA_PER_HPA: f32 = 100.0;
/// Counts per degree Celsius.
const TEMP_LSB_PER_C: f32 = 100.0;
/// The largest pressure count, 2^23 - 1, in pascals.
const PRESSURE_MAX_PA: f32 = 8_388_607.0 / PRESSURE_LSB_PER_HPA * PA_PER_HPA;
/// The smallest temperature count, -2^15, in degrees Celsius.
const TEMP_MIN_C: f32 = -32_768.0 / TEMP_LSB_PER_C;
/// The largest temperature count, 2^15 - 1, in degrees Celsius.
const TEMP_MAX_C: f32 = 32_767.0 / TEMP_LSB_PER_C;

/// The bits of CTRL_REG2 that the compare covers: FS_MODE, LFPF_CFG, EN_LPFP and BDU.
const CTRL_REG2_COMPARE_MASK: u8 = 0x78;

/// A register that differs from the written value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Difference {
    register: u8,
    expected: u8,
    found: u8,
}

/// The two registers that `configure` wrote, as the part holds them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Written {
    ctrl_reg1: u8,
    ctrl_reg2: u8,
}

/// Failure of an ILPS22QS operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The I2C bus failed.
    Bus(E),
    /// BOOT_ON stayed set for the whole poll after a reset.
    BootTimeout,
    /// WHO_AM_I holds a value other than [`WHO_AM_I_VALUE`].
    WrongIdentity {
        /// The value that the part gave.
        found: u8,
    },
    /// A register does not hold the value that `configure` wrote.
    ReadBack {
        /// The address of the register.
        register: u8,
        /// The value that `configure` wrote, under the compare mask.
        expected: u8,
        /// The value that the part gave, under the compare mask.
        found: u8,
    },
    /// A register does not hold the value that `configure` wrote, found by `health`.
    ConfigurationLost {
        /// The address of the register.
        register: u8,
        /// The value that `configure` wrote, under the compare mask.
        expected: u8,
        /// The value that the part gave, under the compare mask.
        found: u8,
    },
    /// `health` ran before `configure` wrote a configuration.
    NotConfigured,
    /// The sample is not finite or is outside the range of the counts.
    OutOfRange,
    /// A count is at a limit of its format.
    Saturated {
        /// One bit for each saturated channel: bit 0 is the pressure, bit 1 is the temperature.
        channels: u8,
    },
}

/// Give the raw pressure and temperature counts of the five result bytes.
fn raw_counts(d: &[u8; RESULT_BYTES]) -> (i32, i16) {
    let raw_pressure = i32::from_le_bytes([d[0], d[1], d[2], 0]).wrapping_shl(8) >> 8;
    let raw_temp = i16::from_le_bytes([d[3], d[4]]);
    (raw_pressure, raw_temp)
}

/// Decode the five result bytes (registers 0x28 to 0x2C) into SI units.
///
/// The pressure is a 24-bit two's complement count and the temperature is a
/// 16-bit two's complement count. Both are least significant byte first.
pub fn decode_sample(d: &[u8; RESULT_BYTES]) -> Barometer {
    let (raw_pressure, raw_temp) = raw_counts(d);
    Barometer {
        pressure_pascals: raw_pressure as f32 / PRESSURE_LSB_PER_HPA * PA_PER_HPA,
        sensor_temperature_celsius: f32::from(raw_temp) / TEMP_LSB_PER_C,
    }
}

/// Give the mask of the channels of the five result bytes whose count is at a
/// limit of its format: bit 0 is the pressure, bit 1 is the temperature.
pub fn saturated_channels_of(d: &[u8; RESULT_BYTES]) -> u8 {
    let (raw_pressure, raw_temp) = raw_counts(d);
    let pressure = saturated_channels(&[raw_pressure], PRESSURE_FORMAT_MIN, PRESSURE_FORMAT_MAX);
    let temperature = saturated_channels(
        &[i32::from(raw_temp)],
        i32::from(i16::MIN),
        i32::from(i16::MAX),
    );
    pressure | temperature.wrapping_shl(1)
}

/// True when both values are finite and inside the range of the counts.
pub fn is_in_range(pressure_pascals: f32, sensor_temperature_celsius: f32) -> bool {
    pressure_pascals.is_finite()
        && sensor_temperature_celsius.is_finite()
        && (0.0..=PRESSURE_MAX_PA).contains(&pressure_pascals)
        && (TEMP_MIN_C..=TEMP_MAX_C).contains(&sensor_temperature_celsius)
}

/// True when the status byte reports a new pressure and a new temperature.
pub const fn data_ready(status: u8) -> bool {
    status & (STATUS_P_DA | STATUS_T_DA) == (STATUS_P_DA | STATUS_T_DA)
}

/// ILPS22QS over a blocking `I2c` bus.
pub struct Ilps22qs<I2C> {
    i2c: I2C,
    address: u8,
    written: Option<Written>,
}

impl<I2C: I2c> Ilps22qs<I2C> {
    /// Wrap an owned bus. `address` is [`ADDRESS`]. No bus traffic until a read
    /// or configure call.
    pub fn new(i2c: I2C, address: u8) -> Self {
        Self {
            i2c,
            address,
            written: None,
        }
    }

    /// Recover the bus.
    pub fn release(self) -> I2C {
        self.i2c
    }

    fn read_regs(&mut self, reg: u8, out: &mut [u8]) -> Result<(), Error<I2C::Error>> {
        self.i2c
            .write_read(self.address, &[reg], out)
            .map_err(Error::Bus)
    }

    fn read_reg(&mut self, reg: u8) -> Result<u8, Error<I2C::Error>> {
        let mut b = [0u8; 1];
        self.read_regs(reg, &mut b)?;
        Ok(b[0])
    }

    fn write_reg(&mut self, reg: u8, val: u8) -> Result<(), Error<I2C::Error>> {
        self.i2c
            .write(self.address, &[reg, val])
            .map_err(Error::Bus)
    }

    /// Reset the part and wait for BOOT_ON to clear. The poll ends after a
    /// bounded number of reads, so a part that never boots cannot block.
    fn reset<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        let ctrl2 = self.read_reg(REG_CTRL_REG2)?;
        self.write_reg(REG_CTRL_REG2, ctrl2 | CTRL_REG2_SWRESET)?;
        delay.delay_ms(SETTLE_MS);
        for attempt in 1..=BOOT_POLLS {
            if self.read_reg(REG_INT_SOURCE)? & INT_SOURCE_BOOT_ON == 0 {
                return Ok(());
            }
            if attempt < BOOT_POLLS {
                delay.delay_ms(SETTLE_MS);
            }
        }
        Err(Error::BootTimeout)
    }

    /// Read CTRL_REG1 and CTRL_REG2 and give the first register that differs
    /// from `written`, as a `Difference`.
    fn find_difference(
        &mut self,
        written: Written,
    ) -> Result<Option<Difference>, Error<I2C::Error>> {
        let ctrl1 = self.read_reg(REG_CTRL_REG1)?;
        if ctrl1 != written.ctrl_reg1 {
            return Ok(Some(Difference {
                register: REG_CTRL_REG1,
                expected: written.ctrl_reg1,
                found: ctrl1,
            }));
        }
        let ctrl2 = self.read_reg(REG_CTRL_REG2)? & CTRL_REG2_COMPARE_MASK;
        let expected = written.ctrl_reg2 & CTRL_REG2_COMPARE_MASK;
        if ctrl2 != expected {
            return Ok(Some(Difference {
                register: REG_CTRL_REG2,
                expected,
                found: ctrl2,
            }));
        }
        Ok(None)
    }

    /// Read one sample, or `None` when the part has no new pressure and
    /// temperature pair. It reads the temperature first and the pressure last,
    /// so that PRESS_OUT_H is the last address read. A sample that is not finite
    /// or is outside the range of the counts gives `OutOfRange`, and a count at
    /// a limit of its format gives `Saturated`.
    pub fn read_sample(&mut self) -> Result<Option<Barometer>, Error<I2C::Error>> {
        if !data_ready(self.read_reg(REG_STATUS)?) {
            return Ok(None);
        }
        let mut temperature = [0u8; TEMPERATURE_BYTES];
        self.read_regs(REG_TEMP_OUT_L, &mut temperature)?;
        let mut pressure = [0u8; PRESSURE_BYTES];
        self.read_regs(REG_PRESS_OUT_XL, &mut pressure)?;
        let [p0, p1, p2] = pressure;
        let [t0, t1] = temperature;
        let data = [p0, p1, p2, t0, t1];
        // A negative pressure count inside the format is a fault, not a clipped value.
        let (raw_pressure, _) = raw_counts(&data);
        let fault = raw_pressure < 0 && raw_pressure != PRESSURE_FORMAT_MIN;
        if fault {
            return Err(Error::OutOfRange);
        }
        let channels = saturated_channels_of(&data);
        if channels != 0 {
            return Err(Error::Saturated { channels });
        }
        let sample = decode_sample(&data);
        if !is_in_range(sample.pressure_pascals, sample.sensor_temperature_celsius) {
            return Err(Error::OutOfRange);
        }
        Ok(Some(sample))
    }
}

impl<I2C: I2c> Sensor for Ilps22qs<I2C> {
    type Error = Error<I2C::Error>;

    fn probe(&mut self) -> Result<u8, Self::Error> {
        self.read_reg(REG_WHO_AM_I)
    }

    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.written = None;
        let found = self.read_reg(REG_WHO_AM_I)?;
        if found != WHO_AM_I_VALUE {
            return Err(Error::WrongIdentity { found });
        }
        self.reset(delay)?;
        delay.delay_ms(SETTLE_MS);
        self.write_reg(REG_CTRL_REG2, CTRL_REG2_BDU)?;
        self.write_reg(REG_CTRL_REG1, CTRL_REG1_ODR_25HZ | CTRL_REG1_AVG_128)?;
        let filter = CTRL_REG2_BDU | CTRL_REG2_EN_LPFP | CTRL_REG2_LFPF_ODR9;
        self.write_reg(REG_CTRL_REG2, filter)?;
        let ctrl2 = self.read_reg(REG_CTRL_REG2)?;
        let ctrl_reg2 = ctrl2 & !CTRL_REG2_FS_MODE;
        self.write_reg(REG_CTRL_REG2, ctrl_reg2)?;
        delay.delay_ms(SETTLE_MS);
        let written = Written {
            ctrl_reg1: CTRL_REG1_ODR_25HZ | CTRL_REG1_AVG_128,
            ctrl_reg2,
        };
        if let Some(Difference {
            register,
            expected,
            found,
        }) = self.find_difference(written)?
        {
            return Err(Error::ReadBack {
                register,
                expected,
                found,
            });
        }
        self.written = Some(written);
        Ok(())
    }
}

impl<I2C: I2c> Health for Ilps22qs<I2C> {
    type Error = Error<I2C::Error>;

    fn health(&mut self) -> Result<(), Self::Error> {
        let written = self.written.ok_or(Error::NotConfigured)?;
        let Some(Difference {
            register,
            expected,
            found,
        }) = self.find_difference(written)?
        else {
            return Ok(());
        };
        Err(Error::ConfigurationLost {
            register,
            expected,
            found,
        })
    }
}

#[cfg(kani)]
mod proofs;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
