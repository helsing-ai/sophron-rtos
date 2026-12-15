// @relation(SPH-LIB-DEV-021, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-038, SPH-LIB-DEV-040, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! DPS310 barometer driver (I2C).
//!
//! The part holds 18 bytes of calibration coefficients that are packed across
//! byte boundaries. The driver unpacks them once, in `configure`, and applies
//! them to each raw sample to give pascals and degrees Celsius. The unpacking
//! and the compensation are pure functions: the tests and the proofs call them
//! without a bus.
//!
//! The bring-up reads the identity, resets the part, waits for SENSOR_RDY and
//! COEF_RDY with a bounded poll, reads the coefficients, selects the
//! temperature sensor that the coefficients belong to, and starts continuous
//! measurement. It then applies the temperature correction sequence of the
//! manufacturer driver and measures the temperature once. It reads back each
//! register that it wrote, except the bits that the part sets by itself.
//!
//! `configure` refuses a part whose ID register is not [`PRODUCT_ID`]. The
//! driver compares the whole byte, which holds the product and the revision.
//!
//! `health` reads PRS_CFG, TMP_CFG, MEAS_CFG bits 2:0 and, when `configure`
//! wrote it, CFG_REG. It writes nothing and does not wait. CFG_REG is not
//! compared in `LowPower`, because `configure` does not write it there.
//!
//! # Worst-case blocking time
//!
//! `configure` blocks for at most 340 ms: 40 ms after the reset, then three
//! polls of at most 100 reads, each read followed by 1 ms (SENSOR_RDY,
//! COEF_RDY and the temperature measurement). A part that answers at the first
//! read of each poll blocks `configure` for 40 ms. `read_sample` and `health`
//! never wait: they block only for the bus transfers.
//!
//! # New data
//!
//! `read_sample` checks PRS_RDY once. It gives `None` when the flag is clear,
//! and then reads no result bytes. The temperature in a sample comes from the
//! result block of the same read.
//!
//! # FIFO
//!
//! The driver does not use the FIFO. In `Standard` and `HighPrecision`,
//! `configure` writes CFG_REG = 0x0C, which clears FIFO_EN, so a read gives the
//! latest result. In `LowPower` it relies on the reset value of FIFO_EN, which
//! is 0 (CFG_REG reset value 00h, data sheet V1.1, section 8.6).
//!
//! # Measuring range and saturation
//!
//! `read_sample` refuses a pressure outside 30000 Pa to 120000 Pa, a
//! temperature outside -40 degrees Celsius to 85 degrees Celsius, and a value
//! that is not finite. The limits are the operating range of the data sheet
//! (section 3.1, table 3). They hold for each mode.
//!
//! The raw pressure and the raw temperature are 24-bit two's complement counts
//! (section 8.1 and 8.2). A count at -2^23 or 2^23 - 1, a limit of that format,
//! can be a clipped value. `read_sample` refuses such a sample with
//! [`Error::Saturated`] before the compensation, whose `channels` mask names
//! each such channel: bit 0 is the pressure, bit 1 is the temperature
//! (SPH-LIB-DEV-062).
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes these registers. The data sheet documents each as rw or w
//! (section 7, table 15), except the three registers of the correction:
//!
//! | Register | Address | Values |
//! | --- | --- | --- |
//! | PRS_CFG | 0x06 | The rate and the oversampling of the mode |
//! | TMP_CFG | 0x07 | The same, with TMP_EXT from COEF_SRCE |
//! | MEAS_CFG | 0x08 | 0x07 continuous pressure and temperature, 0x02 one temperature measurement |
//! | CFG_REG | 0x09 | 0x0C, T_SHIFT and P_SHIFT, in the modes above 8 times oversampling |
//! | RESET | 0x0C | 0x09, the soft reset |
//! | 0x0E, 0x0F, 0x62 | 0x0E, 0x0F, 0x62 | The correction sequence of SPH-LIB-DEV-038 |
//!
//! Bit 7 of PRS_CFG and bits 6 to 4 of RESET are reserved (sections 8.3 and
//! 8.9), and the driver writes them as 0. MEAS_CFG bits 7 to 3 are read-only or
//! reserved, and the driver writes them as 0. The registers 0x0E, 0x0F and 0x62
//! are not in the data sheet. SPH-LIB-DEV-038 requires the writes, which the
//! manufacturer driver makes; the driver does not read them back.
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The driver applies no correction from samples. The calibration coefficients
//! are the factory calibration of the part, and the correction sequence of
//! SPH-LIB-DEV-038 is a fix of the part that the manufacturer gives.
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! The data sheet V1.1 describes no self-test, so the driver gives none.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! The part can give INT_PRS on the SDO pin (section 4.6 and 8.6). The driver
//! does not use it. The SDO pin also selects the I2C address, and the data
//! sheet ties the polarity to it: active high only with SDO pulled low, address
//! 0x76. The interrupt stays active until a read of INT_STS (section 8.7), so it
//! is a level, and the read path would have to read INT_STS. The data sheet does
//! not state the output stage of the pin.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{saturated_channels, Barometer, Sensor};

/// Value of the ID register of the DPS310.
pub const PRODUCT_ID: u8 = 0x10;
/// I2C address with SDO pulled to ground.
pub const ADDRESS_SDO_LOW: u8 = 0x76;
/// I2C address with SDO high or floating.
pub const ADDRESS_SDO_HIGH: u8 = 0x77;

const REG_PSR_B2: u8 = 0x00;
const REG_PRS_CFG: u8 = 0x06;
const REG_TMP_CFG: u8 = 0x07;
const REG_MEAS_CFG: u8 = 0x08;
const REG_CFG_REG: u8 = 0x09;
const REG_CORRECT_A: u8 = 0x0E;
const REG_CORRECT_B: u8 = 0x0F;
const REG_CORRECT_C: u8 = 0x62;
const REG_RESET: u8 = 0x0C;
const REG_ID: u8 = 0x0D;
const REG_COEF: u8 = 0x10;
const REG_COEF_SRCE: u8 = 0x28;

const RESET_SOFT_RST: u8 = 0x09;
const MEAS_CFG_COEF_RDY: u8 = 0x80;
const MEAS_CFG_SENSOR_RDY: u8 = 0x40;
const MEAS_CFG_PRS_RDY: u8 = 0x10;
const MEAS_CFG_TMP_RDY: u8 = 0x20;
const MEAS_CFG_CONTINUOUS: u8 = 0x07;
const MEAS_CFG_TEMPERATURE_ONCE: u8 = 0x02;
// Bits 2:0 are the MEAS_CTRL field. The part sets the other bits.
const MEAS_CFG_CTRL_MASK: u8 = 0x07;
const CFG_REG_SHIFT: u8 = 0x0C; // T_SHIFT | P_SHIFT
const TMP_CFG_EXT: u8 = 0x80;
const COEF_SRCE_EXT: u8 = 0x80;

/// Length of the calibration coefficient block.
pub const COEF_BYTES: usize = 18;
/// Length of the pressure and temperature result block.
pub const RESULT_BYTES: usize = 6;

/// The limits of the 24-bit format of a raw count.
const RAW_FORMAT_MIN: i32 = -8_388_608;
const RAW_FORMAT_MAX: i32 = 8_388_607;

// The data sheet gives 40 ms to COEF_RDY after a reset, and the C++ driver waits
// that time before the first status read. The poll then allows 100 ms more.
const RESET_WAIT_MS: u32 = 40;
const READY_POLLS: u32 = 100;
const READY_POLL_MS: u32 = 1;

/// Lowest pressure that a sample can hold, in pascals.
pub const PRESSURE_MIN_PASCALS: f32 = 30_000.0;
/// Highest pressure that a sample can hold, in pascals.
pub const PRESSURE_MAX_PASCALS: f32 = 120_000.0;
/// Lowest temperature that a sample can hold, in degrees Celsius.
pub const TEMPERATURE_MIN_CELSIUS: f32 = -40.0;
/// Highest temperature that a sample can hold, in degrees Celsius.
pub const TEMPERATURE_MAX_CELSIUS: f32 = 85.0;

/// Failure of a DPS310 operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The I2C bus failed.
    Bus(E),
    /// A ready flag stayed clear for the whole poll.
    NotReady,
    /// A sample read or a health check came before `configure`.
    NotConfigured,
    /// The ID register holds a value other than [`PRODUCT_ID`].
    WrongIdentity {
        /// The value that the part gave.
        found: u8,
    },
    /// A register that `configure` wrote does not hold the value that it wrote.
    ReadBack {
        /// The address of the register.
        register: u8,
        /// The value that `configure` wrote.
        expected: u8,
        /// The value that the part gave.
        found: u8,
    },
    /// The part no longer holds the configuration that `configure` wrote.
    ConfigurationLost {
        /// The address of the register.
        register: u8,
        /// The value that `configure` wrote.
        expected: u8,
        /// The value that the part gave.
        found: u8,
    },
    /// A sample is outside the measuring range, or is not finite.
    OutOfRange,
    /// A raw count is at a limit of its 24-bit format.
    Saturated {
        /// One bit for each saturated channel: bit 0 is the pressure, bit 1 is the temperature.
        channels: u8,
    },
}

/// Oversampling rate of a measurement. It sets the scale factor and the need
/// for the result shift.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Oversampling {
    /// 1 sample for each result.
    X1,
    /// 2 samples for each result.
    X2,
    /// 4 samples for each result.
    X4,
    /// 8 samples for each result.
    X8,
    /// 16 samples for each result.
    X16,
    /// 32 samples for each result.
    X32,
    /// 64 samples for each result.
    X64,
    /// 128 samples for each result.
    X128,
}

impl Oversampling {
    /// The PRC field value of PRS_CFG and TMP_CFG.
    pub const fn prc_bits(self) -> u8 {
        match self {
            Oversampling::X1 => 0,
            Oversampling::X2 => 1,
            Oversampling::X4 => 2,
            Oversampling::X8 => 3,
            Oversampling::X16 => 4,
            Oversampling::X32 => 5,
            Oversampling::X64 => 6,
            Oversampling::X128 => 7,
        }
    }

    /// The compensation scale factor (kP and kT) of the data sheet.
    pub const fn scale_factor(self) -> f32 {
        match self {
            Oversampling::X1 => 524_288.0,
            Oversampling::X2 => 1_572_864.0,
            Oversampling::X4 => 3_670_016.0,
            Oversampling::X8 => 7_864_320.0,
            Oversampling::X16 => 253_952.0,
            Oversampling::X32 => 516_096.0,
            Oversampling::X64 => 1_040_384.0,
            Oversampling::X128 => 2_088_960.0,
        }
    }

    /// The data sheet requires the result shift above 8 times oversampling.
    pub const fn needs_shift(self) -> bool {
        match self {
            Oversampling::X1 | Oversampling::X2 | Oversampling::X4 | Oversampling::X8 => false,
            Oversampling::X16 | Oversampling::X32 | Oversampling::X64 | Oversampling::X128 => true,
        }
    }
}

/// Measurement mode: an oversampling rate with the measurement rate it runs at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// 8 times oversampling at 32 Hz.
    LowPower,
    /// 16 times oversampling at 32 Hz.
    Standard,
    /// 64 times oversampling at 16 Hz.
    HighPrecision,
}

impl Mode {
    /// The oversampling rate of the mode.
    pub const fn oversampling(self) -> Oversampling {
        match self {
            Mode::LowPower => Oversampling::X8,
            Mode::Standard => Oversampling::X16,
            Mode::HighPrecision => Oversampling::X64,
        }
    }

    /// The RATE field of PRS_CFG and TMP_CFG, in bits 6:4.
    const fn rate_bits(self) -> u8 {
        match self {
            Mode::LowPower | Mode::Standard => 0x50,
            Mode::HighPrecision => 0x40,
        }
    }

    /// The value of PRS_CFG, and of TMP_CFG with the internal sensor.
    pub const fn cfg_value(self) -> u8 {
        self.rate_bits() | self.oversampling().prc_bits()
    }
}

/// Calibration coefficients of the part, sign-extended.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Coefficients {
    /// The temperature offset, from 12 bits.
    pub c0: i32,
    /// The temperature gain, from 12 bits.
    pub c1: i32,
    /// The pressure offset, from 20 bits.
    pub c00: i32,
    /// The first-order pressure gain, from 20 bits.
    pub c10: i32,
    /// The pressure gain of the temperature, from 16 bits.
    pub c01: i32,
    /// The pressure gain of the product of pressure and temperature, from 16 bits.
    pub c11: i32,
    /// The second-order pressure gain, from 16 bits.
    pub c20: i32,
    /// The pressure gain of the product of the squared pressure and temperature, from 16 bits.
    pub c21: i32,
    /// The third-order pressure gain, from 16 bits.
    pub c30: i32,
}

/// Sign-extend the low `BITS` bits of `raw` as a two's complement number.
pub const fn sign_extend<const BITS: u32>(raw: u32) -> i32 {
    let shift = 32u32.saturating_sub(BITS);
    (raw.wrapping_shl(shift) as i32).wrapping_shr(shift)
}

/// Unpack the 18 coefficient bytes of registers 0x10 to 0x21.
pub fn unpack_coefficients(b: &[u8; COEF_BYTES]) -> Coefficients {
    let w = |i: usize| u32::from(b[i]);
    let c0 = (w(0) << 4) | (w(1) >> 4);
    let c1 = ((w(1) & 0x0F) << 8) | w(2);
    let c00 = (w(3) << 12) | (w(4) << 4) | (w(5) >> 4);
    let c10 = ((w(5) & 0x0F) << 16) | (w(6) << 8) | w(7);
    let pair = |i: usize| (w(i) << 8) | w(i + 1);
    Coefficients {
        c0: sign_extend::<12>(c0),
        c1: sign_extend::<12>(c1),
        c00: sign_extend::<20>(c00),
        c10: sign_extend::<20>(c10),
        c01: sign_extend::<16>(pair(8)),
        c11: sign_extend::<16>(pair(10)),
        c20: sign_extend::<16>(pair(12)),
        c21: sign_extend::<16>(pair(14)),
        c30: sign_extend::<16>(pair(16)),
    }
}

/// Decode the result block into raw pressure and raw temperature counts. Each
/// is 24 bits, two's complement, most significant byte first.
pub fn decode_raw(d: &[u8; RESULT_BYTES]) -> (i32, i32) {
    let word =
        |i: usize| (u32::from(d[i]) << 16) | (u32::from(d[i + 1]) << 8) | u32::from(d[i + 2]);
    (sign_extend::<24>(word(0)), sign_extend::<24>(word(3)))
}

/// Give the mask of the raw counts at a limit of the 24-bit format: bit 0 is
/// the pressure, bit 1 is the temperature.
pub fn saturated_counts(raw_p: i32, raw_t: i32) -> u8 {
    saturated_channels(&[raw_p, raw_t], RAW_FORMAT_MIN, RAW_FORMAT_MAX)
}

/// Compensate raw counts into pascals and degrees Celsius.
///
/// `scale` is the scale factor of the oversampling rate. The part uses one
/// factor for pressure and for temperature.
pub fn compensate(c: &Coefficients, scale: f32, raw_p: i32, raw_t: i32) -> Barometer {
    let p = raw_p as f32 / scale;
    let t = raw_t as f32 / scale;
    let sensor_temperature_celsius = c.c0 as f32 * 0.5 + c.c1 as f32 * t;
    let pressure_pascals = c.c00 as f32
        + p * (c.c10 as f32 + p * (c.c20 as f32 + p * c.c30 as f32))
        + t * c.c01 as f32
        + t * p * (c.c11 as f32 + p * c.c21 as f32);
    Barometer {
        pressure_pascals,
        sensor_temperature_celsius,
    }
}

/// True when both values of the sample are finite and inside the measuring
/// range. A comparison with NaN is false, so NaN is refused too.
pub fn is_in_range(sample: &Barometer) -> bool {
    let p = sample.pressure_pascals;
    let t = sample.sensor_temperature_celsius;
    p.is_finite()
        && t.is_finite()
        && (PRESSURE_MIN_PASCALS..=PRESSURE_MAX_PASCALS).contains(&p)
        && (TEMPERATURE_MIN_CELSIUS..=TEMPERATURE_MAX_CELSIUS).contains(&t)
}

/// The values that `configure` leaves for the sample reads and the health
/// check.
#[derive(Clone, Copy)]
struct Active {
    coef: Coefficients,
    scale: f32,
    prs_cfg: u8,
    tmp_cfg: u8,
    /// The value written to CFG_REG, or `None` when `configure` did not write it.
    cfg_reg: Option<u8>,
}

/// DPS310 over a blocking `I2c` bus.
pub struct Dps310<I2C> {
    i2c: I2C,
    address: u8,
    mode: Mode,
    active: Option<Active>,
}

impl<I2C: I2c> Dps310<I2C> {
    /// Wrap an owned bus. `address` is [`ADDRESS_SDO_LOW`] or
    /// [`ADDRESS_SDO_HIGH`]. No bus traffic until a read or configure call.
    pub fn new(i2c: I2C, address: u8, mode: Mode) -> Self {
        Self {
            i2c,
            address,
            mode,
            active: None,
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

    /// Poll MEAS_CFG until a bit of `mask` is set. The poll ends after a
    /// bounded number of reads, so a part that never answers cannot block.
    fn wait_meas_flag<D: DelayNs>(
        &mut self,
        mask: u8,
        delay: &mut D,
    ) -> Result<(), Error<I2C::Error>> {
        for _ in 0..READY_POLLS {
            if self.read_reg(REG_MEAS_CFG)? & mask != 0 {
                return Ok(());
            }
            delay.delay_ms(READY_POLL_MS);
        }
        Err(Error::NotReady)
    }

    /// Write the measurement set-up and start continuous measurement. It gives
    /// the values that it wrote to PRS_CFG, TMP_CFG and CFG_REG.
    ///
    /// The coefficients are valid for one temperature sensor only, so TMP_CFG
    /// selects the sensor that COEF_SRCE names.
    fn start_continuous(&mut self) -> Result<(u8, u8, Option<u8>), Error<I2C::Error>> {
        let mode = self.mode;
        let mut tmp_cfg = mode.cfg_value();
        if self.read_reg(REG_COEF_SRCE)? & COEF_SRCE_EXT != 0 {
            tmp_cfg |= TMP_CFG_EXT;
        }
        self.write_reg(REG_PRS_CFG, mode.cfg_value())?;
        self.write_reg(REG_TMP_CFG, tmp_cfg)?;
        let cfg_reg = if mode.oversampling().needs_shift() {
            self.write_reg(REG_CFG_REG, CFG_REG_SHIFT)?;
            Some(CFG_REG_SHIFT)
        } else {
            None
        };
        self.write_reg(REG_MEAS_CFG, MEAS_CFG_CONTINUOUS)?;
        Ok((mode.cfg_value(), tmp_cfg, cfg_reg))
    }

    /// Apply the temperature correction sequence and measure the temperature
    /// once, then start continuous measurement again.
    ///
    /// The registers 0x0E, 0x0F and 0x62 are not in the data sheet, so the
    /// driver does not read them back. The temperature measurement makes the
    /// part hold a corrected temperature before the first pressure result.
    fn correct_temperature<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.write_reg(REG_CORRECT_A, 0xA5)?;
        self.write_reg(REG_CORRECT_B, 0x96)?;
        self.write_reg(REG_CORRECT_C, 0x02)?;
        self.write_reg(REG_CORRECT_A, 0x00)?;
        self.write_reg(REG_CORRECT_B, 0x00)?;
        self.write_reg(REG_MEAS_CFG, MEAS_CFG_TEMPERATURE_ONCE)?;
        self.wait_meas_flag(MEAS_CFG_TMP_RDY, delay)?;
        self.write_reg(REG_MEAS_CFG, MEAS_CFG_CONTINUOUS)
    }

    /// Read the configuration registers and refuse a value that differs from
    /// `active`. `lost` builds the error, so a read-back and a health check
    /// give different errors.
    fn compare_registers(
        &mut self,
        active: &Active,
        lost: fn(u8, u8, u8) -> Error<I2C::Error>,
    ) -> Result<(), Error<I2C::Error>> {
        let checks = [
            (REG_PRS_CFG, 0xFF, active.prs_cfg),
            (REG_TMP_CFG, 0xFF, active.tmp_cfg),
            (REG_MEAS_CFG, MEAS_CFG_CTRL_MASK, MEAS_CFG_CONTINUOUS),
        ];
        for (register, mask, expected) in checks {
            let found = self.read_reg(register)?;
            if found & mask != expected {
                return Err(lost(register, expected, found & mask));
            }
        }
        if let Some(expected) = active.cfg_reg {
            let found = self.read_reg(REG_CFG_REG)?;
            if found != expected {
                return Err(lost(REG_CFG_REG, expected, found));
            }
        }
        Ok(())
    }

    /// Read one sample, or `None` when no new pressure result is ready.
    ///
    /// A raw count at a limit of its format gives [`Error::Saturated`]. A
    /// sample outside the measuring range, or not finite, gives
    /// [`Error::OutOfRange`].
    pub fn read_sample(&mut self) -> Result<Option<Barometer>, Error<I2C::Error>> {
        let Some(active) = self.active else {
            return Err(Error::NotConfigured);
        };
        if self.read_reg(REG_MEAS_CFG)? & MEAS_CFG_PRS_RDY == 0 {
            return Ok(None);
        }
        let mut data = [0u8; RESULT_BYTES];
        self.read_regs(REG_PSR_B2, &mut data)?;
        let (raw_p, raw_t) = decode_raw(&data);
        let channels = saturated_counts(raw_p, raw_t);
        if channels != 0 {
            return Err(Error::Saturated { channels });
        }
        let sample = compensate(&active.coef, active.scale, raw_p, raw_t);
        if !is_in_range(&sample) {
            return Err(Error::OutOfRange);
        }
        Ok(Some(sample))
    }
}

impl<I2C: I2c> Sensor for Dps310<I2C> {
    type Error = Error<I2C::Error>;

    fn probe(&mut self) -> Result<u8, Self::Error> {
        self.read_reg(REG_ID)
    }

    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.active = None;
        let found = self.probe()?;
        if found != PRODUCT_ID {
            return Err(Error::WrongIdentity { found });
        }
        self.write_reg(REG_RESET, RESET_SOFT_RST)?;
        delay.delay_ms(RESET_WAIT_MS);
        self.wait_meas_flag(MEAS_CFG_SENSOR_RDY, delay)?;
        self.wait_meas_flag(MEAS_CFG_COEF_RDY, delay)?;
        let mut raw = [0u8; COEF_BYTES];
        self.read_regs(REG_COEF, &mut raw)?;
        let coef = unpack_coefficients(&raw);
        let (prs_cfg, tmp_cfg, cfg_reg) = self.start_continuous()?;
        self.correct_temperature(delay)?;
        let active = Active {
            coef,
            scale: self.mode.oversampling().scale_factor(),
            prs_cfg,
            tmp_cfg,
            cfg_reg,
        };
        self.compare_registers(&active, |register, expected, found| Error::ReadBack {
            register,
            expected,
            found,
        })?;
        self.active = Some(active);
        Ok(())
    }
}

impl<I2C: I2c> Health for Dps310<I2C> {
    type Error = Error<I2C::Error>;

    fn health(&mut self) -> Result<(), Self::Error> {
        let Some(active) = self.active else {
            return Err(Error::NotConfigured);
        };
        self.compare_registers(&active, |register, expected, found| {
            Error::ConfigurationLost {
                register,
                expected,
                found,
            }
        })
    }
}

#[cfg(kani)]
mod proofs;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
