// @relation(SPH-LIB-DEV-012, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! BMM350 magnetometer driver (I2C).
//!
//! Two device quirks shape the protocol. First, every register read returns two leading dummy
//! bytes, so a read of N registers requests N+2 bytes and discards the first two (data sheet
//! BST-BMM350-DS001-27, section 9.2.3). Second, the part only measures after a soft reset followed
//! by a magnetic reset (bit reset, then flux-guide reset) and a change to normal mode. Each wait
//! comes from the [`DelayNs`] that the caller gives (SPH-LIB-DEV-014).
//!
//! The reported field is in microtesla with the factory OTP trim applied: the offset,
//! sensitivity, temperature and cross-axis coefficients of each part, by the formulas of the Bosch
//! SensorAPI v1.10.0. The data sheet requires this compensation (section 5.2).
//!
//! # Identity, read-back and health
//!
//! [`Sensor::probe`] reads CHIP_ID at each address from 0x14 to 0x17, and keeps the first address
//! that gives 0x33. [`Sensor::configure`] reads CHIP_ID before its first write and refuses another
//! value with [`Error::Identity`] (SPH-LIB-DEV-031). After the writes it reads back INT_CTRL and
//! PMU_CMD_AGGR_SET, and checks that PMU_CMD_STATUS_0 reports normal mode (SPH-LIB-DEV-032). It does not compare CMD,
//! OTP_CMD_REG, PMU_CMD and PMU_CMD_AXIS_EN: their command and enable bits are write-only
//! (sections 8.5, 8.6, 8.29 and 8.35). [`Health::health`] reads the same registers, with no write
//! and no wait (SPH-LIB-DEV-033).
//!
//! # Freshness and latch
//!
//! [`Bmm350::read`] reads the field, the temperature and the sensortime, 0x31 to 0x3F, in one burst
//! read. A burst read that starts at a data address halts the update of the data registers, so the
//! bytes come from one sample (section 5.2, SPH-LIB-DEV-035). The part writes the sensortime only
//! when it makes a new sample (section 5.2.2), so the driver gives `Ok(None)` when the sensortime
//! equals the sensortime of the previous read (SPH-LIB-DEV-034). The driver does not use
//! INT_STATUS: in pulsed mode its data-ready bit clears itself after 1.25 ms (section 5.5).
//!
//! # Range and saturation
//!
//! Each channel is a 21-bit two's complement value in a 24-bit register (section 5): -1048576 to
//! +1048575. A register whose bits 23 to 21 are not the sign extension of bit 20 is a fault, and
//! the driver refuses the sample with [`Error::OutOfRange`]. A count at a limit of the format can
//! be a value that the part clipped, and the driver refuses it with [`Error::Saturated`]
//! (SPH-LIB-DEV-062):
//!
//! | Bit | Channel | Limits refused as a saturation |
//! | --- | --- | --- |
//! | 0, 1, 2 | Field X, Y, Z | -1048576 and +1048575 |
//! | 3 | Temperature | -1048576 and +1048575 |
//!
//! The compensation of each axis uses the temperature and the other axes, so a saturation of any
//! channel refuses the sample. After the compensation, the driver refuses a field outside
//! ±2000 µT on an axis (table 2), a temperature outside -40 °C to +85 °C (table 4), and a value that
//! is not finite, with [`Error::OutOfRange`] (SPH-LIB-DEV-036). A format fault wins over a
//! saturation.
//!
//! # Blocking time
//!
//! The worst case adds the waits that the driver takes from the `delay` to the I2C transfers at
//! 100 kHz. A register read or write takes at most 0.7 ms there, and a burst read of the data
//! takes at most 2 ms.
//!
//! | Function | Worst case | Waits | Transfers |
//! | --- | --- | --- | --- |
//! | `configure` | 575 ms | 220 ms: 24 (reset) + 96 (32 OTP words, 10 polls of 0.3 ms each) + 19 (bit reset) + 23 (flux-guide reset) + 20 (rate) + 38 (normal mode) | 499 register transfers and 1 burst |
//! | `read` | 2 ms | none | 1 burst |
//! | `health` | 3 ms | none | 3 register reads |
//! | `self_test` | 175 ms | 117 ms: 6 (suspend) + 3 × (1 + 20 + 3) (forced samples) + 1 + 38 (normal mode) | 67 register transfers and 4 bursts |
//!
//! The part has no FIFO. A late read gives the newest sample.
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes these registers only, each R/W or W in the register descriptions of the data
//! sheet (section 8):
//!
//! | Register | Address | Values |
//! | --- | --- | --- |
//! | PMU_CMD_AGGR_SET | 0x04 | 0x24: 100 Hz, 4 samples averaged |
//! | PMU_CMD_AXIS_EN | 0x05 | 0x07: X, Y and Z, in suspend mode |
//! | PMU_CMD | 0x06 | 0x00 suspend, 0x01 normal, 0x02 update of rate and averaging, 0x03 forced, 0x05 flux-guide reset, 0x07 bit reset |
//! | INT_CTRL | 0x2E | 0x00, or 0x8E with [`Bmm350::with_data_ready`] |
//! | OTP_CMD_REG | 0x50 | 0x20 to 0x3F (read of an OTP word), then 0x80 (OTP off) |
//! | TMR_SELFTEST_USER | 0x60 | 0x0D (X), 0x15 (Y), then 0x00, during `self_test` only |
//! | CMD | 0x7E | 0xB6, the soft reset |
//!
//! Each reserved bit that the driver writes is 0, its reset value: bits 7 and 6 of
//! PMU_CMD_AGGR_SET, bits 6 to 4 of PMU_CMD_AXIS_EN and PMU_CMD, bits 6 to 4 of INT_CTRL, and bits 7
//! to 5 of TMR_SELFTEST_USER. The driver changes the enabled axes in suspend mode, as section 5.7
//! requires. It never sets st_n and st_p of TMR_SELFTEST_USER together, which can damage the
//! part (section 8.33).
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The OTP compensation is the factory trim of the part. The driver applies no correction from
//! samples, and leaves the hard-iron and soft-iron calibration to the system.
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! [`Bmm350::self_test`] runs the self-test of section 5.1.6. The part must be in suspend mode, and
//! forced mode captures each sample. The function takes one sample with the self-test off, one with
//! the positive self-test field on X, and one with it on Y (TMR_SELFTEST_USER, with the current
//! generator on). The data sheet requires a change of 130 µT or more on each of X and Y, and the
//! function gives [`Error::SelfTestFailed`] otherwise. The part has no self-test of Z. The function
//! then turns the self-test off, enters normal mode and reads back the configuration, also after a
//! failure.
//!
//! The ambient field adds to the self-test field, so the part must not move, and the ambient field
//! must not change, during the test.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! [`Bmm350::with_data_ready`] gives a driver whose `configure` writes INT_CTRL = 0x8E: data-ready
//! on the INT pin (int_output_en), push-pull, active high and pulsed (sections 5.5 and 8.11). In
//! pulsed mode the signal clears itself after 1.25 ms. The data sheet marks int_output_en as
//! reserved in the A-sample silicon, so this configuration is for production parts. [`Bmm350::new`]
//! leaves INT_CTRL at its reset value 0x00.
//!
//! # Axes
//!
//! Figure 12 of the data sheet (section 10.1) gives the coordinate system of the part: right-handed,
//! with the laser-marking side up. The driver gives the axes X, Y and Z in this order, with their
//! sign, and rotates nothing (SPH-LIB-DEV-041).

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{saturated_channels, Magnetometer, Sensor};

/// CHIP_ID value for the BMM350.
pub const CHIP_ID_VALUE: u8 = 0x33;

/// The lowest count of the 21-bit format.
pub const COUNT_MIN: i32 = -1_048_576;

/// The highest count of the 21-bit format.
pub const COUNT_MAX: i32 = 1_048_575;

/// The field range of each axis, in microtesla (table 2).
pub const FIELD_RANGE_MICROTESLA: f32 = 2000.0;

/// The operating temperature range of the part, in degrees Celsius (table 4).
pub const TEMPERATURE_RANGE_CELSIUS: (f32, f32) = (-40.0, 85.0);

/// The self-test change that each of X and Y must reach, in microtesla (section 5.1.6).
pub const SELF_TEST_MIN_MICROTESLA: f32 = 130.0;

// The 7-bit address: 0x14 or 0x15 by ADSEL, and bit 1 from the OTP (section 9.2).
const ADDR_MIN: u8 = 0x14;
const ADDR_MAX: u8 = 0x17;

const REG_CHIP_ID: u8 = 0x00;
const REG_PMU_CMD_AGGR_SET: u8 = 0x04;
const REG_PMU_CMD_AXIS_EN: u8 = 0x05;
const REG_PMU_CMD: u8 = 0x06;
const REG_PMU_CMD_STATUS_0: u8 = 0x07;
const REG_INT_CTRL: u8 = 0x2E;
const REG_MAG_X_XLSB: u8 = 0x31;
const REG_OTP_CMD: u8 = 0x50;
const REG_OTP_DATA_MSB: u8 = 0x52;
const REG_OTP_STATUS: u8 = 0x55;
const REG_TMR_SELFTEST_USER: u8 = 0x60;
const REG_CMD: u8 = 0x7E;

const CMD_SOFTRESET: u8 = 0xB6;
const OTP_CMD_DIR_READ: u8 = 0x20;
const OTP_CMD_PWR_OFF: u8 = 0x80;
const OTP_STATUS_ERROR_MASK: u8 = 0xE0;
const OTP_STATUS_CMD_DONE: u8 = 0x01;
const OTP_DATA_LENGTH: u8 = 32;
const OTP_POLLS: u32 = 10;
const OTP_POLL_US: u32 = 300;

// PMU command opcodes (section 8.6).
const PMU_SUSPEND: u8 = 0x00;
const PMU_NORMAL: u8 = 0x01;
const PMU_UPD_OAE: u8 = 0x02;
const PMU_FORCED: u8 = 0x03;
const PMU_FGR: u8 = 0x05;
const PMU_BR: u8 = 0x07;

// PMU_CMD_STATUS_0: bit 0 busy, bit 3 normal mode (section 8.7). Bits 7 to 5 hold the last
// command; the data sheet marks them as reserved, and the Bosch SensorAPI reads them
// (BMM350_PMU_CMD_VALUE_MSK).
const PMU_STATUS_BUSY: u8 = 0x01;
const PMU_STATUS_NORMAL: u8 = 0x08;
const PMU_STATUS_COMMAND_SHIFT: u32 = 5;
const PMU_STATUS_COMMAND_MASK: u8 = 0x07;

// The longest wait of each PMU command, in 1 ms polls (Bosch SensorAPI delays, rounded up).
const SUSPEND_POLLS: u32 = 6;
const BR_POLLS: u32 = 19;
const FGR_POLLS: u32 = 23;
const UPD_OAE_POLLS: u32 = 20;
const NORMAL_POLLS: u32 = 38;
const FORCED_POLLS: u32 = 3;
const PMU_POLL_MS: u32 = 1;

const SOFT_RESET_MS: u32 = 24;
// A forced conversion from suspend with 4 samples averaged and a full recharge takes 20 ms
// (Bosch SensorAPI BMM350_SUS_TO_FORCEDMODE_AVG_4_DELAY).
const FORCED_CONVERSION_MS: u32 = 20;
const SELF_TEST_SETTLE_MS: u32 = 1;

// INT_CTRL (section 8.11).
const INT_CTRL_OFF: u8 = 0x00;
const INT_CTRL_DRDY_EN: u8 = 0x80;
const INT_CTRL_OUTPUT_EN: u8 = 0x08;
const INT_CTRL_PUSH_PULL: u8 = 0x04;
const INT_CTRL_ACTIVE_HIGH: u8 = 0x02;
const INT_CTRL_DATA_READY: u8 =
    INT_CTRL_DRDY_EN | INT_CTRL_OUTPUT_EN | INT_CTRL_PUSH_PULL | INT_CTRL_ACTIVE_HIGH;
// PMU_CMD_AGGR_SET: 4 samples averaged (avg = 2) and 100 Hz (odr = 4).
const AGGR_100HZ_AVG4: u8 = 0x24;
const AXIS_EN_XYZ: u8 = 0x07;

// TMR_SELFTEST_USER (section 8.33): st_igen_en bit 0, st_p bit 2, ist_en_x bit 3, ist_en_y bit 4.
const SELF_TEST_OFF: u8 = 0x00;
const SELF_TEST_IGEN: u8 = 0x01;
const SELF_TEST_POSITIVE: u8 = 0x04;
const SELF_TEST_X: u8 = 0x08;
const SELF_TEST_Y: u8 = 0x10;
const SELF_TEST_POSITIVE_X: u8 = SELF_TEST_IGEN | SELF_TEST_POSITIVE | SELF_TEST_X;
const SELF_TEST_POSITIVE_Y: u8 = SELF_TEST_IGEN | SELF_TEST_POSITIVE | SELF_TEST_Y;

// Field and temperature scaling to µT and °C (Bosch SensorAPI constants).
const POWER: f32 = 1_000_000.0 / 1_048_576.0;
const XY_SENS: f32 = 14.55;
const Z_SENS: f32 = 9.0;
const TEMP_SENS: f32 = 0.00204;
const XY_INA_GAIN: f32 = 19.46;
const Z_INA_GAIN: f32 = 31.0;
const ADC_GAIN: f32 = 1.0 / 1.5;
const LUT_GAIN: f32 = 0.714_607_24;
const XY_SCALE: f32 = POWER / (XY_SENS * XY_INA_GAIN * ADC_GAIN * LUT_GAIN);
const Z_SCALE: f32 = POWER / (Z_SENS * Z_INA_GAIN * ADC_GAIN * LUT_GAIN);
const TEMP_SCALE: f32 = 1.0 / (TEMP_SENS * ADC_GAIN * LUT_GAIN * 1_048_576.0);
const TEMP_OFFSET: f32 = 25.49;

const SENS_CORR_Y: f32 = 0.01;
const TCS_CORR_Z: f32 = 0.0001;

/// The bytes of one burst read: the field and the temperature (12) and the sensortime (3).
pub const DATA_BYTES: usize = 15;
// The two dummy bytes of a read come first.
const DUMMY_BYTES: usize = 2;
const READ_BUF: usize = DATA_BYTES + DUMMY_BYTES;

// The bits 23 to 21 of a 24-bit register: the sign extension of a 21-bit value.
const FORMAT_SHIFT: u32 = 11;

/// Factory OTP compensation coefficients (per-die trim).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MagComp {
    offset: [f32; 3],
    offset_temp: f32,
    sensit: [f32; 3],
    sensit_temp: f32,
    tco: [f32; 3],
    tcs: [f32; 3],
    t0: f32,
    cross_x_y: f32,
    cross_y_x: f32,
    cross_z_x: f32,
    cross_z_y: f32,
}

/// The raw field and temperature counts, sign-extended from the 24-bit registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawField {
    /// The field counts on the X, Y and Z axes.
    pub mag: [i32; 3],
    /// The temperature count.
    pub temp: i32,
}

/// A compensated sample: the field and the die temperature.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Compensated {
    /// The field in microtesla, on the axes of the part.
    pub field: Magnetometer,
    /// The die temperature, in degrees Celsius.
    pub die_temperature_celsius: f32,
}

/// A failure of the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The I2C bus failed.
    Bus(E),
    /// CHIP_ID holds this value, not [`CHIP_ID_VALUE`].
    Identity(u8),
    /// An OTP read did not end, or ended with an error. The field is OTP_STATUS_REG.
    Otp(u8),
    /// The PMU did not report the end of this command in its allowed time.
    PmuTimeout(u8),
    /// A register did not hold the expected value when `configure` read it back. For
    /// PMU_CMD_STATUS_0 the values are the normal-mode bit.
    ReadBack {
        /// The register address.
        register: u8,
        /// The expected value.
        expected: u8,
        /// The value that the read gave.
        actual: u8,
    },
    /// A register no longer holds the configuration of `configure`. [`Health::health`] gives it.
    ConfigurationLost {
        /// The register address.
        register: u8,
        /// The expected value.
        expected: u8,
        /// The value that the read gave.
        actual: u8,
    },
    /// A read, `health` or `self_test` ran before a `configure` that succeeded.
    NotConfigured,
    /// A register is not a 21-bit value, or a compensated value is outside the range of the part
    /// or not finite.
    OutOfRange,
    /// A count is at [`COUNT_MIN`] or [`COUNT_MAX`].
    Saturated {
        /// One bit for each saturated channel: bits 0 to 2 are X, Y and Z, bit 3 is the
        /// temperature.
        channels: u8,
    },
    /// The self-test change of X or Y is below [`SELF_TEST_MIN_MICROTESLA`].
    SelfTestFailed,
}

impl<E> From<E> for Error<E> {
    fn from(e: E) -> Self {
        Self::Bus(e)
    }
}

/// BMM350 over a blocking `I2c` bus. Holds the resolved bus address, the OTP coefficients that
/// `configure` read, and the sensortime of the last sample.
pub struct Bmm350<I2C> {
    i2c: I2C,
    addr: u8,
    comp: MagComp,
    int_ctrl: u8,
    configured: bool,
    last_time: Option<u32>,
}

impl<I2C: I2c> Bmm350<I2C> {
    /// Wrap an owned I2C bus. The address is resolved by [`Sensor::probe`]. `configure` leaves the
    /// INT pin off.
    pub fn new(i2c: I2C) -> Self {
        Self::with_int_ctrl(i2c, INT_CTRL_OFF)
    }

    /// Wrap an owned I2C bus, with a `configure` that puts data-ready on the INT pin: push-pull,
    /// active high and pulsed.
    pub fn with_data_ready(i2c: I2C) -> Self {
        Self::with_int_ctrl(i2c, INT_CTRL_DATA_READY)
    }

    fn with_int_ctrl(i2c: I2C, int_ctrl: u8) -> Self {
        Self {
            i2c,
            addr: ADDR_MIN,
            comp: MagComp::default(),
            int_ctrl,
            configured: false,
            last_time: None,
        }
    }

    /// Recover the underlying I2C bus.
    pub fn release(self) -> I2C {
        self.i2c
    }

    /// The resolved 7-bit bus address.
    pub fn address(&self) -> u8 {
        self.addr
    }

    /// Read `out.len()` registers from `reg`, and drop the two leading dummy bytes. `out` holds at
    /// most [`DATA_BYTES`] bytes.
    fn read_regs(&mut self, reg: u8, out: &mut [u8]) -> Result<(), I2C::Error> {
        let mut buf = [0u8; READ_BUF];
        let n = out.len().min(DATA_BYTES);
        let end = n.saturating_add(DUMMY_BYTES);
        let (Some(read), Some(out)) = (buf.get_mut(..end), out.get_mut(..n)) else {
            return Ok(());
        };
        self.i2c.write_read(self.addr, &[reg], read)?;
        let data = read.get(DUMMY_BYTES..).unwrap_or(&[]);
        out.copy_from_slice(data);
        Ok(())
    }

    fn read_reg(&mut self, reg: u8) -> Result<u8, I2C::Error> {
        let mut b = [0u8; 1];
        self.read_regs(reg, &mut b)?;
        Ok(b[0])
    }

    fn write_reg(&mut self, reg: u8, val: u8) -> Result<(), I2C::Error> {
        self.i2c.write(self.addr, &[reg, val])
    }

    /// Wait until the PMU reports the end of `cmd` (see [`pmu_done`]). It polls at 1 ms up to
    /// `polls` times, and gives [`Error::PmuTimeout`] after the last.
    fn wait_pmu<D: DelayNs>(
        &mut self,
        cmd: u8,
        polls: u32,
        delay: &mut D,
    ) -> Result<(), Error<I2C::Error>> {
        for _ in 0..polls {
            delay.delay_ms(PMU_POLL_MS);
            if pmu_done(cmd, self.read_reg(REG_PMU_CMD_STATUS_0)?) {
                return Ok(());
            }
        }
        Err(Error::PmuTimeout(cmd))
    }

    /// Write a PMU command and wait for its end.
    fn pmu_command<D: DelayNs>(
        &mut self,
        cmd: u8,
        polls: u32,
        delay: &mut D,
    ) -> Result<(), Error<I2C::Error>> {
        self.write_reg(REG_PMU_CMD, cmd)?;
        self.wait_pmu(cmd, polls, delay)
    }

    /// Read one 16-bit OTP word (big-endian): write the address with DIR_READ, poll
    /// OTP_STATUS_REG for the end of the command, then read the data.
    fn read_otp_word<D: DelayNs>(
        &mut self,
        index: u8,
        delay: &mut D,
    ) -> Result<u16, Error<I2C::Error>> {
        self.write_reg(REG_OTP_CMD, OTP_CMD_DIR_READ | index)?;
        let mut status = 0;
        let mut done = false;
        for _ in 0..OTP_POLLS {
            delay.delay_us(OTP_POLL_US);
            status = self.read_reg(REG_OTP_STATUS)?;
            if status & OTP_STATUS_ERROR_MASK != 0 {
                return Err(Error::Otp(status));
            }
            if status & OTP_STATUS_CMD_DONE != 0 {
                done = true;
                break;
            }
        }
        if !done {
            return Err(Error::Otp(status));
        }
        let mut b = [0u8; 2];
        self.read_regs(REG_OTP_DATA_MSB, &mut b)?;
        Ok(u16::from_be_bytes(b))
    }

    /// Read each OTP word and extract the compensation coefficients.
    fn load_otp<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        let mut otp = [0u16; OTP_DATA_LENGTH as usize];
        for (index, word) in (0u8..).zip(otp.iter_mut()) {
            *word = self.read_otp_word(index, delay)?;
        }
        self.comp = coefficients(&otp);
        Ok(())
    }

    /// Read the field, the temperature and the sensortime in one burst.
    fn read_data(&mut self) -> Result<[u8; DATA_BYTES], I2C::Error> {
        let mut data = [0u8; DATA_BYTES];
        self.read_regs(REG_MAG_X_XLSB, &mut data)?;
        Ok(data)
    }

    /// Read one sample, when the part has made one since the last read.
    ///
    /// It gives `Ok(None)` when the sensortime has not changed, which is not an error. It refuses a
    /// sample with a format fault or a compensated value outside the range of the part with
    /// [`Error::OutOfRange`], and a sample with a channel at a limit of the format with
    /// [`Error::Saturated`].
    pub fn read(&mut self) -> Result<Option<Magnetometer>, Error<I2C::Error>> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        let data = self.read_data()?;
        let time = sensortime(&data);
        if self.last_time == Some(time) {
            return Ok(None);
        }
        self.last_time = Some(time);
        let compensated = check_sample(&data, &self.comp)?;
        Ok(Some(compensated.field))
    }

    /// Read back the configuration, and give the first register that differs, as (register,
    /// expected, actual).
    fn first_difference(&mut self) -> Result<Option<(u8, u8, u8)>, I2C::Error> {
        for (register, expected) in [
            (REG_INT_CTRL, self.int_ctrl),
            (REG_PMU_CMD_AGGR_SET, AGGR_100HZ_AVG4),
        ] {
            let actual = self.read_reg(register)?;
            if actual != expected {
                return Ok(Some((register, expected, actual)));
            }
        }
        let normal = self.read_reg(REG_PMU_CMD_STATUS_0)? & PMU_STATUS_NORMAL;
        if normal != PMU_STATUS_NORMAL {
            return Ok(Some((REG_PMU_CMD_STATUS_0, PMU_STATUS_NORMAL, normal)));
        }
        Ok(None)
    }

    /// Read back the configuration, and refuse a difference with [`Error::ReadBack`].
    fn read_back(&mut self) -> Result<(), Error<I2C::Error>> {
        if let Some((register, expected, actual)) = self.first_difference()? {
            return Err(Error::ReadBack {
                register,
                expected,
                actual,
            });
        }
        Ok(())
    }

    /// Enter normal mode, read back the configuration, and take the sensortime of the newest
    /// sample, so that the next read gives only a sample that the part makes after it.
    fn start_normal<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.pmu_command(PMU_NORMAL, NORMAL_POLLS, delay)?;
        self.read_back()?;
        let data = self.read_data()?;
        self.last_time = Some(sensortime(&data));
        Ok(())
    }

    /// Run the self-test of the part, then return to normal mode with the configuration of
    /// `configure`.
    ///
    /// It gives [`Error::NotConfigured`] before `configure`, [`Error::SelfTestFailed`] when the
    /// change of X or Y is below 130 µT, and [`Error::ReadBack`] when the configuration does not
    /// read back after the test. The part must not move during the test. The module documentation
    /// gives the procedure and the worst-case blocking time of 175 ms.
    pub fn self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        self.configured = false;
        let outcome = self.run_self_test(delay);
        self.write_reg(REG_TMR_SELFTEST_USER, SELF_TEST_OFF)?;
        delay.delay_ms(SELF_TEST_SETTLE_MS);
        self.start_normal(delay)?;
        self.configured = true;
        outcome
    }

    // The three forced samples of the self-test. The caller turns the self-test off.
    fn run_self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.pmu_command(PMU_SUSPEND, SUSPEND_POLLS, delay)?;
        let off = self.forced_sample(SELF_TEST_OFF, delay)?;
        let on_x = self.forced_sample(SELF_TEST_POSITIVE_X, delay)?;
        let on_y = self.forced_sample(SELF_TEST_POSITIVE_Y, delay)?;
        if !self_test_passes(&off, &on_x, &on_y) {
            return Err(Error::SelfTestFailed);
        }
        Ok(())
    }

    // Set the self-test field, take one forced sample and give its raw counts.
    fn forced_sample<D: DelayNs>(
        &mut self,
        self_test: u8,
        delay: &mut D,
    ) -> Result<RawField, Error<I2C::Error>> {
        self.write_reg(REG_TMR_SELFTEST_USER, self_test)?;
        delay.delay_ms(SELF_TEST_SETTLE_MS);
        self.write_reg(REG_PMU_CMD, PMU_FORCED)?;
        delay.delay_ms(FORCED_CONVERSION_MS);
        self.wait_pmu(PMU_FORCED, FORCED_POLLS, delay)?;
        let data = self.read_data()?;
        Ok(decode(&data))
    }
}

impl<I2C: I2c> Sensor for Bmm350<I2C> {
    type Error = Error<I2C::Error>;

    /// Read CHIP_ID at each address from 0x14 to 0x17, and keep the first address that gives
    /// [`CHIP_ID_VALUE`]. With no such address, it gives the last value or error, at 0x14.
    fn probe(&mut self) -> Result<u8, Self::Error> {
        let mut last = Ok(0u8);
        for addr in ADDR_MIN..=ADDR_MAX {
            self.addr = addr;
            last = self.read_reg(REG_CHIP_ID).map_err(Error::Bus);
            if last.as_ref().is_ok_and(|id| *id == CHIP_ID_VALUE) {
                return last;
            }
        }
        self.addr = ADDR_MIN;
        last
    }

    /// Check CHIP_ID, reset the part, read the OTP, run the magnetic reset, write the
    /// configuration in suspend mode, enter normal mode and read the configuration back.
    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.configured = false;
        self.last_time = None;
        let id = self.read_reg(REG_CHIP_ID)?;
        if id != CHIP_ID_VALUE {
            return Err(Error::Identity(id));
        }
        self.write_reg(REG_CMD, CMD_SOFTRESET)?;
        delay.delay_ms(SOFT_RESET_MS);
        self.load_otp(delay)?;
        self.write_reg(REG_OTP_CMD, OTP_CMD_PWR_OFF)?;
        // After the reset the part is in suspend mode (section 5.1).
        self.pmu_command(PMU_BR, BR_POLLS, delay)?;
        self.pmu_command(PMU_FGR, FGR_POLLS, delay)?;
        self.write_reg(REG_PMU_CMD_AXIS_EN, AXIS_EN_XYZ)?;
        self.write_reg(REG_INT_CTRL, self.int_ctrl)?;
        self.write_reg(REG_PMU_CMD_AGGR_SET, AGGR_100HZ_AVG4)?;
        self.pmu_command(PMU_UPD_OAE, UPD_OAE_POLLS, delay)?;
        self.start_normal(delay)?;
        self.configured = true;
        Ok(())
    }
}

impl<I2C: I2c> Health for Bmm350<I2C> {
    type Error = Error<I2C::Error>;

    /// Read INT_CTRL, PMU_CMD_AGGR_SET and PMU_CMD_STATUS_0, and compare each with the
    /// configuration: a reset of the part clears INT_CTRL, sets PMU_CMD_AGGR_SET to 0x14 and
    /// leaves suspend mode (SPH-LIB-DEV-033). The call writes nothing and does not wait.
    fn health(&mut self) -> Result<(), Self::Error> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        if let Some((register, expected, actual)) = self.first_difference()? {
            return Err(Error::ConfigurationLost {
                register,
                expected,
                actual,
            });
        }
        Ok(())
    }
}

/// True when PMU_CMD_STATUS_0 reports the end of `cmd`: busy clear, and then normal mode for the
/// normal command, not normal mode for the suspend command, and the command field equal to `cmd`
/// for the reset and forced commands, as the Bosch SensorAPI checks them. The update of the rate
/// and averaging needs busy clear only; the read-back of PMU_CMD_STATUS_1 checks its result.
fn pmu_done(cmd: u8, status: u8) -> bool {
    if status & PMU_STATUS_BUSY != 0 {
        return false;
    }
    let normal = status & PMU_STATUS_NORMAL != 0;
    if cmd == PMU_NORMAL {
        return normal;
    }
    if cmd == PMU_SUSPEND {
        return !normal;
    }
    if cmd == PMU_UPD_OAE {
        return true;
    }
    (status >> PMU_STATUS_COMMAND_SHIFT) & PMU_STATUS_COMMAND_MASK == cmd
}

/// Extract the compensation coefficients from the 32 OTP words (Bosch SensorAPI
/// `update_mag_off_sens`).
fn coefficients(otp: &[u16; OTP_DATA_LENGTH as usize]) -> MagComp {
    // Sign-extend a value in the low 12 bits.
    let s12 = |v: u16| -> f32 { f32::from(((v << 4) as i16) >> 4) };
    let lo8 = |v: u16| -> f32 { f32::from(v as u8 as i8) };
    let hi8 = |v: u16| -> f32 { f32::from((v >> 8) as u8 as i8) };
    let word = |i: usize| otp.get(i).copied().unwrap_or(0);
    let (w0d, w0e, w0f, w10, w11) = (word(0x0D), word(0x0E), word(0x0F), word(0x10), word(0x11));
    let (w12, w13, w14, w15, w16, w18) = (
        word(0x12),
        word(0x13),
        word(0x14),
        word(0x15),
        word(0x16),
        word(0x18),
    );
    MagComp {
        offset: [
            s12(w0e & 0x0FFF),
            s12(((w0e & 0xF000) >> 4) + (w0f & 0x00FF)),
            s12((w0f & 0x0F00) + (w10 & 0x00FF)),
        ],
        offset_temp: lo8(w0d) / 5.0,
        sensit: [
            hi8(w10) / 256.0,
            lo8(w11) / 256.0 + SENS_CORR_Y,
            hi8(w11) / 256.0,
        ],
        sensit_temp: hi8(w0d) / 512.0,
        tco: [lo8(w12) / 32.0, lo8(w13) / 32.0, lo8(w14) / 32.0],
        tcs: [
            hi8(w12) / 16384.0,
            hi8(w13) / 16384.0,
            hi8(w14) / 16384.0 - TCS_CORR_Z,
        ],
        t0: f32::from(w18 as i16) / 512.0 + 23.0,
        cross_x_y: lo8(w15) / 800.0,
        cross_y_x: hi8(w15) / 800.0,
        cross_z_x: lo8(w16) / 800.0,
        cross_z_y: hi8(w16) / 800.0,
    }
}

/// The 24-bit little-endian value at `o` of the data block, sign-extended from bit 23.
fn signed24(data: &[u8; DATA_BYTES], o: usize) -> i32 {
    let byte = |i: usize| data.get(i).copied().unwrap_or(0);
    let v = u32::from_le_bytes([
        0,
        byte(o),
        byte(o.saturating_add(1)),
        byte(o.saturating_add(2)),
    ]);
    (v as i32) >> 8
}

/// The sensortime of the data block, 24 bits unsigned.
pub fn sensortime(data: &[u8; DATA_BYTES]) -> u32 {
    let [.., t0, t1, t2] = *data;
    u32::from_le_bytes([t0, t1, t2, 0])
}

/// Decode the field and temperature counts of the data block. Each channel is little-endian
/// (XLSB, LSB, MSB), sign-extended from bit 23 of its register.
pub fn decode(data: &[u8; DATA_BYTES]) -> RawField {
    RawField {
        mag: [signed24(data, 0), signed24(data, 3), signed24(data, 6)],
        temp: signed24(data, 9),
    }
}

/// True when each channel is a 21-bit value: bits 23 to 21 of the register are the sign
/// extension of bit 20.
pub fn in_format(raw: &RawField) -> bool {
    let [x, y, z] = raw.mag;
    let fits = |c: i32| (c << FORMAT_SHIFT) >> FORMAT_SHIFT == c;
    fits(x) && fits(y) && fits(z) && fits(raw.temp)
}

/// Give the mask of the channels at [`COUNT_MIN`] or [`COUNT_MAX`]: bits 0 to 2 are X, Y and Z,
/// bit 3 is the temperature.
pub fn saturated_channels_of(raw: &RawField) -> u8 {
    let [x, y, z] = raw.mag;
    saturated_channels(&[x, y, z, raw.temp], COUNT_MIN, COUNT_MAX)
}

/// True when the compensated field and temperature are finite and inside the range of the part.
pub fn in_range(c: &Compensated) -> bool {
    let (low, high) = TEMPERATURE_RANGE_CELSIUS;
    let t = c.die_temperature_celsius;
    let field_ok = c
        .field
        .magnetic_field_microtesla
        .iter()
        .all(|v| v.is_finite() && v.abs() <= FIELD_RANGE_MICROTESLA);
    field_ok && t.is_finite() && t >= low && t <= high
}

/// Check and compensate one data block: a format fault, then a saturation, then the range of the
/// compensated sample.
fn check_sample<E>(data: &[u8; DATA_BYTES], comp: &MagComp) -> Result<Compensated, Error<E>> {
    let raw = decode(data);
    if !in_format(&raw) {
        return Err(Error::OutOfRange);
    }
    let channels = saturated_channels_of(&raw);
    if channels != 0 {
        return Err(Error::Saturated { channels });
    }
    let compensated = compensate(&raw, comp);
    if !in_range(&compensated) {
        return Err(Error::OutOfRange);
    }
    Ok(compensated)
}

/// True when the positive self-test field raised X by at least 130 µT in `on_x` and Y by at least
/// 130 µT in `on_y`, against `off` (section 5.1.6). The changes are the counts times the scale of
/// the X and Y axes, as in the Bosch SensorAPI.
pub fn self_test_passes(off: &RawField, on_x: &RawField, on_y: &RawField) -> bool {
    let [off_x, off_y, _] = off.mag;
    let [x, _, _] = on_x.mag;
    let [_, y, _] = on_y.mag;
    let change = |on: i32, off: i32| (on as f32 - off as f32) * XY_SCALE;
    change(x, off_x) >= SELF_TEST_MIN_MICROTESLA && change(y, off_y) >= SELF_TEST_MIN_MICROTESLA
}

/// Apply the factory OTP compensation to raw counts: scale to µT and °C, then the temperature
/// offset and sensitivity, the sensitivity and offset of each axis, the temperature coefficients
/// (TCO, TCS) and the cross-axis correction (Bosch SensorAPI v1.10.0,
/// `bmm350_get_compensated_mag_xyz_temp_data`). With a zero [`MagComp`] this is the scale and the
/// temperature offset only.
pub fn compensate(raw: &RawField, c: &MagComp) -> Compensated {
    let [rx, ry, rz] = raw.mag;
    let mut m = [
        rx as f32 * XY_SCALE,
        ry as f32 * XY_SCALE,
        rz as f32 * Z_SCALE,
    ];
    let temp = raw.temp as f32 * TEMP_SCALE - TEMP_OFFSET;
    let temp = (1.0 + c.sensit_temp) * temp + c.offset_temp;

    let dt = temp - c.t0;
    for (((m_a, sensit), offset), (tco, tcs)) in m
        .iter_mut()
        .zip(c.sensit)
        .zip(c.offset)
        .zip(c.tco.into_iter().zip(c.tcs))
    {
        *m_a = (1.0 + sensit) * *m_a + offset + tco * dt;
        *m_a /= 1.0 + tcs * dt;
    }

    let [mx, my, mz] = m;
    let denom = 1.0 - c.cross_y_x * c.cross_x_y;
    let cx = (mx - c.cross_x_y * my) / denom;
    let cy = (my - c.cross_y_x * mx) / denom;
    let cz = mz
        + (mx * (c.cross_y_x * c.cross_z_y - c.cross_z_x)
            - my * (c.cross_z_y - c.cross_x_y * c.cross_z_x))
            / denom;

    Compensated {
        field: Magnetometer {
            magnetic_field_microtesla: [cx, cy, cz],
        },
        die_temperature_celsius: temp,
    }
}

#[cfg(kani)]
mod proofs;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
