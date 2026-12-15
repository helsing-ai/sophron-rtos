// @relation(SPH-LIB-DEV-052, SPH-LIB-DEV-064, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! LPS22HH barometer driver (I2C), from DocID030890 Rev 2.
//!
//! `configure` reads WHO_AM_I and refuses a part that is not an LPS22HH. It resets the part through
//! SWRESET of CTRL_REG2, polls the bit until the part clears it, and writes the configuration of the
//! driver:
//!
//! - I3C_DISABLE of IF_CTRL, which section 7.5 recommends on an I2C bus;
//! - LOW_NOISE_EN, while the output data rate is still zero, because section 9.7 permits a change of
//!   the bit in power-down only, and the address increment IF_ADD_INC, which is 1 at reset;
//! - DRDY of CTRL_REG3: the data-ready signal on INT_DRDY, push-pull and active high at reset
//!   (INT_H_L = 0, PP_OD = 0). The data sheet gives no pulsed mode, so the pin holds its level until a
//!   read of the output (SPH-LIB-DEV-055);
//! - 25 Hz in continuous mode with BDU, and no optional low-pass filter.
//!
//! The part can take the reset within the byte that holds SWRESET and then refuse its acknowledge.
//! The driver takes a data NACK of the reset write as the reset; the poll of SWRESET and the
//! read-back show the state of the part.
//!
//! At the end it reads back each register that it wrote and refuses a difference. The part clears
//! SWRESET, BOOT and ONE_SHOT by itself; the driver writes each as zero, so each compare covers the
//! whole register.
//!
//! `read_sample` reads STATUS, and when P_DA and T_DA are set, TEMP_OUT_L and TEMP_OUT_H, then
//! PRESS_OUT_XL to PRESS_OUT_H. Section 9.6 states that PRESS_OUT_H must be the last address read
//! for BDU to hold the bytes of one sample (SPH-LIB-DEV-035). It gives `None` when the part has no new
//! pair. It refuses a sample:
//!
//! - with a count at a limit of its format, 24 bits for the pressure and 16 bits for the
//!   temperature, with [`Error::Saturated`] (SPH-LIB-DEV-062);
//! - outside the operating range of table 3, 260 hPa to 1260 hPa and -40 °C to +85 °C, with
//!   [`Error::OutOfRange`].
//!
//! The data sheet describes no self-test, so the driver gives none (SPH-LIB-DEV-059).
//!
//! `health` reads back the registers that `configure` wrote. It writes nothing and does not wait.
//!
//! The driver writes no reference or offset register (REF_P, RPDS), and no FIFO register. It writes
//! only IF_CTRL, CTRL_REG1, CTRL_REG2 and CTRL_REG3, each with the bits that section 9 shows at zero
//! (SPH-LIB-DEV-058, SPH-LIB-DEV-063).
//!
//! Worst-case blocking time, from the delays of the driver (SPH-LIB-DEV-037):
//!
//! - `configure`: [`RESET_POLLS`] ms for the reset poll. The time of the bus transfers adds to it.
//! - `read_sample` and `health`: no delay. `read_sample` makes three bus transfers.
//!
//! The FIFO is in bypass mode at reset (section 9.9). The driver writes no FIFO register, so a read
//! gives the latest sample only.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::{Error as _, ErrorKind, I2c, NoAcknowledgeSource};

use crate::health::Health;
use crate::sensor::{Barometer, Sensor};

/// The value of the WHO_AM_I register of the LPS22HH.
pub const WHO_AM_I_VALUE: u8 = 0xB3;
/// The I2C address with SA0 high. With SA0 low the part answers at 0x5C.
pub const ADDRESS: u8 = 0x5D;

const REG_IF_CTRL: u8 = 0x0E;
const REG_WHO_AM_I: u8 = 0x0F;
const REG_CTRL_REG1: u8 = 0x10;
const REG_CTRL_REG2: u8 = 0x11;
const REG_CTRL_REG3: u8 = 0x12;
const REG_STATUS: u8 = 0x27;
const REG_PRESS_OUT_XL: u8 = 0x28;
#[cfg(test)]
const REG_PRESS_OUT_H: u8 = 0x2A;
const REG_TEMP_OUT_L: u8 = 0x2B;
#[cfg(test)]
const REG_TEMP_OUT_H: u8 = 0x2C;

/// IF_CTRL.I3C_DISABLE.
const IF_CTRL_I3C_DISABLE: u8 = 0x02;
/// IF_CTRL bits 6:5, which section 9.4 shows at zero.
const IF_CTRL_FIXED: u8 = 0x60;
/// CTRL_REG1: ODR = 25 Hz (011), bits 6:4.
const CTRL_REG1_ODR_25HZ: u8 = 0x30;
/// CTRL_REG1.ODR, bits 6:4.
#[cfg(test)]
const CTRL_REG1_ODR_MASK: u8 = 0x70;
/// CTRL_REG1.BDU.
const CTRL_REG1_BDU: u8 = 0x02;
/// CTRL_REG1 bit 7, which section 9.6 shows at zero.
const CTRL_REG1_FIXED: u8 = 0x80;
/// CTRL_REG2 bits.
const CTRL_REG2_IF_ADD_INC: u8 = 0x10;
const CTRL_REG2_SWRESET: u8 = 0x04;
const CTRL_REG2_LOW_NOISE_EN: u8 = 0x02;
/// CTRL_REG2 bit 3, which section 9.7 shows at zero.
const CTRL_REG2_FIXED: u8 = 0x08;
/// CTRL_REG3.DRDY.
const CTRL_REG3_DRDY: u8 = 0x04;
/// CTRL_REG3 bits 7:6, which section 9.8 shows at zero.
const CTRL_REG3_FIXED: u8 = 0xC0;
/// STATUS bits.
const STATUS_P_DA: u8 = 0x01;
const STATUS_T_DA: u8 = 0x02;

/// Each register that the driver writes, with the bits that DocID030890 shows at zero
/// (SPH-LIB-DEV-063).
pub const WRITTEN_REGISTERS: [(u8, u8); 4] = [
    (REG_IF_CTRL, IF_CTRL_FIXED),
    (REG_CTRL_REG1, CTRL_REG1_FIXED),
    (REG_CTRL_REG2, CTRL_REG2_FIXED),
    (REG_CTRL_REG3, CTRL_REG3_FIXED),
];

/// The configuration that `configure` writes, in the order of the writes and of the compare. The
/// low-noise mode comes before the data rate, while the part is in power-down.
const CONFIGURATION: [(u8, u8); 4] = [
    (REG_IF_CTRL, IF_CTRL_I3C_DISABLE),
    (REG_CTRL_REG2, CTRL_REG2_IF_ADD_INC | CTRL_REG2_LOW_NOISE_EN),
    (REG_CTRL_REG3, CTRL_REG3_DRDY),
    (REG_CTRL_REG1, CTRL_REG1_ODR_25HZ | CTRL_REG1_BDU),
];

/// The reads of CTRL_REG2, 1 ms apart, before the reset poll gives up. DocID030890 gives no time
/// for the software reset.
pub const RESET_POLLS: u32 = 50;

/// The counts for each hectopascal (table 3).
const PRESSURE_COUNTS_PER_HPA: f32 = 4096.0;
/// Pascals for each hectopascal.
const PA_PER_HPA: f32 = 100.0;
/// The counts for each degree Celsius (table 3).
const TEMP_COUNTS_PER_C: f32 = 100.0;
/// The operating pressure range of the part, in counts: 260 hPa to 1260 hPa (table 3).
const PRESSURE_MIN_COUNTS: i32 = 260 * 4096;
const PRESSURE_MAX_COUNTS: i32 = 1260 * 4096;
/// The operating temperature range of the part, in counts: -40 °C to +85 °C (table 3).
const TEMP_MIN_COUNTS: i16 = -4000;
const TEMP_MAX_COUNTS: i16 = 8500;
/// The limits of the 24-bit two's complement format of the pressure.
const PRESSURE_FORMAT_MAX: i32 = 0x7F_FFFF;
const PRESSURE_FORMAT_MIN: i32 = -0x80_0000;

/// A register that differs from the written value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Difference {
    register: u8,
    expected: u8,
    found: u8,
}

/// The failure of an LPS22HH operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The I2C bus failed.
    Bus(E),
    /// WHO_AM_I holds a value other than [`WHO_AM_I_VALUE`].
    WrongIdentity {
        /// The value that the part gave.
        found: u8,
    },
    /// SWRESET stayed set for each read of the reset poll.
    ResetTimeout,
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
    /// `read_sample` or `health` ran before a call of `configure` succeeded.
    NotConfigured,
    /// A count is at a limit of its format. Bit 0 is the pressure and bit 1 the temperature.
    Saturated {
        /// The saturated channels.
        channels: u8,
    },
    /// The pressure or the temperature is outside the operating range of the part.
    OutOfRange,
}

/// The counts of one sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    /// The pressure, a 24-bit two's complement count.
    pub pressure: i32,
    /// The temperature.
    pub temperature: i16,
}

/// Gives the counts of the two temperature bytes from TEMP_OUT_L and the three pressure bytes from
/// PRESS_OUT_XL, each low byte first.
pub fn counts_of(temperature: &[u8; 2], pressure: &[u8; 3]) -> Counts {
    let [p0, p1, p2] = *pressure;
    Counts {
        pressure: i32::from_le_bytes([p0, p1, p2, 0]).wrapping_shl(8) >> 8,
        temperature: i16::from_le_bytes(*temperature),
    }
}

/// Gives the bits of the channels with a count at a limit of its format: bit 0 for the pressure,
/// bit 1 for the temperature.
pub fn saturated_channels(counts: &Counts) -> u8 {
    let pressure = counts.pressure == PRESSURE_FORMAT_MAX || counts.pressure == PRESSURE_FORMAT_MIN;
    let temperature = counts.temperature == i16::MAX || counts.temperature == i16::MIN;
    u8::from(pressure) | u8::from(temperature) << 1
}

/// Tells whether both values are inside the operating range of the part.
pub fn is_in_range(counts: &Counts) -> bool {
    (PRESSURE_MIN_COUNTS..=PRESSURE_MAX_COUNTS).contains(&counts.pressure)
        && (TEMP_MIN_COUNTS..=TEMP_MAX_COUNTS).contains(&counts.temperature)
}

/// Gives the sample of the counts, in pascals and degrees Celsius.
pub fn decode_sample(counts: &Counts) -> Barometer {
    Barometer {
        pressure_pascals: counts.pressure as f32 / PRESSURE_COUNTS_PER_HPA * PA_PER_HPA,
        sensor_temperature_celsius: f32::from(counts.temperature) / TEMP_COUNTS_PER_C,
    }
}

/// Tells whether the status byte reports a new pressure and a new temperature.
pub const fn data_ready(status: u8) -> bool {
    status & (STATUS_P_DA | STATUS_T_DA) == (STATUS_P_DA | STATUS_T_DA)
}

/// LPS22HH over a blocking `I2c` bus.
pub struct Lps22hh<I2C> {
    i2c: I2C,
    address: u8,
    configured: bool,
}

impl<I2C: I2c> Lps22hh<I2C> {
    /// Wraps an owned bus. `address` is [`ADDRESS`], or 0x5C with SA0 low. No bus traffic until a
    /// call.
    pub fn new(i2c: I2C, address: u8) -> Self {
        Self {
            i2c,
            address,
            configured: false,
        }
    }

    /// Gives the bus back.
    pub fn release(self) -> I2C {
        self.i2c
    }

    fn read_regs(&mut self, reg: u8, out: &mut [u8]) -> Result<(), Error<I2C::Error>> {
        self.i2c
            .write_read(self.address, &[reg], out)
            .map_err(Error::Bus)
    }

    fn read_reg(&mut self, reg: u8) -> Result<u8, Error<I2C::Error>> {
        let mut byte = [0u8; 1];
        self.read_regs(reg, &mut byte)?;
        let [value] = byte;
        Ok(value)
    }

    fn write_reg(&mut self, reg: u8, value: u8) -> Result<(), Error<I2C::Error>> {
        self.i2c
            .write(self.address, &[reg, value])
            .map_err(Error::Bus)
    }

    /// Resets the part and waits for SWRESET to clear. The poll ends after [`RESET_POLLS`] reads.
    fn reset<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        let written = self.write_reg(REG_CTRL_REG2, CTRL_REG2_IF_ADD_INC | CTRL_REG2_SWRESET);
        // A part that runs can take the reset within the byte that holds SWRESET and then refuse
        // its acknowledge. The poll and the read-back of the configuration show the state of the
        // part, so a refused data byte is not an error here, and each other error is.
        if let Err(Error::Bus(error)) = &written {
            if error.kind() != ErrorKind::NoAcknowledge(NoAcknowledgeSource::Data) {
                return written;
            }
        }
        for attempt in 1..=RESET_POLLS {
            if self.read_reg(REG_CTRL_REG2)? & CTRL_REG2_SWRESET == 0 {
                return Ok(());
            }
            if attempt < RESET_POLLS {
                delay.delay_ms(1);
            }
        }
        Err(Error::ResetTimeout)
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

    /// Reads one sample, or `None` when the part has no new pressure and temperature pair. It gives
    /// [`Error::NotConfigured`], with no bus access, until a call of `configure` succeeds
    /// (SPH-LIB-DEV-064).
    pub fn read_sample(&mut self) -> Result<Option<Barometer>, Error<I2C::Error>> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        if !data_ready(self.read_reg(REG_STATUS)?) {
            return Ok(None);
        }
        let mut temperature = [0u8; 2];
        self.read_regs(REG_TEMP_OUT_L, &mut temperature)?;
        let mut pressure = [0u8; 3];
        self.read_regs(REG_PRESS_OUT_XL, &mut pressure)?;
        let counts = counts_of(&temperature, &pressure);
        let channels = saturated_channels(&counts);
        if channels != 0 {
            return Err(Error::Saturated { channels });
        }
        if !is_in_range(&counts) {
            return Err(Error::OutOfRange);
        }
        Ok(Some(decode_sample(&counts)))
    }
}

impl<I2C: I2c> Sensor for Lps22hh<I2C> {
    type Error = Error<I2C::Error>;

    fn probe(&mut self) -> Result<u8, Self::Error> {
        self.read_reg(REG_WHO_AM_I)
    }

    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.configured = false;
        let found = self.read_reg(REG_WHO_AM_I)?;
        if found != WHO_AM_I_VALUE {
            return Err(Error::WrongIdentity { found });
        }
        self.reset(delay)?;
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
        self.configured = true;
        Ok(())
    }
}

impl<I2C: I2c> Health for Lps22hh<I2C> {
    type Error = Error<I2C::Error>;

    fn health(&mut self) -> Result<(), Self::Error> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        let Some(Difference {
            register,
            expected,
            found,
        }) = self.find_difference()?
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
