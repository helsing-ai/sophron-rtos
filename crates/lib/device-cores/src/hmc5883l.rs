// @relation(SPH-LIB-DEV-025, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The HMC5883L magnetometer (SPH-LIB-DEV-025).
//!
//! The driver configures the part for continuous measurement and gives each sample as a
//! [`Magnetometer`] in microteslas (SPH-LIB-DEV-040).
//!
//! # Axes
//!
//! The data registers hold the axes in the order X, Z, Y. [`decode`] returns them in the order
//! X, Y, Z. The driver rotates nothing (SPH-LIB-DEV-041). The pinout drawing of the data sheet
//! (Form 900405 Rev E, page 4, top view) marks the axes as follows. A positive X reading comes
//! from a field that points to the edge with the pins 5 to 8. A positive Y reading comes from a
//! field that points to the edge with the pins 9 to 12. The drawing marks Z with a circle and a
//! dot, which is the direction out of the top face.
//!
//! # Blocking time (SPH-LIB-DEV-037)
//!
//! No function waits on a delay. Each function blocks only for its bus transfers. The figures
//! assume the lowest bus clock that the part supports, 100 kHz, and 9 bit times for each byte on
//! the wire, the address bytes included, so 90 us for each byte. The part does not stretch the
//! clock. A faster bus gives a proportionally shorter time.
//!
//! | Function | Bytes on the wire | Worst-case blocking time |
//! | --- | --- | --- |
//! | `configure` | 6 (identity) + 3 * 3 (writes) + 5 (read-back) = 20 | 1.8 ms |
//! | `read` | 4 (status) + 9 (data) = 13 | 1.2 ms |
//! | `health` | 5 | 0.5 ms |
//! | `self_test` | see the self-test section | 2.0 s |
//!
//! The part has no FIFO.
//!
//! # Identity, configuration and health
//!
//! [`Sensor::configure`] reads identification registers A, B and C first. It gives
//! [`Error::WrongPart`] and writes nothing if they do not read `H43` (SPH-LIB-DEV-031). After
//! its writes it reads back configuration registers A and B, and gives
//! [`Error::ReadBackMismatch`] for a difference (SPH-LIB-DEV-032). It does not read the mode
//! register: a read of the mode register sets the LOCK bit, and the part then gives no new data
//! until the host reads all six data registers. [`Health::health`] repeats the compare of the two
//! configuration registers and gives [`Error::ConfigurationLost`] for a difference
//! (SPH-LIB-DEV-033). A reset of the part restores configuration A, so `health` detects it.
//!
//! # Freshness
//!
//! [`Hmc5883l::read`] reads the status register once. It gives `Ok(None)` when the RDY bit is
//! clear (SPH-LIB-DEV-034). In continuous mode the data sheet (page 16) says that RDY clears when
//! the part starts its next write to the data registers, and it does not say that a read of the
//! data clears RDY. A read that is faster than the 15 Hz output rate can then give the same sample
//! twice.
//!
//! # Gain change
//!
//! The part applies a new gain from its second measurement after the write of configuration
//! register B (data sheet, page 13). The first measurement after the write uses the previous gain.
//! After each write of configuration register B, [`Hmc5883l::read`] reads and discards the next two
//! samples and gives `Ok(None)` for each of them. The first sample that it gives has the new
//! gain. The count of two assumes that the host read each earlier sample before the write. The data
//! sheet does not say what the part does with a completed sample that the host did not read.
//!
//! # Range and saturation
//!
//! The data registers hold a 12-bit value, from -2048 (0xF800) to 2047 (0x07FF) for every gain
//! (data sheet, page 13). A count at -2048 or 2047 is at a limit of that format. An axis that holds
//! [`OVERFLOW_VALUE`], -4096, shows an ADC overflow or underflow (page 15). [`decode`] and
//! [`Hmc5883l::read`] refuse a sample with an axis at a format limit or at [`OVERFLOW_VALUE`] with
//! [`DecodeError::Saturated`] or [`Error::Saturated`]. The `channels` mask names each such axis:
//! bit 0 is X, bit 1 is Y, bit 2 is Z (SPH-LIB-DEV-062). Any other count outside the format gives
//! [`DecodeError::OutOfRange`] or [`Error::OutOfRange`] (SPH-LIB-DEV-036), also when another axis is
//! saturated, because such a count shows a fault. A scaled value that is not finite gives
//! [`DecodeError::NotFinite`] or [`Error::NotFinite`].
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes these registers only, each documented as read/write in the register list of
//! the data sheet (page 11):
//!
//! | Register | Address | Values |
//! | --- | --- | --- |
//! | Configuration A | 0x00 | 0x70: 8 samples averaged, 15 Hz, normal measurement; 0x71, the positive bias, during `self_test` |
//! | Configuration B | 0x01 | The value of a [`Gain`], in bits 7 to 5 only |
//! | Mode | 0x02 | 0x00: continuous measurement |
//!
//! CRA7 is reserved and set to 0 (table 4). CRB4 to CRB0 must be 0 (table 8). MR7 (HS) and MR6 to
//! MR2 are 0 (table 10).
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The driver applies no correction. [`Hmc5883l::set_gain`] selects a range of the part and the
//! scale that the data sheet gives for it, which is not a correction. The data sheet (page 20)
//! shows a compensation of the scale from the self-test result. The driver does not apply it,
//! because it is a correction from samples.
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! [`Hmc5883l::self_test`] runs the positive self-test of the data sheet (page 19). It writes
//! configuration A with the positive bias, then a gain and the continuous mode. For each set of
//! data the part measures the field, then the field with an internal bias of about 1.1 gauss, and
//! gives the difference. The first set after a gain change has the previous gain, so the function
//! discards two sets and judges the next one. Each axis must be inside the limits of the
//! specification table (page 2) for that gain: 243 to 575 counts at gain 5 (+/-4.7 Ga). When an
//! axis is outside, the procedure of the data sheet repeats the test at gain 6, with the limits 206
//! to 487, and at gain 7, with the limits 143 to 339. When the test at gain 7 fails too, the
//! function gives [`Error::SelfTestFailed`].
//!
//! After the test, the function writes configuration A and B with the values of `configure` and
//! [`Hmc5883l::set_gain`], reads them back, and makes [`Hmc5883l::read`] discard the next two
//! samples. It does this also when the test fails.
//!
//! The data sheet names no condition of the part for the test. The bias field adds to the field
//! around the part, so a field that changes during one set can change the result.
//!
//! The function reads the status register every 10 ms, for at most 210 ms for each set of data.
//! The first set after a write of configuration A comes after two output periods, 133 ms at 15 Hz
//! (page 14). Three gains of three sets each take at most 1.9 s. With the restore and the bus
//! transfers, the worst-case blocking time is 2.0 s.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! The DRDY pin (pin 15) of the part goes low for 250 us when the part places a sample in the data
//! registers. A pull-up inside the part holds it high at other times (table 1). The signal is a
//! pulse for each sample. No register of the part selects the drive or the polarity of the pin, so
//! no configuration makes it push-pull and active high. The driver does not use the pin.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{saturated_channels, Magnetometer, Sensor};

/// 7-bit bus address of the part.
pub const ADDRESS: u8 = 0x1E;

/// Value of identification register A (ASCII `H`). [`Sensor::probe`] returns it
/// when the three identification registers match.
pub const CHIP_ID_VALUE: u8 = 0x48;
const ID_B_VALUE: u8 = 0x34;
const ID_C_VALUE: u8 = 0x33;

/// Value that an axis holds after an ADC overflow or underflow.
pub const OVERFLOW_VALUE: i16 = -4096;

const REG_CONFIG_A: u8 = 0x00;
const REG_CONFIG_B: u8 = 0x01;
const REG_MODE: u8 = 0x02;
const REG_DATA_X_MSB: u8 = 0x03;
const REG_STATUS: u8 = 0x09;
const REG_ID_A: u8 = 0x0A;

// 8 samples averaged, 15 Hz output rate, normal measurement.
const CONFIG_A_8AVG_15HZ: u8 = 0x60 | 0x10;
// MS1:MS0 = 01: the positive bias configuration of the self-test (table 6).
const CONFIG_A_POSITIVE_BIAS: u8 = 0x01;
const MODE_CONTINUOUS: u8 = 0x00;
const STATUS_RDY: u8 = 0x01;

// The samples that `read` discards after a write of configuration register B. The part applies the
// new gain from its second measurement, so the first sample after the write has the old gain.
const GAIN_SETTLE_SAMPLES: u8 = 2;

const GAUSS_TO_MICROTESLA: f32 = 100.0;

// The wait before each status read of the self-test, in milliseconds, and the reads for one set of
// data. 21 reads span 210 ms, more than the 133 ms to the first set after a configuration write.
const SELF_TEST_POLL_WAIT_MS: u32 = 10;
const SELF_TEST_POLLS: u32 = 21;

/// The gains of the self-test, in the order of the procedure of the data sheet, with the lowest
/// and the highest count of an axis that passes (data sheet, pages 2 and 19).
const SELF_TEST_STEPS: [(Gain, i16, i16); 3] = [
    (Gain::Ga4_7, 243, 575),
    (Gain::Ga5_6, 206, 487),
    (Gain::Ga8_1, 143, 339),
];

/// Gain setting of the part. It selects the field range and the counts per gauss.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Gain {
    /// Range +/-0.88 Ga.
    Ga0_88,
    /// Range +/-1.3 Ga. This is the gain that `configure` sets.
    Ga1_3,
    /// Range +/-1.9 Ga.
    Ga1_9,
    /// Range +/-2.5 Ga.
    Ga2_5,
    /// Range +/-4.0 Ga.
    Ga4_0,
    /// Range +/-4.7 Ga.
    Ga4_7,
    /// Range +/-5.6 Ga.
    Ga5_6,
    /// Range +/-8.1 Ga.
    Ga8_1,
}

impl Gain {
    /// The value of configuration register B for this gain.
    pub const fn register_value(self) -> u8 {
        match self {
            Gain::Ga0_88 => 0x00,
            Gain::Ga1_3 => 0x20,
            Gain::Ga1_9 => 0x40,
            Gain::Ga2_5 => 0x60,
            Gain::Ga4_0 => 0x80,
            Gain::Ga4_7 => 0xA0,
            Gain::Ga5_6 => 0xC0,
            Gain::Ga8_1 => 0xE0,
        }
    }

    /// The counts per gauss for this gain.
    pub const fn counts_per_gauss(self) -> f32 {
        match self {
            Gain::Ga0_88 => 1370.0,
            Gain::Ga1_3 => 1090.0,
            Gain::Ga1_9 => 820.0,
            Gain::Ga2_5 => 660.0,
            Gain::Ga4_0 => 440.0,
            Gain::Ga4_7 => 390.0,
            Gain::Ga5_6 => 330.0,
            Gain::Ga8_1 => 230.0,
        }
    }
}

/// The lowest count that the data registers give for a measurement (0xF800).
pub const MIN_COUNT: i16 = -2048;

/// The highest count that the data registers give for a measurement (0x07FF).
pub const MAX_COUNT: i16 = 2047;

/// The reason that a sample does not decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// At least one axis is at [`MIN_COUNT`], at [`MAX_COUNT`] or at [`OVERFLOW_VALUE`].
    Saturated {
        /// One bit for each saturated axis: bit 0 is X, bit 1 is Y, bit 2 is Z.
        channels: u8,
    },
    /// At least one axis holds a count outside [`MIN_COUNT`] to [`MAX_COUNT`] that is not
    /// [`OVERFLOW_VALUE`].
    OutOfRange,
    /// The scale gives a value that is not finite.
    NotFinite,
}

/// The reason that a function of the driver fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The bus failed.
    Bus(E),
    /// The identification registers do not read `H43`, so the part is not an HMC5883L.
    WrongPart,
    /// A configuration register that `configure` wrote does not read back with the value that it
    /// wrote.
    ReadBackMismatch,
    /// A function that needs a configured part ran before `configure` succeeded.
    NotConfigured,
    /// A configuration register does not hold the value that `configure` wrote.
    ConfigurationLost,
    /// At least one axis is at [`MIN_COUNT`], at [`MAX_COUNT`] or at [`OVERFLOW_VALUE`].
    Saturated {
        /// One bit for each saturated axis: bit 0 is X, bit 1 is Y, bit 2 is Z.
        channels: u8,
    },
    /// At least one axis holds a count outside [`MIN_COUNT`] to [`MAX_COUNT`] that is not
    /// [`OVERFLOW_VALUE`].
    OutOfRange,
    /// The scale gives a value that is not finite.
    NotFinite,
    /// The status register did not show a set of data during the self-test, in the allowed reads.
    NotReady,
    /// An axis of the self-test is outside the limits of the data sheet at each gain of the test.
    SelfTestFailed,
}

impl<E> From<DecodeError> for Error<E> {
    fn from(error: DecodeError) -> Self {
        if let DecodeError::Saturated { channels } = error {
            return Error::Saturated { channels };
        }
        if error == DecodeError::OutOfRange {
            return Error::OutOfRange;
        }
        Error::NotFinite
    }
}

/// Refuse an axis outside the output range of the data registers, then a saturated axis.
fn check_counts(counts: [i16; 3]) -> Result<(), DecodeError> {
    let fault = counts
        .iter()
        .any(|c| !(MIN_COUNT..=MAX_COUNT).contains(c) && *c != OVERFLOW_VALUE);
    if fault {
        return Err(DecodeError::OutOfRange);
    }
    let wide = counts.map(i32::from);
    let at_format_limit = saturated_channels(&wide, i32::from(MIN_COUNT), i32::from(MAX_COUNT));
    let overflowed =
        saturated_channels(&wide, i32::from(OVERFLOW_VALUE), i32::from(OVERFLOW_VALUE));
    let channels = at_format_limit | overflowed;
    if channels != 0 {
        return Err(DecodeError::Saturated { channels });
    }
    Ok(())
}

/// Give the raw counts of the six data bytes, in the register order X, Z, Y, as X, Y, Z.
fn raw_axes(data: &[u8; 6]) -> [i16; 3] {
    [
        i16::from_be_bytes([data[0], data[1]]),
        i16::from_be_bytes([data[4], data[5]]),
        i16::from_be_bytes([data[2], data[3]]),
    ]
}

/// Give true when each axis of a self-test set is inside `low` to `high` counts.
fn self_test_passes(data: &[u8; 6], low: i16, high: i16) -> bool {
    raw_axes(data).iter().all(|c| (low..=high).contains(c))
}

/// Decode the six data bytes, in the register order X, Z, Y, into microteslas.
///
/// Each axis is a big-endian two's complement value. `counts_per_gauss` comes
/// from [`Gain::counts_per_gauss`]. One gauss is 100 microteslas.
pub fn decode(data: &[u8; 6], counts_per_gauss: f32) -> Result<Magnetometer, DecodeError> {
    let [x, y, z] = raw_axes(data);
    check_counts([x, y, z])?;
    let to_microtesla = |counts: i16| f32::from(counts) / counts_per_gauss * GAUSS_TO_MICROTESLA;
    let field = [to_microtesla(x), to_microtesla(y), to_microtesla(z)];
    if !field.iter().all(|v| v.is_finite()) {
        return Err(DecodeError::NotFinite);
    }
    Ok(Magnetometer {
        magnetic_field_microtesla: field,
    })
}

/// Reduce the three identification bytes to the one byte that [`Sensor::probe`]
/// returns. The result equals [`CHIP_ID_VALUE`] only if all three bytes match.
fn identity_byte(id: [u8; 3]) -> u8 {
    let expected = [CHIP_ID_VALUE, ID_B_VALUE, ID_C_VALUE];
    for (got, want) in id.iter().zip(expected.iter()) {
        if got != want {
            // A mismatch must never look like a match.
            return if *got == CHIP_ID_VALUE { 0x00 } else { *got };
        }
    }
    CHIP_ID_VALUE
}

/// HMC5883L over a blocking `I2c` bus.
pub struct Hmc5883l<I2C> {
    i2c: I2C,
    gain: Gain,
    // True after `configure` succeeded. `health` compares against what `configure` wrote.
    configured: bool,
    // The samples that `read` still discards because the part has not applied the gain yet.
    settle_samples: u8,
}

impl<I2C: I2c> Hmc5883l<I2C> {
    /// Wrap an owned I2C bus. The gain is [`Gain::Ga1_3`], as after `configure`.
    pub fn new(i2c: I2C) -> Self {
        Self {
            i2c,
            gain: Gain::Ga1_3,
            configured: false,
            settle_samples: 0,
        }
    }

    /// Recover the underlying I2C bus.
    pub fn release(self) -> I2C {
        self.i2c
    }

    /// The gain that [`Hmc5883l::read`] uses to scale a sample.
    pub fn gain(&self) -> Gain {
        self.gain
    }

    /// Write the gain to the part and use it for the samples that [`Hmc5883l::read`] gives
    /// next. The part applies a new gain from its second measurement, so `read` discards the next
    /// two samples and gives `Ok(None)` for them.
    pub fn set_gain(&mut self, gain: Gain) -> Result<(), I2C::Error> {
        self.write_reg(REG_CONFIG_B, gain.register_value())?;
        self.gain = gain;
        self.settle_samples = GAIN_SETTLE_SAMPLES;
        Ok(())
    }

    /// Read the three identification bytes, in the order A, B, C.
    pub fn read_identity(&mut self) -> Result<[u8; 3], I2C::Error> {
        let mut id = [0u8; 3];
        self.i2c.write_read(ADDRESS, &[REG_ID_A], &mut id)?;
        Ok(id)
    }

    /// Read the status register once. Give `Ok(None)` when the part has no new sample, or when
    /// the sample still has the previous gain after [`Hmc5883l::set_gain`]. Otherwise read the
    /// six data bytes and decode them.
    pub fn read(&mut self) -> Result<Option<Magnetometer>, Error<I2C::Error>> {
        let mut status = [0u8; 1];
        self.i2c
            .write_read(ADDRESS, &[REG_STATUS], &mut status)
            .map_err(Error::Bus)?;
        if status[0] & STATUS_RDY == 0 {
            return Ok(None);
        }
        let mut data = [0u8; 6];
        self.i2c
            .write_read(ADDRESS, &[REG_DATA_X_MSB], &mut data)
            .map_err(Error::Bus)?;
        if self.settle_samples > 0 {
            self.settle_samples = self.settle_samples.saturating_sub(1);
            return Ok(None);
        }
        let sample = decode(&data, self.gain.counts_per_gauss())?;
        Ok(Some(sample))
    }

    /// Run the positive self-test of the part, then restore the configuration of `configure` and
    /// [`Hmc5883l::set_gain`].
    ///
    /// The function gives [`Error::NotConfigured`] before `configure`, [`Error::SelfTestFailed`]
    /// when an axis is outside the limits at each gain of the test, [`Error::NotReady`] when the
    /// part gives no set of data in the allowed reads, and [`Error::ReadBackMismatch`] when the
    /// restored configuration does not read back. The module documentation gives the procedure, the
    /// limits and the worst-case blocking time of 2.0 s.
    pub fn self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        let outcome = self.run_self_test(delay);
        self.restore_configuration()?;
        outcome
    }

    // The steps of the self-test with the bias on. The caller restores the configuration.
    fn run_self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.write_reg(REG_CONFIG_A, CONFIG_A_8AVG_15HZ | CONFIG_A_POSITIVE_BIAS)
            .map_err(Error::Bus)?;
        for (gain, low, high) in SELF_TEST_STEPS {
            self.write_reg(REG_CONFIG_B, gain.register_value())
                .map_err(Error::Bus)?;
            self.write_reg(REG_MODE, MODE_CONTINUOUS)
                .map_err(Error::Bus)?;
            for _ in 0..GAIN_SETTLE_SAMPLES {
                self.read_ready_data(delay)?;
            }
            if self_test_passes(&self.read_ready_data(delay)?, low, high) {
                return Ok(());
            }
        }
        Err(Error::SelfTestFailed)
    }

    // Write the configuration that `configure` and `set_gain` wrote, and read it back. The part
    // applies the gain from its second measurement, so `read` discards the next two samples.
    fn restore_configuration(&mut self) -> Result<(), Error<I2C::Error>> {
        self.write_reg(REG_CONFIG_A, CONFIG_A_8AVG_15HZ)
            .map_err(Error::Bus)?;
        self.write_reg(REG_CONFIG_B, self.gain.register_value())
            .map_err(Error::Bus)?;
        self.settle_samples = GAIN_SETTLE_SAMPLES;
        if self.read_configuration().map_err(Error::Bus)? != self.expected_configuration() {
            return Err(Error::ReadBackMismatch);
        }
        Ok(())
    }

    // Read the status register until RDY is set, then read the six data bytes.
    fn read_ready_data<D: DelayNs>(&mut self, delay: &mut D) -> Result<[u8; 6], Error<I2C::Error>> {
        for _ in 0..SELF_TEST_POLLS {
            delay.delay_ms(SELF_TEST_POLL_WAIT_MS);
            let mut status = [0u8; 1];
            self.i2c
                .write_read(ADDRESS, &[REG_STATUS], &mut status)
                .map_err(Error::Bus)?;
            if status[0] & STATUS_RDY != 0 {
                let mut data = [0u8; 6];
                self.i2c
                    .write_read(ADDRESS, &[REG_DATA_X_MSB], &mut data)
                    .map_err(Error::Bus)?;
                return Ok(data);
            }
        }
        Err(Error::NotReady)
    }

    fn write_reg(&mut self, reg: u8, val: u8) -> Result<(), I2C::Error> {
        self.i2c.write(ADDRESS, &[reg, val])
    }

    // Read configuration registers A and B in one burst.
    fn read_configuration(&mut self) -> Result<[u8; 2], I2C::Error> {
        let mut config = [0u8; 2];
        self.i2c.write_read(ADDRESS, &[REG_CONFIG_A], &mut config)?;
        Ok(config)
    }

    fn expected_configuration(&self) -> [u8; 2] {
        [CONFIG_A_8AVG_15HZ, self.gain.register_value()]
    }
}

impl<I2C: I2c> Sensor for Hmc5883l<I2C> {
    type Error = Error<I2C::Error>;

    /// Read the identification registers. The result is [`CHIP_ID_VALUE`] only
    /// if registers A, B and C all match `H43`. Otherwise it is the first byte
    /// that differs, or 0x00 if that byte equals [`CHIP_ID_VALUE`].
    fn probe(&mut self) -> Result<u8, Self::Error> {
        self.read_identity().map(identity_byte).map_err(Error::Bus)
    }

    /// Check the identification registers, start continuous measurement with 8 averaged samples
    /// at 15 Hz and the gain [`Gain::Ga1_3`], and read back configuration registers A and B.
    ///
    /// The function gives [`Error::WrongPart`] before any write if the part is not an HMC5883L. It
    /// gives [`Error::ReadBackMismatch`] if a register does not hold what it wrote.
    ///
    /// The sequence has no wait, so `delay` is not used. The caller must not
    /// call `configure` before the power-up time of the part has passed. The
    /// first sample comes one measurement period after the mode write, and
    /// [`Hmc5883l::read`] gives `Ok(None)` until then.
    fn configure<D: DelayNs>(&mut self, _delay: &mut D) -> Result<(), Self::Error> {
        self.configured = false;
        if self.probe()? != CHIP_ID_VALUE {
            return Err(Error::WrongPart);
        }
        self.gain = Gain::Ga1_3;
        self.settle_samples = 0;
        self.write_reg(REG_CONFIG_A, CONFIG_A_8AVG_15HZ)
            .map_err(Error::Bus)?;
        self.write_reg(REG_CONFIG_B, self.gain.register_value())
            .map_err(Error::Bus)?;
        self.write_reg(REG_MODE, MODE_CONTINUOUS)
            .map_err(Error::Bus)?;
        if self.read_configuration().map_err(Error::Bus)? != self.expected_configuration() {
            return Err(Error::ReadBackMismatch);
        }
        self.configured = true;
        Ok(())
    }
}

impl<I2C: I2c> Health for Hmc5883l<I2C> {
    type Error = Error<I2C::Error>;

    /// Read configuration registers A and B and compare them with the values that `configure` and
    /// [`Hmc5883l::set_gain`] wrote. It gives [`Error::NotConfigured`] before `configure`.
    fn health(&mut self) -> Result<(), Self::Error> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        if self.read_configuration().map_err(Error::Bus)? != self.expected_configuration() {
            return Err(Error::ConfigurationLost);
        }
        Ok(())
    }
}

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
