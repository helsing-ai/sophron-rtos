// @relation(SPH-LIB-DEV-024, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The MEMSIC MMC5616WA magnetometer (SPH-LIB-DEV-024).
//!
//! [`Sensor::configure`] checks the product identification, resets the part, writes the bandwidth,
//! runs one SET and one RESET pulse and starts continuous measurement. It then reads back `CTRL1`,
//! `ODR` and `CTRL2`. `CTRL0` is not compared: the part clears its pulse, trigger and
//! `Cmm_freq_en` bits by itself. [`Health::health`] reads the same three registers and compares
//! them with the values that `configure` wrote.
//!
//! [`Mmc5616wa::read`] makes one read of `STATUS1`. It gives `Ok(None)` when `Meas_m_done` is clear,
//! and otherwise reads the nine data bytes in one burst and gives a [`Magnetometer`] in
//! microteslas. The burst gives the bytes of one sample (SPH-LIB-DEV-035).
//!
//! Each axis is a 20-bit unsigned value that is centred on [`MIDPOINT`]. The pure functions
//! [`assemble_raw`], [`centred_counts`], [`counts_to_microtesla`], [`decode`], [`is_in_range`],
//! [`saturated_axes`] and [`range_fault`] have no bus access.
//! [`Mmc5616wa::read_temperature`] gives the die temperature as a [`Temperature`].
//!
//! # Range and saturation
//!
//! The format of each axis is 0 to 0xF_FFFF (data sheet v1.7, page 10). A raw value at either
//! limit can be a clipped value. [`Mmc5616wa::read`] refuses such a sample with
//! [`Error::Saturated`], whose `channels` mask names each such axis: bit 0 is X, bit 1 is Y,
//! bit 2 is Z (SPH-LIB-DEV-062). It refuses a sample that is not finite or is outside the field
//! range of the part, 30 G ([`FIELD_RANGE_MICROTESLA`], page 1), on an axis that is not saturated,
//! with [`Error::OutOfRange`] (SPH-LIB-DEV-036). A range fault wins over a saturation of another
//! axis.
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes these registers only. The data sheet documents each as Read/Write or
//! Write-only (pages 12 to 15):
//!
//! | Register | Address | Values |
//! | --- | --- | --- |
//! | ODR | 0x1A | The `odr` of the [`Config`] |
//! | Internal control 0 | 0x1B | `Do Set`, `Do Reset`, `Auto_SR_en`, `Take_meas_M`, `Take_meas_T`, `Auto_st_en` and `Cmm_freq_en` |
//! | Internal control 1 | 0x1C | `Sw_reset`, then the bandwidth |
//! | Internal control 2 | 0x1D | 0x00, or `Cmm_en` and `hpower` |
//! | ST_X_TH, ST_Y_TH, ST_Z_TH | 0x1E to 0x20 | The self-test thresholds, during `self_test` only |
//!
//! `Start_MDT` (bit 2 of internal control 0), `INT_meas_done_en` and `INT_mdt_en` (bits 6 and 5
//! of internal control 2) are for factory use only, and the driver writes them as 0. The driver
//! reads the factory self-test values ST_X to ST_Z (0x27 to 0x29) and never writes them.
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The driver keeps no offset and applies no correction. The automatic SET/RESET of the part
//! (`Auto_SR_en`), which removes the bridge offset in the part, is on.
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! [`Mmc5616wa::self_test`] runs the self-test of the data sheet (page 19). It leaves continuous
//! mode, reads the factory self-test values ST_X, ST_Y and ST_Z, writes 80 % of each as the
//! threshold of its axis, and writes `Take_meas_M` and `Auto_st_en`. The part clears both bits at
//! the end of the operation (page 13), and the driver polls internal control 0 for that. The part
//! compares the output change of each axis with its threshold and sets `Sat_sensor` in `STATUS1`
//! when an axis fails. The function gives [`Error::SelfTestFailed`] when `Sat_sensor` is set. It
//! then starts continuous mode again and reads back the configuration of `configure`, also when
//! the test fails. The data sheet names no condition of the part for the test.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! The part has no interrupt pin: its pins are VSA, SCL, VDD and SDA (page 6). Its data-ready
//! interrupt is an in-band interrupt of I3C only (page 1). The driver uses I2C and reads
//! `Meas_m_done`.
//!
//! # Blocking time
//!
//! The figures are the waits that the driver takes from the `delay`. The bus transfers come on top.
//!
//! | Function | Worst case | Sum |
//! | --- | --- | --- |
//! | `configure` | 52 ms | 20 + 10 + (1 + 10) + (1 + 10) |
//! | `read` | 0 ms | One status read and one burst read, no wait |
//! | `health` | 0 ms | Three register reads, no wait |
//! | `self_test` | 204 ms | 5 + 199 poll |
//! | `read_temperature` | 195 ms | 5 + 19 x 10 |
//!
//! The driver does not enable the FIFO of the part. Continuous mode keeps only the newest sample,
//! and a late read gives that sample.
//!
//! # Axes
//!
//! The drawing on page 27 of the data sheet (v1.7) shows the axes of the part. X and Y lie in the
//! plane of the top face, and Z points out of the top face. The output code rises with the field
//! along each arrow. The driver rotates nothing: the order is X, Y, Z of the part, with the sign of
//! the output code.

use core::num::NonZeroU8;

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{saturated_channels, Magnetometer, Sensor, Temperature};

/// 7-bit bus address of the part.
pub const ADDRESS: u8 = 0x30;

/// Value of the product identification register. [`Sensor::probe`] returns the register value.
pub const CHIP_ID_VALUE: u8 = 0x11;

/// The 20-bit value of a zero field.
pub const MIDPOINT: i32 = 524_288;

/// The field of one count, in microteslas (0.0625 mG).
pub const MICROTESLA_PER_COUNT: f32 = 6.25e-3;

/// The measuring range of each axis, in microteslas: plus and minus 30 G.
pub const FIELD_RANGE_MICROTESLA: f32 = 3_000.0;

/// The highest raw value of an axis, the upper limit of the 20-bit format.
pub const RAW_MAX: i32 = 0xF_FFFF;

const REG_XOUT0: u8 = 0x00;
const REG_TOUT: u8 = 0x09;
const REG_STATUS1: u8 = 0x18;
const REG_ODR: u8 = 0x1A;
const REG_CTRL0: u8 = 0x1B;
const REG_CTRL1: u8 = 0x1C;
const REG_CTRL2: u8 = 0x1D;
const REG_ST_X_TH: u8 = 0x1E;
const REG_ST_X: u8 = 0x27;
const REG_PRODUCT_ID: u8 = 0x39;

const STATUS1_SAT_SENSOR: u8 = 0x20;
const STATUS1_MEAS_M_DONE: u8 = 0x40;
const STATUS1_MEAS_T_DONE: u8 = 0x80;

// The bits of internal control 0 (data sheet v1.7, page 13).
const CTRL0_TAKE_MEAS_M: u8 = 0x01;
const CTRL0_TAKE_MEAS_T: u8 = 0x02;
const CTRL0_DO_SET: u8 = 0x08;
const CTRL0_DO_RESET: u8 = 0x10;
const CTRL0_AUTO_SR_EN: u8 = 0x20;
const CTRL0_AUTO_ST_EN: u8 = 0x40;
const CTRL0_CMM_FREQ_EN: u8 = 0x80;

// The bit of each axis in the mask of a saturated sample.
const AXIS_X_BIT: u8 = 0x01;
const AXIS_Y_BIT: u8 = 0x02;
const AXIS_Z_BIT: u8 = 0x04;

// The threshold of the self-test is 80 % of the factory value (page 19): four fifths.
const SELF_TEST_THRESHOLD_NUMERATOR: u16 = 4;
const SELF_TEST_THRESHOLD_DENOMINATOR: u16 = 5;
const CTRL1_SW_RESET: u8 = 0x80;
const CTRL2_CMM_EN: u8 = 0x10;
const CTRL2_HPOWER: u8 = 0x80;
const CTRL2_CONTINUOUS: u8 = CTRL2_CMM_EN | CTRL2_HPOWER;

// The part holds all 20 bits of an axis in three registers.
const BURST_LEN: usize = 9;

// Waits of the bring-up, in milliseconds.
const RESET_WAIT_MS: u32 = 20;
const POST_RESET_WAIT_MS: u32 = 10;
const PULSE_WAIT_MS: u32 = 1;
const POST_PULSE_WAIT_MS: u32 = 10;

// The wait after the part leaves continuous mode, in milliseconds.
const MODE_WAIT_MS: u32 = 5;

// Polls of internal control 0 before the self-test gives up, and the wait between two polls.
const SELF_TEST_POLLS: u32 = 200;
const SELF_TEST_POLL_WAIT_MS: u32 = 1;

// Status polls before a temperature read gives up, and the wait between two polls.
const TEMPERATURE_POLLS: u32 = 20;
const TEMPERATURE_POLL_WAIT_MS: u32 = 10;

const TEMPERATURE_C_PER_COUNT: f32 = 0.8;
const TEMPERATURE_ZERO_C: f32 = -75.0;

/// Measurement bandwidth. It selects the length of the decimation filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Bandwidth {
    /// Measurement time 6.6 ms, the most precise setting.
    #[default]
    Bw00,
    /// Measurement time 3.5 ms.
    Bw01,
    /// Measurement time 2.0 ms.
    Bw10,
    /// Measurement time 1.2 ms, the fastest setting.
    Bw11,
}

impl Bandwidth {
    /// The value of control register 1 for this bandwidth.
    pub const fn register_value(self) -> u8 {
        match self {
            Bandwidth::Bw00 => 0x00,
            Bandwidth::Bw01 => 0x01,
            Bandwidth::Bw10 => 0x02,
            Bandwidth::Bw11 => 0x03,
        }
    }
}

/// The settings that [`Sensor::configure`] writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// Measurement bandwidth.
    pub bandwidth: Bandwidth,
    /// Continuous-mode output data rate register. The value zero would leave the part out of
    /// continuous mode, so the type excludes it.
    pub odr: NonZeroU8,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bandwidth: Bandwidth::Bw00,
            odr: NonZeroU8::MAX,
        }
    }
}

/// The reason that a call of the driver gives no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The bus failed.
    Bus(E),
    /// The product identification register holds a value that is not [`CHIP_ID_VALUE`].
    WrongIdentity {
        /// The value that the part gave.
        found: u8,
    },
    /// A register of the part does not hold the value that `configure` wrote.
    ReadBack {
        /// The address of the register.
        register: u8,
        /// The value that `configure` wrote.
        wrote: u8,
        /// The value that the part gave.
        read: u8,
    },
    /// A register of the part no longer holds the value that `configure` wrote.
    ConfigurationLost {
        /// The address of the register.
        register: u8,
        /// The value that `configure` wrote.
        wrote: u8,
        /// The value that the part gave.
        read: u8,
    },
    /// `health` or `self_test` ran before `configure` wrote a configuration.
    NotConfigured,
    /// A sample is not finite or is outside [`FIELD_RANGE_MICROTESLA`] on an axis that is not
    /// saturated.
    OutOfRange,
    /// At least one axis is at a limit of the 20-bit format, 0 or [`RAW_MAX`].
    Saturated {
        /// One bit for each saturated axis: bit 0 is X, bit 1 is Y, bit 2 is Z.
        channels: u8,
    },
    /// The part did not set or clear a status bit in the allowed number of polls.
    NotReady,
    /// The part set `Sat_sensor`: an axis of the self-test is below its threshold.
    SelfTestFailed,
}

/// The values that `configure` wrote to the registers that the part keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Written {
    ctrl1: u8,
    odr: u8,
    ctrl2: u8,
}

/// Assemble the 20-bit unsigned value of one axis from its three register bytes.
///
/// `high` holds bits 19:12, `mid` holds bits 11:4, and bits 7:4 of `low` hold bits 3:0. The
/// result is in `0..=0xF_FFFF`.
pub fn assemble_raw(high: u8, mid: u8, low: u8) -> i32 {
    (i32::from(high) << 12) | (i32::from(mid) << 4) | i32::from(low >> 4)
}

/// The signed count of an axis: the raw value less [`MIDPOINT`].
pub fn centred_counts(raw: i32) -> i32 {
    raw.saturating_sub(MIDPOINT)
}

/// The field in microteslas for a signed count.
pub fn counts_to_microtesla(counts: i32) -> f32 {
    counts as f32 * MICROTESLA_PER_COUNT
}

/// Give the raw 20-bit value of each axis of the nine bytes, in the order X, Y, Z.
///
/// The bytes are X, Y and Z bits 19:4 as three pairs, then the low-bit bytes of X, Y and Z.
fn raw_axes(data: &[u8; BURST_LEN]) -> [i32; 3] {
    [
        assemble_raw(data[0], data[1], data[6]),
        assemble_raw(data[2], data[3], data[7]),
        assemble_raw(data[4], data[5], data[8]),
    ]
}

/// Decode the nine bytes from register 0x00 into microteslas, in the order X, Y, Z.
///
/// The function does not check the range: [`is_in_range`] and [`range_fault`] do, and
/// [`saturated_axes`] finds a raw value at a limit of the format.
pub fn decode(data: &[u8; BURST_LEN]) -> Magnetometer {
    let [x, y, z] = raw_axes(data);
    let axis = |raw: i32| counts_to_microtesla(centred_counts(raw));
    Magnetometer {
        magnetic_field_microtesla: [axis(x), axis(y), axis(z)],
    }
}

/// Give the mask of the axes of the nine bytes whose raw value is 0 or [`RAW_MAX`]: bit 0 is X,
/// bit 1 is Y, bit 2 is Z.
pub fn saturated_axes(data: &[u8; BURST_LEN]) -> u8 {
    saturated_channels(&raw_axes(data), 0, RAW_MAX)
}

/// True if one axis is finite and inside [`FIELD_RANGE_MICROTESLA`].
fn axis_in_range(axis: f32) -> bool {
    axis.is_finite() && axis.abs() <= FIELD_RANGE_MICROTESLA
}

/// True if each axis of the sample is finite and inside [`FIELD_RANGE_MICROTESLA`].
pub fn is_in_range(sample: &Magnetometer) -> bool {
    let [x, y, z] = sample.magnetic_field_microtesla;
    axis_in_range(x) && axis_in_range(y) && axis_in_range(z)
}

/// True if an axis that is not in the `saturated` mask is not finite or is outside
/// [`FIELD_RANGE_MICROTESLA`].
pub fn range_fault(sample: &Magnetometer, saturated: u8) -> bool {
    let [x, y, z] = sample.magnetic_field_microtesla;
    let fault = |axis: f32, bit: u8| saturated & bit == 0 && !axis_in_range(axis);
    fault(x, AXIS_X_BIT) || fault(y, AXIS_Y_BIT) || fault(z, AXIS_Z_BIT)
}

/// The self-test threshold of an axis: 80 % of its factory self-test value (page 19), rounded
/// down.
pub fn self_test_threshold(factory: u8) -> u8 {
    let scaled = u16::from(factory).saturating_mul(SELF_TEST_THRESHOLD_NUMERATOR)
        / SELF_TEST_THRESHOLD_DENOMINATOR;
    u8::try_from(scaled).unwrap_or(u8::MAX)
}

/// Convert the temperature register into degrees Celsius.
pub fn decode_temperature(raw: u8) -> f32 {
    f32::from(raw) * TEMPERATURE_C_PER_COUNT + TEMPERATURE_ZERO_C
}

/// MMC5616WA over a blocking `I2c` bus.
pub struct Mmc5616wa<I2C> {
    i2c: I2C,
    config: Config,
    written: Option<Written>,
}

impl<I2C: I2c> Mmc5616wa<I2C> {
    /// Wrap an owned I2C bus with the default [`Config`].
    pub fn new(i2c: I2C) -> Self {
        Self::with_config(i2c, Config::default())
    }

    /// Wrap an owned I2C bus with the given settings.
    pub fn with_config(i2c: I2C, config: Config) -> Self {
        Self {
            i2c,
            config,
            written: None,
        }
    }

    /// Recover the underlying I2C bus.
    pub fn release(self) -> I2C {
        self.i2c
    }

    /// Run the self-test of the part, then restore the configuration of `configure`.
    ///
    /// The method gives [`Error::NotConfigured`] before `configure`, [`Error::SelfTestFailed`]
    /// when the part sets `Sat_sensor`, [`Error::NotReady`] when the part does not end the
    /// operation in the allowed polls, and [`Error::ReadBack`] when the restored configuration
    /// does not read back. The module documentation gives the procedure; the worst-case
    /// blocking time is 204 ms.
    pub fn self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        let wrote = self.written.ok_or(Error::NotConfigured)?;
        let outcome = self.run_self_test(delay);
        self.resume_continuous().map_err(Error::Bus)?;
        let read = self.read_kept().map_err(Error::Bus)?;
        if let Some((register, wrote, read)) = first_difference(&wrote, &read) {
            return Err(Error::ReadBack {
                register,
                wrote,
                read,
            });
        }
        outcome
    }

    // The procedure of the data sheet (page 19), outside continuous mode.
    fn run_self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.write_reg(REG_CTRL2, 0).map_err(Error::Bus)?;
        delay.delay_ms(MODE_WAIT_MS);
        let mut factory = [0u8; 3];
        self.i2c
            .write_read(ADDRESS, &[REG_ST_X], &mut factory)
            .map_err(Error::Bus)?;
        let [x, y, z] = factory;
        let thresholds = [
            REG_ST_X_TH,
            self_test_threshold(x),
            self_test_threshold(y),
            self_test_threshold(z),
        ];
        self.i2c.write(ADDRESS, &thresholds).map_err(Error::Bus)?;
        self.write_reg(REG_CTRL0, CTRL0_TAKE_MEAS_M | CTRL0_AUTO_ST_EN)
            .map_err(Error::Bus)?;
        self.wait_for_clear(REG_CTRL0, CTRL0_TAKE_MEAS_M | CTRL0_AUTO_ST_EN, delay)?;
        let status = self.read_reg(REG_STATUS1).map_err(Error::Bus)?;
        if status & STATUS1_SAT_SENSOR != 0 {
            return Err(Error::SelfTestFailed);
        }
        Ok(())
    }

    /// Read and decode the sample of the continuous mode, if the part has a new one.
    ///
    /// The method makes one read of `STATUS1`. It gives `Ok(None)` when `Meas_m_done` is clear, and
    /// that is not an error. Otherwise it reads the nine data bytes in one burst, which clears the
    /// bit. It refuses a sample with a saturated axis with [`Error::Saturated`], and a sample
    /// outside the range of the part with [`Error::OutOfRange`].
    pub fn read(&mut self) -> Result<Option<Magnetometer>, Error<I2C::Error>> {
        let status = self.read_reg(REG_STATUS1).map_err(Error::Bus)?;
        if status & STATUS1_MEAS_M_DONE == 0 {
            return Ok(None);
        }
        let sample = self.read_burst()?;
        Ok(Some(sample))
    }

    /// Read the die temperature.
    ///
    /// The part measures the temperature only outside continuous mode. The method leaves
    /// continuous mode, measures, and enters it again, also after a failure. It polls for the
    /// result up to 20 times and then gives [`Error::NotReady`].
    pub fn read_temperature<D: DelayNs>(
        &mut self,
        delay: &mut D,
    ) -> Result<Temperature, Error<I2C::Error>> {
        let measured = self.measure_temperature(delay);
        let resumed = self.resume_continuous();
        let value = measured?;
        resumed.map_err(Error::Bus)?;
        Ok(Temperature {
            temperature_celsius: value,
        })
    }

    fn measure_temperature<D: DelayNs>(&mut self, delay: &mut D) -> Result<f32, Error<I2C::Error>> {
        self.write_reg(REG_CTRL2, 0).map_err(Error::Bus)?;
        delay.delay_ms(MODE_WAIT_MS);
        self.read_reg(REG_STATUS1).map_err(Error::Bus)?;
        self.write_reg(REG_CTRL0, CTRL0_AUTO_SR_EN | CTRL0_TAKE_MEAS_T)
            .map_err(Error::Bus)?;
        self.wait_for(
            STATUS1_MEAS_T_DONE,
            TEMPERATURE_POLLS,
            TEMPERATURE_POLL_WAIT_MS,
            delay,
        )?;
        let raw = self.read_reg(REG_TOUT).map_err(Error::Bus)?;
        Ok(decode_temperature(raw))
    }

    fn resume_continuous(&mut self) -> Result<(), I2C::Error> {
        self.write_reg(REG_CTRL2, CTRL2_CONTINUOUS)?;
        self.write_reg(REG_CTRL0, CTRL0_AUTO_SR_EN | CTRL0_CMM_FREQ_EN)
    }

    // A SET or a RESET pulse. The part clears the bit when the pulse ends.
    fn pulse<D: DelayNs>(&mut self, bit: u8, delay: &mut D) -> Result<(), I2C::Error> {
        self.write_reg(REG_CTRL0, bit)?;
        delay.delay_ms(PULSE_WAIT_MS);
        Ok(())
    }

    // One burst gives the bytes of one sample. A range fault comes before a saturation.
    fn read_burst(&mut self) -> Result<Magnetometer, Error<I2C::Error>> {
        let mut data = [0u8; BURST_LEN];
        self.i2c
            .write_read(ADDRESS, &[REG_XOUT0], &mut data)
            .map_err(Error::Bus)?;
        let sample = decode(&data);
        let channels = saturated_axes(&data);
        if range_fault(&sample, channels) {
            return Err(Error::OutOfRange);
        }
        if channels != 0 {
            return Err(Error::Saturated { channels });
        }
        Ok(sample)
    }

    // Poll `reg` until each bit of `bits` is clear. A bus error ends the poll at once.
    fn wait_for_clear<D: DelayNs>(
        &mut self,
        reg: u8,
        bits: u8,
        delay: &mut D,
    ) -> Result<(), Error<I2C::Error>> {
        for poll in 0..SELF_TEST_POLLS {
            if self.read_reg(reg).map_err(Error::Bus)? & bits == 0 {
                return Ok(());
            }
            if poll.saturating_add(1) < SELF_TEST_POLLS {
                delay.delay_ms(SELF_TEST_POLL_WAIT_MS);
            }
        }
        Err(Error::NotReady)
    }

    // Poll the status register for `bit`. A bus error ends the poll at once.
    fn wait_for<D: DelayNs>(
        &mut self,
        bit: u8,
        polls: u32,
        wait_ms: u32,
        delay: &mut D,
    ) -> Result<(), Error<I2C::Error>> {
        for poll in 0..polls {
            let status = self.read_reg(REG_STATUS1).map_err(Error::Bus)?;
            if status & bit != 0 {
                return Ok(());
            }
            if poll.saturating_add(1) < polls {
                delay.delay_ms(wait_ms);
            }
        }
        Err(Error::NotReady)
    }

    fn write_reg(&mut self, reg: u8, val: u8) -> Result<(), I2C::Error> {
        self.i2c.write(ADDRESS, &[reg, val])
    }

    fn read_reg(&mut self, reg: u8) -> Result<u8, I2C::Error> {
        let mut val = [0u8; 1];
        self.i2c.write_read(ADDRESS, &[reg], &mut val)?;
        Ok(val[0])
    }

    // The register values that the part keeps, in the order of `Written`.
    fn read_kept(&mut self) -> Result<Written, I2C::Error> {
        Ok(Written {
            ctrl1: self.read_reg(REG_CTRL1)?,
            odr: self.read_reg(REG_ODR)?,
            ctrl2: self.read_reg(REG_CTRL2)?,
        })
    }
}

// The first register of the three that differs, as (register, wrote, read).
fn first_difference(wrote: &Written, read: &Written) -> Option<(u8, u8, u8)> {
    [
        (REG_CTRL1, wrote.ctrl1, read.ctrl1),
        (REG_ODR, wrote.odr, read.odr),
        (REG_CTRL2, wrote.ctrl2, read.ctrl2),
    ]
    .into_iter()
    .find(|(_, w, r)| w != r)
}

impl<I2C: I2c> Sensor for Mmc5616wa<I2C> {
    type Error = Error<I2C::Error>;

    /// Read the product identification register. The value of a genuine part is
    /// [`CHIP_ID_VALUE`].
    fn probe(&mut self) -> Result<u8, Self::Error> {
        self.read_reg(REG_PRODUCT_ID).map_err(Error::Bus)
    }

    /// Check the product identification, reset the part, set the bandwidth, run one SET and one
    /// RESET pulse, start continuous measurement with automatic SET/RESET and high power, and read
    /// back `CTRL1`, `ODR` and `CTRL2`.
    ///
    /// The method refuses a part with another identification with [`Error::WrongIdentity`], and a
    /// register that differs with [`Error::ReadBack`].
    ///
    /// Each wait comes from `delay`; the total is 52 ms. The caller must not call `configure`
    /// before the power-up time of the part has passed. The first sample comes one measurement
    /// period after the last write, and [`Mmc5616wa::read`] gives `None` until then.
    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.written = None;
        let found = self.probe()?;
        if found != CHIP_ID_VALUE {
            return Err(Error::WrongIdentity { found });
        }
        let wrote = Written {
            ctrl1: self.config.bandwidth.register_value(),
            odr: self.config.odr.get(),
            ctrl2: CTRL2_CONTINUOUS,
        };
        self.write_reg(REG_CTRL1, CTRL1_SW_RESET)
            .map_err(Error::Bus)?;
        delay.delay_ms(RESET_WAIT_MS);
        delay.delay_ms(POST_RESET_WAIT_MS);
        self.write_reg(REG_CTRL1, wrote.ctrl1).map_err(Error::Bus)?;
        self.write_reg(REG_CTRL0, CTRL0_AUTO_SR_EN)
            .map_err(Error::Bus)?;
        self.pulse(CTRL0_DO_SET, delay).map_err(Error::Bus)?;
        delay.delay_ms(POST_PULSE_WAIT_MS);
        self.pulse(CTRL0_DO_RESET, delay).map_err(Error::Bus)?;
        delay.delay_ms(POST_PULSE_WAIT_MS);
        self.write_reg(REG_CTRL2, 0).map_err(Error::Bus)?;
        self.write_reg(REG_ODR, wrote.odr).map_err(Error::Bus)?;
        self.write_reg(REG_CTRL0, CTRL0_AUTO_SR_EN | CTRL0_CMM_FREQ_EN)
            .map_err(Error::Bus)?;
        self.write_reg(REG_CTRL2, wrote.ctrl2).map_err(Error::Bus)?;
        let read = self.read_kept().map_err(Error::Bus)?;
        if let Some((register, wrote, read)) = first_difference(&wrote, &read) {
            return Err(Error::ReadBack {
                register,
                wrote,
                read,
            });
        }
        self.written = Some(wrote);
        Ok(())
    }
}

impl<I2C: I2c> Health for Mmc5616wa<I2C> {
    type Error = Error<I2C::Error>;

    /// Read `CTRL1`, `ODR` and `CTRL2`, and compare them with the values that
    /// [`Sensor::configure`] wrote. The method writes nothing, reads no data register and does
    /// not wait. A difference gives [`Error::ConfigurationLost`], and a call before a successful
    /// `configure` gives [`Error::NotConfigured`].
    fn health(&mut self) -> Result<(), Self::Error> {
        let wrote = self.written.ok_or(Error::NotConfigured)?;
        let read = self.read_kept().map_err(Error::Bus)?;
        match first_difference(&wrote, &read) {
            Some((register, wrote, read)) => Err(Error::ConfigurationLost {
                register,
                wrote,
                read,
            }),
            None => Ok(()),
        }
    }
}

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
