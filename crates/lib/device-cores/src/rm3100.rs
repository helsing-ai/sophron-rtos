// @relation(SPH-LIB-DEV-077, SPH-LIB-DEV-078, SPH-LIB-DEV-079, SPH-LIB-DEV-080, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, SPH-LIB-DEV-065, SPH-LIB-DEV-066, SPH-LIB-DEV-068, SPH-LIB-DEV-069, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The RM3100 magnetometer of PNI (SPH-LIB-DEV-077).
//!
//! The driver starts continuous measurement on the three axes with a cycle count of 200, and gives
//! each sample as a [`Magnetometer`] in microteslas (SPH-LIB-DEV-040). The source of each fact is
//! the PNI user manual, Doc 1017252 V16.0, "RM3100 & RM2100 Magneto-Inductive Magnetometer User
//! Manual".
//!
//! # Bus transactions
//!
//! A register read is a write of the register number, then a read, with a STOP between them
//! (section 4.5.2, page 28). The register number has no bit 7 on I2C. The part increments the
//! register address after each byte, so one read gets adjacent registers (section 4.5.2).
//!
//! # Identity (SPH-LIB-DEV-031, SPH-LIB-DEV-078)
//!
//! The part has no identity register with a documented value. REVID gives a revision, and the
//! manual gives no value for it (section 5.6.3, page 38). [`Sensor::probe`] reads HSHAKE and REVID
//! in one burst, and gives REVID. It refuses a HSHAKE that does not follow the register layout of
//! section 5.6.2: bit 7 clear, bit 3 set, bit 2 clear, and DRC0 and DRC1 set. A bus that reads only
//! zeros or only ones fails that test. DRC1 is the default setting that clears DRDY on a read of the
//! results, which the freshness check below needs. DRC0 is the default setting that clears DRDY on
//! each register write. With it, the first write of `configure` and of `self_test` clears a DRDY that
//! the part set before, so an old sample does not come as new and does not end the self-test. The driver never writes HSHAKE. The task that owns the
//! driver decides what to do with the REVID value.
//!
//! # Configuration and read-back (SPH-LIB-DEV-032, SPH-LIB-DEV-078, SPH-LIB-DEV-079)
//!
//! [`Sensor::configure`] does these steps:
//!
//! 1. It reads the identity.
//! 2. It writes 0x00 to CMM, which stops a continuous mode that an earlier start left running.
//! 3. It writes the cycle count 200 (0x00C8) to CCX, CCY and CCZ in one burst.
//! 4. It writes [`TMRC_75_HZ`] to TMRC.
//! 5. It reads CCX to CCZ and TMRC back, and refuses a difference.
//! 6. It writes [`CMM_CONTINUOUS_3_AXES`] to CMM, which starts continuous mode on the three axes
//!    with DRDY after the measurements on all three.
//!
//! The write to TMRC ends continuous mode (section 5.2, page 31), so it comes before the write to
//! CMM. A read of CMM also ends continuous mode, so the driver never reads CMM back. The cycle
//! count sets the gain, so a count that did not take gives a wrong scale with no error.
//!
//! TMRC 0x95 gives about 13 ms between readings, about 75 Hz (table 5-4, page 33). The part holds
//! that rate to about 7 % at one standard deviation (section 5.2.1). A task that reads at 25 Hz
//! needs a new sample in each 40 ms. A rate that is 14 % low (two standard deviations) still gives
//! a sample every 15 ms, so each 40 ms holds at least two samples. The cycle count limits the 3-axis
//! rate to about 147 Hz (table 3-1, page 5), so the part holds the requested rate.
//!
//! # Steps with no wait (SPH-LIB-DEV-065, SPH-LIB-DEV-069)
//!
//! `configure` waits for nothing, so it takes no time from the `DelayNs` that the caller gives. The
//! manual gives no time for a register write to take effect, no start-up time after power-up and
//! no status for either (section 5, page 29). The evidence that a write takes effect at once is the
//! read-back of step 5: a register that did not take its value gives
//! [`Error::ReadBackMismatch`]. A part that does not answer yet fails the identity check of step 1,
//! and the caller calls `configure` again. The first sample comes after one measurement interval,
//! about 13 ms, and DRDY shows it.
//!
//! # Health (SPH-LIB-DEV-033)
//!
//! [`Health::health`] reads CCX to CCZ and TMRC, and refuses a difference from what `configure`
//! wrote. A reset of the part gives a TMRC of 0x96, so `health` finds it. It writes nothing and
//! never reads CMM, so it does not end continuous mode. It cannot show that continuous mode runs.
//! A part that left continuous mode gives no new sample, and the task finds that with the
//! freshness check.
//!
//! # Freshness and latch (SPH-LIB-DEV-034, SPH-LIB-DEV-035)
//!
//! [`Rm3100::read`] reads STATUS. It gives `Ok(None)` when DRDY, bit 7, is clear. Bits 0 to 6 are
//! indeterminate and the driver ignores them (section 5.4.1, page 34). When DRDY is set, it reads
//! the nine result bytes of MX, MY and MZ in one burst. The read clears DRDY at the first data
//! byte with the default HSHAKE, so each sample comes one time (section 5.6.2, page 38).
//!
//! # Range and saturation (SPH-LIB-DEV-036, SPH-LIB-DEV-062, SPH-LIB-DEV-079)
//!
//! A result is 24 bits, MSB first, in two's complement (section 5.5, page 34). The gain is 75 counts
//! per µT at a cycle count of 200, and the field measurement range is ±800 µT (table 3-1, page 5).
//! [`decode`] refuses a count of -8388608 or 8388607 on any axis as [`Error::Saturated`], whose
//! `channels` mask names each such axis: bit 0 is X, bit 1 is Y and bit 2 is Z. It refuses a field
//! outside ±800 µT as [`Error::OutOfRange`]. A saturated axis takes precedence.
//!
//! # Axes (SPH-LIB-DEV-041)
//!
//! The driver gives the order X, Y, Z, as the registers give it, with no rotation and no sign
//! change. The MagI2C measures three external sensors. The X axis is the sensor on pins 15 to 18,
//! the Y axis the sensor on pins 10 to 13, and the Z axis the sensor on pins 6 to 9 (table 4-1).
//! The board sets the direction and the sign of each axis by the placement and the connection of
//! its sensor; figure 4-4 gives the connection for a north-east-down frame.
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes CMM, CCX to CCZ (as one burst), TMRC, BIST and POLL only (table 5-1, page 29).
//! It never writes a read-only register (MX to MZ, STATUS, REVID), a reserved bit, or a register
//! that the manual does not define. The CMM, TMRC, BIST and POLL values leave each reserved bit
//! at 0.
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The driver applies the gain of table 3-1 only. It applies no offset, scale or alignment.
//!
//! # Self-test (SPH-LIB-DEV-059, SPH-LIB-DEV-080)
//!
//! [`Rm3100::self_test`] runs the sequence of figure 5-1 (page 37):
//!
//! 1. It reads the identity. It writes nothing to a part that fails the identity check.
//! 2. It writes 0x00 to CMM, because a write to POLL in continuous mode gets a NACK (section 4.5.1).
//! 3. It writes 0x8F to BIST (STE, a timeout of 4 sleep cycles, 4 LR periods), and 0x70 to POLL.
//! 4. It waits 10 ms, the wait of figure 5-1.
//! 5. It reads BIST and STATUS in one burst until DRDY is set, with 1 ms between two reads. The
//!    manual gives DRDY as the end of the test (section 5.6.1), and gives no maximum time. Two
//!    times the 10 ms of the figure is 20 ms (SPH-LIB-DEV-068), so the last read comes when the
//!    waits reach 20 ms, and a test that has not ended then gives [`Error::NotReady`]
//!    (SPH-LIB-DEV-066).
//! 6. It writes 0x00 to POLL and BIST.
//! 7. It runs the steps of `configure`, so the part runs as `configure` left it.
//!
//! The test refuses a BIST with STE clear, which the manual calls invalid. It refuses each axis
//! whose OK bit is clear. An LR oscillator that does not work shows a sensor coil that is open or
//! shorted. Step 6 and step 7 run after a failed test too. The function then gives the error of the
//! test, also when step 6 or step 7 fails. The manual states no condition of the part for the test.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! The DRDY pin, pin 23, goes high when a measurement is complete, and goes low when the host reads
//! the results or writes a register (section 4.4). It is a level that a read clears. The part has
//! no register that selects a pulse or the polarity, so the driver configures nothing.
//!
//! # Blocking time (SPH-LIB-DEV-037)
//!
//! The figures assume a bus clock of 100 kHz, which is the lowest clock of the standard mode, and 9
//! bit times for each byte on the wire, the address bytes included, so 90 µs for each byte. The
//! manual does not state clock stretching, so the figures assume none. A write of a register number
//! and a value is 3 bytes. A read of n registers is 3 + n bytes.
//!
//! | Function | Waits | Bytes on the wire | Worst-case blocking time |
//! | --- | --- | --- | --- |
//! | `probe` | none | 5 | 0.5 ms |
//! | `configure` | none | 5 + 3 + 8 + 3 + 13 + 3 = 35 | 3.2 ms |
//! | `read` | none | 4 + 12 = 16 | 1.5 ms |
//! | `health` | none | 9 + 4 = 13 | 1.2 ms |
//! | `self_test` | 10 ms + 10 * 1 ms | 5 + 9 + 11 * 5 + 6 + 35 = 110 | 29.9 ms |
//!
//! The part has no FIFO.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{saturated_channels, Magnetometer, Sensor};

/// 7-bit bus address of the part with SA0 and SA1 at ground. The upper five bits are 0b01000 and
/// the two pins add the lower two bits (sections 4.3.3 and 4.5, pages 24 and 27). The manual is
/// not consistent about which pin is which bit, so a part with one pin high needs a check of its
/// address.
pub const ADDRESS: u8 = 0x20;

/// POLL: starts a single measurement. A write while continuous mode runs gets a NACK (sections 5.3
/// and 5.6.2).
pub const REG_POLL: u8 = 0x00;
/// CMM: starts and stops continuous measurement mode (section 5.2, page 31).
pub const REG_CMM: u8 = 0x01;
/// CCX: the MSB of the X cycle count. The LSB follows at 0x05 (table 5-2, page 30).
pub const REG_CCX: u8 = 0x04;
/// CCY: the MSB of the Y cycle count. The LSB follows at 0x07.
pub const REG_CCY: u8 = 0x06;
/// CCZ: the MSB of the Z cycle count. The LSB follows at 0x09.
pub const REG_CCZ: u8 = 0x08;
/// TMRC: the update rate of continuous mode (section 5.2.1, page 32).
pub const REG_TMRC: u8 = 0x0B;
/// MX: the first of the three bytes of the X result, MSB first (table 5-5, page 35). Read-only.
pub const REG_MX: u8 = 0x24;
/// MY: the first of the three bytes of the Y result. Read-only.
pub const REG_MY: u8 = 0x27;
/// MZ: the first of the three bytes of the Z result. Read-only.
pub const REG_MZ: u8 = 0x2A;
/// BIST: the built-in self test (section 5.6.1, page 35).
pub const REG_BIST: u8 = 0x33;
/// STATUS: bit 7 is DRDY (section 5.4.1, page 34). Read-only.
pub const REG_STATUS: u8 = 0x34;
/// HSHAKE: the DRDY clearing rule and the NACK causes (section 5.6.2, page 38).
pub const REG_HSHAKE: u8 = 0x35;
/// REVID: the revision of the MagI2C (section 5.6.3, page 38). Read-only.
pub const REG_REVID: u8 = 0x36;

/// The number of bytes of the three cycle count registers, CCX to CCZ.
pub const CYCLE_COUNT_LEN: usize = 6;
/// The number of bytes of the three results, MX to MZ.
pub const RESULTS_LEN: usize = 9;
/// The number of bytes of one result.
pub const RESULT_LEN: usize = 3;

/// CMM bit 0, START: starts continuous mode. A write of 0 to the bit stops it (section 5.2).
pub const CMM_START: u8 = 1 << 0;
/// CMM bit 2, DRDM: DRDY after a measurement on any axis. With the bit clear, DRDY comes after
/// the measurements on all selected axes (table 5-3, page 31).
pub const CMM_DRDM_ANY_AXIS: u8 = 1 << 2;
/// CMM bit 4, CMX: measure the X axis.
pub const CMM_CMX: u8 = 1 << 4;
/// CMM bit 5, CMY: measure the Y axis.
pub const CMM_CMY: u8 = 1 << 5;
/// CMM bit 6, CMZ: measure the Z axis.
pub const CMM_CMZ: u8 = 1 << 6;
/// The CMM value that starts continuous mode on the three axes, with DRDY after all three.
pub const CMM_CONTINUOUS_3_AXES: u8 = CMM_CMZ | CMM_CMY | CMM_CMX | CMM_START;
/// The CMM value that stops continuous mode.
pub const CMM_STOP: u8 = 0x00;

/// POLL bit 4, PMX: measure the X axis (section 5.3, page 32).
pub const POLL_PMX: u8 = 1 << 4;
/// POLL bit 5, PMY: measure the Y axis.
pub const POLL_PMY: u8 = 1 << 5;
/// POLL bit 6, PMZ: measure the Z axis.
pub const POLL_PMZ: u8 = 1 << 6;
/// The POLL value for the three axes. With BIST bit STE set, it starts the self test.
pub const POLL_3_AXES: u8 = POLL_PMZ | POLL_PMY | POLL_PMX;
/// The POLL value that selects no axis.
pub const POLL_NONE: u8 = 0x00;

/// The fixed upper nibble of TMRC, 0b1001 (section 5.2.1, page 32).
pub const TMRC_BASE: u8 = 0x90;
/// The power-up value of TMRC, about 37 Hz (table 5-4, page 33).
pub const TMRC_DEFAULT: u8 = 0x96;
/// TMRC for about 75 Hz, a time of about 13 ms between readings (table 5-4, page 33).
pub const TMRC_75_HZ: u8 = TMRC_BASE | 0x05;

/// STATUS bit 7, DRDY: the results registers hold data that the host did not read (section 5.4.1).
/// Bits 0 to 6 are indeterminate.
pub const STATUS_DRDY: u8 = 1 << 7;

/// BIST bit 7, STE: run the built-in self test when POLL is written (section 5.6.1, page 36).
pub const BIST_STE: u8 = 1 << 7;
/// BIST bit 6, ZOK, read-only: the Z LR oscillator works.
pub const BIST_ZOK: u8 = 1 << 6;
/// BIST bit 5, YOK, read-only: the Y LR oscillator works.
pub const BIST_YOK: u8 = 1 << 5;
/// BIST bit 4, XOK, read-only: the X LR oscillator works.
pub const BIST_XOK: u8 = 1 << 4;
/// The three OK bits of BIST.
pub const BIST_OK_MASK: u8 = BIST_ZOK | BIST_YOK | BIST_XOK;
/// BIST bits 3 and 2, BW: a timeout of 4 sleep oscillation cycles, 120 µs (table 5-6, page 36).
pub const BIST_BW_4_CYCLES: u8 = 0b11 << 2;
/// BIST bits 1 and 0, BP: 4 LR periods (table 5-7, page 36).
pub const BIST_BP_4_PERIODS: u8 = 0b11;
/// The BIST value that figure 5-1 (page 37) writes: STE, 4 sleep cycles and 4 LR periods.
pub const BIST_RUN: u8 = BIST_STE | BIST_BW_4_CYCLES | BIST_BP_4_PERIODS;
/// The BIST value that restores the register (figure 5-1).
pub const BIST_RESTORE: u8 = 0x00;
/// The wait that figure 5-1 gives between the write of POLL and the read of BIST, in ms.
pub const BIST_WAIT_MS: u32 = 10;
/// The maximum time of the built-in self test, in ms: two times the wait of figure 5-1, because the
/// manual gives no maximum (SPH-LIB-DEV-068).
pub const BIST_MAX_MS: u32 = 2 * BIST_WAIT_MS;

/// HSHAKE bit 0, DRC0: any register write clears DRDY (section 5.6.2, page 38).
pub const HSHAKE_DRC0: u8 = 1 << 0;
/// HSHAKE bit 1, DRC1: a read of the results clears DRDY at the first data byte.
pub const HSHAKE_DRC1: u8 = 1 << 1;
/// HSHAKE bit 7, fixed at 0 (section 5.6.2, page 38).
pub const HSHAKE_BIT_7: u8 = 1 << 7;
/// HSHAKE bit 3, fixed at 1.
pub const HSHAKE_BIT_3: u8 = 1 << 3;
/// HSHAKE bit 2, fixed at 0.
pub const HSHAKE_BIT_2: u8 = 1 << 2;
/// The HSHAKE bits that the register layout fixes. Bits 4 to 6 are the NACK causes, and the
/// power-up value 0x1B has bit 4 set, so they are not fixed.
pub const HSHAKE_FIXED_MASK: u8 = HSHAKE_BIT_7 | HSHAKE_BIT_3 | HSHAKE_BIT_2;
/// The value of the fixed HSHAKE bits.
pub const HSHAKE_FIXED_VALUE: u8 = HSHAKE_BIT_3;

/// The cycle count that the driver writes to each axis. It gives a gain of 75 counts per µT
/// (table 3-1, page 5).
pub const CYCLE_COUNT: u16 = 200;

/// The gain at a cycle count of 200, in counts per microtesla (table 3-1, page 5).
pub const GAIN_COUNTS_PER_MICROTESLA: i32 = 75;

/// The largest field magnitude that the driver accepts, in microteslas. It is the field
/// measurement range of the part (table 3-1, footnote 3: the monotonic region of the output curve).
pub const MAX_FIELD_MICROTESLA: i32 = 800;

/// The largest magnitude of a raw count that the driver accepts, 800 µT at 75 counts per µT.
pub const MAX_COUNTS: u32 = (MAX_FIELD_MICROTESLA * GAIN_COUNTS_PER_MICROTESLA).unsigned_abs();

/// The most negative raw count of the 24-bit format (section 5.5, page 34).
pub const COUNTS_MIN: i32 = -8_388_608;

/// The most positive raw count of the 24-bit format.
pub const COUNTS_MAX: i32 = 8_388_607;

/// Bit 0 of an axis mask: the X axis.
pub const AXIS_X: u8 = 1 << 0;
/// Bit 1 of an axis mask: the Y axis.
pub const AXIS_Y: u8 = 1 << 1;
/// Bit 2 of an axis mask: the Z axis.
pub const AXIS_Z: u8 = 1 << 2;

/// The wait between two reads of BIST and STATUS, in ms.
const BIST_POLL_WAIT_MS: u32 = 1;
/// The number of waits between the reads of BIST and STATUS, so that the waits of the test reach
/// [`BIST_MAX_MS`]. One read comes before the first wait and one after each wait.
const BIST_POLL_WAITS: u32 = (BIST_MAX_MS - BIST_WAIT_MS) / BIST_POLL_WAIT_MS;

// The number of bits in the byte that the sign extension drops. A 24-bit value placed in the top
// three bytes of an `i32` becomes a sign-extended value after an arithmetic shift right by one byte.
const BYTE_BITS: u32 = 8;

// The six bytes of CCX, CCY and CCZ, MSB first, as `configure` writes them and `health` expects them.
const CYCLE_COUNT_BYTES: [u8; CYCLE_COUNT_LEN] = {
    let [msb, lsb] = CYCLE_COUNT.to_be_bytes();
    [msb, lsb, msb, lsb, msb, lsb]
};

/// The reason that nine result bytes do not give a sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// A raw count is at a limit of the 24-bit format, so the part can have clipped it.
    Saturated {
        /// One bit for each saturated axis: bit 0 is X, bit 1 is Y, bit 2 is Z.
        channels: u8,
    },
    /// A field is outside ±800 µT.
    OutOfRange,
}

/// The reason that a function of the driver fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The bus failed.
    Bus(E),
    /// HSHAKE does not follow the layout of the register, so the part is not a MagI2C, or the bus
    /// does not read it.
    WrongIdentity {
        /// The value of HSHAKE.
        handshake: u8,
    },
    /// CCX to CCZ or TMRC does not read back with the value that `configure` wrote.
    ReadBackMismatch,
    /// A function that needs a configured part ran before `configure` succeeded.
    NotConfigured,
    /// CCX to CCZ or TMRC does not hold the value that `configure` wrote.
    ConfigurationLost,
    /// A raw count is at a limit of the 24-bit format.
    Saturated {
        /// One bit for each saturated axis: bit 0 is X, bit 1 is Y, bit 2 is Z.
        channels: u8,
    },
    /// A field is outside ±800 µT.
    OutOfRange,
    /// The part did not set DRDY at the end of the built-in self test in its maximum time.
    NotReady,
    /// The part read BIST with STE clear after the test, which the manual calls an invalid result.
    SelfTestInvalid,
    /// At least one axis did not pass the built-in self test.
    SelfTestFailed {
        /// One bit for each failed axis: bit 0 is X, bit 1 is Y, bit 2 is Z.
        channels: u8,
    },
}

impl<E> From<DecodeError> for Error<E> {
    fn from(error: DecodeError) -> Self {
        match error {
            DecodeError::Saturated { channels } => Error::Saturated { channels },
            DecodeError::OutOfRange => Error::OutOfRange,
        }
    }
}

/// Convert the three bytes of one result, MSB first, into a signed count.
pub fn extend_sign(bytes: [u8; RESULT_LEN]) -> i32 {
    let [msb, mid, lsb] = bytes;
    i32::from_be_bytes([msb, mid, lsb, 0]) >> BYTE_BITS
}

/// Convert the nine bytes of the registers MX to MZ into the three raw counts, in the order X, Y, Z.
pub fn unpack(data: &[u8; RESULTS_LEN]) -> [i32; 3] {
    let [x2, x1, x0, y2, y1, y0, z2, z1, z0] = *data;
    [
        extend_sign([x2, x1, x0]),
        extend_sign([y2, y1, y0]),
        extend_sign([z2, z1, z0]),
    ]
}

/// Convert the nine bytes of the registers MX to MZ into a sample.
///
/// The function gives [`DecodeError::Saturated`] when a count is -8388608 or 8388607, and
/// [`DecodeError::OutOfRange`] when a count is outside ±60000, which is ±800 µT. A saturated axis
/// takes precedence over an axis out of range.
pub fn decode(data: &[u8; RESULTS_LEN]) -> Result<Magnetometer, DecodeError> {
    let counts = unpack(data);
    check_counts(counts)?;
    Ok(Magnetometer {
        magnetic_field_microtesla: counts.map(scale),
    })
}

// A count in the accepted range has at most 16 bits, so the conversion to `f32` is exact.
fn scale(counts: i32) -> f32 {
    counts as f32 / GAIN_COUNTS_PER_MICROTESLA as f32
}

// Refuse a saturated axis, then an axis outside the field measurement range.
fn check_counts(counts: [i32; 3]) -> Result<(), DecodeError> {
    let channels = saturated_channels(&counts, COUNTS_MIN, COUNTS_MAX);
    if channels != 0 {
        return Err(DecodeError::Saturated { channels });
    }
    let out_of_range = counts.iter().any(|c| c.unsigned_abs() > MAX_COUNTS);
    if out_of_range {
        return Err(DecodeError::OutOfRange);
    }
    Ok(())
}

// The fixed bits of the HSHAKE layout (section 5.6.2, page 38), DRC1, which the freshness of
// `read` needs, and DRC0, which makes the writes of `configure` and `self_test` clear a DRDY that
// the part set before them.
fn handshake_is_valid(handshake: u8) -> bool {
    let layout_is_fixed = handshake & HSHAKE_FIXED_MASK == HSHAKE_FIXED_VALUE;
    let clears_ready_on_read = handshake & HSHAKE_DRC1 != 0;
    let clears_ready_on_write = handshake & HSHAKE_DRC0 != 0;
    layout_is_fixed && clears_ready_on_read && clears_ready_on_write
}

// The mask of the axes whose OK bit is clear in the BIST register at the end of the test.
fn failed_axes(bist: u8) -> u8 {
    let mut axes = 0;
    if bist & BIST_XOK == 0 {
        axes |= AXIS_X;
    }
    if bist & BIST_YOK == 0 {
        axes |= AXIS_Y;
    }
    if bist & BIST_ZOK == 0 {
        axes |= AXIS_Z;
    }
    axes
}

// Check the BIST register that the part gave at the end of the test.
fn check_bist<E>(bist: u8) -> Result<(), Error<E>> {
    if bist & BIST_STE == 0 {
        return Err(Error::SelfTestInvalid);
    }
    let channels = failed_axes(bist);
    if channels != 0 {
        return Err(Error::SelfTestFailed { channels });
    }
    Ok(())
}

/// RM3100 over a blocking `I2c` bus.
pub struct Rm3100<I2C> {
    i2c: I2C,
    address: u8,
    // True after `configure` succeeded, and until the next `configure` or `self_test` starts.
    configured: bool,
}

impl<I2C: I2c> Rm3100<I2C> {
    /// Wrap an owned I2C bus. `address` is from 0x20 to 0x23, as SA0 and SA1 select; [`ADDRESS`] is
    /// the address with both at ground.
    pub fn new(i2c: I2C, address: u8) -> Self {
        Self {
            i2c,
            address,
            configured: false,
        }
    }

    /// Recover the underlying I2C bus.
    pub fn release(self) -> I2C {
        self.i2c
    }

    /// Read one sample if the part has a new one.
    ///
    /// The function reads STATUS, and then reads MX to MZ in one burst. It never waits. It gives
    /// `Ok(None)` when DRDY is clear, and [`Error::NotConfigured`] before `configure`.
    pub fn read(&mut self) -> Result<Option<Magnetometer>, Error<I2C::Error>> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        let mut status = [0u8; 1];
        self.read_regs(REG_STATUS, &mut status)?;
        let [status] = status;
        if status & STATUS_DRDY == 0 {
            return Ok(None);
        }
        let mut data = [0u8; RESULTS_LEN];
        self.read_regs(REG_MX, &mut data)?;
        Ok(Some(decode(&data)?))
    }

    /// Run the built-in self test of the part, and give an error if an axis does not pass.
    ///
    /// The function stops continuous mode for the test. After the test it restores POLL and BIST and
    /// runs `configure`, whatever the result, so the part runs as `configure` left it. It gives the
    /// error of the test when the test fails, and otherwise the error of the restore. It gives [`Error::WrongIdentity`] before it
    /// writes anything if the part fails the identity check, and [`Error::NotReady`] if DRDY does
    /// not rise in the maximum time of the test.
    pub fn self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.configured = false;
        self.probe()?;
        let outcome = self.run_bist(delay);
        let restore = self.restore(delay);
        // A failed test shows a failed sensor coil, so its error wins over an error of the restore.
        outcome.and(restore)
    }

    // Restore POLL and BIST, and configure the part again.
    fn restore<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.write_reg(REG_POLL, POLL_NONE)?;
        self.write_reg(REG_BIST, BIST_RESTORE)?;
        self.configure(delay)
    }

    fn run_bist<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        self.write_reg(REG_CMM, CMM_STOP)?;
        self.write_reg(REG_BIST, BIST_RUN)?;
        self.write_reg(REG_POLL, POLL_3_AXES)?;
        delay.delay_ms(BIST_WAIT_MS);
        let bist = self.wait_bist_end(delay)?;
        check_bist(bist)
    }

    // Give BIST from the first read at which STATUS has DRDY set. The reads go on until the waits
    // reach the maximum time of the test, and one read follows the last wait.
    fn wait_bist_end<D: DelayNs>(&mut self, delay: &mut D) -> Result<u8, Error<I2C::Error>> {
        for poll in 0..=BIST_POLL_WAITS {
            let mut bist_and_status = [0u8; 2];
            self.read_regs(REG_BIST, &mut bist_and_status)?;
            let [bist, status] = bist_and_status;
            if status & STATUS_DRDY != 0 {
                return Ok(bist);
            }
            if poll < BIST_POLL_WAITS {
                delay.delay_ms(BIST_POLL_WAIT_MS);
            }
        }
        Err(Error::NotReady)
    }

    fn write_cycle_counts(&mut self) -> Result<(), Error<I2C::Error>> {
        let [c0, c1, c2, c3, c4, c5] = CYCLE_COUNT_BYTES;
        self.i2c
            .write(self.address, &[REG_CCX, c0, c1, c2, c3, c4, c5])
            .map_err(Error::Bus)
    }

    // Read CCX to CCZ and TMRC, and compare them with what `configure` writes.
    fn configuration_matches(&mut self) -> Result<bool, Error<I2C::Error>> {
        let mut cycle_counts = [0u8; CYCLE_COUNT_LEN];
        let mut tmrc = [0u8; 1];
        self.read_regs(REG_CCX, &mut cycle_counts)?;
        self.read_regs(REG_TMRC, &mut tmrc)?;
        Ok(cycle_counts == CYCLE_COUNT_BYTES && tmrc == [TMRC_75_HZ])
    }

    fn write_reg(&mut self, reg: u8, val: u8) -> Result<(), Error<I2C::Error>> {
        self.i2c
            .write(self.address, &[reg, val])
            .map_err(Error::Bus)
    }

    fn read_regs(&mut self, reg: u8, out: &mut [u8]) -> Result<(), Error<I2C::Error>> {
        self.i2c.write(self.address, &[reg]).map_err(Error::Bus)?;
        self.i2c.read(self.address, out).map_err(Error::Bus)
    }
}

impl<I2C: I2c> Sensor for Rm3100<I2C> {
    type Error = Error<I2C::Error>;

    /// Read HSHAKE and REVID in one burst, check HSHAKE, and give REVID.
    ///
    /// The function gives [`Error::WrongIdentity`] for a HSHAKE that does not follow its layout or
    /// that has DRC0 or DRC1 clear. It
    /// does not compare REVID with a value, because the manual gives none. Call it before
    /// `configure`, not between two samples: the manual does not say which reads end continuous mode.
    fn probe(&mut self) -> Result<u8, Self::Error> {
        let mut identity = [0u8; 2];
        self.read_regs(REG_HSHAKE, &mut identity)?;
        let [handshake, revid] = identity;
        if !handshake_is_valid(handshake) {
            return Err(Error::WrongIdentity { handshake });
        }
        Ok(revid)
    }

    /// Check the part, write the cycle counts and TMRC, read them back, and start continuous
    /// measurement on the three axes.
    ///
    /// The function gives [`Error::WrongIdentity`] before any write if the part fails the identity
    /// check. It gives [`Error::ReadBackMismatch`] if a register does not hold what it wrote. In that
    /// case continuous mode stays off. It never waits, so it does not use `delay`.
    fn configure<D: DelayNs>(&mut self, _delay: &mut D) -> Result<(), Self::Error> {
        self.configured = false;
        self.probe()?;
        self.write_reg(REG_CMM, CMM_STOP)?;
        self.write_cycle_counts()?;
        self.write_reg(REG_TMRC, TMRC_75_HZ)?;
        if !self.configuration_matches()? {
            return Err(Error::ReadBackMismatch);
        }
        self.write_reg(REG_CMM, CMM_CONTINUOUS_3_AXES)?;
        self.configured = true;
        Ok(())
    }
}

impl<I2C: I2c> Health for Rm3100<I2C> {
    type Error = Error<I2C::Error>;

    /// Read CCX to CCZ and TMRC and compare them with the values that `configure` wrote.
    ///
    /// The function writes nothing and does not read CMM, so it does not end continuous mode. It
    /// gives [`Error::NotConfigured`] before `configure`.
    fn health(&mut self) -> Result<(), Self::Error> {
        if !self.configured {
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
