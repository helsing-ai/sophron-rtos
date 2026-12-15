// @relation(SPH-LIB-DEV-029, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The ADXL345 accelerometer (SPH-LIB-DEV-029), on SPI mode 3.
//!
//! A read sets bit 7 of the register byte. A multi-byte read also sets bit 6, so that the device
//! increments the register address. A write sends the register byte, then the value. The driver
//! never holds the SPI clock: the caller's `SpiDevice` sets it and frames chip-select.
//!
//! The decode of a sample is a pure function. The driver owns no time source: each wait comes from
//! the `DelayNs` that the caller gives.
//!
//! # Blocking time
//!
//! - `configure` waits for nothing. It makes 11 SPI transfers of at most 2 bytes (DEVID, five
//!   writes, five read-backs). At the bring-up clock of 400 kHz this takes less than 1 ms. The
//!   worst case is 1 ms.
//! - `read_sample` makes 2 SPI transfers of at most 7 bytes, with no wait. The worst case is 1 ms.
//! - `health` makes 5 SPI transfers of 2 bytes, with no wait. The worst case is 1 ms.
//! - `bring_up` takes at most 502 ms: 100 ms power-up wait, 4 retry waits of 100 ms, 1 ms for the
//!   5 DEVID reads and 1 ms for `configure`.
//! - `self_test` takes at most 145 ms: 28 samples, each after at most 5 status reads with a wait
//!   of 1 ms before each, and 5 ms of bus transfers.
//!
//! # Freshness
//!
//! A read checks DATA_READY (INT_SOURCE bit 7) first, and gives `Ok(None)` when it is clear. The
//! part sets DATA_READY whether or not the interrupt is enabled, and a read of the data registers
//! clears it (data sheet Rev. 0, page 17, INT_SOURCE). Because the driver reads INT_SOURCE only to
//! test the bit, any other flag in the register is ignored.
//!
//! # FIFO
//!
//! The driver writes no FIFO register, so the FIFO stays in bypass mode, its reset state (FIFO_CTL
//! reset value 0x00, table 16 and table 19). In bypass mode the FIFO stays empty (page 12), and the
//! read gives the newest sample, never an old one.
//!
//! # Range and saturation
//!
//! `DATA_FORMAT` selects full resolution at plus or minus 16 g, which is 13 bits (table 1): -4096
//! to 4095 counts. A count at either limit of that format can be a clipped value, and
//! [`Adxl345::read_sample`] refuses it with [`Error::Saturated`], whose `channels` mask names each
//! such axis: bit 0 is X, bit 1 is Y, bit 2 is Z (SPH-LIB-DEV-062). A count outside the format
//! gives [`Error::OutOfRange`] (SPH-LIB-DEV-036), also when another axis is saturated.
//!
//! # Axes
//!
//! Figure 16 of the data sheet (Rev. 0, page 22) and the top view of figure 2 mark the axes +x, +y
//! and +z of the part. The output of an axis increases when the part accelerates along its arrow.
//! The driver gives the axes X, Y and Z in the order of the registers, with their sign, and rotates
//! nothing.
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes these registers only, each R/W in the register map of the data sheet (table
//! 16):
//!
//! | Register | Address | Values |
//! | --- | --- | --- |
//! | BW_RATE | 0x2C | 0x0E: 1600 Hz output data rate, 800 Hz bandwidth, normal power (table 6) |
//! | POWER_CTL | 0x2D | 0x08: measure mode |
//! | INT_ENABLE | 0x2E | 0x80 with a [`DataReadyPin`], to enable DATA_READY; 0x00 without |
//! | INT_MAP | 0x2F | 0x80 for [`DataReadyPin::Int2`]; 0x00 otherwise |
//! | DATA_FORMAT | 0x31 | 0x0B: full resolution, plus or minus 16 g, INT_INVERT clear; 0x8B during `self_test` |
//!
//! Bits 7 to 5 of BW_RATE, bits 7 and 6 of POWER_CTL and bit 4 of DATA_FORMAT are 0 (page 16 and
//! page 17), and the driver writes them as 0.
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The driver applies no correction. It does not write OFSX, OFSY or OFSZ, the user offset
//! registers of the part (page 15).
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! [`Adxl345::self_test`] follows "Using Self-Test" of the data sheet (page 21). The data rate of
//! `configure`, 1600 Hz, meets the condition of 100 Hz or more, and full resolution at 16 g is the
//! recommended mode. The function averages 10 samples with SELF_TEST clear, sets SELF_TEST in
//! DATA_FORMAT, discards 4 samples while the output settles, and averages 10 samples again. The
//! change of each axis must be inside table 12: X 50 to 540 counts, Y -540 to -50 counts, Z 75 to
//! 875 counts. A change outside gives [`Error::SelfTestFailed`]. The function then clears
//! SELF_TEST, reads back the configuration of `configure`, and discards 4 samples, also when the
//! test fails.
//!
//! The part must not move during the test: the data sheet assumes that the sensor does not move
//! between the two averages (page 21).
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! [`Adxl345::with_data_ready`] gives a driver whose `configure` maps DATA_READY to INT1 or INT2
//! (INT_MAP) and enables it (INT_ENABLE). INT_INVERT is clear, so the pin is active high (page
//! 17). The signal is a level: DATA_READY is set while new data is available, and a read of the
//! data registers clears it (page 12 and page 17). The part has no pulse mode. The data sheet does
//! not state the output stage of INT1 and INT2, and no register selects it.

use embedded_hal::delay::DelayNs;
use embedded_hal::spi::{Operation, SpiDevice};

use crate::health::Health;
use crate::sensor::{saturated_channels, Accelerometer, Sensor};

/// The value of the DEVID register.
pub const DEVICE_ID_VALUE: u8 = 0xE5;

/// Metres per second squared for one count, at full resolution and plus or minus 16 g.
pub const SCALE_MPS2_PER_COUNT: f32 = 0.038246;

/// The lowest count of full resolution at plus or minus 16 g (13 bits, signed).
pub const COUNT_MIN: i16 = -4096;

/// The highest count of full resolution at plus or minus 16 g (13 bits, signed).
pub const COUNT_MAX: i16 = 4095;

/// The number of tries to read the DEVID register in [`Adxl345::bring_up`].
pub const DEVICE_ID_TRIES: u8 = 5;

/// The wait after power-up, in milliseconds, before the first DEVID read.
pub const POWER_UP_DELAY_MS: u32 = 100;

/// The wait between two DEVID tries, in milliseconds.
pub const DEVICE_ID_RETRY_DELAY_MS: u32 = 100;

/// The number of bytes of one sample (X, Y, Z; two bytes each).
pub const SAMPLE_BYTES: usize = 6;

const READ_BIT: u8 = 0x80;
const MULTI_BYTE_BIT: u8 = 0x40;

const REG_DEVID: u8 = 0x00;
const REG_INT_SOURCE: u8 = 0x30;
const REG_BW_RATE: u8 = 0x2C;
const REG_POWER_CTL: u8 = 0x2D;
const REG_DATA_FORMAT: u8 = 0x31;
const REG_DATAX0: u8 = 0x32;

const REG_INT_ENABLE: u8 = 0x2E;
const REG_INT_MAP: u8 = 0x2F;

/// DATA_READY, bit 7 of INT_SOURCE, INT_ENABLE and INT_MAP.
const INT_SOURCE_DATA_READY: u8 = 0x80;
/// DATA_READY in INT_ENABLE: the interrupt output is on.
const INT_ENABLE_DATA_READY: u8 = 0x80;
/// DATA_READY in INT_MAP: a 1 sends the interrupt to INT2, a 0 to INT1.
const INT_MAP_DATA_READY_INT2: u8 = 0x80;
/// The value of INT_ENABLE and INT_MAP with no interrupt.
const INT_NONE: u8 = 0x00;
/// SELF_TEST, bit 7 of DATA_FORMAT.
const DATA_FORMAT_SELF_TEST: u8 = 0x80;

/// The self-test limits of the output change of each axis, X, Y and Z, in counts at full
/// resolution (data sheet table 12).
const SELF_TEST_LIMITS: [(i32, i32); 3] = [(50, 540), (-540, -50), (75, 875)];
/// The samples of each average of the self-test.
const SELF_TEST_SAMPLES: i32 = 10;
/// The samples that the self-test discards after a change of SELF_TEST, while the output settles.
const SELF_TEST_SETTLE_SAMPLES: u32 = 4;
/// The status reads for one sample of the self-test, and the wait before each read.
const SELF_TEST_POLLS: u32 = 5;
const SELF_TEST_POLL_WAIT_MS: u32 = 1;

/// Measure mode.
const POWER_CTL_MEASURE: u8 = 0x08;
/// Full resolution, plus or minus 16 g.
const DATA_FORMAT_FULL_RES_16G: u8 = 0x0B;
/// 1600 Hz output data rate, 800 Hz bandwidth (data sheet table 6).
const BW_RATE_800_HZ: u8 = 0x0E;

/// The interrupt pin of the part that carries DATA_READY.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataReadyPin {
    /// The INT1 pin.
    Int1,
    /// The INT2 pin.
    Int2,
}

/// The failure of a driver call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The SPI bus failed.
    Bus(E),
    /// The DEVID register held another value. The field is the last value read.
    WrongDevice(u8),
    /// A register did not hold the value that `configure` wrote.
    Readback {
        /// The register address.
        register: u8,
        /// The value that `configure` wrote.
        expected: u8,
        /// The value that the read gave.
        actual: u8,
    },
    /// A register of the part no longer holds the value that `configure` wrote.
    ConfigurationLost {
        /// The register address.
        register: u8,
        /// The value that `configure` wrote.
        expected: u8,
        /// The value that the read gave.
        actual: u8,
    },
    /// `health` or `self_test` ran before `configure` succeeded.
    NotConfigured,
    /// A count of the sample is outside the range of the configuration, or a value is not finite.
    OutOfRange,
    /// A count is at a limit of the 13-bit format, [`COUNT_MIN`] or [`COUNT_MAX`].
    Saturated {
        /// One bit for each saturated axis: bit 0 is X, bit 1 is Y, bit 2 is Z.
        channels: u8,
    },
    /// DATA_READY did not come during the self-test in the allowed status reads.
    NotReady,
    /// The self-test change of an axis is outside the limits of the data sheet.
    SelfTestFailed,
}

impl<E> From<E> for Error<E> {
    fn from(e: E) -> Self {
        Self::Bus(e)
    }
}

/// An ADXL345 on a blocking `SpiDevice`.
pub struct Adxl345<SPI> {
    spi: SPI,
    configured: bool,
    data_ready: Option<DataReadyPin>,
}

impl<SPI: SpiDevice> Adxl345<SPI> {
    /// Wrap an owned `SpiDevice`. The call does no bus traffic. `configure` enables no interrupt.
    pub fn new(spi: SPI) -> Self {
        Self {
            spi,
            configured: false,
            data_ready: None,
        }
    }

    /// Wrap an owned `SpiDevice`, with a `configure` that puts DATA_READY on `pin`, active high.
    /// The call does no bus traffic.
    pub fn with_data_ready(spi: SPI, pin: DataReadyPin) -> Self {
        Self {
            spi,
            configured: false,
            data_ready: Some(pin),
        }
    }

    /// The configuration registers that `configure` writes, as (register, value) pairs in write
    /// order. INT_MAP comes before INT_ENABLE, so that the interrupt is on its pin before it is
    /// enabled (page 12).
    fn configuration(&self) -> [(u8, u8); 5] {
        let (map, enable) = data_ready_registers(self.data_ready);
        [
            (REG_POWER_CTL, POWER_CTL_MEASURE),
            (REG_DATA_FORMAT, DATA_FORMAT_FULL_RES_16G),
            (REG_BW_RATE, BW_RATE_800_HZ),
            (REG_INT_MAP, map),
            (REG_INT_ENABLE, enable),
        ]
    }

    /// Read back each configuration register and give the first that differs, as (register,
    /// expected, actual).
    fn first_difference(&mut self) -> Result<Option<(u8, u8, u8)>, SPI::Error> {
        for (register, expected) in self.configuration() {
            let actual = self.read_reg(register)?;
            if actual != expected {
                return Ok(Some((register, expected, actual)));
            }
        }
        Ok(None)
    }

    /// Recover the underlying `SpiDevice`.
    pub fn release(self) -> SPI {
        self.spi
    }

    fn read_reg(&mut self, reg: u8) -> Result<u8, SPI::Error> {
        let mut value = [0u8; 1];
        self.spi.transaction(&mut [
            Operation::Write(&[reg | READ_BIT]),
            Operation::Read(&mut value),
        ])?;
        Ok(value[0])
    }

    fn write_reg(&mut self, reg: u8, value: u8) -> Result<(), SPI::Error> {
        self.spi.write(&[reg, value])
    }

    /// Read the DEVID register once. The caller compares it with [`DEVICE_ID_VALUE`].
    pub fn device_id(&mut self) -> Result<u8, SPI::Error> {
        self.read_reg(REG_DEVID)
    }

    /// Read the six data registers in one burst.
    fn read_data(&mut self) -> Result<[u8; SAMPLE_BYTES], SPI::Error> {
        let mut raw = [0u8; SAMPLE_BYTES];
        self.spi.transaction(&mut [
            Operation::Write(&[REG_DATAX0 | READ_BIT | MULTI_BYTE_BIT]),
            Operation::Read(&mut raw),
        ])?;
        Ok(raw)
    }

    /// Read one sample from the six data registers in one burst, when the part has one.
    ///
    /// The call reads INT_SOURCE first. It gives `Ok(None)` when DATA_READY is clear, which is not
    /// an error. It gives `Error::OutOfRange` for a sample outside the measuring range, and
    /// `Error::Saturated` for a count at a limit of the format.
    pub fn read_sample(&mut self) -> Result<Option<Accelerometer>, Error<SPI::Error>> {
        if self.read_reg(REG_INT_SOURCE)? & INT_SOURCE_DATA_READY == 0 {
            return Ok(None);
        }
        let raw = self.read_data()?;
        if !counts_in_range(&raw) {
            return Err(Error::OutOfRange);
        }
        let channels = saturated_axes(&raw);
        if channels != 0 {
            return Err(Error::Saturated { channels });
        }
        let sample = decode(&raw);
        if !sample.acceleration_m_s2.iter().all(|a| a.is_finite()) {
            return Err(Error::OutOfRange);
        }
        Ok(Some(sample))
    }

    /// Wait for power-up, read DEVID with a bounded retry, refuse another device, then configure.
    ///
    /// A bus error ends the call at once. It is never read as an identity value.
    pub fn bring_up<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        delay.delay_ms(POWER_UP_DELAY_MS);
        let mut id = 0;
        for attempt in 0..DEVICE_ID_TRIES {
            if attempt > 0 {
                delay.delay_ms(DEVICE_ID_RETRY_DELAY_MS);
            }
            id = self.device_id()?;
            if id == DEVICE_ID_VALUE {
                return self.write_configuration();
            }
        }
        Err(Error::WrongDevice(id))
    }

    fn write_configuration(&mut self) -> Result<(), Error<SPI::Error>> {
        self.configured = false;
        for (reg, value) in self.configuration() {
            self.write_reg(reg, value)?;
        }
        if let Some((register, expected, actual)) = self.first_difference()? {
            return Err(Error::Readback {
                register,
                expected,
                actual,
            });
        }
        self.configured = true;
        Ok(())
    }

    /// Run the self-test of the part, then restore the configuration of `configure`.
    ///
    /// The call gives [`Error::NotConfigured`] before `configure`, [`Error::SelfTestFailed`] when
    /// the change of an axis is outside the limits of the data sheet, [`Error::NotReady`] when a
    /// sample does not come in the allowed status reads, and [`Error::Readback`] when the restored
    /// configuration does not read back. The part must be at rest. The module documentation gives
    /// the procedure and the worst-case blocking time of 145 ms.
    pub fn self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        let outcome = self.run_self_test(delay);
        self.write_reg(REG_DATA_FORMAT, DATA_FORMAT_FULL_RES_16G)?;
        if let Some((register, expected, actual)) = self.first_difference()? {
            return Err(Error::Readback {
                register,
                expected,
                actual,
            });
        }
        self.discard_samples(SELF_TEST_SETTLE_SAMPLES, delay)?;
        outcome
    }

    // The two averages of the self-test. The caller clears SELF_TEST.
    fn run_self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        let off = self.average_counts(delay)?;
        self.write_reg(
            REG_DATA_FORMAT,
            DATA_FORMAT_FULL_RES_16G | DATA_FORMAT_SELF_TEST,
        )?;
        self.discard_samples(SELF_TEST_SETTLE_SAMPLES, delay)?;
        let on = self.average_counts(delay)?;
        if !self_test_passes(off, on) {
            return Err(Error::SelfTestFailed);
        }
        Ok(())
    }

    // Wait for DATA_READY and read the counts of the next sample.
    fn next_counts<D: DelayNs>(&mut self, delay: &mut D) -> Result<[i16; 3], Error<SPI::Error>> {
        for _ in 0..SELF_TEST_POLLS {
            delay.delay_ms(SELF_TEST_POLL_WAIT_MS);
            if self.read_reg(REG_INT_SOURCE)? & INT_SOURCE_DATA_READY != 0 {
                return Ok(raw_counts(&self.read_data()?));
            }
        }
        Err(Error::NotReady)
    }

    fn discard_samples<D: DelayNs>(
        &mut self,
        samples: u32,
        delay: &mut D,
    ) -> Result<(), Error<SPI::Error>> {
        for _ in 0..samples {
            self.next_counts(delay)?;
        }
        Ok(())
    }

    // The mean count of each axis over the samples of one self-test average.
    fn average_counts<D: DelayNs>(&mut self, delay: &mut D) -> Result<[i32; 3], Error<SPI::Error>> {
        let mut sum = [0i32; 3];
        for _ in 0..SELF_TEST_SAMPLES {
            let [x, y, z] = self.next_counts(delay)?;
            let [sx, sy, sz] = sum;
            sum = [
                sx.saturating_add(i32::from(x)),
                sy.saturating_add(i32::from(y)),
                sz.saturating_add(i32::from(z)),
            ];
        }
        Ok(sum.map(|s| s / SELF_TEST_SAMPLES))
    }
}

impl<SPI: SpiDevice> Sensor for Adxl345<SPI> {
    type Error = Error<SPI::Error>;

    fn probe(&mut self) -> Result<u8, Self::Error> {
        Ok(self.device_id()?)
    }

    /// Check DEVID, write the five configuration registers, and read each back. The device needs
    /// no wait between the writes.
    fn configure<D: DelayNs>(&mut self, _delay: &mut D) -> Result<(), Self::Error> {
        let id = self.device_id()?;
        if id != DEVICE_ID_VALUE {
            return Err(Error::WrongDevice(id));
        }
        self.write_configuration()
    }
}

impl<SPI: SpiDevice> Health for Adxl345<SPI> {
    type Error = Error<SPI::Error>;

    /// Read the five configuration registers and compare them with the values that `configure`
    /// wrote. The call writes nothing and does not wait.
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

/// The values of INT_MAP and INT_ENABLE for a DATA_READY pin.
const fn data_ready_registers(pin: Option<DataReadyPin>) -> (u8, u8) {
    let Some(pin) = pin else {
        return (INT_NONE, INT_NONE);
    };
    if let DataReadyPin::Int2 = pin {
        return (INT_MAP_DATA_READY_INT2, INT_ENABLE_DATA_READY);
    }
    (INT_NONE, INT_ENABLE_DATA_READY)
}

/// The count of each axis of the six data bytes, in the order X, Y, Z.
fn raw_counts(raw: &[u8; SAMPLE_BYTES]) -> [i16; 3] {
    [
        i16::from_le_bytes([raw[0], raw[1]]),
        i16::from_le_bytes([raw[2], raw[3]]),
        i16::from_le_bytes([raw[4], raw[5]]),
    ]
}

/// Give the mask of the axes of the six data bytes whose count is [`COUNT_MIN`] or [`COUNT_MAX`]:
/// bit 0 is X, bit 1 is Y, bit 2 is Z.
pub fn saturated_axes(raw: &[u8; SAMPLE_BYTES]) -> u8 {
    saturated_channels(
        &raw_counts(raw).map(i32::from),
        i32::from(COUNT_MIN),
        i32::from(COUNT_MAX),
    )
}

/// True when the change of each axis from `off` to `on`, the self-test averages in counts, is
/// inside the limits of the data sheet (table 12).
pub fn self_test_passes(off: [i32; 3], on: [i32; 3]) -> bool {
    let [ox, oy, oz] = off;
    let [nx, ny, nz] = on;
    let [lx, ly, lz] = SELF_TEST_LIMITS;
    let within = |change: i32, (low, high): (i32, i32)| change >= low && change <= high;
    within(nx.saturating_sub(ox), lx)
        && within(ny.saturating_sub(oy), ly)
        && within(nz.saturating_sub(oz), lz)
}

/// True when each axis count of the six data bytes is inside the range of full resolution at plus
/// or minus 16 g.
pub fn counts_in_range(raw: &[u8; SAMPLE_BYTES]) -> bool {
    (0..3).all(|i| {
        let count = i16::from_le_bytes([raw[2 * i], raw[2 * i + 1]]);
        (COUNT_MIN..=COUNT_MAX).contains(&count)
    })
}

/// Decode the six data bytes to metres per second squared. Each axis is a little-endian signed
/// 16-bit count, in the order X, Y, Z. The conversion from `i16` to `f32` is exact.
pub fn decode(raw: &[u8; SAMPLE_BYTES]) -> Accelerometer {
    let axis = |lo: u8, hi: u8| f32::from(i16::from_le_bytes([lo, hi])) * SCALE_MPS2_PER_COUNT;
    Accelerometer {
        acceleration_m_s2: [
            axis(raw[0], raw[1]),
            axis(raw[2], raw[3]),
            axis(raw[4], raw[5]),
        ],
    }
}

#[cfg(kani)]
mod proofs;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
