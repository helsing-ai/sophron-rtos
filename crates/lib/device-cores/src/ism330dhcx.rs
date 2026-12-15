// @relation(SPH-LIB-DEV-049, SPH-LIB-DEV-064, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-060, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! ISM330DHCX IMU driver (I2C), from DS13012 Rev 7.
//!
//! `configure` reads WHO_AM_I and refuses a part that is not an ISM330DHCX. It resets the part
//! through SW_RESET of CTRL3_C, polls the bit until the part clears it, and writes the
//! configuration of the driver:
//!
//! - the accelerometer at 104 Hz and ±16 g, high-performance mode, with no second filter stage;
//! - the gyroscope at 104 Hz and ±2000 dps, high-performance mode;
//! - BDU, so that the bytes of one output come from one sample, and IF_INC, the address increment;
//! - DEVICE_CONF of CTRL9_XL, which DS13012 section 9.20 recommends in each configuration;
//! - the data-ready signals of both sensors on INT1, push-pull and active high, in the pulsed mode
//!   of COUNTER_BDR_REG1: each sample gives a pulse of 75 µs (SPH-LIB-DEV-055).
//!
//! At the end it reads back each register that it wrote and refuses a difference. The part clears
//! SW_RESET and BOOT by itself, and the driver writes both as zero, so each compare covers the whole
//! register.
//!
//! The axes are those of DS13012 figure 4: a right-handed set with Z out of the top face of the
//! package (SPH-LIB-DEV-041).
//!
//! `read_sample` reads STATUS_REG, and when both XLDA and GDA are set, the 14 bytes from OUT_TEMP_L
//! to OUTZ_H_A in one burst. It gives `None` when the part has no new pair. It refuses a sample:
//!
//! - with a count at a limit of the 16-bit format, with [`Error::Saturated`] (SPH-LIB-DEV-062);
//! - with a rate above the full scale of ±2000 dps, which is 28 571 counts, or a die temperature
//!   outside the operating range of -40 °C to +105 °C, with [`Error::OutOfRange`]. At ±16 g, 32 767
//!   counts are 15.99 g, so each count of the accelerometer that is not saturated is in the range.
//!
//! `self_test` runs the self-test of both sensors, as DS13012 table 2 defines it: the absolute
//! change of the mean of five outputs, with the self-test on and off, of a part at rest. It sets
//! each sensor in turn to the setting of the limits: the accelerometer at 52 Hz and ±4 g, the
//! gyroscope at 208 Hz and ±2000 dps. After a wait of 100 ms it discards one sample. It refuses an
//! accelerometer change outside 40 mg to 1700 mg and a gyroscope change outside 150 dps to 700 dps
//! on any axis (SPH-LIB-DEV-060). At the end it writes the configuration of `configure` again and
//! reads it back. DS13012 gives the limits and the definition, not the sequence; the sequence of the
//! waits and the sample count follows the self-test example of the ST standard C driver, which a
//! record of the driver names. The example uses 90 mg as its lowest accelerometer change, from an
//! earlier revision of the data sheet: revision 6 changed the limit to 40 mg.
//!
//! `health` reads back the registers that `configure` wrote. It writes nothing and does not wait.
//!
//! The driver applies no correction of its own, and writes no user offset register
//! (SPH-LIB-DEV-058). It writes only these registers (SPH-LIB-DEV-063): CTRL1_XL, CTRL2_G, CTRL3_C,
//! CTRL5_C, CTRL9_XL, COUNTER_BDR_REG1 and INT1_CTRL, each with the bits that DS13012 section 9
//! fixes at zero.
//!
//! Worst-case blocking time, from the delays of the driver (SPH-LIB-DEV-037):
//!
//! - `configure`: [`RESET_POLLS`] ms for the reset poll. The time of the bus transfers adds to it.
//! - `read_sample` and `health`: no delay. `read_sample` makes two bus transfers.
//! - `self_test`: [`SELF_TEST_MAX_MS`] ms when each wait for a sample runs to its bound; a part
//!   that gives each sample at its rate takes about 600 ms.
//!
//! The FIFO is in bypass mode at reset (DS13012 section 9.6). The driver writes no FIFO register
//! and reads no FIFO, so a read gives the latest sample only.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{Imu, Sensor};

/// The value of the WHO_AM_I register of the ISM330DHCX.
pub const WHO_AM_I_VALUE: u8 = 0x6B;
/// The I2C address with SDO/SA0 high. With SA0 low the part answers at 0x6A.
pub const ADDRESS: u8 = 0x6B;

const REG_COUNTER_BDR_REG1: u8 = 0x0B;
const REG_INT1_CTRL: u8 = 0x0D;
const REG_WHO_AM_I: u8 = 0x0F;
const REG_CTRL1_XL: u8 = 0x10;
const REG_CTRL2_G: u8 = 0x11;
const REG_CTRL3_C: u8 = 0x12;
const REG_CTRL5_C: u8 = 0x14;
const REG_CTRL9_XL: u8 = 0x18;
const REG_STATUS: u8 = 0x1E;
const REG_OUT_TEMP_L: u8 = 0x20;

/// CTRL1_XL: ODR_XL = 104 Hz (0100) and FS_XL = ±16 g (01).
const CTRL1_XL_104HZ_16G: u8 = 0x44;
/// CTRL1_XL: ODR_XL = 52 Hz (0011) and FS_XL = ±4 g (10), the setting of the self-test.
const CTRL1_XL_52HZ_4G: u8 = 0x38;
/// CTRL1_XL bit 0, which DS13012 table 41 fixes at zero.
const CTRL1_XL_FIXED: u8 = 0x01;
/// CTRL2_G: ODR_G = 104 Hz (0100) and FS_G = ±2000 dps (11).
const CTRL2_G_104HZ_2000DPS: u8 = 0x4C;
/// CTRL2_G: ODR_G = 208 Hz (0101) and FS_G = ±2000 dps (11), the setting of the self-test.
const CTRL2_G_208HZ_2000DPS: u8 = 0x5C;
/// CTRL2_G with both output data rates at zero: the sensor is off.
const CTRL_OFF: u8 = 0x00;
/// CTRL3_C bits.
const CTRL3_C_BDU: u8 = 0x40;
const CTRL3_C_IF_INC: u8 = 0x04;
const CTRL3_C_SW_RESET: u8 = 0x01;
/// CTRL3_C bit 1, which DS13012 table 47 fixes at zero.
const CTRL3_C_FIXED: u8 = 0x02;
/// CTRL5_C: ST_XL = positive self-test (01), bits 1:0.
const CTRL5_C_ST_XL_POSITIVE: u8 = 0x01;
/// CTRL5_C: ST_G = positive self-test (01), bits 3:2.
const CTRL5_C_ST_G_POSITIVE: u8 = 0x04;
/// CTRL5_C bits 7 and 4, which DS13012 table 51 fixes at zero.
const CTRL5_C_FIXED: u8 = 0x90;
/// CTRL9_XL at reset: DEN_X, DEN_Y and DEN_Z set.
const CTRL9_XL_RESET: u8 = 0xE0;
/// CTRL9_XL.DEVICE_CONF.
const CTRL9_XL_DEVICE_CONF: u8 = 0x02;
/// CTRL9_XL bit 0, which DS13012 table 62 fixes at zero.
const CTRL9_XL_FIXED: u8 = 0x01;
/// COUNTER_BDR_REG1.dataready_pulsed.
const COUNTER_BDR_DATAREADY_PULSED: u8 = 0x80;
/// COUNTER_BDR_REG1 bits 4:3, which DS13012 table 32 fixes at zero.
const COUNTER_BDR_FIXED: u8 = 0x18;
/// INT1_CTRL: INT1_DRDY_XL and INT1_DRDY_G.
const INT1_CTRL_DRDY_XL_G: u8 = 0x03;
/// STATUS_REG bits.
const STATUS_XLDA: u8 = 0x01;
const STATUS_GDA: u8 = 0x02;
#[cfg(test)]
const STATUS_TDA: u8 = 0x04;

/// Each register that the driver writes, with the bits that DS13012 fixes at zero (SPH-LIB-DEV-063).
pub const WRITTEN_REGISTERS: [(u8, u8); 7] = [
    (REG_CTRL1_XL, CTRL1_XL_FIXED),
    (REG_CTRL2_G, 0),
    (REG_CTRL3_C, CTRL3_C_FIXED),
    (REG_CTRL5_C, CTRL5_C_FIXED),
    (REG_CTRL9_XL, CTRL9_XL_FIXED),
    (REG_COUNTER_BDR_REG1, COUNTER_BDR_FIXED),
    (REG_INT1_CTRL, 0),
];

/// The configuration that `configure` writes, in the order of the writes and of the compare.
const CONFIGURATION: [(u8, u8); 6] = [
    (REG_CTRL3_C, CTRL3_C_BDU | CTRL3_C_IF_INC),
    (REG_CTRL9_XL, CTRL9_XL_RESET | CTRL9_XL_DEVICE_CONF),
    (REG_COUNTER_BDR_REG1, COUNTER_BDR_DATAREADY_PULSED),
    (REG_INT1_CTRL, INT1_CTRL_DRDY_XL_G),
    (REG_CTRL1_XL, CTRL1_XL_104HZ_16G),
    (REG_CTRL2_G, CTRL2_G_104HZ_2000DPS),
];

/// The length of the block from OUT_TEMP_L to OUTZ_H_A.
pub const RESULT_BYTES: usize = 14;

/// The reads of CTRL3_C, 1 ms apart, before the reset poll gives up. DS13012 gives no time for the
/// software reset.
pub const RESET_POLLS: u32 = 50;
/// The reads of STATUS_REG, 1 ms apart, before a wait for a sample of the self-test gives up. A
/// sample of the self-test comes each 19.2 ms at 52 Hz.
const SAMPLE_POLLS: u32 = 50;
/// The wait after a change of the self-test setting, before the first sample is discarded.
const SETTLE_MS: u32 = 100;
/// The samples of each mean of the self-test.
const SELF_TEST_SAMPLES: u8 = 5;
/// The bound of the self-test: four settings, each with its settling wait and six waits for a
/// sample, of which the first is discarded.
pub const SELF_TEST_MAX_MS: u64 = 4 * (SETTLE_MS as u64 + 6 * SAMPLE_POLLS as u64);

/// The acceleration of gravity, in metres per second squared, for each g.
const STANDARD_GRAVITY: f32 = 9.806_65;
/// The accelerometer sensitivity at ±16 g, in g for each count (DS13012 table 2: 0.488 mg).
const ACCEL_G_PER_COUNT: f32 = 0.488e-3;
/// The accelerometer sensitivity at ±4 g, in milli-g for each count (DS13012 table 2: 0.122 mg).
const SELF_TEST_ACCEL_MG_PER_COUNT: f32 = 0.122;
/// The gyroscope sensitivity at ±2000 dps, in degrees per second for each count (70 mdps).
const GYRO_DPS_PER_COUNT: f32 = 0.070;
/// Radians for each degree.
const RAD_PER_DEG: f32 = core::f32::consts::PI / 180.0;
/// The largest count of a rate inside ±2000 dps: 2000 / 0.070 = 28 571.4.
const GYRO_RANGE_COUNTS: i16 = 28_571;
/// The temperature counts for each degree Celsius, with 0 counts at 25 °C (DS13012 table 4).
const TEMP_COUNTS_PER_C: f32 = 256.0;
const TEMP_ZERO_C: f32 = 25.0;
/// The operating temperature range of the part (DS13012 table 2).
const TEMP_MIN_C: f32 = -40.0;
const TEMP_MAX_C: f32 = 105.0;
/// The self-test limits of DS13012 table 2.
const SELF_TEST_ACCEL_MIN_MG: f32 = 40.0;
const SELF_TEST_ACCEL_MAX_MG: f32 = 1700.0;
const SELF_TEST_GYRO_MIN_DPS: f32 = 150.0;
const SELF_TEST_GYRO_MAX_DPS: f32 = 700.0;

/// A register that differs from the written value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Difference {
    register: u8,
    expected: u8,
    found: u8,
}

/// The failure of an ISM330DHCX operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The I2C bus failed.
    Bus(E),
    /// WHO_AM_I holds a value other than [`WHO_AM_I_VALUE`].
    WrongIdentity {
        /// The value that the part gave.
        found: u8,
    },
    /// SW_RESET stayed set for each read of the reset poll.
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
    /// A count is at a limit of its format. Bits 0 to 2 are the accelerometer axes X, Y and Z, and
    /// bits 3 to 5 the gyroscope axes.
    Saturated {
        /// The saturated channels.
        channels: u8,
    },
    /// A rate is above the full scale, or the die temperature is outside the operating range.
    OutOfRange,
    /// The self-test change of a channel is outside the limits of DS13012 table 2. The bits are
    /// those of [`Error::Saturated`].
    SelfTest {
        /// The failing channels.
        channels: u8,
    },
    /// The part gave no sample within the bound of a wait of the self-test.
    DataTimeout,
}

/// The counts of one burst: the die temperature, the gyroscope and the accelerometer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    /// The die temperature.
    pub temperature: i16,
    /// The gyroscope axes X, Y and Z.
    pub gyro: [i16; 3],
    /// The accelerometer axes X, Y and Z.
    pub accel: [i16; 3],
}

/// Gives the counts of the 14 bytes from OUT_TEMP_L, each a 16-bit two's complement value, low byte
/// first.
pub fn counts_of(d: &[u8; RESULT_BYTES]) -> Counts {
    let [t0, t1, g0, g1, g2, g3, g4, g5, a0, a1, a2, a3, a4, a5] = *d;
    Counts {
        temperature: i16::from_le_bytes([t0, t1]),
        gyro: [
            i16::from_le_bytes([g0, g1]),
            i16::from_le_bytes([g2, g3]),
            i16::from_le_bytes([g4, g5]),
        ],
        accel: [
            i16::from_le_bytes([a0, a1]),
            i16::from_le_bytes([a2, a3]),
            i16::from_le_bytes([a4, a5]),
        ],
    }
}

/// Gives the bits of the channels with a count at a limit of the 16-bit format: bits 0 to 2 for the
/// accelerometer, bits 3 to 5 for the gyroscope.
pub fn saturated_channels(counts: &Counts) -> u8 {
    axes_at_limit(counts.accel) | axes_at_limit(counts.gyro) << 3
}

/// Gives the bits 0 to 2 of the axes of one sensor with a count at a limit of the 16-bit format.
fn axes_at_limit(axes: [i16; 3]) -> u8 {
    let [x, y, z] = axes;
    let at_limit = |count: i16| count == i16::MAX || count == i16::MIN;
    u8::from(at_limit(x)) | u8::from(at_limit(y)) << 1 | u8::from(at_limit(z)) << 2
}

/// Tells whether each rate is inside ±2000 dps and the die temperature inside the operating range.
pub fn is_in_range(counts: &Counts) -> bool {
    let temperature = temperature_of(counts.temperature);
    let rates = counts
        .gyro
        .iter()
        .all(|count| (-GYRO_RANGE_COUNTS..=GYRO_RANGE_COUNTS).contains(count));
    rates && (TEMP_MIN_C..=TEMP_MAX_C).contains(&temperature)
}

/// Gives the sample of the counts, in metres per second squared and radians per second.
pub fn decode_sample(counts: &Counts) -> Imu {
    let [ax, ay, az] = counts.accel;
    let [gx, gy, gz] = counts.gyro;
    let accel = |count: i16| f32::from(count) * ACCEL_G_PER_COUNT * STANDARD_GRAVITY;
    let rate = |count: i16| f32::from(count) * GYRO_DPS_PER_COUNT * RAD_PER_DEG;
    Imu {
        acceleration_m_s2: [accel(ax), accel(ay), accel(az)],
        rotation_rad_s: [rate(gx), rate(gy), rate(gz)],
    }
}

/// Gives the die temperature of a count, in degrees Celsius.
pub fn temperature_of(count: i16) -> f32 {
    TEMP_ZERO_C + f32::from(count) / TEMP_COUNTS_PER_C
}

/// Tells whether the status byte reports a new accelerometer and a new gyroscope sample.
pub const fn data_ready(status: u8) -> bool {
    status & (STATUS_XLDA | STATUS_GDA) == (STATUS_XLDA | STATUS_GDA)
}

/// Gives the bits of the axes whose self-test change, in the unit of `per_count`, is outside
/// `minimum` to `maximum`, placed from bit `first`.
fn failing_axes(off: Sums, on: Sums, per_count: f32, limits: (f32, f32), first: u8) -> u8 {
    let (minimum, maximum) = limits;
    let mut channels = 0;
    let mut bit = 1_u8.wrapping_shl(u32::from(first));
    for (low, high) in off.iter().zip(on.iter()) {
        let change = mean_of(high.saturating_sub(*low)).abs() * per_count;
        if !(minimum..=maximum).contains(&change) {
            channels |= bit;
        }
        bit = bit.wrapping_shl(1);
    }
    channels
}

/// The sums of the counts of each axis over the samples of one mean of the self-test.
type Sums = [i32; 3];

/// The sums of the accelerometer and of the gyroscope over the samples of one mean.
#[derive(Clone, Copy)]
struct SensorSums {
    accel: Sums,
    gyro: Sums,
}

/// Adds the counts of one sample to the sums of its axes.
fn add_counts(sums: &mut Sums, counts: [i16; 3]) {
    for (sum, count) in sums.iter_mut().zip(counts) {
        *sum = sum.saturating_add(i32::from(count));
    }
}

/// Gives the mean of a sum of [`SELF_TEST_SAMPLES`] counts.
fn mean_of(sum: i32) -> f32 {
    sum as f32 / f32::from(SELF_TEST_SAMPLES)
}

/// One sensor of the part, for the self-test.
#[derive(Clone, Copy)]
struct SelfTestSensor {
    /// The status bit of a new sample.
    ready: u8,
    /// CTRL1_XL and CTRL2_G during the test.
    setting: (u8, u8),
    /// The CTRL5_C value that turns its self-test on.
    on: u8,
}

const ACCEL_SELF_TEST: SelfTestSensor = SelfTestSensor {
    ready: STATUS_XLDA,
    setting: (CTRL1_XL_52HZ_4G, CTRL_OFF),
    on: CTRL5_C_ST_XL_POSITIVE,
};

const GYRO_SELF_TEST: SelfTestSensor = SelfTestSensor {
    ready: STATUS_GDA,
    setting: (CTRL_OFF, CTRL2_G_208HZ_2000DPS),
    on: CTRL5_C_ST_G_POSITIVE,
};

/// ISM330DHCX over a blocking `I2c` bus.
pub struct Ism330dhcx<I2C> {
    i2c: I2C,
    address: u8,
    configured: bool,
    temperature: Option<i16>,
}

impl<I2C: I2c> Ism330dhcx<I2C> {
    /// Wraps an owned bus. `address` is [`ADDRESS`], or 0x6A with SA0 low. No bus traffic until a
    /// call.
    pub fn new(i2c: I2C, address: u8) -> Self {
        Self {
            i2c,
            address,
            configured: false,
            temperature: None,
        }
    }

    /// Gives the bus back.
    pub fn release(self) -> I2C {
        self.i2c
    }

    /// Gives the die temperature of the last sample that `read_sample` gave, in degrees Celsius.
    pub fn temperature_celsius(&self) -> Option<f32> {
        self.temperature.map(temperature_of)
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

    /// Resets the part and waits for SW_RESET to clear. The poll ends after [`RESET_POLLS`] reads.
    fn reset<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.write_reg(REG_CTRL3_C, CTRL3_C_IF_INC | CTRL3_C_SW_RESET)?;
        for attempt in 1..=RESET_POLLS {
            if self.read_reg(REG_CTRL3_C)? & CTRL3_C_SW_RESET == 0 {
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
    fn read_counts(&mut self) -> Result<Counts, Error<I2C::Error>> {
        let mut data = [0u8; RESULT_BYTES];
        self.read_regs(REG_OUT_TEMP_L, &mut data)?;
        Ok(counts_of(&data))
    }

    /// Reads one sample, or `None` when the part has no new accelerometer and gyroscope pair. It
    /// gives [`Error::NotConfigured`], with no bus access, until a call of `configure` succeeds
    /// (SPH-LIB-DEV-064).
    pub fn read_sample(&mut self) -> Result<Option<Imu>, Error<I2C::Error>> {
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
        if !is_in_range(&counts) {
            return Err(Error::OutOfRange);
        }
        self.temperature = Some(counts.temperature);
        Ok(Some(decode_sample(&counts)))
    }

    /// Waits for a new sample of the sensor of `ready`, with a bounded poll.
    fn wait_sample<D: DelayNs>(
        &mut self,
        delay: &mut D,
        ready: u8,
    ) -> Result<Counts, Error<I2C::Error>> {
        for attempt in 1..=SAMPLE_POLLS {
            if self.read_reg(REG_STATUS)? & ready != 0 {
                return self.read_counts();
            }
            if attempt < SAMPLE_POLLS {
                delay.delay_ms(1);
            }
        }
        Err(Error::DataTimeout)
    }

    /// Waits [`SETTLE_MS`], discards one sample, and gives the sums of the next
    /// [`SELF_TEST_SAMPLES`] samples of each axis of the accelerometer and of the gyroscope.
    fn sums<D: DelayNs>(
        &mut self,
        delay: &mut D,
        ready: u8,
    ) -> Result<SensorSums, Error<I2C::Error>> {
        delay.delay_ms(SETTLE_MS);
        let _ = self.wait_sample(delay, ready)?;
        let mut sums = SensorSums {
            accel: [0; 3],
            gyro: [0; 3],
        };
        for _ in 0..SELF_TEST_SAMPLES {
            let counts = self.wait_sample(delay, ready)?;
            add_counts(&mut sums.accel, counts.accel);
            add_counts(&mut sums.gyro, counts.gyro);
        }
        Ok(sums)
    }

    /// Runs the self-test of one sensor and gives the sums of its axes with the self-test off and
    /// on.
    fn self_test_sums<D: DelayNs>(
        &mut self,
        delay: &mut D,
        sensor: SelfTestSensor,
    ) -> Result<(Sums, Sums), Error<I2C::Error>> {
        let (ctrl1, ctrl2) = sensor.setting;
        self.write_reg(REG_CTRL5_C, 0)?;
        self.write_reg(REG_CTRL1_XL, ctrl1)?;
        self.write_reg(REG_CTRL2_G, ctrl2)?;
        let off = self.sums(delay, sensor.ready)?;
        self.write_reg(REG_CTRL5_C, sensor.on)?;
        let on = self.sums(delay, sensor.ready);
        self.write_reg(REG_CTRL5_C, 0)?;
        let on = on?;
        if sensor.ready == STATUS_XLDA {
            return Ok((off.accel, on.accel));
        }
        Ok((off.gyro, on.gyro))
    }

    /// Runs both self-tests and gives the failing channels.
    fn run_self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<u8, Error<I2C::Error>> {
        let (accel_off, accel_on) = self.self_test_sums(delay, ACCEL_SELF_TEST)?;
        let accel_limits = (SELF_TEST_ACCEL_MIN_MG, SELF_TEST_ACCEL_MAX_MG);
        let accel = failing_axes(
            accel_off,
            accel_on,
            SELF_TEST_ACCEL_MG_PER_COUNT,
            accel_limits,
            0,
        );
        let (gyro_off, gyro_on) = self.self_test_sums(delay, GYRO_SELF_TEST)?;
        let gyro_limits = (SELF_TEST_GYRO_MIN_DPS, SELF_TEST_GYRO_MAX_DPS);
        let gyro = failing_axes(gyro_off, gyro_on, GYRO_DPS_PER_COUNT, gyro_limits, 3);
        Ok(accel | gyro)
    }

    /// Runs the self-test of the accelerometer and of the gyroscope of a part at rest, and writes
    /// the configuration of `configure` again (SPH-LIB-DEV-059, SPH-LIB-DEV-060). It refuses a
    /// change outside the limits with [`Error::SelfTest`].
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
        self.write_reg(REG_CTRL5_C, 0)?;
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

impl<I2C: I2c> Sensor for Ism330dhcx<I2C> {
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

impl<I2C: I2c> Health for Ism330dhcx<I2C> {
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
