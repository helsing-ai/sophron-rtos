// @relation(SPH-LIB-DEV-050, SPH-LIB-DEV-064, SPH-LIB-DEV-051, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-061, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! IIS2MDC magnetometer driver (I2C), from DocID030986 Rev 1.
//!
//! `configure` reads WHO_AM_I and refuses a part that is not an IIS2MDC. It resets the part through
//! SOFT_RST of CFG_REG_A, polls the bit until the part clears it, and writes the configuration of
//! the driver:
//!
//! - COMP_TEMP_EN, the temperature compensation of the part, which the data sheet states must be 1
//!   for correct operation (table 24, note 1; SPH-LIB-DEV-051);
//! - 100 Hz in continuous mode, high resolution;
//! - OFF_CANC, the offset cancellation of the part, with the set and reset pulses at each output.
//!   Table 3 states the offset of the part, ±60 mgauss, only with the offset cancellation on. It is
//!   a function of the part, not a correction that the driver learns (SPH-LIB-DEV-058);
//! - BDU, so that the bytes of one output come from one sample;
//! - DRDY_on_PIN: Zyxda on the INT/DRDY pin, push-pull (section 8.7). The part holds the level until
//!   a read of the output; it has no pulsed mode (SPH-LIB-DEV-055).
//!
//! At the end it reads back each register that it wrote and refuses a difference.
//!
//! The I2C interface of the part increments the register address only when bit 7 of the
//! sub-address is set (section 6.1.1). The driver sets it for each read of more than one register.
//!
//! The axes are those of DocID030986 figure 2: a right-handed set with Z out of the top face of the
//! package (SPH-LIB-DEV-041).
//!
//! `read_sample` reads STATUS_REG, and when Zyxda is set, the six bytes from OUTX_L_REG in one burst.
//! It gives `None` when the part has no new set. Its full scale on one axis is ±49.152 gauss, which
//! fills the 16-bit format at 1.5 mgauss for each count, so the range check is the check of
//! saturation: a count at a limit of the format gives [`Error::Saturated`] (SPH-LIB-DEV-062).
//!
//! `self_test` runs the self-test of the part, as table 3 defines it: the absolute change of the mean
//! of 50 outputs, with the self-test on and off, of a part at rest, refused outside 15 mgauss to
//! 500 mgauss on any axis (SPH-LIB-DEV-061). DocID030986 gives the limits and the definition, not
//! the sequence: the waits and the sample count follow the self-test example of the ST standard C
//! driver, which the record of the driver names. At the end it writes the configuration again and
//! reads it back.
//!
//! `health` reads back the registers that `configure` wrote. It writes nothing and does not wait.
//!
//! The driver writes no offset register (OFFSET_X_REG_L to OFFSET_Z_REG_H). It writes only CFG_REG_A,
//! CFG_REG_B and CFG_REG_C, each with the bits that section 8 fixes at zero (SPH-LIB-DEV-063).
//!
//! Worst-case blocking time, from the delays of the driver (SPH-LIB-DEV-037):
//!
//! - `configure`: [`RESET_POLLS`] ms for the reset poll. The time of the bus transfers adds to it.
//! - `read_sample` and `health`: no delay. `read_sample` makes two bus transfers.
//! - `self_test`: [`SELF_TEST_MAX_MS`] ms when each wait for a sample runs to its bound; a part
//!   that gives each sample at 100 Hz takes about 1.1 s.
//!
//! The part has no FIFO.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{Magnetometer, Sensor};

/// The value of the WHO_AM_I register of the IIS2MDC.
pub const WHO_AM_I_VALUE: u8 = 0x40;
/// The only I2C address that the part answers on.
pub const ADDRESS: u8 = 0x1E;

const REG_WHO_AM_I: u8 = 0x4F;
const REG_CFG_REG_A: u8 = 0x60;
const REG_CFG_REG_B: u8 = 0x61;
const REG_CFG_REG_C: u8 = 0x62;
const REG_STATUS: u8 = 0x67;
const REG_OUTX_L: u8 = 0x68;

/// Bit 7 of the sub-address: the part increments the register address after each byte.
const SUB_INCREMENT: u8 = 0x80;

/// CFG_REG_A bits.
const CFG_REG_A_COMP_TEMP_EN: u8 = 0x80;
const CFG_REG_A_SOFT_RST: u8 = 0x20;
/// CFG_REG_A: ODR = 100 Hz (11), bits 3:2.
const CFG_REG_A_ODR_100HZ: u8 = 0x0C;
/// CFG_REG_A at reset: MD = idle (11).
const CFG_REG_A_RESET: u8 = 0x03;
/// CFG_REG_B: OFF_CANC, with Set_FREQ at 0.
const CFG_REG_B_OFF_CANC: u8 = 0x02;
/// CFG_REG_B bits 7:5, which DocID030986 table 27 shows at zero.
const CFG_REG_B_FIXED: u8 = 0xE0;
/// CFG_REG_C bits.
const CFG_REG_C_BDU: u8 = 0x10;
const CFG_REG_C_SELF_TEST: u8 = 0x02;
const CFG_REG_C_DRDY_ON_PIN: u8 = 0x01;
/// CFG_REG_C bits 7 and 2, which DocID030986 table 30 fixes at zero.
const CFG_REG_C_FIXED: u8 = 0x84;
/// STATUS_REG.Zyxda.
const STATUS_ZYXDA: u8 = 0x08;

/// Each register that the driver writes, with the bits that DocID030986 fixes at zero
/// (SPH-LIB-DEV-063). CFG_REG_A has no fixed bit.
pub const WRITTEN_REGISTERS: [(u8, u8); 3] = [
    (REG_CFG_REG_A, 0),
    (REG_CFG_REG_B, CFG_REG_B_FIXED),
    (REG_CFG_REG_C, CFG_REG_C_FIXED),
];

/// The configuration that `configure` writes, in the order of the writes and of the compare.
const CONFIGURATION: [(u8, u8); 3] = [
    (REG_CFG_REG_C, CFG_REG_C_BDU | CFG_REG_C_DRDY_ON_PIN),
    (REG_CFG_REG_B, CFG_REG_B_OFF_CANC),
    (REG_CFG_REG_A, CFG_REG_A_COMP_TEMP_EN | CFG_REG_A_ODR_100HZ),
];

/// The length of the block from OUTX_L_REG to OUTZ_H_REG.
pub const RESULT_BYTES: usize = 6;

/// The reads of CFG_REG_A, 1 ms apart, before the reset poll gives up. DocID030986 gives no time for
/// the soft reset.
pub const RESET_POLLS: u32 = 50;
/// The reads of STATUS_REG, 1 ms apart, before a wait for a sample of the self-test gives up. A
/// sample comes each 10 ms at 100 Hz, and each 20 ms in the first output with OFF_CANC (table 12).
const SAMPLE_POLLS: u32 = 30;
/// The wait after the start of the measurement, before the first mean of the self-test.
const SETTLE_OFF_MS: u32 = 20;
/// The wait after the self-test is turned on.
const SETTLE_ON_MS: u32 = 60;
/// The samples of each mean of the self-test.
const SELF_TEST_SAMPLES: u8 = 50;
/// The bound of the self-test: both settling waits, and for each mean one sample that is discarded
/// and 50 samples, each within its bound.
pub const SELF_TEST_MAX_MS: u64 = SETTLE_OFF_MS as u64
    + SETTLE_ON_MS as u64
    + 2 * (SELF_TEST_SAMPLES as u64 + 1) * SAMPLE_POLLS as u64;

/// The sensitivity of the part, in microteslas for each count: 1.5 mgauss, and 1 gauss is 100 µT
/// (table 3).
const MICROTESLA_PER_COUNT: f32 = 0.15;
/// The sensitivity of the part in milligauss for each count, for the limits of the self-test.
const MILLIGAUSS_PER_COUNT: f32 = 1.5;
/// The self-test limits of DocID030986 table 3.
const SELF_TEST_MIN_MG: f32 = 15.0;
const SELF_TEST_MAX_MG: f32 = 500.0;

/// A register that differs from the written value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Difference {
    register: u8,
    expected: u8,
    found: u8,
}

/// The failure of an IIS2MDC operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The I2C bus failed.
    Bus(E),
    /// WHO_AM_I holds a value other than [`WHO_AM_I_VALUE`].
    WrongIdentity {
        /// The value that the part gave.
        found: u8,
    },
    /// SOFT_RST stayed set for each read of the reset poll.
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
    /// `read_sample`, `health` or `self_test` ran before a call of `configure` succeeded.
    NotConfigured,
    /// A count is at a limit of its format. Bits 0 to 2 are the axes X, Y and Z.
    Saturated {
        /// The saturated axes.
        channels: u8,
    },
    /// The self-test change of an axis is outside the limits of table 3. The bits are those of
    /// [`Error::Saturated`].
    SelfTest {
        /// The failing axes.
        channels: u8,
    },
    /// The part gave no sample within the bound of a wait of the self-test.
    DataTimeout,
}

/// Gives the counts of the six bytes from OUTX_L_REG, each a 16-bit two's complement value, low byte
/// first.
pub fn counts_of(d: &[u8; RESULT_BYTES]) -> [i16; 3] {
    let [x0, x1, y0, y1, z0, z1] = *d;
    [
        i16::from_le_bytes([x0, x1]),
        i16::from_le_bytes([y0, y1]),
        i16::from_le_bytes([z0, z1]),
    ]
}

/// Gives the bits of the axes with a count at a limit of the 16-bit format.
pub fn saturated_channels(counts: &[i16; 3]) -> u8 {
    let [x, y, z] = *counts;
    let at_limit = |count: i16| count == i16::MAX || count == i16::MIN;
    u8::from(at_limit(x)) | u8::from(at_limit(y)) << 1 | u8::from(at_limit(z)) << 2
}

/// Gives the sample of the counts, in microteslas.
pub fn decode_sample(counts: &[i16; 3]) -> Magnetometer {
    let [x, y, z] = *counts;
    let field = |count: i16| f32::from(count) * MICROTESLA_PER_COUNT;
    Magnetometer {
        magnetic_field_microtesla: [field(x), field(y), field(z)],
    }
}

/// Tells whether the status byte reports a new set of the three axes.
pub const fn data_ready(status: u8) -> bool {
    status & STATUS_ZYXDA != 0
}

/// The sums of the counts of each axis over the samples of one mean of the self-test.
type Sums = [i32; 3];

/// Gives the bits of the axes whose self-test change is outside the limits of table 3.
fn failing_axes(off: Sums, on: Sums) -> u8 {
    let mut channels = 0;
    let mut bit = 1_u8;
    for (low, high) in off.iter().zip(on.iter()) {
        let mean = high.saturating_sub(*low) as f32 / f32::from(SELF_TEST_SAMPLES);
        let change = mean.abs() * MILLIGAUSS_PER_COUNT;
        if !(SELF_TEST_MIN_MG..=SELF_TEST_MAX_MG).contains(&change) {
            channels |= bit;
        }
        bit = bit.wrapping_shl(1);
    }
    channels
}

/// IIS2MDC over a blocking `I2c` bus.
pub struct Iis2mdc<I2C> {
    i2c: I2C,
    address: u8,
    configured: bool,
}

impl<I2C: I2c> Iis2mdc<I2C> {
    /// Wraps an owned bus. `address` is [`ADDRESS`]. No bus traffic until a call.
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

    /// Resets the part and waits for SOFT_RST to clear. The poll ends after [`RESET_POLLS`] reads.
    fn reset<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.write_reg(REG_CFG_REG_A, CFG_REG_A_RESET | CFG_REG_A_SOFT_RST)?;
        for attempt in 1..=RESET_POLLS {
            if self.read_reg(REG_CFG_REG_A)? & CFG_REG_A_SOFT_RST == 0 {
                return Ok(());
            }
            if attempt < RESET_POLLS {
                delay.delay_ms(1);
            }
        }
        Err(Error::ResetTimeout)
    }

    /// Writes the configuration of the driver.
    fn write_configuration(&mut self) -> Result<(), Error<I2C::Error>> {
        for (register, value) in CONFIGURATION {
            self.write_reg(register, value)?;
        }
        Ok(())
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

    /// Reads one burst of the output registers.
    fn read_counts(&mut self) -> Result<[i16; 3], Error<I2C::Error>> {
        let mut data = [0u8; RESULT_BYTES];
        self.read_regs(REG_OUTX_L, &mut data)?;
        Ok(counts_of(&data))
    }

    /// Reads one sample, or `None` when the part has no new set of the three axes. It gives
    /// [`Error::NotConfigured`], with no bus access, until a call of `configure` succeeds
    /// (SPH-LIB-DEV-064).
    pub fn read_sample(&mut self) -> Result<Option<Magnetometer>, Error<I2C::Error>> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        if !data_ready(self.read_reg(REG_STATUS)?) {
            return Ok(None);
        }
        let counts = self.read_counts()?;
        let channels = saturated_channels(&counts);
        if channels != 0 {
            return Err(Error::Saturated { channels });
        }
        Ok(Some(decode_sample(&counts)))
    }

    /// Waits for a new set of the three axes, with a bounded poll.
    fn wait_sample<D: DelayNs>(&mut self, delay: &mut D) -> Result<[i16; 3], Error<I2C::Error>> {
        for attempt in 1..=SAMPLE_POLLS {
            if data_ready(self.read_reg(REG_STATUS)?) {
                return self.read_counts();
            }
            if attempt < SAMPLE_POLLS {
                delay.delay_ms(1);
            }
        }
        Err(Error::DataTimeout)
    }

    /// Waits `settle_ms`, discards one sample, and gives the sums of the next
    /// [`SELF_TEST_SAMPLES`] samples of each axis.
    fn sums<D: DelayNs>(
        &mut self,
        delay: &mut D,
        settle_ms: u32,
    ) -> Result<Sums, Error<I2C::Error>> {
        delay.delay_ms(settle_ms);
        let _ = self.wait_sample(delay)?;
        let mut sums = [0_i32; 3];
        for _ in 0..SELF_TEST_SAMPLES {
            let counts = self.wait_sample(delay)?;
            for (sum, count) in sums.iter_mut().zip(counts) {
                *sum = sum.saturating_add(i32::from(count));
            }
        }
        Ok(sums)
    }

    /// Takes the means with the self-test off and on, and gives the failing axes.
    fn run_self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<u8, Error<I2C::Error>> {
        let off = self.sums(delay, SETTLE_OFF_MS)?;
        self.write_reg(
            REG_CFG_REG_C,
            CFG_REG_C_BDU | CFG_REG_C_DRDY_ON_PIN | CFG_REG_C_SELF_TEST,
        )?;
        let on = self.sums(delay, SETTLE_ON_MS)?;
        Ok(failing_axes(off, on))
    }

    /// Runs the self-test of a part at rest, and writes the configuration of `configure` again
    /// (SPH-LIB-DEV-059, SPH-LIB-DEV-061). It refuses a change outside the limits with
    /// [`Error::SelfTest`].
    pub fn self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        let tested = self.run_self_test(delay);
        let restored = self.restore();
        let channels = tested?;
        restored?;
        if channels != 0 {
            return Err(Error::SelfTest { channels });
        }
        Ok(())
    }

    /// Writes the configuration again and reads it back.
    fn restore(&mut self) -> Result<(), Error<I2C::Error>> {
        self.write_configuration()?;
        self.check_read_back()
    }

    /// Reads the configuration back, and refuses a difference with [`Error::ReadBack`].
    fn check_read_back(&mut self) -> Result<(), Error<I2C::Error>> {
        let Some(Difference {
            register,
            expected,
            found,
        }) = self.find_difference()?
        else {
            return Ok(());
        };
        Err(Error::ReadBack {
            register,
            expected,
            found,
        })
    }
}

impl<I2C: I2c> Sensor for Iis2mdc<I2C> {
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
        self.write_configuration()?;
        self.check_read_back()?;
        self.configured = true;
        Ok(())
    }
}

impl<I2C: I2c> Health for Iis2mdc<I2C> {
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
