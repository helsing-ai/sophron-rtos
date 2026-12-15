// @relation(SPH-LIB-DEV-047, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The BMM150 magnetometer (SPH-LIB-DEV-047).
//!
//! The driver wakes the part, checks its identity, reads its trim registers, starts continuous
//! measurement with the high accuracy preset, and gives each sample as a [`Magnetometer`] in
//! microteslas, with the factory compensation applied (SPH-LIB-DEV-040).
//!
//! # Bring-up (SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032)
//!
//! After power-on the part is in suspend mode. In suspend mode only the power control register
//! 0x4B answers, and the chip identity register 0x40 reads 0x00 (data sheet BST-BMM150-DS001-05,
//! section 4.2.2). [`Sensor::configure`] therefore does these steps:
//!
//! 1. It writes 0x00 to register 0x4B, which puts the part in suspend mode, and waits 1 ms.
//! 2. It writes 0x01 to register 0x4B, which puts the part in sleep mode, and waits 3 ms. The data
//!    sheet gives 3.0 ms as the maximum start-up time from suspend to sleep (section 1.1).
//! 3. It reads the chip identity and refuses a value other than [`CHIP_ID_VALUE`].
//! 4. It reads the trim registers 0x5D to 0x71 two times, and refuses two reads that differ or a
//!    trim with a zero divisor.
//! 5. It writes the repetitions and the operation mode, and reads back registers 0x4B, 0x4C, 0x51
//!    and 0x52.
//!
//! The step through suspend mode is a full power-on reset of the registers (section 5.6). A part
//! that a warm restart of the host left in normal mode then starts from its reset values too.
//!
//! # Compensation
//!
//! The raw counts depend on the resistance of the hall plate, RHALL, and on the trim of the part.
//! [`decode`] applies the floating-point compensation of the Bosch BMM150 SensorAPI
//! (`compensate_x`, `compensate_y` and `compensate_z` in `bmm150.c`). The data sheet does not give
//! the formula (section 4.3.2).
//!
//! # Range (SPH-LIB-DEV-036)
//!
//! An axis that overflowed holds -4096 on X or Y, or -16384 on Z, and the part sets the overflow
//! flag in register 0x4A (section 4.6.6). [`decode`] refuses such a sample. It refuses an RHALL of
//! zero, because the compensation divides by it. It refuses a compensated value outside the
//! typical range of the part, 1300 microteslas on X and Y and 2500 microteslas on Z (section 1.1),
//! and a value that is not finite.
//!
//! # Freshness (SPH-LIB-DEV-034, SPH-LIB-DEV-035)
//!
//! [`Bmm150::read`] reads registers 0x42 to 0x4A in one burst. The part does not update the data
//! registers during a read, so the burst gives the axes, RHALL and the status of one measurement
//! (section 4.3.1). The read gives `Ok(None)` when the data ready bit, bit 0 of register 0x48, is
//! clear. The part clears the bit after each read of the data registers, so each sample comes one
//! time. The first sample comes one measurement period, 50 ms, after `configure`.
//!
//! # Axes (SPH-LIB-DEV-041)
//!
//! The driver gives the register order X, Y, Z with no sign change, and rotates nothing. Figure 21
//! and table 33 of the data sheet (section 8.2, page 46) mark the axes. In a top view with the
//! pin 1 dot at the bottom left corner, positive X points to the left edge and positive Y points to
//! the top edge. Positive Z points out of the bottom face, the face with the solder balls. The
//! three axes are right-handed. A positive axis that points to magnetic north gives a positive
//! value.
//!
//! # Blocking time (SPH-LIB-DEV-037)
//!
//! The figures assume the lowest bus clock that the part supports, 100 kHz, and 9 bit times for
//! each byte on the wire, the address bytes included, so 90 us for each byte. The data sheet does
//! not state clock stretching, so the figures assume none.
//!
//! | Function | Waits | Bytes on the wire | Worst-case blocking time |
//! | --- | --- | --- | --- |
//! | `configure` | 1 ms + 3 ms | 6 + 4 + 2 * 24 + 9 + 2 * 5 = 77 | 11 ms |
//! | `read` | none | 12 | 1.1 ms |
//! | `health` | none | 2 * 5 = 10 | 0.9 ms |
//! | `self_test` | 1 ms + 3 ms + 2 ms + 9 * 1 ms | 6 + 4 + 3 + 10 * 4 + 8 = 61 | 21 ms |
//!
//! The part has no FIFO.
//!
//! # Self-test
//!
//! [`Bmm150::self_test`] runs the normal self-test of the part (section 4.4.1), for the start-up
//! built-in test of the owning task. It wakes the part, checks its identity, and sets the
//! self-test bit of register 0x4C in sleep mode. The part clears the bit when the test ends, and
//! sets bit 0 of registers 0x42, 0x44 and 0x46 for each axis that passed. The data sheet gives no
//! test time. The function waits 2 ms, as the Bosch SensorAPI does, then reads the bit up to 10
//! times, 1 ms apart. The wake-up resets the registers of the part, so the caller calls
//! `configure` after the test.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{Magnetometer, Sensor};

/// 7-bit bus address of the part with CSB and SDO at ground. CSB high adds 2 and SDO high adds 1,
/// so the part answers at 0x10 to 0x13 (data sheet, table 30).
pub const ADDRESS: u8 = 0x10;

/// Value of the chip identity register 0x40 in sleep mode and in normal mode.
pub const CHIP_ID_VALUE: u8 = 0x32;

/// The number of trim registers, 0x5D to 0x71.
pub const TRIM_LEN: usize = 21;

/// The number of data and status registers, 0x42 to 0x4A.
pub const DATA_LEN: usize = 9;

/// Bit 0 of register 0x48: the data registers hold a sample that the host did not read.
pub const DATA_READY: u8 = 0x01;

/// Bit 6 of register 0x4A: at least one axis overflowed.
pub const STATUS_OVERFLOW: u8 = 0x40;

/// The value of X or Y after an overflow.
pub const OVERFLOW_XY: i16 = -4096;

/// The value of Z after an overflow.
pub const OVERFLOW_Z: i16 = -16384;

/// The largest field on X and Y that the driver accepts, in microteslas.
pub const MAX_XY_MICROTESLA: f32 = 1300.0;

/// The largest field on Z that the driver accepts, in microteslas.
pub const MAX_Z_MICROTESLA: f32 = 2500.0;

const REG_CHIP_ID: u8 = 0x40;
const REG_DATA_X_LSB: u8 = 0x42;
const REG_POWER_CONTROL: u8 = 0x4B;
const REG_OP_MODE: u8 = 0x4C;
const REG_REPXY: u8 = 0x51;
const REG_REPZ: u8 = 0x52;
const REG_TRIM: u8 = 0x5D;

const POWER_SUSPEND: u8 = 0x00;
const POWER_SLEEP: u8 = 0x01;

// Normal mode (Opmode 00b) at 20 Hz (Data rate 101b). The self-test bits stay clear.
const OP_MODE_NORMAL_20HZ: u8 = 0x28;
// Sleep mode (Opmode 11b) with the normal self-test bit set. The data rate stays at its default.
const OP_MODE_SLEEP_SELF_TEST: u8 = 0x07;
const OP_MODE_SELF_TEST: u8 = 0x01;
// Bit 0 of registers 0x42, 0x44 and 0x46: the axis passed the normal self-test.
const SELF_TEST_PASSED: u8 = 0x01;

// The high accuracy preset of data sheet table 3: nXY = 47 = 1 + 2 * REPXY and nZ = 83 = 1 + REPZ.
const REPXY_HIGH_ACCURACY: u8 = 0x17;
const REPZ_HIGH_ACCURACY: u8 = 0x52;

// The values that registers 0x4B and 0x4C, and 0x51 and 0x52, hold after `configure`.
const POWER_AND_MODE: [u8; 2] = [POWER_SLEEP, OP_MODE_NORMAL_20HZ];
const REPETITIONS: [u8; 2] = [REPXY_HIGH_ACCURACY, REPZ_HIGH_ACCURACY];

// The data sheet gives no time from sleep to suspend. The PX4 driver waits 1 ms.
const SUSPEND_WAIT_MS: u32 = 1;
// The maximum start-up time from suspend to sleep, data sheet section 1.1.
const START_UP_WAIT_MS: u32 = 3;
// The wait of the Bosch SensorAPI after it sets the self-test bit. The data sheet gives no time.
const SELF_TEST_WAIT_MS: u32 = 2;
const SELF_TEST_POLL_WAIT_MS: u32 = 1;
// Reads of the self-test bit before the driver gives up, the first read included.
const SELF_TEST_POLLS: u32 = 10;

/// The factory trim of one part, from registers 0x5D to 0x71.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trim {
    x1: i8,
    y1: i8,
    x2: i8,
    y2: i8,
    z1: u16,
    z2: i16,
    z3: i16,
    z4: i16,
    xy1: u8,
    xy2: i8,
    xyz1: u16,
}

impl Trim {
    /// Unpack the trim registers 0x5D to 0x71. The result is `None` when xyz1, z1 or z2 is zero,
    /// because the compensation divides by each of them.
    pub fn from_registers(bytes: &[u8; TRIM_LEN]) -> Option<Self> {
        let trim = Self::unpack(bytes);
        if trim.is_valid() {
            Some(trim)
        } else {
            None
        }
    }

    // The layout is the layout that `read_trim_registers` of the Bosch SensorAPI reads. The bytes
    // at 0x5F to 0x61 and at 0x66 to 0x67 are reserved.
    fn unpack(b: &[u8; TRIM_LEN]) -> Self {
        Self {
            x1: b[0] as i8,
            y1: b[1] as i8,
            z4: i16::from_le_bytes([b[5], b[6]]),
            x2: b[7] as i8,
            y2: b[8] as i8,
            z2: i16::from_le_bytes([b[11], b[12]]),
            z1: u16::from_le_bytes([b[13], b[14]]),
            xyz1: u16::from_le_bytes([b[15], b[16] & XYZ1_HIGH_MASK]),
            z3: i16::from_le_bytes([b[17], b[18]]),
            xy2: b[19] as i8,
            xy1: b[20],
        }
    }

    fn is_valid(&self) -> bool {
        self.xyz1 != 0 && self.z1 != 0 && self.z2 != 0
    }
}

// The bit layout of registers 0x42 to 0x49 (data sheet, section 5.2.4): the MSB register holds the
// high bits of a signed value, and the LSB register holds its low bits above the status bits.
const XY_LOW_BITS: u32 = 5;
const XY_LSB_SHIFT: u32 = 3;
const Z_LOW_BITS: u32 = 7;
const Z_LSB_SHIFT: u32 = 1;
const RHALL_LOW_BITS: u32 = 6;
const RHALL_LSB_SHIFT: u32 = 2;
// Bit 7 of register 0x6D is not part of xyz1.
const XYZ1_HIGH_MASK: u8 = 0x7F;

// The constants of the floating-point compensation of the Bosch BMM150 SensorAPI
// (`compensate_x`, `compensate_y` and `compensate_z` of `bmm150.c`). Each is the scale of a fixed-point
// term of the integer formula, so each is a power of two, with two offsets.
const TWO_POW_3: f32 = 8.0;
const TWO_POW_4: f32 = 16.0;
const TWO_POW_8: f32 = 256.0;
const TWO_POW_13: f32 = 8192.0;
const TWO_POW_14: f32 = 16_384.0;
const TWO_POW_15: f32 = 32_768.0;
const TWO_POW_17: f32 = 131_072.0;
const TWO_POW_28: f32 = 268_435_456.0;
const Z_DIVISOR_SCALE: f32 = 4.0;
const XY_SENSITIVITY_OFFSET: f32 = 160.0;

/// The raw counts of one sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawSample {
    /// X, 13-bit two's complement.
    pub x: i16,
    /// Y, 13-bit two's complement.
    pub y: i16,
    /// Z, 15-bit two's complement.
    pub z: i16,
    /// The resistance of the hall plate, 14-bit unsigned.
    pub rhall: u16,
}

/// Unpack registers 0x42 to 0x49 into the raw counts. The low bits of each LSB register that are
/// not data hold the self-test results and the data ready bit, so the shifts drop them.
pub fn unpack(data: &[u8; DATA_LEN]) -> RawSample {
    RawSample {
        x: (i16::from(data[1] as i8) << XY_LOW_BITS) | i16::from(data[0] >> XY_LSB_SHIFT),
        y: (i16::from(data[3] as i8) << XY_LOW_BITS) | i16::from(data[2] >> XY_LSB_SHIFT),
        z: (i16::from(data[5] as i8) << Z_LOW_BITS) | i16::from(data[4] >> Z_LSB_SHIFT),
        rhall: (u16::from(data[7]) << RHALL_LOW_BITS) | u16::from(data[6] >> RHALL_LSB_SHIFT),
    }
}

/// The reason that a sample does not decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// An axis holds its overflow value, or the status has the overflow flag.
    Overflow,
    /// RHALL is zero, so the compensation has no hall plate resistance.
    HallResistanceZero,
    /// A compensated value is outside the range of the part.
    OutOfRange,
    /// A compensated value is not finite.
    NotFinite,
}

/// The reason that a function of the driver fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The bus failed.
    Bus(E),
    /// The chip identity register does not read [`CHIP_ID_VALUE`] in sleep mode.
    WrongIdentity,
    /// The two reads of the trim registers differ.
    TrimMismatch,
    /// The trim has xyz1, z1 or z2 at zero.
    InvalidTrim,
    /// The self-test bit did not clear in the allowed number of reads.
    NotReady,
    /// At least one axis did not pass the normal self-test.
    SelfTestFailed,
    /// A register that `configure` wrote does not read back with the value that it wrote.
    ReadBackMismatch,
    /// A function that needs a configured part ran before `configure` succeeded.
    NotConfigured,
    /// A register does not hold the value that `configure` wrote.
    ConfigurationLost,
    /// An axis overflowed.
    Overflow,
    /// RHALL is zero.
    HallResistanceZero,
    /// A compensated value is outside the range of the part.
    OutOfRange,
    /// A compensated value is not finite.
    NotFinite,
}

impl<E> From<DecodeError> for Error<E> {
    fn from(error: DecodeError) -> Self {
        match error {
            DecodeError::Overflow => Error::Overflow,
            DecodeError::HallResistanceZero => Error::HallResistanceZero,
            DecodeError::OutOfRange => Error::OutOfRange,
            DecodeError::NotFinite => Error::NotFinite,
        }
    }
}

/// Refuse a raw sample that overflowed or has no hall plate resistance. `status` is register 0x4A.
fn check_raw(raw: &RawSample, status: u8) -> Result<(), DecodeError> {
    let overflow_code = raw.x == OVERFLOW_XY || raw.y == OVERFLOW_XY || raw.z == OVERFLOW_Z;
    if overflow_code || status & STATUS_OVERFLOW != 0 {
        return Err(DecodeError::Overflow);
    }
    if raw.rhall == 0 {
        return Err(DecodeError::HallResistanceZero);
    }
    Ok(())
}

/// Refuse a compensated field that is not finite or is outside the range of the part.
fn check_field(field: [f32; 3]) -> Result<(), DecodeError> {
    if !field.iter().all(|v| v.is_finite()) {
        return Err(DecodeError::NotFinite);
    }
    let [x, y, z] = field;
    let xy_in_range = x.abs() <= MAX_XY_MICROTESLA && y.abs() <= MAX_XY_MICROTESLA;
    if !xy_in_range || z.abs() > MAX_Z_MICROTESLA {
        return Err(DecodeError::OutOfRange);
    }
    Ok(())
}

// The X and Y compensation of the Bosch SensorAPI, in microteslas. `t1` and `t2` are x1 and x2,
// or y1 and y2. The caller makes sure that RHALL is not zero.
fn compensate_xy(counts: i16, rhall: u16, t1: i8, t2: i8, trim: &Trim) -> f32 {
    let r = f32::from(trim.xyz1) * TWO_POW_14 / f32::from(rhall) - TWO_POW_14;
    let c1 = f32::from(trim.xy2) * (r * r / TWO_POW_28);
    let c2 = c1 + r * f32::from(trim.xy1) / TWO_POW_14;
    let c3 = f32::from(t2) + XY_SENSITIVITY_OFFSET;
    let c4 = f32::from(counts) * ((c2 + TWO_POW_8) * c3);
    (c4 / TWO_POW_13 + f32::from(t1) * TWO_POW_3) / TWO_POW_4
}

// The Z compensation of the Bosch SensorAPI, in microteslas. A trim that gives a zero divisor here
// gives a value that is not finite, which `check_field` refuses.
fn compensate_z(counts: i16, rhall: u16, trim: &Trim) -> f32 {
    let z0 = f32::from(counts) - f32::from(trim.z4);
    let z1 = f32::from(rhall) - f32::from(trim.xyz1);
    let z2 = f32::from(trim.z3) * z1;
    let z3 = f32::from(trim.z1) * f32::from(rhall) / TWO_POW_15;
    let z4 = f32::from(trim.z2) + z3;
    let z5 = z0 * TWO_POW_17 - z2;
    (z5 / (z4 * Z_DIVISOR_SCALE)) / TWO_POW_4
}

/// Give true if registers 0x42 to 0x46 show that each axis passed the normal self-test.
fn self_test_passes(results: &[u8; 5]) -> bool {
    [results[0], results[2], results[4]]
        .iter()
        .all(|r| r & SELF_TEST_PASSED != 0)
}

/// Decode registers 0x42 to 0x4A into a compensated sample in microteslas.
///
/// The function does not read the data ready bit; [`Bmm150::read`] does.
pub fn decode(data: &[u8; DATA_LEN], trim: &Trim) -> Result<Magnetometer, DecodeError> {
    let raw = unpack(data);
    check_raw(&raw, data[8])?;
    let field = [
        compensate_xy(raw.x, raw.rhall, trim.x1, trim.x2, trim),
        compensate_xy(raw.y, raw.rhall, trim.y1, trim.y2, trim),
        compensate_z(raw.z, raw.rhall, trim),
    ];
    check_field(field)?;
    Ok(Magnetometer {
        magnetic_field_microtesla: field,
    })
}

/// BMM150 over a blocking `I2c` bus.
pub struct Bmm150<I2C> {
    i2c: I2C,
    address: u8,
    // The trim of the part, present after a successful `configure`.
    trim: Option<Trim>,
}

impl<I2C: I2c> Bmm150<I2C> {
    /// Wrap an owned I2C bus. `address` is from 0x10 to 0x13, as the CSB and SDO pins select;
    /// [`ADDRESS`] is the address with both at ground.
    pub fn new(i2c: I2C, address: u8) -> Self {
        Self {
            i2c,
            address,
            trim: None,
        }
    }

    /// Recover the underlying I2C bus.
    pub fn release(self) -> I2C {
        self.i2c
    }

    /// Read one sample if the part has a new one.
    ///
    /// The function reads registers 0x42 to 0x4A in one burst and never waits. It gives `Ok(None)`
    /// when the data ready bit is clear, and [`Error::NotConfigured`] before `configure`.
    pub fn read(&mut self) -> Result<Option<Magnetometer>, Error<I2C::Error>> {
        let trim = self.trim.ok_or(Error::NotConfigured)?;
        let mut data = [0u8; DATA_LEN];
        self.read_regs(REG_DATA_X_LSB, &mut data)?;
        if data[6] & DATA_READY == 0 {
            return Ok(None);
        }
        Ok(Some(decode(&data, &trim)?))
    }

    /// Run the normal self-test of the part, and give [`Error::SelfTestFailed`] if an axis fails.
    ///
    /// The function wakes the part, so it resets the registers of the part, and the driver is not
    /// configured after it. It gives [`Error::WrongIdentity`] before it starts the test in another
    /// part, and [`Error::NotReady`] if the part does not end the test in time.
    pub fn self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.trim = None;
        self.wake(delay)?;
        if self.probe()? != CHIP_ID_VALUE {
            return Err(Error::WrongIdentity);
        }
        self.write_reg(REG_OP_MODE, OP_MODE_SLEEP_SELF_TEST)?;
        delay.delay_ms(SELF_TEST_WAIT_MS);
        self.wait_self_test_end(delay)?;
        let mut results = [0u8; 5];
        self.read_regs(REG_DATA_X_LSB, &mut results)?;
        if !self_test_passes(&results) {
            return Err(Error::SelfTestFailed);
        }
        Ok(())
    }

    fn wait_self_test_end<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        for poll in 0..SELF_TEST_POLLS {
            let mut mode = [0u8; 1];
            self.read_regs(REG_OP_MODE, &mut mode)?;
            if mode[0] & OP_MODE_SELF_TEST == 0 {
                return Ok(());
            }
            if poll.saturating_add(1) < SELF_TEST_POLLS {
                delay.delay_ms(SELF_TEST_POLL_WAIT_MS);
            }
        }
        Err(Error::NotReady)
    }

    // Put the part in suspend mode, then in sleep mode. This resets each register except 0x4B.
    fn wake<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.write_reg(REG_POWER_CONTROL, POWER_SUSPEND)?;
        delay.delay_ms(SUSPEND_WAIT_MS);
        self.write_reg(REG_POWER_CONTROL, POWER_SLEEP)?;
        delay.delay_ms(START_UP_WAIT_MS);
        Ok(())
    }

    // The trim has no checksum, so two reads that agree are the evidence of a good transfer.
    fn read_trim(&mut self) -> Result<Trim, Error<I2C::Error>> {
        let mut first = [0u8; TRIM_LEN];
        let mut second = [0u8; TRIM_LEN];
        self.read_regs(REG_TRIM, &mut first)?;
        self.read_regs(REG_TRIM, &mut second)?;
        let trim = Trim::unpack(&first);
        if trim != Trim::unpack(&second) {
            return Err(Error::TrimMismatch);
        }
        if !trim.is_valid() {
            return Err(Error::InvalidTrim);
        }
        Ok(trim)
    }

    // Registers 0x4B and 0x4C, then 0x51 and 0x52, as `configure` wrote them.
    fn configuration_matches(&mut self) -> Result<bool, Error<I2C::Error>> {
        let mut power_and_mode = [0u8; 2];
        let mut repetitions = [0u8; 2];
        self.read_regs(REG_POWER_CONTROL, &mut power_and_mode)?;
        self.read_regs(REG_REPXY, &mut repetitions)?;
        Ok(power_and_mode == POWER_AND_MODE && repetitions == REPETITIONS)
    }

    fn write_reg(&mut self, reg: u8, val: u8) -> Result<(), Error<I2C::Error>> {
        self.i2c
            .write(self.address, &[reg, val])
            .map_err(Error::Bus)
    }

    fn read_regs(&mut self, reg: u8, out: &mut [u8]) -> Result<(), Error<I2C::Error>> {
        self.i2c
            .write_read(self.address, &[reg], out)
            .map_err(Error::Bus)
    }
}

impl<I2C: I2c> Sensor for Bmm150<I2C> {
    type Error = Error<I2C::Error>;

    /// Read the chip identity register 0x40. A part in suspend mode gives 0x00.
    fn probe(&mut self) -> Result<u8, Self::Error> {
        let mut id = [0u8; 1];
        self.read_regs(REG_CHIP_ID, &mut id)?;
        Ok(id[0])
    }

    /// Wake the part, check its identity, read its trim, start normal mode at 20 Hz with the high
    /// accuracy preset, and read back each register that it wrote.
    ///
    /// The function gives [`Error::WrongIdentity`] before any configuration write if the part
    /// does not read [`CHIP_ID_VALUE`]. It gives [`Error::TrimMismatch`] or
    /// [`Error::InvalidTrim`] for a trim that it cannot use, and [`Error::ReadBackMismatch`] if a
    /// register does not hold what it wrote.
    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.trim = None;
        self.wake(delay)?;
        if self.probe()? != CHIP_ID_VALUE {
            return Err(Error::WrongIdentity);
        }
        let trim = self.read_trim()?;
        self.write_reg(REG_REPXY, REPXY_HIGH_ACCURACY)?;
        self.write_reg(REG_REPZ, REPZ_HIGH_ACCURACY)?;
        self.write_reg(REG_OP_MODE, OP_MODE_NORMAL_20HZ)?;
        if !self.configuration_matches()? {
            return Err(Error::ReadBackMismatch);
        }
        self.trim = Some(trim);
        Ok(())
    }
}

impl<I2C: I2c> Health for Bmm150<I2C> {
    type Error = Error<I2C::Error>;

    /// Read registers 0x4B, 0x4C, 0x51 and 0x52 and compare them with the values that
    /// `configure` wrote. A part that went back to suspend mode has bit 0 of register 0x4B clear,
    /// so `health` finds it. It gives [`Error::NotConfigured`] before `configure`.
    fn health(&mut self) -> Result<(), Self::Error> {
        if self.trim.is_none() {
            return Err(Error::NotConfigured);
        }
        if !self.configuration_matches()? {
            return Err(Error::ConfigurationLost);
        }
        Ok(())
    }
}

#[cfg(kani)]
mod proofs;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
