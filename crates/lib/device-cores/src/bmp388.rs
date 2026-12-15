// @relation(SPH-LIB-DEV-046, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! BMP388 and BMP390 barometer driver (I2C).
//!
//! The part holds 21 bytes of trimming coefficients in its non-volatile memory, at 0x31 to 0x45.
//! Some coefficients are signed and some are unsigned, and each has its own scale. The driver
//! parses them once, in `configure`, and applies the floating-point compensation of the data sheet
//! (BST-BMP388-DS001, appendix 9) to each raw sample. The parse, the scale and the compensation are
//! pure functions: the tests and the proofs call them without a bus.
//!
//! The bring-up reads the identity, waits for the command decoder with a bounded poll, resets the
//! part, reads the trimming coefficients with their CRC, and starts normal mode. It reads back each
//! register that it wrote.
//!
//! # Identity
//!
//! `configure` accepts the chip ID [`CHIP_ID_BMP388`] and the chip ID [`CHIP_ID_BMP390`], and
//! refuses each other value. The BMP390 has the register map, the trimming coefficients and the
//! compensation formulae of the BMP388, so one driver serves both. [`Bmp388::part`] gives the part
//! that `configure` found.
//!
//! # Trimming CRC
//!
//! Register 0x30 holds a CRC-8 of the 21 trimming bytes. The data sheet does not describe it. The
//! Bosch self-test (`bmp3_selftest.c`) and the PX4 driver check it, and `configure` does the same.
//! A coefficient with a bit error from the bus or from the memory then gives an error, not a wrong
//! pressure for the life of the driver.
//!
//! # Health
//!
//! `health` reads OSR, ODR, CONFIG and PWR_CTRL, and compares the bits that the data sheet defines.
//! A reset of the part sets PWR_CTRL back to sleep mode, which `health` finds. `health` does not
//! read ERR_REG or EVENT, because a read clears their flags. It writes nothing and does not wait.
//!
//! # Worst-case blocking time
//!
//! `configure` blocks for at most 11 ms: a poll of at most 10 reads of STATUS, each read that finds
//! the command decoder busy followed by 1 ms, then 2 ms after the soft reset. A poll that never
//! finds the decoder ready blocks for 10 ms and gives [`Error::NotReady`]. A part that is ready at
//! the first read blocks `configure` for 2 ms. `read_sample` and `health` never wait: they block
//! only for the bus transfers.
//!
//! # New data
//!
//! `read_sample` reads STATUS and the six data bytes in one burst. It gives `None` when drdy_press
//! is clear. The part clears drdy_press when a pressure data register is read, so each sample comes
//! once. The temperature in a sample comes from the same burst.
//!
//! # FIFO
//!
//! The driver does not use the FIFO. The soft reset sets FIFO_CONFIG_1 to its reset value, in which
//! fifo_mode is 0, so the data registers give the latest measurement.
//!
//! # Measuring range
//!
//! `read_sample` refuses a pressure outside 30000 Pa to 125000 Pa, a temperature outside -40
//! degrees Celsius to 85 degrees Celsius, and a value that is not finite. The limits are the
//! operating range of the data sheet, and the limits at which the Bosch API clamps its result.
//! They hold for each mode.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{Barometer, Sensor};

/// Value of the CHIP_ID register of the BMP388.
pub const CHIP_ID_BMP388: u8 = 0x50;
/// Value of the CHIP_ID register of the BMP390.
pub const CHIP_ID_BMP390: u8 = 0x60;
/// I2C address with SDO connected to ground.
pub const ADDRESS_SDO_LOW: u8 = 0x76;
/// I2C address with SDO connected to VDDIO.
pub const ADDRESS_SDO_HIGH: u8 = 0x77;

const REG_CHIP_ID: u8 = 0x00;
const REG_ERR: u8 = 0x02;
const REG_STATUS: u8 = 0x03;
const REG_PWR_CTRL: u8 = 0x1B;
const REG_OSR: u8 = 0x1C;
const REG_ODR: u8 = 0x1D;
const REG_CONFIG: u8 = 0x1F;
const REG_TRIM_CRC: u8 = 0x30;
const REG_CMD: u8 = 0x7E;

const CMD_SOFT_RESET: u8 = 0xB6;
const STATUS_CMD_RDY: u8 = 0x10;
const STATUS_DRDY_PRESS: u8 = 0x20;
// fatal_err, cmd_err and conf_err.
const ERR_MASK: u8 = 0x07;
// press_en, temp_en and normal mode.
const PWR_CTRL_NORMAL: u8 = 0x33;
// The IIR filter in bypass mode.
const CONFIG_IIR_OFF: u8 = 0x00;

// The oversampling of OSR (data sheet table 24): osr_p in bits 2:0 and osr_t in bits 5:3, each the
// exponent of the rate.
const OSR_P_SHIFT: u8 = 0;
const OSR_T_SHIFT: u8 = 3;
const OVERSAMPLING_X1: u8 = 0b000;
const OVERSAMPLING_X2: u8 = 0b001;
const OVERSAMPLING_X8: u8 = 0b011;
const OVERSAMPLING_X16: u8 = 0b100;
// odr_sel of ODR (data sheet table 25): the output rate is 200 Hz divided by 2 to this power.
const ODR_50_HZ: u8 = 0x02;
const ODR_25_HZ: u8 = 0x03;

// The CRC-8 of the trimming bytes in the Bosch self-test: polynomial 0x1D, most significant bit
// first, start value 0xFF and final XOR 0xFF.
const CRC_POLYNOMIAL: u8 = 0x1D;
const CRC_SEED: u8 = 0xFF;
const CRC_FINAL_XOR: u8 = 0xFF;
const CRC_TOP_BIT: u8 = 0x80;
const CRC_LOW_BITS: u8 = 0x7F;

// The bits that the data sheet defines in each register that `configure` writes. The data sheet
// guarantees no value for a reserved bit.
const PWR_CTRL_MASK: u8 = 0x33;
const OSR_MASK: u8 = 0x3F;
const ODR_MASK: u8 = 0x1F;
const CONFIG_MASK: u8 = 0x0E;

/// Length of the trimming coefficient block, 0x31 to 0x45.
pub const TRIM_BYTES: usize = 21;
/// Length of the pressure and temperature data block, 0x04 to 0x09.
pub const DATA_BYTES: usize = 6;

// The data sheet gives 2 ms from power-on to the first communication, and the Bosch API waits 2 ms
// after the soft reset. The poll for cmd_rdy allows 10 ms.
const READY_POLLS: u32 = 10;
const READY_POLL_MS: u32 = 1;
const RESET_WAIT_MS: u32 = 2;

/// Lowest pressure that a sample can hold, in pascals.
pub const PRESSURE_MIN_PASCALS: f32 = 30_000.0;
/// Highest pressure that a sample can hold, in pascals.
pub const PRESSURE_MAX_PASCALS: f32 = 125_000.0;
/// Lowest temperature that a sample can hold, in degrees Celsius.
pub const TEMPERATURE_MIN_CELSIUS: f32 = -40.0;
/// Highest temperature that a sample can hold, in degrees Celsius.
pub const TEMPERATURE_MAX_CELSIUS: f32 = 85.0;

/// Failure of a BMP388 operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The I2C bus failed.
    Bus(E),
    /// The command decoder stayed busy for the whole poll.
    NotReady,
    /// A sample read or a health check came before `configure`.
    NotConfigured,
    /// The CHIP_ID register holds a value other than [`CHIP_ID_BMP388`] and [`CHIP_ID_BMP390`].
    WrongIdentity {
        /// The value that the part gave.
        found: u8,
    },
    /// ERR_REG reports an error after the soft reset or after the configuration.
    PartError {
        /// The bits fatal_err (0), cmd_err (1) and conf_err (2) of ERR_REG.
        err_reg: u8,
    },
    /// The CRC of the trimming coefficients is not the CRC that the part holds.
    TrimmingCrc {
        /// The CRC that register 0x30 holds.
        expected: u8,
        /// The CRC of the 21 trimming bytes that the driver read.
        found: u8,
    },
    /// A register that `configure` wrote does not hold the value that it wrote.
    ReadBack {
        /// The address of the register.
        register: u8,
        /// The value that `configure` wrote.
        expected: u8,
        /// The value that the part gave, with the reserved bits removed.
        found: u8,
    },
    /// The part no longer holds the configuration that `configure` wrote.
    ConfigurationLost {
        /// The address of the register.
        register: u8,
        /// The value that `configure` wrote.
        expected: u8,
        /// The value that the part gave, with the reserved bits removed.
        found: u8,
    },
    /// A sample is outside the measuring range, or is not finite.
    OutOfRange,
}

/// The part that `configure` found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The BMP388, chip ID [`CHIP_ID_BMP388`].
    Bmp388,
    /// The BMP390, chip ID [`CHIP_ID_BMP390`].
    Bmp390,
}

impl Part {
    /// The part of a chip ID, or `None` for a chip ID that the driver does not serve.
    pub const fn from_chip_id(chip_id: u8) -> Option<Part> {
        match chip_id {
            CHIP_ID_BMP388 => Some(Part::Bmp388),
            CHIP_ID_BMP390 => Some(Part::Bmp390),
            _ => None,
        }
    }
}

/// Measurement mode: the oversampling rates with the output data rate that they fit in. Each mode
/// is a use case of the data sheet (table 10), with the IIR filter off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// 8 times pressure and 1 time temperature oversampling at 50 Hz.
    Standard,
    /// 16 times pressure and 2 times temperature oversampling at 25 Hz.
    HighPrecision,
}

impl Mode {
    /// The value of OSR: osr_t in bits 5:3, osr_p in bits 2:0.
    pub const fn osr_value(self) -> u8 {
        match self {
            Mode::Standard => (OVERSAMPLING_X1 << OSR_T_SHIFT) | (OVERSAMPLING_X8 << OSR_P_SHIFT),
            Mode::HighPrecision => {
                (OVERSAMPLING_X2 << OSR_T_SHIFT) | (OVERSAMPLING_X16 << OSR_P_SHIFT)
            }
        }
    }

    /// The value of ODR: odr_sel, the prescaler of 200 Hz as a power of two.
    pub const fn odr_value(self) -> u8 {
        match self {
            Mode::Standard => ODR_50_HZ,
            Mode::HighPrecision => ODR_25_HZ,
        }
    }
}

/// The trimming coefficients as the part stores them, with the sign of data sheet table 23.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Trimming {
    /// NVM_PAR_T1, 16 bits, unsigned.
    pub t1: u16,
    /// NVM_PAR_T2, 16 bits, unsigned.
    pub t2: u16,
    /// NVM_PAR_T3, 8 bits, signed.
    pub t3: i8,
    /// NVM_PAR_P1, 16 bits, signed.
    pub p1: i16,
    /// NVM_PAR_P2, 16 bits, signed.
    pub p2: i16,
    /// NVM_PAR_P3, 8 bits, signed.
    pub p3: i8,
    /// NVM_PAR_P4, 8 bits, signed.
    pub p4: i8,
    /// NVM_PAR_P5, 16 bits, unsigned.
    pub p5: u16,
    /// NVM_PAR_P6, 16 bits, unsigned.
    pub p6: u16,
    /// NVM_PAR_P7, 8 bits, signed.
    pub p7: i8,
    /// NVM_PAR_P8, 8 bits, signed.
    pub p8: i8,
    /// NVM_PAR_P9, 16 bits, signed.
    pub p9: i16,
    /// NVM_PAR_P10, 8 bits, signed.
    pub p10: i8,
    /// NVM_PAR_P11, 8 bits, signed.
    pub p11: i8,
}

/// The trimming coefficients in floating point, scaled as data sheet appendix 9.1 gives.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Coefficients {
    /// PAR_T1 = NVM_PAR_T1 / 2^-8.
    pub t1: f32,
    /// PAR_T2 = NVM_PAR_T2 / 2^30.
    pub t2: f32,
    /// PAR_T3 = NVM_PAR_T3 / 2^48.
    pub t3: f32,
    /// PAR_P1 = (NVM_PAR_P1 - 2^14) / 2^20.
    pub p1: f32,
    /// PAR_P2 = (NVM_PAR_P2 - 2^14) / 2^29.
    pub p2: f32,
    /// PAR_P3 = NVM_PAR_P3 / 2^32.
    pub p3: f32,
    /// PAR_P4 = NVM_PAR_P4 / 2^37.
    pub p4: f32,
    /// PAR_P5 = NVM_PAR_P5 / 2^-3.
    pub p5: f32,
    /// PAR_P6 = NVM_PAR_P6 / 2^6.
    pub p6: f32,
    /// PAR_P7 = NVM_PAR_P7 / 2^8.
    pub p7: f32,
    /// PAR_P8 = NVM_PAR_P8 / 2^15.
    pub p8: f32,
    /// PAR_P9 = NVM_PAR_P9 / 2^48.
    pub p9: f32,
    /// PAR_P10 = NVM_PAR_P10 / 2^48.
    pub p10: f32,
    /// PAR_P11 = NVM_PAR_P11 / 2^65.
    pub p11: f32,
}

/// Parse the 21 trimming bytes of registers 0x31 to 0x45. A 16-bit coefficient is least
/// significant byte first.
pub fn parse_trimming(b: &[u8; TRIM_BYTES]) -> Trimming {
    Trimming {
        t1: u16::from_le_bytes([b[0], b[1]]),
        t2: u16::from_le_bytes([b[2], b[3]]),
        t3: i8::from_le_bytes([b[4]]),
        p1: i16::from_le_bytes([b[5], b[6]]),
        p2: i16::from_le_bytes([b[7], b[8]]),
        p3: i8::from_le_bytes([b[9]]),
        p4: i8::from_le_bytes([b[10]]),
        p5: u16::from_le_bytes([b[11], b[12]]),
        p6: u16::from_le_bytes([b[13], b[14]]),
        p7: i8::from_le_bytes([b[15]]),
        p8: i8::from_le_bytes([b[16]]),
        p9: i16::from_le_bytes([b[17], b[18]]),
        p10: i8::from_le_bytes([b[19]]),
        p11: i8::from_le_bytes([b[20]]),
    }
}

impl Trimming {
    /// Scale the coefficients into floating point. Each divisor is a power of two, so each
    /// coefficient is exact in `f32`.
    pub fn scale(&self) -> Coefficients {
        Coefficients {
            t1: f32::from(self.t1) * 256.0,
            t2: f32::from(self.t2) / 1_073_741_824.0,
            t3: f32::from(self.t3) / 281_474_976_710_656.0,
            p1: (f32::from(self.p1) - 16_384.0) / 1_048_576.0,
            p2: (f32::from(self.p2) - 16_384.0) / 536_870_912.0,
            p3: f32::from(self.p3) / 4_294_967_296.0,
            p4: f32::from(self.p4) / 137_438_953_472.0,
            p5: f32::from(self.p5) * 8.0,
            p6: f32::from(self.p6) / 64.0,
            p7: f32::from(self.p7) / 256.0,
            p8: f32::from(self.p8) / 32_768.0,
            p9: f32::from(self.p9) / 281_474_976_710_656.0,
            p10: f32::from(self.p10) / 281_474_976_710_656.0,
            p11: f32::from(self.p11) / 36_893_488_147_419_103_232.0,
        }
    }
}

/// One step of the trimming CRC of the Bosch self-test: CRC-8, polynomial 0x1D, most significant
/// bit first.
const fn trimming_crc_step(seed: u8, data: u8) -> u8 {
    let mut seed = seed;
    let mut data = data;
    let mut bit = 0;
    while bit < 8 {
        let feedback = (seed ^ data) & CRC_TOP_BIT != 0;
        seed = (seed & CRC_LOW_BITS) << 1;
        data = (data & CRC_LOW_BITS) << 1;
        if feedback {
            seed ^= CRC_POLYNOMIAL;
        }
        bit += 1;
    }
    seed
}

/// The CRC of the 21 trimming bytes, with the start value 0xFF and the final XOR 0xFF of the Bosch
/// self-test. Register 0x30 holds the CRC that the factory wrote.
pub fn trimming_crc(b: &[u8; TRIM_BYTES]) -> u8 {
    let mut crc = CRC_SEED;
    for byte in b {
        crc = trimming_crc_step(crc, *byte);
    }
    crc ^ CRC_FINAL_XOR
}

/// Decode the data block into raw pressure and raw temperature counts. Each is 24 bits, unsigned,
/// least significant byte first.
pub fn decode_raw(d: &[u8; DATA_BYTES]) -> (u32, u32) {
    let [p0, p1, p2, t0, t1, t2] = *d;
    (
        u32::from_le_bytes([p0, p1, p2, 0]),
        u32::from_le_bytes([t0, t1, t2, 0]),
    )
}

/// Compensate raw counts into pascals and degrees Celsius with the floating-point formulae of data
/// sheet appendix 9.2 and 9.3. The order of the operations is the order of the data sheet.
pub fn compensate(c: &Coefficients, raw_p: u32, raw_t: u32) -> Barometer {
    let dt = raw_t as f32 - c.t1;
    let t_lin = dt * c.t2 + (dt * dt) * c.t3;
    let t_lin2 = t_lin * t_lin;
    let t_lin3 = t_lin2 * t_lin;
    let offset = c.p5 + c.p6 * t_lin + c.p7 * t_lin2 + c.p8 * t_lin3;
    let p = raw_p as f32;
    let sensitivity = p * (c.p1 + c.p2 * t_lin + c.p3 * t_lin2 + c.p4 * t_lin3);
    let higher = (p * p) * (c.p9 + c.p10 * t_lin) + (p * p * p) * c.p11;
    Barometer {
        pressure_pascals: offset + sensitivity + higher,
        sensor_temperature_celsius: t_lin,
    }
}

/// True when both values of the sample are finite and inside the measuring range. A comparison
/// with NaN is false, so NaN is refused too.
pub fn is_in_range(sample: &Barometer) -> bool {
    let p = sample.pressure_pascals;
    let t = sample.sensor_temperature_celsius;
    p.is_finite()
        && t.is_finite()
        && (PRESSURE_MIN_PASCALS..=PRESSURE_MAX_PASCALS).contains(&p)
        && (TEMPERATURE_MIN_CELSIUS..=TEMPERATURE_MAX_CELSIUS).contains(&t)
}

/// The values that `configure` leaves for the sample reads and the health check.
#[derive(Clone, Copy)]
struct Active {
    part: Part,
    coef: Coefficients,
}

/// BMP388 or BMP390 over a blocking `I2c` bus.
pub struct Bmp388<I2C> {
    i2c: I2C,
    address: u8,
    mode: Mode,
    active: Option<Active>,
}

impl<I2C: I2c> Bmp388<I2C> {
    /// Wrap an owned bus. `address` is [`ADDRESS_SDO_LOW`] or [`ADDRESS_SDO_HIGH`]. No bus traffic
    /// until a read or configure call.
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

    /// The part that `configure` found, or `None` before `configure` succeeds.
    pub fn part(&self) -> Option<Part> {
        match self.active {
            Some(active) => Some(active.part),
            None => None,
        }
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

    /// Refuse an error that ERR_REG reports. A read clears cmd_err and conf_err.
    fn check_err_reg(&mut self) -> Result<(), Error<I2C::Error>> {
        let err_reg = self.read_reg(REG_ERR)? & ERR_MASK;
        if err_reg != 0 {
            return Err(Error::PartError { err_reg });
        }
        Ok(())
    }

    /// Poll STATUS until cmd_rdy is set, then write the soft reset and check that the part took it.
    /// The poll ends after a bounded number of reads, so a part that never answers cannot block.
    fn soft_reset<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        let mut ready = false;
        for _ in 0..READY_POLLS {
            if self.read_reg(REG_STATUS)? & STATUS_CMD_RDY != 0 {
                ready = true;
                break;
            }
            delay.delay_ms(READY_POLL_MS);
        }
        if !ready {
            return Err(Error::NotReady);
        }
        self.write_reg(REG_CMD, CMD_SOFT_RESET)?;
        delay.delay_ms(RESET_WAIT_MS);
        self.check_err_reg()
    }

    /// Read the trimming coefficients and their CRC in one burst, and refuse a CRC that differs.
    fn read_trimming(&mut self) -> Result<Coefficients, Error<I2C::Error>> {
        let mut block = [0u8; 1 + TRIM_BYTES];
        self.read_regs(REG_TRIM_CRC, &mut block)?;
        let [expected, trim @ ..] = block;
        let found = trimming_crc(&trim);
        if found != expected {
            return Err(Error::TrimmingCrc { expected, found });
        }
        Ok(parse_trimming(&trim).scale())
    }

    /// The registers that `configure` writes, in the order that it writes them, with the mask of
    /// the defined bits and the value. PWR_CTRL is last: it starts normal mode with the settings
    /// that come before it.
    fn configuration(&self) -> [(u8, u8, u8); 4] {
        [
            (REG_OSR, OSR_MASK, self.mode.osr_value()),
            (REG_ODR, ODR_MASK, self.mode.odr_value()),
            (REG_CONFIG, CONFIG_MASK, CONFIG_IIR_OFF),
            (REG_PWR_CTRL, PWR_CTRL_MASK, PWR_CTRL_NORMAL),
        ]
    }

    /// Read the configuration registers and refuse a value that differs from the value that
    /// `configure` wrote. `lost` builds the error, so a read-back and a health check give
    /// different errors.
    fn compare_registers(
        &mut self,
        lost: fn(u8, u8, u8) -> Error<I2C::Error>,
    ) -> Result<(), Error<I2C::Error>> {
        for (register, mask, expected) in self.configuration() {
            let found = self.read_reg(register)? & mask;
            if found != expected {
                return Err(lost(register, expected, found));
            }
        }
        Ok(())
    }

    /// Read one sample, or `None` when no new pressure result is ready.
    ///
    /// A sample outside the measuring range, or not finite, gives [`Error::OutOfRange`].
    pub fn read_sample(&mut self) -> Result<Option<Barometer>, Error<I2C::Error>> {
        let Some(active) = self.active else {
            return Err(Error::NotConfigured);
        };
        let mut burst = [0u8; 1 + DATA_BYTES];
        self.read_regs(REG_STATUS, &mut burst)?;
        let [status, data @ ..] = burst;
        if status & STATUS_DRDY_PRESS == 0 {
            return Ok(None);
        }
        let (raw_p, raw_t) = decode_raw(&data);
        let sample = compensate(&active.coef, raw_p, raw_t);
        if !is_in_range(&sample) {
            return Err(Error::OutOfRange);
        }
        Ok(Some(sample))
    }
}

impl<I2C: I2c> Sensor for Bmp388<I2C> {
    type Error = Error<I2C::Error>;

    fn probe(&mut self) -> Result<u8, Self::Error> {
        self.read_reg(REG_CHIP_ID)
    }

    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.active = None;
        let found = self.probe()?;
        let Some(part) = Part::from_chip_id(found) else {
            return Err(Error::WrongIdentity { found });
        };
        self.soft_reset(delay)?;
        let coef = self.read_trimming()?;
        for (register, _, value) in self.configuration() {
            self.write_reg(register, value)?;
        }
        self.check_err_reg()?;
        self.compare_registers(|register, expected, found| Error::ReadBack {
            register,
            expected,
            found,
        })?;
        self.active = Some(Active { part, coef });
        Ok(())
    }
}

impl<I2C: I2c> Health for Bmp388<I2C> {
    type Error = Error<I2C::Error>;

    fn health(&mut self) -> Result<(), Self::Error> {
        if self.active.is_none() {
            return Err(Error::NotConfigured);
        }
        self.compare_registers(|register, expected, found| Error::ConfigurationLost {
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
