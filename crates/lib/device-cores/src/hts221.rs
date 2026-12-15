// @relation(SPH-LIB-DEV-053, SPH-LIB-DEV-064, SPH-LIB-DEV-054, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! HTS221 humidity and temperature driver (I2C), from DocID026333 Rev 5.
//!
//! `configure` reads WHO_AM_I and refuses a part that is not an HTS221. The part has no software
//! reset: the driver sets BOOT of CTRL_REG2, which loads the trimming and the calibration registers
//! again from the memory of the part, and polls the bit until the part clears it. It then writes the
//! configuration of the driver:
//!
//! - DRDY_EN of CTRL_REG3: the data-ready signal on pin 3, push-pull and active high (section 7.5).
//!   The pin holds its level until a read of HUMIDITY_OUT_H and TEMP_OUT_H; the part has no pulsed
//!   mode (SPH-LIB-DEV-055);
//! - PD, BDU and 1 Hz in CTRL_REG1.
//!
//! AV_CONF keeps its reset value, 32 humidity and 16 temperature samples for each output. At the end
//! the driver reads back each register that it wrote and refuses a difference.
//!
//! `configure` then reads the calibration registers 0x30 to 0x3F (section 8). Each part holds its own
//! two calibration points for each quantity; the driver converts each output by linear interpolation
//! between them (SPH-LIB-DEV-054). This is the decode of the part, not a correction that the system
//! learns (SPH-LIB-DEV-058). A calibration with two equal output counts is refused.
//!
//! The I2C interface increments the register address only when bit 7 of the sub-address is set
//! (section 5.1.1). The driver sets it for each read of more than one register.
//!
//! `read_sample` reads STATUS_REG, and when H_DA and T_DA are set, the four bytes from
//! HUMIDITY_OUT_L in one burst. It gives `None` when the part has no new pair. It refuses a sample:
//!
//! - with a count at a limit of the 16-bit format, with [`Error::Saturated`] (SPH-LIB-DEV-062);
//! - with a temperature outside the operating range of -40 °C to +120 °C (table 3), with
//!   [`Error::OutOfRange`].
//!
//! It clips a humidity outside 0 %rH to 100 %rH to that range, as section 7.8 states.
//!
//! The data sheet describes no self-test, so the driver gives none (SPH-LIB-DEV-059).
//!
//! `health` reads back the registers that `configure` wrote and the calibration registers, writes
//! nothing and does not wait.
//!
//! The driver writes only CTRL_REG1, CTRL_REG2 and CTRL_REG3, each with its reserved bits at zero, the
//! value at reset. It writes no reserved register and no calibration register, which table 15
//! marks "Do not modify" (SPH-LIB-DEV-063).
//!
//! Worst-case blocking time, from the delays of the driver (SPH-LIB-DEV-037):
//!
//! - `configure`: [`BOOT_POLLS`] ms for the reboot poll. The time of the bus transfers adds to it.
//! - `read_sample` and `health`: no delay.
//!
//! The part has no FIFO.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{Hygrometer, Sensor};

/// The value of the WHO_AM_I register of the HTS221.
pub const WHO_AM_I_VALUE: u8 = 0xBC;
/// The only I2C address that the part answers on.
pub const ADDRESS: u8 = 0x5F;

const REG_WHO_AM_I: u8 = 0x0F;
#[cfg(test)]
const REG_AV_CONF: u8 = 0x10;
const REG_CTRL_REG1: u8 = 0x20;
const REG_CTRL_REG2: u8 = 0x21;
const REG_CTRL_REG3: u8 = 0x22;
const REG_STATUS: u8 = 0x27;
const REG_HUMIDITY_OUT_L: u8 = 0x28;
const REG_CALIBRATION: u8 = 0x30;

/// Bit 7 of the sub-address: the part increments the register address after each byte.
const SUB_INCREMENT: u8 = 0x80;

/// CTRL_REG1: PD (bit 7), BDU (bit 2) and ODR = 1 Hz (01).
const CTRL_REG1_ACTIVE_BDU_1HZ: u8 = 0x85;
/// CTRL_REG1 bits 6:3, reserved.
const CTRL_REG1_RESERVED: u8 = 0x78;
/// CTRL_REG2.BOOT.
const CTRL_REG2_BOOT: u8 = 0x80;
/// CTRL_REG2 bits 6:2, reserved.
const CTRL_REG2_RESERVED: u8 = 0x7C;
/// CTRL_REG3.DRDY_EN, with DRDY_H_L and PP_OD at 0: active high and push-pull.
const CTRL_REG3_DRDY_EN: u8 = 0x04;
/// CTRL_REG3 bits 5:3 and 1:0, reserved.
const CTRL_REG3_RESERVED: u8 = 0x3B;
/// STATUS_REG bits.
const STATUS_H_DA: u8 = 0x02;
const STATUS_T_DA: u8 = 0x01;

/// Each register that the driver writes, with its reserved bits (SPH-LIB-DEV-063).
pub const WRITTEN_REGISTERS: [(u8, u8); 3] = [
    (REG_CTRL_REG1, CTRL_REG1_RESERVED),
    (REG_CTRL_REG2, CTRL_REG2_RESERVED),
    (REG_CTRL_REG3, CTRL_REG3_RESERVED),
];

/// The configuration that `configure` writes, in the order of the writes and of the compare.
const CONFIGURATION: [(u8, u8); 2] = [
    (REG_CTRL_REG3, CTRL_REG3_DRDY_EN),
    (REG_CTRL_REG1, CTRL_REG1_ACTIVE_BDU_1HZ),
];

/// The length of the calibration block, 0x30 to 0x3F.
pub const CALIBRATION_BYTES: usize = 16;
/// The length of the output block, HUMIDITY_OUT_L to TEMP_OUT_H.
pub const RESULT_BYTES: usize = 4;

/// The reads of CTRL_REG2, 1 ms apart, before the reboot poll gives up. DocID026333 gives no time
/// for the reboot.
pub const BOOT_POLLS: u32 = 50;

/// The operating temperature range of the part (table 3).
const TEMP_MIN_C: f32 = -40.0;
const TEMP_MAX_C: f32 = 120.0;
/// The range to which section 7.8 clips the humidity.
const HUMIDITY_MIN_PCT: f32 = 0.0;
const HUMIDITY_MAX_PCT: f32 = 100.0;

/// A register that differs from the written value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Difference {
    register: u8,
    expected: u8,
    found: u8,
}

/// The failure of an HTS221 operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The I2C bus failed.
    Bus(E),
    /// WHO_AM_I holds a value other than [`WHO_AM_I_VALUE`].
    WrongIdentity {
        /// The value that the part gave.
        found: u8,
    },
    /// BOOT stayed set for each read of the reboot poll.
    BootTimeout,
    /// A register does not hold the value that `configure` wrote.
    ReadBack {
        /// The address of the register.
        register: u8,
        /// The value that `configure` wrote.
        expected: u8,
        /// The value that the part gave.
        found: u8,
    },
    /// A register does not hold the value that `configure` wrote, found by `health`.
    ConfigurationLost {
        /// The address of the register.
        register: u8,
        /// The value that `configure` wrote.
        expected: u8,
        /// The value that the part gave.
        found: u8,
    },
    /// The calibration has two equal output counts for one quantity.
    InvalidCalibration,
    /// The calibration registers no longer hold the values that `configure` read.
    CalibrationLost,
    /// `read_sample` or `health` ran before a call of `configure` succeeded.
    NotConfigured,
    /// A count is at a limit of its format. Bit 0 is the humidity and bit 1 the temperature.
    Saturated {
        /// The saturated channels.
        channels: u8,
    },
    /// The temperature is outside the operating range of the part.
    OutOfRange,
}

/// The two calibration points of each quantity (DocID026333 table 19).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Calibration {
    /// The humidity of the first point, in units of 0.5 %rH.
    pub h0_rh_x2: u8,
    /// The humidity of the second point, in units of 0.5 %rH.
    pub h1_rh_x2: u8,
    /// The temperature of the first point, in units of 0.125 °C, ten bits.
    pub t0_degc_x8: u16,
    /// The temperature of the second point, in units of 0.125 °C, ten bits.
    pub t1_degc_x8: u16,
    /// The humidity output count of the first point.
    pub h0_t0_out: i16,
    /// The humidity output count of the second point.
    pub h1_t0_out: i16,
    /// The temperature output count of the first point.
    pub t0_out: i16,
    /// The temperature output count of the second point.
    pub t1_out: i16,
}

/// Gives the calibration of the 16 bytes from 0x30, or `None` when the two output counts of one
/// quantity are equal. Register 0x35 holds bits 9:8 of T0 in bits 1:0 and of T1 in bits 3:2.
pub fn calibration_of(bytes: &[u8; CALIBRATION_BYTES]) -> Option<Calibration> {
    let [h0, h1, t0, t1, _, msb, h0l, h0h, _, _, h1l, h1h, t0l, t0h, t1l, t1h] = *bytes;
    let calibration = Calibration {
        h0_rh_x2: h0,
        h1_rh_x2: h1,
        t0_degc_x8: u16::from(msb & 0x03) << 8 | u16::from(t0),
        t1_degc_x8: u16::from(msb & 0x0C) << 6 | u16::from(t1),
        h0_t0_out: i16::from_le_bytes([h0l, h0h]),
        h1_t0_out: i16::from_le_bytes([h1l, h1h]),
        t0_out: i16::from_le_bytes([t0l, t0h]),
        t1_out: i16::from_le_bytes([t1l, t1h]),
    };
    if calibration.h0_t0_out == calibration.h1_t0_out || calibration.t0_out == calibration.t1_out {
        return None;
    }
    Some(calibration)
}

/// The counts of one sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    /// The humidity.
    pub humidity: i16,
    /// The temperature.
    pub temperature: i16,
}

/// Gives the counts of the four bytes from HUMIDITY_OUT_L, each low byte first.
pub fn counts_of(d: &[u8; RESULT_BYTES]) -> Counts {
    let [h0, h1, t0, t1] = *d;
    Counts {
        humidity: i16::from_le_bytes([h0, h1]),
        temperature: i16::from_le_bytes([t0, t1]),
    }
}

/// Gives the bits of the channels with a count at a limit of the 16-bit format: bit 0 for the
/// humidity, bit 1 for the temperature.
pub fn saturated_channels(counts: &Counts) -> u8 {
    let at_limit = |count: i16| count == i16::MAX || count == i16::MIN;
    u8::from(at_limit(counts.humidity)) | u8::from(at_limit(counts.temperature)) << 1
}

/// Gives the value of `count` on the line through (`count0`, `value0`) and (`count1`, `value1`).
/// The caller gives two different counts.
fn interpolate(count: i16, (count0, value0): (i16, f32), (count1, value1): (i16, f32)) -> f32 {
    let span = f32::from(count1) - f32::from(count0);
    value0 + (f32::from(count) - f32::from(count0)) * (value1 - value0) / span
}

/// Gives the sample of the counts with the calibration of the part: the temperature in degrees
/// Celsius, and the humidity in %rH clipped to 0 to 100.
pub fn decode_sample(calibration: &Calibration, counts: &Counts) -> Hygrometer {
    let t0 = f32::from(calibration.t0_degc_x8) / 8.0;
    let t1 = f32::from(calibration.t1_degc_x8) / 8.0;
    let h0 = f32::from(calibration.h0_rh_x2) / 2.0;
    let h1 = f32::from(calibration.h1_rh_x2) / 2.0;
    let temperature = interpolate(
        counts.temperature,
        (calibration.t0_out, t0),
        (calibration.t1_out, t1),
    );
    let humidity = interpolate(
        counts.humidity,
        (calibration.h0_t0_out, h0),
        (calibration.h1_t0_out, h1),
    );
    Hygrometer {
        humidity_pct: humidity.clamp(HUMIDITY_MIN_PCT, HUMIDITY_MAX_PCT),
        sensor_temperature_celsius: temperature,
    }
}

/// Tells whether the temperature of a sample is finite and inside the operating range of the part.
pub fn is_in_range(sample: &Hygrometer) -> bool {
    (TEMP_MIN_C..=TEMP_MAX_C).contains(&sample.sensor_temperature_celsius)
        && sample.humidity_pct.is_finite()
}

/// Tells whether the status byte reports a new humidity and a new temperature.
pub const fn data_ready(status: u8) -> bool {
    status & (STATUS_H_DA | STATUS_T_DA) == (STATUS_H_DA | STATUS_T_DA)
}

/// HTS221 over a blocking `I2c` bus.
pub struct Hts221<I2C> {
    i2c: I2C,
    address: u8,
    calibration: Option<([u8; CALIBRATION_BYTES], Calibration)>,
}

impl<I2C: I2c> Hts221<I2C> {
    /// Wraps an owned bus. `address` is [`ADDRESS`]. No bus traffic until a call.
    pub fn new(i2c: I2C, address: u8) -> Self {
        Self {
            i2c,
            address,
            calibration: None,
        }
    }

    /// Gives the bus back.
    pub fn release(self) -> I2C {
        self.i2c
    }

    fn read_regs(&mut self, reg: u8, out: &mut [u8]) -> Result<(), Error<I2C::Error>> {
        self.i2c
            .write_read(self.address, &[reg | SUB_INCREMENT], out)
            .map_err(Error::Bus)
    }

    fn read_reg(&mut self, reg: u8) -> Result<u8, Error<I2C::Error>> {
        let mut byte = [0u8; 1];
        self.i2c
            .write_read(self.address, &[reg], &mut byte)
            .map_err(Error::Bus)?;
        let [value] = byte;
        Ok(value)
    }

    fn write_reg(&mut self, reg: u8, value: u8) -> Result<(), Error<I2C::Error>> {
        self.i2c
            .write(self.address, &[reg, value])
            .map_err(Error::Bus)
    }

    /// Reboots the memory of the part and waits for BOOT to clear. The poll ends after
    /// [`BOOT_POLLS`] reads.
    fn reboot<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.write_reg(REG_CTRL_REG2, CTRL_REG2_BOOT)?;
        for attempt in 1..=BOOT_POLLS {
            if self.read_reg(REG_CTRL_REG2)? & CTRL_REG2_BOOT == 0 {
                return Ok(());
            }
            if attempt < BOOT_POLLS {
                delay.delay_ms(1);
            }
        }
        Err(Error::BootTimeout)
    }

    /// Reads each register of the configuration and gives the first that differs.
    fn find_difference(&mut self) -> Result<Option<Difference>, Error<I2C::Error>> {
        for (register, expected) in CONFIGURATION {
            let found = self.read_reg(register)?;
            if found != expected {
                return Ok(Some(Difference {
                    register,
                    expected,
                    found,
                }));
            }
        }
        Ok(None)
    }

    /// Reads the calibration registers.
    fn read_calibration(&mut self) -> Result<[u8; CALIBRATION_BYTES], Error<I2C::Error>> {
        let mut bytes = [0u8; CALIBRATION_BYTES];
        self.read_regs(REG_CALIBRATION, &mut bytes)?;
        Ok(bytes)
    }

    /// Reads one sample, or `None` when the part has no new humidity and temperature pair. It gives
    /// [`Error::NotConfigured`], with no bus access, until a call of `configure` succeeds
    /// (SPH-LIB-DEV-064).
    pub fn read_sample(&mut self) -> Result<Option<Hygrometer>, Error<I2C::Error>> {
        let Some((_, calibration)) = self.calibration else {
            return Err(Error::NotConfigured);
        };
        if !data_ready(self.read_reg(REG_STATUS)?) {
            return Ok(None);
        }
        let mut data = [0u8; RESULT_BYTES];
        self.read_regs(REG_HUMIDITY_OUT_L, &mut data)?;
        let counts = counts_of(&data);
        let channels = saturated_channels(&counts);
        if channels != 0 {
            return Err(Error::Saturated { channels });
        }
        let sample = decode_sample(&calibration, &counts);
        if !is_in_range(&sample) {
            return Err(Error::OutOfRange);
        }
        Ok(Some(sample))
    }
}

impl<I2C: I2c> Sensor for Hts221<I2C> {
    type Error = Error<I2C::Error>;

    fn probe(&mut self) -> Result<u8, Self::Error> {
        self.read_reg(REG_WHO_AM_I)
    }

    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.calibration = None;
        let found = self.read_reg(REG_WHO_AM_I)?;
        if found != WHO_AM_I_VALUE {
            return Err(Error::WrongIdentity { found });
        }
        self.reboot(delay)?;
        for (register, value) in CONFIGURATION {
            self.write_reg(register, value)?;
        }
        if let Some(Difference {
            register,
            expected,
            found,
        }) = self.find_difference()?
        {
            return Err(Error::ReadBack {
                register,
                expected,
                found,
            });
        }
        let bytes = self.read_calibration()?;
        let calibration = calibration_of(&bytes).ok_or(Error::InvalidCalibration)?;
        self.calibration = Some((bytes, calibration));
        Ok(())
    }
}

impl<I2C: I2c> Health for Hts221<I2C> {
    type Error = Error<I2C::Error>;

    fn health(&mut self) -> Result<(), Self::Error> {
        let Some((read, _)) = self.calibration else {
            return Err(Error::NotConfigured);
        };
        if let Some(Difference {
            register,
            expected,
            found,
        }) = self.find_difference()?
        {
            return Err(Error::ConfigurationLost {
                register,
                expected,
                found,
            });
        }
        if self.read_calibration()? != read {
            return Err(Error::CalibrationLost);
        }
        Ok(())
    }
}

#[cfg(kani)]
mod proofs;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
