// @relation(SPH-LIB-DEV-070, SPH-LIB-DEV-071, SPH-LIB-DEV-072, SPH-LIB-DEV-073, SPH-LIB-DEV-074, SPH-LIB-DEV-075, SPH-LIB-DEV-076, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, SPH-LIB-DEV-065, SPH-LIB-DEV-066, SPH-LIB-DEV-067, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The AUAV dual pressure sensor of Amphenol All Sensors on an I2C bus (SPH-LIB-DEV-070).
//!
//! The source of each fact is the data sheet DS-0432 Rev E, "AUAV Dual Pressure Sensor Series".
//!
//! The part holds two sensors: a differential channel and an absolute channel. Each channel has its
//! own I2C address and processes its commands on its own (page 9), so one [`Auav`] serves one
//! channel. Two instances share the bus through the bus layer of the caller. The differential
//! channel gives a [`DifferentialPressure`] and the absolute channel gives a [`Barometer`], each in
//! a [`Sample`] (SPH-LIB-DEV-040).
//!
//! # Measurement cycle
//!
//! A task measures in three steps, so that it never blocks for the data update time:
//!
//! 1. [`Auav::start`] writes one measurement command.
//! 2. The task waits for the end of conversion. It polls [`Auav::read_status`], or it waits for
//!    the EOC pin of the channel.
//! 3. [`Auav::read_sample`] reads the result.
//!
//! [`Auav::measure`] does the three steps and blocks for the maximum data update time of the
//! command (SPH-LIB-DEV-067).
//!
//! # Identity, read-back and axes
//!
//! The part has no identity register, so `configure` has no identity to refuse (SPH-LIB-DEV-031).
//! [`Sensor::probe`] gives the status byte of one status read, and does not judge it. The part
//! holds no configuration that the driver writes, so there is nothing to read back
//! (SPH-LIB-DEV-032). Each channel measures one pressure, not three axes, so the driver rotates
//! nothing (SPH-LIB-DEV-041).
//!
//! # Status byte (SPH-LIB-DEV-071)
//!
//! Each reply of the part starts with the status byte: the status read, the data read and the
//! memory data read (pages 9 to 11). [`classify`] gives [`Status::Ready`] only for the good status
//! of the channel, 0x50 on the differential channel and 0x40 on the absolute channel (page 11). It
//! gives [`Status::Busy`] only for the good status with bit 5 set, 0x70 or 0x60. Each other status
//! is a [`Fault`], so a bus that floats high (0xFF) is a fault at once, not a part that stays busy.
//!
//! # Configuration (SPH-LIB-DEV-072, SPH-LIB-DEV-073)
//!
//! [`Sensor::configure`] does the initialisation of page 12. It waits the power-on delay of 2.5 ms
//! (page 3), sends Start-Single, waits 11 ms (more than the 10 ms of page 12), and reads and
//! discards the result. It then reads the ten coefficient words of the channel. Each word is a
//! memory read request, a wait, and a memory data read. The driver accepts a word only from a reply
//! with the good status of the channel. A busy reply gets a new request with two times the wait:
//! 2 ms, 4 ms, then 8 ms. Page 12 asks for a longer wait when a reply is busy, and 2 ms is the
//! maximum access time of page 3. Each request is a new step, and each memory data read comes after
//! the maximum time of its step (SPH-LIB-DEV-066). A reply that is still busy after 8 ms, four times
//! that maximum, refuses the channel with [`Error::CoefficientBusy`]. A reply with a fault status
//! refuses the channel with [`Error::Fault`]. The driver gives no sample until it holds each
//! coefficient.
//!
//! The first reading after power-on has no status that the driver waits for: page 12 gives the
//! wait, and the driver discards the reading whatever its status.
//!
//! # Health (SPH-LIB-DEV-033)
//!
//! [`Health::health`] makes one status read, and sends no command. The data sheet permits a status
//! read at any time (page 5), and a status read does not change the result that the part holds
//! (page 12: the host polls the status, then reads the data). A fault status is an error. A busy
//! status is not, because the part is busy during each measurement. The part holds no
//! configuration, so the status byte is the only state that the check can read.
//!
//! # Freshness and latch (SPH-LIB-DEV-034, SPH-LIB-DEV-035)
//!
//! The part gives the good status for a result that the host read before, so the status cannot
//! show a stale result. The driver keeps the state itself. [`Auav::start`] marks a measurement as
//! started, and the first read with a status that is not busy ends it. [`Auav::read_sample`]
//! refuses a read with no started measurement with [`Error::NotStarted`], and gives `Ok(None)`
//! while the part is busy. A data read sends no command, so a data read while the part is busy only
//! gives the busy status, and the driver discards the data bytes of that reply. The pressure and
//! the temperature come from one read of seven bytes, so they are from the same measurement.
//!
//! # Range and saturation (SPH-LIB-DEV-076)
//!
//! A raw count of 0 or 0xFFFFFF is at a limit of the 24-bit format and can be a clipped value. The
//! driver refuses it with [`Error::Saturated`], whose `channels` mask names each such count: bit 0
//! is the pressure, bit 1 is the temperature (SPH-LIB-DEV-062). A pressure outside the range of
//! the part, or a value that is not finite, is [`Error::OutOfRange`] (SPH-LIB-DEV-036). The limits
//! are the range of page 2 widened by 1 % ([`RANGE_MARGIN`] gives the reason): the extended
//! compensation can move a true pressure at the end of the range slightly outside it. Status bit 0
//! (ALU error) reports a pressure outside the range of the part itself, and is a fault.
//!
//! # Writes (SPH-LIB-DEV-063, SPH-LIB-DEV-075)
//!
//! The part has no register map. The driver writes only the bytes of tables 1 and 3: the five
//! measurement commands, and the EEPROM addresses of the coefficients of its channel. Page 9 warns
//! that an undocumented command corrupts the calibration. Each write is one byte.
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The driver applies the extended compensation of pages 13 to 16 with the factory coefficients of
//! the channel (SPH-LIB-DEV-074). It applies no offset or scale of its own.
//!
//! # Units (SPH-LIB-DEV-074)
//!
//! Each pressure is in pascals. The data sheet states the differential ranges in inches of water,
//! and does not state which inch of water. [`DifferentialRange::full_scale_pa`] converts each range
//! with the conventional inch of water of NIST SP 811, Appendix B.8: 249.088 91 Pa.
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! The data sheet describes no self-test, so the driver gives none.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! The part has an end-of-conversion pin for each channel (page 12). EOC-A is low from the command
//! to the end of the measurement, then high until the next command: a level. EOC-D gives a 5 µs
//! high pulse at the end of the measurement. Each gives a rising edge at the end of a measurement.
//! The part has no register to configure the pins, so the driver configures nothing.
//!
//! # Blocking time (SPH-LIB-DEV-037)
//!
//! The figures assume an I2C bus at 400 kHz and no clock stretching. One byte takes 9 clocks,
//! 22.5 µs, so a status read takes about 0.05 ms, a command 0.05 ms, a memory data read 0.1 ms and
//! a data read 0.2 ms. At 100 kHz each bus time is four times longer.
//!
//! | Function | Worst-case blocking time |
//! | --- | --- |
//! | `probe`, `health`, `read_status`, `start` | 0.05 ms: one access of two bytes |
//! | `read_sample` | 0.2 ms: one data read, and the compensation |
//! | `measure` | 0.25 ms plus the maximum data update time of the command: 16.45 ms for Start-Average8 on the differential channel, 83.55 ms for Start-Average16 on the absolute channel |
//! | `configure` | 158.3 ms: 2.5 ms, 0.05 ms, 11 ms and 0.2 ms for the first reading, then ten words of three attempts each, 14.45 ms for each word |
//!
//! With no busy reply, `configure` takes 35.3 ms. The part has no FIFO.
//!
//! # Arithmetic
//!
//! The compensation computes in `f32`. With coefficients of 0.1 or less, the rounding error of the
//! compensation is less than 8 counts of the 24-bit output. The part resolves 17.2 bits with no
//! missing code (page 3), which is about 111 counts of 24 bits. The example code of the data sheet
//! truncates the compensated pressure to an unsigned 24-bit integer (page 16). The driver keeps it
//! as `f32`. The difference is less than one count, and a negative result does not saturate to
//! zero.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{saturated_channels, Barometer, DifferentialPressure, Sensor};

/// The 7-bit I2C address of the differential channel: 38 (page 4).
pub const DIFFERENTIAL_ADDRESS: u8 = 0x26;
/// The 7-bit I2C address of the absolute channel: 39 (page 4).
pub const ABSOLUTE_ADDRESS: u8 = 0x27;

/// The number of 16-bit coefficient words of one channel (page 10, table 2).
pub const COEFFICIENT_WORDS: usize = 10;
/// The EEPROM address of the first coefficient word of the differential channel: 43 (page 10,
/// tables 2 and 3).
pub const DIFFERENTIAL_COEFFICIENT_BASE: u8 = 0x2B;
/// The EEPROM address of the first coefficient word of the absolute channel: 47 (page 10, tables 2
/// and 3).
pub const ABSOLUTE_COEFFICIENT_BASE: u8 = 0x2F;

/// The length of a data read: the status, the pressure and the temperature (page 11, table 5).
pub const DATA_READ_BYTES: usize = 7;
/// The length of a memory data read: the status and one 16-bit word (page 11, table 6).
pub const MEMORY_READ_BYTES: usize = 3;
/// The length of a status read (page 9, table 1).
pub const STATUS_READ_BYTES: usize = 1;

/// The power-on delay of the part: 2.5 ms maximum (page 3).
pub const POWER_ON_DELAY_US: u32 = 2_500;
/// The wait after the first Start-Single command: more than 10 ms (page 12).
pub const FIRST_READING_WAIT_US: u32 = 11_000;
/// The first wait between a memory read request and its memory data read: the maximum memory read
/// access time of 2000 µs (page 3, note 4).
pub const MEMORY_READ_WAIT_US: u32 = 2_000;
/// The number of memory read requests for one coefficient word. Each new request waits two times
/// as long as the one before, so the last waits four times the maximum access time.
pub const MEMORY_READ_ATTEMPTS: u32 = 3;

/// Bit 6 of the status byte: 1 when the part has power (page 11, table 7).
pub const STATUS_POWER: u8 = 1 << 6;
/// Bit 5 of the status byte: 1 while the part processes a command (page 11, table 7).
pub const STATUS_BUSY: u8 = 1 << 5;
/// Bits 4:3 of the status byte: the mode (page 11, table 7).
pub const STATUS_MODE_MASK: u8 = 0b11 << 3;
/// The mode of normal operation of the differential channel: bits 4:3 = 10 (page 11, table 7).
pub const STATUS_MODE_DIFFERENTIAL_NORMAL: u8 = 0b10 << 3;
/// The mode of normal operation of the absolute channel: bits 4:3 = 00 (page 11, table 7).
pub const STATUS_MODE_ABSOLUTE_NORMAL: u8 = 0b00 << 3;
/// Bit 2 of the status byte: 1 when the EEPROM checksum fails (page 11, table 7).
pub const STATUS_MEMORY_ERROR: u8 = 1 << 2;
/// Bit 0 of the status byte: 1 when the pressure is over or under the range of the ALU (page 11,
/// table 7).
pub const STATUS_ALU_ERROR: u8 = 1 << 0;

/// The status of a completed reading with no error on the differential channel: 0x50 (page 11).
pub const GOOD_STATUS_DIFFERENTIAL: u8 = STATUS_POWER | STATUS_MODE_DIFFERENTIAL_NORMAL;
/// The status of a completed reading with no error on the absolute channel: 0x40 (page 11).
pub const GOOD_STATUS_ABSOLUTE: u8 = STATUS_POWER | STATUS_MODE_ABSOLUTE_NORMAL;

/// The bit of the pressure in the `channels` mask of [`Error::Saturated`].
pub const SATURATED_PRESSURE: u8 = 1 << 0;
/// The bit of the temperature in the `channels` mask of [`Error::Saturated`].
pub const SATURATED_TEMPERATURE: u8 = 1 << 1;

/// One millibar, in pascals.
pub const MILLIBAR_PA: f32 = 100.0;
/// The temperature count at 25 °C, the reference of the temperature correction (page 15).
pub const TREF_COUNTS: u32 = 7_576_807;
/// The scale of the TC50 coefficients to 1 % of the full-scale output, in temperature counts
/// (page 15). The theory section on page 13 writes 167772, the code 167772.2; the driver uses the
/// code.
pub const TC50_SCALE: f32 = 100.0 * 100.0 * 167_772.2;

/// The margin outside the calibrated range in which the driver still accepts a pressure, as a
/// fraction of the range. The largest total error band of the part is ±0.45 % of the full-scale
/// span (page 3). For the differential channel, a span of two times the range makes this 0.9 % of
/// the range; the driver rounds up to 1 %, and uses the same 1 % of the 1000 mbar span on the
/// absolute channel. A true pressure at the end of the range can read up to the error band outside
/// it, and the driver keeps such a reading. A pressure farther out is not a calibrated reading,
/// and the driver refuses it.
pub const RANGE_MARGIN: f32 = 0.01;

/// The largest 24-bit count, the upper limit of the format of each output.
const COUNT_24_MAX: i32 = 0xFF_FFFF;
/// The full scale of a signed 32-bit coefficient: A, B, C and D are divided by 0x7FFFFFFF
/// (page 14).
const COEFFICIENT_32_FULL_SCALE: f32 = 2_147_483_647.0;
/// The full scale of a signed 8-bit coefficient: Es, TC50H and TC50L are divided by 0x7F
/// (page 14).
const COEFFICIENT_8_FULL_SCALE: f32 = 127.0;
/// The middle of the 24-bit pressure output, 0x800000 = 2²³ (pages 4 and 15).
const PRESSURE_MID: f32 = 8_388_608.0;
/// The half scale of the pressure output, 0x7FFFFF, which normalises the signed pressure to ±1
/// (page 15).
const PRESSURE_HALF_SCALE: f32 = 8_388_607.0;
/// The largest 24-bit count, 0xFFFFFF, which scales the compensated pressure back to counts
/// (page 16).
const COUNTS_24_MAX: f32 = 16_777_215.0;
/// 2²⁴, the divisor of the transfer functions (page 4).
const COUNTS_24_SPAN: f32 = 16_777_216.0;
/// The weight of Es in the temperature correction (pages 13 and 16).
const ES_WEIGHT: f32 = 2.5;
/// The gain of both pressure transfer functions (page 4).
const TRANSFER_GAIN: f32 = 1.25;
/// The output at zero absolute pressure, as a fraction of 2²⁴ (pages 3 and 4).
const ABSOLUTE_OFFSET_FRACTION: f32 = 0.1;
/// The absolute pressure at the offset output, in millibars (page 4).
const ABSOLUTE_BASE_MBAR: f32 = 250.0;
/// The absolute span of the transfer function, in millibars (page 4).
const ABSOLUTE_SPAN_MBAR: f32 = 1000.0;
/// The upper end of the absolute range of each part, in millibars (page 2).
const ABSOLUTE_TOP_MBAR: f32 = 1250.0;
/// The span of the temperature transfer function, in °C (page 4).
const TEMPERATURE_SPAN_C: f32 = 155.0;
/// The temperature at the count 0, negated, in °C (page 4).
const TEMPERATURE_OFFSET_C: f32 = 45.0;

/// A measurement command (page 9, table 1). The discriminant is the command byte; each command is
/// one byte over I2C.
///
/// A command wakes the channel, measures once or the given number of times, and gives the average
/// (page 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[repr(u8)]
pub enum Command {
    /// Start-Single, 0xAA: one measurement.
    Single = 0xAA,
    /// Start-Average2, 0xAC: the average of 2 measurements.
    Average2 = 0xAC,
    /// Start-Average4, 0xAD: the average of 4 measurements.
    Average4 = 0xAD,
    /// Start-Average8, 0xAE: the average of 8 measurements.
    Average8 = 0xAE,
    /// Start-Average16, 0xAF: the average of 16 measurements.
    Average16 = 0xAF,
}

impl Command {
    /// Each command, in the order of table 1.
    pub const ALL: [Command; 5] = [
        Command::Single,
        Command::Average2,
        Command::Average4,
        Command::Average8,
        Command::Average16,
    ];

    /// The command byte of table 1 (page 9).
    pub const fn byte(self) -> u8 {
        self as u8
    }

    /// The maximum data update time of the command, in microseconds, as (differential, absolute)
    /// (page 3).
    const fn update_times_max_us(self) -> (u32, u32) {
        match self {
            Command::Single => (2_200, 5_400),
            Command::Average2 => (4_200, 10_600),
            Command::Average4 => (8_200, 21_100),
            Command::Average8 => (16_200, 41_900),
            Command::Average16 => (32_100, 83_300),
        }
    }
}

/// The calibrated range of the differential channel: one standard part of page 2. The part does
/// not report its range, so the caller gives it.
///
/// The data sheet states each range in inches of water. The driver holds it in pascals, converted
/// with the conventional inch of water: 25.4 mm of water at 1000 kg/m³ under the standard gravity
/// of 9.80665 m/s², which is 249.088 91 Pa (NIST SP 811, Appendix B.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum DifferentialRange {
    /// The AUAV-L05D: ±5 inH2O, ±1245.444 6 Pa.
    L05D,
    /// The AUAV-L10D: ±10 inH2O, ±2490.889 1 Pa.
    L10D,
    /// The AUAV-L30D: ±30 inH2O, ±7472.667 3 Pa.
    L30D,
    /// The AUAV-L60D: ±60 inH2O, ±14 945.335 Pa.
    L60D,
    /// The AUAV-L100D: ±100 inH2O, ±24 908.89 Pa.
    L100D,
}

impl DifferentialRange {
    /// Each range, in the order of page 2.
    pub const ALL: [DifferentialRange; 5] = [
        DifferentialRange::L05D,
        DifferentialRange::L10D,
        DifferentialRange::L30D,
        DifferentialRange::L60D,
        DifferentialRange::L100D,
    ];

    /// The calibrated range in pascals: the largest positive calibrated pressure.
    pub const fn full_scale_pa(self) -> f32 {
        match self {
            DifferentialRange::L05D => 1_245.444_6,
            DifferentialRange::L10D => 2_490.889_1,
            DifferentialRange::L30D => 7_472.667_3,
            DifferentialRange::L60D => 14_945.335,
            DifferentialRange::L100D => 24_908.89,
        }
    }
}

/// One channel of the part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Channel {
    /// The differential channel, with the calibrated range of the part.
    Differential(DifferentialRange),
    /// The absolute channel, 250 mbar to 1250 mbar for each part (page 2).
    Absolute,
}

impl Channel {
    /// The 7-bit I2C address of the channel (page 4).
    pub const fn address(self) -> u8 {
        match self {
            Channel::Differential(_) => DIFFERENTIAL_ADDRESS,
            Channel::Absolute => ABSOLUTE_ADDRESS,
        }
    }

    /// The EEPROM address of each coefficient word, in the order of table 2: A high, A low,
    /// B high, B low, C high, C low, D high, D low, TC50H and TC50L, Es (page 10).
    pub fn coefficient_addresses(self) -> [u8; COEFFICIENT_WORDS] {
        let base = match self {
            Channel::Differential(_) => DIFFERENTIAL_COEFFICIENT_BASE,
            Channel::Absolute => ABSOLUTE_COEFFICIENT_BASE,
        };
        let mut addresses = [0u8; COEFFICIENT_WORDS];
        for (offset, address) in (0u8..).zip(addresses.iter_mut()) {
            *address = base.wrapping_add(offset);
        }
        addresses
    }

    /// The maximum data update time of `command` on this channel, in microseconds: the time from
    /// the receipt of the command to the end of busy (page 3, note 7).
    pub const fn update_time_max_us(self, command: Command) -> u32 {
        let (differential, absolute) = command.update_times_max_us();
        match self {
            Channel::Differential(_) => differential,
            Channel::Absolute => absolute,
        }
    }

    /// The good status of the channel: 0x50 for the differential channel, 0x40 for the absolute
    /// channel.
    pub const fn good_status(self) -> u8 {
        match self {
            Channel::Differential(_) => GOOD_STATUS_DIFFERENTIAL,
            Channel::Absolute => GOOD_STATUS_ABSOLUTE,
        }
    }

    /// The mode bits of normal operation of the channel.
    const fn normal_mode(self) -> u8 {
        match self {
            Channel::Differential(_) => STATUS_MODE_DIFFERENTIAL_NORMAL,
            Channel::Absolute => STATUS_MODE_ABSOLUTE_NORMAL,
        }
    }
}

/// A status that is neither ready nor busy. The raw byte is in [`Fault::status`]; the functions
/// name the bits of table 7 for a log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault {
    /// The status byte that the part gave.
    pub status: u8,
}

impl Fault {
    /// True when bit 6 (power) is clear.
    pub const fn no_power(self) -> bool {
        self.status & STATUS_POWER == 0
    }

    /// True when the mode bits are not the normal mode of `channel`: a command fault.
    pub const fn command_fault(self, channel: Channel) -> bool {
        self.status & STATUS_MODE_MASK != channel.normal_mode()
    }

    /// True when bit 2 (EEPROM checksum fail) is set.
    pub const fn memory_error(self) -> bool {
        self.status & STATUS_MEMORY_ERROR != 0
    }

    /// True when bit 0 (pressure over or under the range of the ALU) is set.
    pub const fn alu_error(self) -> bool {
        self.status & STATUS_ALU_ERROR != 0
    }
}

/// The meaning of a status byte that is not a fault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The good status of the channel: the part is idle and holds a valid result.
    Ready,
    /// The busy bit is set: the part processes a command.
    Busy,
}

/// Classify the status byte `status` of a reply of `channel` (SPH-LIB-DEV-071).
///
/// The good status of the channel gives [`Status::Ready`]. The good status with bit 5 (busy) set,
/// 0x70 on the differential channel and 0x60 on the absolute channel, gives [`Status::Busy`]. Each
/// other status is a [`Fault`].
pub const fn classify(channel: Channel, status: u8) -> Result<Status, Fault> {
    let good = channel.good_status();
    if status == good {
        return Ok(Status::Ready);
    }
    if status == good | STATUS_BUSY {
        return Ok(Status::Busy);
    }
    Err(Fault { status })
}

/// The extended compensation coefficients of one channel (page 10, table 2, and page 13).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct Coefficients {
    /// The cubic coefficient of the linearity correction, full scale 0x7FFFFFFF.
    pub a: i32,
    /// The square coefficient of the linearity correction, full scale 0x7FFFFFFF.
    pub b: i32,
    /// The linear coefficient of the linearity correction, full scale 0x7FFFFFFF.
    pub c: i32,
    /// The offset of the linearity correction, full scale 0x7FFFFFFF.
    pub d: i32,
    /// The temperature coefficient above 25 °C, full scale 0x7F.
    pub tc50h: i8,
    /// The temperature coefficient below 25 °C, full scale 0x7F.
    pub tc50l: i8,
    /// The pressure weight of the temperature correction, full scale 0x7F.
    pub es: i8,
}

impl Coefficients {
    /// Assemble the coefficients from the ten EEPROM words of a channel, in the order of table 2
    /// (page 10). A, B, C and D are each [high word : low word]. Word 8 holds TC50H in its high
    /// byte and TC50L in its low byte; word 9 holds Es in its low byte (page 14). The high byte of
    /// word 9 is 0 in table 2, and the driver does not use it.
    pub fn from_words(words: &[u16; COEFFICIENT_WORDS]) -> Self {
        let [a_high, a_low, b_high, b_low, c_high, c_low, d_high, d_low, tc50, es] = *words;
        let [tc50h, tc50l] = tc50.to_be_bytes();
        let [_, es] = es.to_be_bytes();
        Self {
            a: signed_32(a_high, a_low),
            b: signed_32(b_high, b_low),
            c: signed_32(c_high, c_low),
            d: signed_32(d_high, d_low),
            tc50h: i8::from_be_bytes([tc50h]),
            tc50l: i8::from_be_bytes([tc50l]),
            es: i8::from_be_bytes([es]),
        }
    }
}

/// The signed 32-bit value [high : low] of two 16-bit words.
fn signed_32(high: u16, low: u16) -> i32 {
    let [h1, h0] = high.to_be_bytes();
    let [l1, l0] = low.to_be_bytes();
    i32::from_be_bytes([h1, h0, l1, l0])
}

/// A signed 32-bit coefficient normalised to ±1.
fn normalise_32(coefficient: i32) -> f32 {
    coefficient as f32 / COEFFICIENT_32_FULL_SCALE
}

/// A signed 8-bit coefficient normalised to ±1.
fn normalise_8(coefficient: i8) -> f32 {
    f32::from(coefficient) / COEFFICIENT_8_FULL_SCALE
}

/// The compensated pressure Pcomp, in 24-bit counts, of the raw pressure and temperature counts of
/// a data read (pages 13 to 16).
///
/// 1. The linearity correction: `Pcorr = P + A·P³ + B·P² + C·P + D`, with `P` the raw pressure
///    normalised to ±1.
/// 2. The temperature correction: `Tcorr = (1 − Es·2.5·|Pnfso − 0.5|) · Tdiff · TC50 / TC50Scale`,
///    with `Pnfso = (Pcorr + 1) / 2`, `Tdiff` the temperature count minus 7576807, and TC50 the
///    coefficient TC50H when `Tdiff > 0`, else TC50L.
/// 3. `Pcomp = (Pnfso − Tcorr) · 0xFFFFFF`.
pub fn compensate(coefficients: &Coefficients, raw_pressure: u32, raw_temperature: u32) -> f32 {
    let pressure = (raw_pressure as f32 - PRESSURE_MID) / PRESSURE_HALF_SCALE;
    let a = normalise_32(coefficients.a);
    let b = normalise_32(coefficients.b);
    let c = normalise_32(coefficients.c);
    let d = normalise_32(coefficients.d);
    let squared = pressure * pressure;
    let corrected = pressure + a * squared * pressure + b * squared + c * pressure + d;
    // Both counts are below 2²⁴, so each is exact in `f32` and so is the difference.
    let temperature_difference = raw_temperature as f32 - TREF_COUNTS as f32;
    let full_scale_fraction = (corrected + 1.0) / 2.0;
    let tc50 = if temperature_difference > 0.0 {
        normalise_8(coefficients.tc50h)
    } else {
        normalise_8(coefficients.tc50l)
    };
    let distance_from_mid = if full_scale_fraction > 0.5 {
        full_scale_fraction - 0.5
    } else {
        0.5 - full_scale_fraction
    };
    let es = normalise_8(coefficients.es);
    let temperature_correction =
        (1.0 - es * ES_WEIGHT * distance_from_mid) * temperature_difference * tc50 / TC50_SCALE;
    (full_scale_fraction - temperature_correction) * COUNTS_24_MAX
}

/// The differential pressure in pascals of a compensated pressure in counts, for a part of the
/// calibrated range `range` (page 4): `1.25 · (Pdig − 2²³) / 2²⁴ · CalRange`, with CalRange two
/// times the range.
pub fn differential_pascals(range: DifferentialRange, compensated: f32) -> f32 {
    let cal_range = 2.0 * range.full_scale_pa();
    TRANSFER_GAIN * (compensated - PRESSURE_MID) / COUNTS_24_SPAN * cal_range
}

/// The absolute pressure in pascals of a compensated pressure in counts (page 4):
/// `250 mbar + 1.25 · (Pdig − 0.1 · 2²⁴) / 2²⁴ · 1000 mbar`.
pub fn absolute_pascals(compensated: f32) -> f32 {
    let offset = ABSOLUTE_OFFSET_FRACTION * COUNTS_24_SPAN;
    let millibars = ABSOLUTE_BASE_MBAR
        + TRANSFER_GAIN * (compensated - offset) / COUNTS_24_SPAN * ABSOLUTE_SPAN_MBAR;
    millibars * MILLIBAR_PA
}

/// The pressure in pascals of a compensated pressure in counts on `channel`.
pub fn pressure_pascals(channel: Channel, compensated: f32) -> f32 {
    match channel {
        Channel::Differential(range) => differential_pascals(range, compensated),
        Channel::Absolute => absolute_pascals(compensated),
    }
}

/// The temperature in °C of a raw 24-bit temperature count (page 4): `Tdig · 155 / 2²⁴ − 45`.
pub fn temperature_celsius(raw_temperature: u32) -> f32 {
    raw_temperature as f32 * TEMPERATURE_SPAN_C / COUNTS_24_SPAN - TEMPERATURE_OFFSET_C
}

/// The lowest and the highest pressure in pascals that the driver accepts on `channel`: the range
/// of the part (page 2) widened by [`RANGE_MARGIN`].
pub fn pressure_limits_pascals(channel: Channel) -> (f32, f32) {
    match channel {
        Channel::Differential(range) => {
            let limit = range.full_scale_pa() * (1.0 + RANGE_MARGIN);
            (-limit, limit)
        }
        Channel::Absolute => {
            let margin = RANGE_MARGIN * ABSOLUTE_SPAN_MBAR;
            (
                (ABSOLUTE_BASE_MBAR - margin) * MILLIBAR_PA,
                (ABSOLUTE_TOP_MBAR + margin) * MILLIBAR_PA,
            )
        }
    }
}

/// One sample of a channel, in the sample type of the kind of the channel (SPH-LIB-DEV-040).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sample {
    /// A sample of the differential channel: the pressure is positive with the higher pressure on
    /// port H (page 3).
    Differential(DifferentialPressure),
    /// A sample of the absolute channel.
    Absolute(Barometer),
}

impl Sample {
    /// The sample of `channel` with this pressure and temperature.
    pub fn new(channel: Channel, pressure_pascals: f32, sensor_temperature_celsius: f32) -> Self {
        match channel {
            Channel::Differential(_) => Sample::Differential(DifferentialPressure {
                pressure_pascals,
                sensor_temperature_celsius,
            }),
            Channel::Absolute => Sample::Absolute(Barometer {
                pressure_pascals,
                sensor_temperature_celsius,
            }),
        }
    }

    /// The pressure in pascals.
    pub fn pressure_pascals(&self) -> f32 {
        match self {
            Sample::Differential(sample) => sample.pressure_pascals,
            Sample::Absolute(sample) => sample.pressure_pascals,
        }
    }

    /// The temperature of the channel in °C.
    pub fn sensor_temperature_celsius(&self) -> f32 {
        match self {
            Sample::Differential(sample) => sample.sensor_temperature_celsius,
            Sample::Absolute(sample) => sample.sensor_temperature_celsius,
        }
    }
}

/// The decoded bytes of a data read, with no judgement (page 11, table 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Raw {
    /// The status byte.
    pub status: u8,
    /// The 24-bit pressure count.
    pub pressure: u32,
    /// The 24-bit temperature count.
    pub temperature: u32,
}

/// The reason that [`convert`] or [`check`] refuses a result whose status is good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    /// A raw count is at a limit of the 24-bit format.
    Saturated {
        /// [`SATURATED_PRESSURE`], [`SATURATED_TEMPERATURE`] or both.
        channels: u8,
    },
    /// The pressure is outside the range of the part, or a value is not finite.
    OutOfRange,
}

/// Failure of an operation of the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The I2C bus failed.
    Bus(E),
    /// The status byte reports a fault of the part (SPH-LIB-DEV-071).
    Fault(Fault),
    /// The operation needs the coefficients, and `configure` has not read them.
    NotConfigured,
    /// A read of a sample came with no started measurement.
    NotStarted,
    /// The memory data read of the coefficient word at this EEPROM address stayed busy after
    /// [`MEMORY_READ_ATTEMPTS`] requests.
    CoefficientBusy {
        /// The EEPROM address of the word.
        address: u8,
    },
    /// The part was busy after the maximum data update time of the command.
    StillBusy,
    /// A raw count is at a limit of the 24-bit format.
    Saturated {
        /// One bit for each saturated count: bit 0 is the pressure, bit 1 is the temperature.
        channels: u8,
    },
    /// The pressure is outside the range of the part, or a value is not finite.
    OutOfRange,
}

impl<E> From<Rejection> for Error<E> {
    fn from(rejection: Rejection) -> Self {
        match rejection {
            Rejection::Saturated { channels } => Error::Saturated { channels },
            Rejection::OutOfRange => Error::OutOfRange,
        }
    }
}

/// Decode the seven bytes of a data read: the status, then the pressure and the temperature, each
/// 24 bits with the most significant byte first (page 11, table 5).
pub fn decode(bytes: &[u8; DATA_READ_BYTES]) -> Raw {
    let [status, p2, p1, p0, t2, t1, t0] = *bytes;
    Raw {
        status,
        pressure: u32::from_be_bytes([0, p2, p1, p0]),
        temperature: u32::from_be_bytes([0, t2, t1, t0]),
    }
}

/// The mask of the outputs of `raw` whose count is 0 or 0xFFFFFF: bit 0 is the pressure, bit 1 is
/// the temperature.
pub fn saturated_counts(raw: &Raw) -> u8 {
    // Each count is a 24-bit value, so the conversion to `i32` is exact.
    let counts = [raw.pressure as i32, raw.temperature as i32];
    saturated_channels(&counts, 0, COUNT_24_MAX)
}

/// The sample of the counts of `raw` on `channel`: the extended compensation, then the transfer
/// functions. A saturated count, a value that is not finite, and a pressure outside the limits of
/// [`pressure_limits_pascals`] are refused. The status of `raw` is not judged.
pub fn convert(
    channel: Channel,
    coefficients: &Coefficients,
    raw: &Raw,
) -> Result<Sample, Rejection> {
    let channels = saturated_counts(raw);
    if channels != 0 {
        return Err(Rejection::Saturated { channels });
    }
    let compensated = compensate(coefficients, raw.pressure, raw.temperature);
    check(
        channel,
        Sample::new(
            channel,
            pressure_pascals(channel, compensated),
            temperature_celsius(raw.temperature),
        ),
    )
}

/// Refuse a sample whose pressure is outside the limits of [`pressure_limits_pascals`] for
/// `channel`, or whose pressure or temperature is not finite.
pub fn check(channel: Channel, sample: Sample) -> Result<Sample, Rejection> {
    let (low, high) = pressure_limits_pascals(channel);
    // A pressure that is not a number is in no range, and an infinite one is outside each range.
    let in_range = (low..=high).contains(&sample.pressure_pascals());
    let finite = sample.sensor_temperature_celsius().is_finite();
    if !in_range || !finite {
        return Err(Rejection::OutOfRange);
    }
    Ok(sample)
}

/// One channel of the AUAV over a blocking `I2c` bus.
pub struct Auav<I2C> {
    i2c: I2C,
    channel: Channel,
    coefficients: Option<Coefficients>,
    started: bool,
}

impl<I2C: I2c> Auav<I2C> {
    /// Wrap a bus for `channel`. The driver makes no bus access until a call.
    pub fn new(i2c: I2C, channel: Channel) -> Self {
        Self {
            i2c,
            channel,
            coefficients: None,
            started: false,
        }
    }

    /// Give the bus back.
    pub fn release(self) -> I2C {
        self.i2c
    }

    /// The channel of the driver.
    pub fn channel(&self) -> Channel {
        self.channel
    }

    /// The coefficients that `configure` read, or `None` before a successful `configure`.
    pub fn coefficients(&self) -> Option<Coefficients> {
        self.coefficients
    }

    /// Read the status byte once: [`Status::Ready`] or [`Status::Busy`]. A fault status is an
    /// error. The function gives [`Error::NotConfigured`] before `configure`.
    pub fn read_status(&mut self) -> Result<Status, Error<I2C::Error>> {
        if self.coefficients.is_none() {
            return Err(Error::NotConfigured);
        }
        let [status] = self.read::<STATUS_READ_BYTES>()?;
        classify(self.channel, status).map_err(Error::Fault)
    }

    /// Start a measurement with `command`: one write of the command byte.
    pub fn start(&mut self, command: Command) -> Result<(), Error<I2C::Error>> {
        if self.coefficients.is_none() {
            return Err(Error::NotConfigured);
        }
        self.write(command.byte())?;
        self.started = true;
        Ok(())
    }

    /// Read the result of the started measurement. `Ok(None)` while the part is busy. A fault
    /// status, a saturated count, a value that is not finite and a pressure outside the range are
    /// errors. A status that is not busy ends the measurement.
    pub fn read_sample(&mut self) -> Result<Option<Sample>, Error<I2C::Error>> {
        let Some(coefficients) = self.coefficients else {
            return Err(Error::NotConfigured);
        };
        if !self.started {
            return Err(Error::NotStarted);
        }
        let raw = decode(&self.read::<DATA_READ_BYTES>()?);
        let status = classify(self.channel, raw.status);
        if let Ok(Status::Busy) = status {
            return Ok(None);
        }
        self.started = false;
        if let Err(fault) = status {
            return Err(Error::Fault(fault));
        }
        Ok(Some(convert(self.channel, &coefficients, &raw)?))
    }

    /// Start a measurement with `command`, wait its maximum data update time (page 3), and read
    /// the result. A part that is still busy then gives [`Error::StillBusy`].
    pub fn measure<D: DelayNs>(
        &mut self,
        delay: &mut D,
        command: Command,
    ) -> Result<Sample, Error<I2C::Error>> {
        self.start(command)?;
        delay.delay_us(self.channel.update_time_max_us(command));
        let Some(sample) = self.read_sample()? else {
            return Err(Error::StillBusy);
        };
        Ok(sample)
    }

    /// Read one coefficient word at the EEPROM address `address`. Each attempt is a memory read
    /// request, a wait, and a memory data read (page 10, tables 3 and 4). A busy reply gets a new
    /// request with two times the wait (page 12).
    fn read_word<D: DelayNs>(
        &mut self,
        delay: &mut D,
        address: u8,
    ) -> Result<u16, Error<I2C::Error>> {
        let mut wait_us = MEMORY_READ_WAIT_US;
        for _ in 0..MEMORY_READ_ATTEMPTS {
            self.write(address)?;
            delay.delay_us(wait_us);
            let [status, high, low] = self.read::<MEMORY_READ_BYTES>()?;
            match classify(self.channel, status) {
                Err(fault) => return Err(Error::Fault(fault)),
                Ok(Status::Ready) => return Ok(u16::from_be_bytes([high, low])),
                Ok(Status::Busy) => wait_us = wait_us.saturating_mul(2),
            }
        }
        Err(Error::CoefficientBusy { address })
    }

    /// Write one byte to the channel: a command of table 1 or an EEPROM address of table 3.
    fn write(&mut self, byte: u8) -> Result<(), Error<I2C::Error>> {
        self.i2c
            .write(self.channel.address(), &[byte])
            .map_err(Error::Bus)
    }

    /// Read `N` bytes from the channel.
    fn read<const N: usize>(&mut self) -> Result<[u8; N], Error<I2C::Error>> {
        let mut bytes = [0u8; N];
        self.i2c
            .read(self.channel.address(), &mut bytes)
            .map_err(Error::Bus)?;
        Ok(bytes)
    }
}

impl<I2C: I2c> Sensor for Auav<I2C> {
    type Error = Error<I2C::Error>;

    /// The part has no identity register. The probe reads the status byte once and gives it. It
    /// does not judge it.
    fn probe(&mut self) -> Result<u8, Self::Error> {
        let [status] = self.read::<STATUS_READ_BYTES>()?;
        Ok(status)
    }

    /// Initialise the channel and read its coefficients (page 12). The module documentation gives
    /// the sequence, the waits and the retry bound. Each wait comes from `delay`.
    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.coefficients = None;
        self.started = false;
        delay.delay_us(POWER_ON_DELAY_US);
        self.write(Command::Single.byte())?;
        delay.delay_us(FIRST_READING_WAIT_US);
        // Page 12: the first reading after power-on is read and discarded.
        let _discarded = self.read::<DATA_READ_BYTES>()?;
        let mut words = [0u16; COEFFICIENT_WORDS];
        for (word, address) in words.iter_mut().zip(self.channel.coefficient_addresses()) {
            *word = self.read_word(delay, address)?;
        }
        self.coefficients = Some(Coefficients::from_words(&words));
        Ok(())
    }
}

impl<I2C: I2c> Health for Auav<I2C> {
    type Error = Error<I2C::Error>;

    /// Check the part with one status read, and send no command. A fault status is an error; a
    /// busy status is not. The function gives [`Error::NotConfigured`] before `configure`.
    fn health(&mut self) -> Result<(), Self::Error> {
        self.read_status()?;
        Ok(())
    }
}

#[cfg(kani)]
mod proofs;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
