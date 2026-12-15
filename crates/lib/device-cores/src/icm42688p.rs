// @relation(SPH-LIB-DEV-018, SPH-LIB-DEV-045, SPH-LIB-DEV-048, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! ICM-42688-P, IIM-42652 and IIM-42653 IMU driver (SPI, mode 0 or mode 3).
//!
//! The parts are the ICM-426xx register family, distinct from the ICM-456xx: WHO_AM_I at 0x75, a
//! bank select at 0x76, and the anti-alias filters in banks 1 and 2. They share the register map
//! that the driver uses, the FIFO packet and the temperature scale.
//!
//! # Parts
//!
//! The parts differ in the WHO_AM_I value, the full scale of the 20-bit FIFO format, the
//! operating temperature range and, on the IIM-42653, three bank 2 registers of the unused AUX1
//! interface. The [`Part`] table holds each difference, and no other code branches on the part.
//!
//! | Part | WHO_AM_I | Full scale | Temperature | Data sheet |
//! | --- | --- | --- | --- | --- |
//! | ICM-42688-P | 0x47 | ±16 g, ±2000 dps | -40 °C to 85 °C | DS-000347 |
//! | IIM-42652 | 0x6F | ±16 g, ±2000 dps | -40 °C to 105 °C | DS-000440 |
//! | IIM-42653 | 0x56 | ±32 g, ±4000 dps | -40 °C to 105 °C | DS-000529 |
//!
//! One position of a board can hold more than one part. The caller gives the parts that it
//! accepts to [`Icm42688p::new`]. `configure` identifies the part by its WHO_AM_I value, and
//! [`Icm42688p::part`] gives it. The decode functions take the part, because the scale of a count
//! is a function of the part.
//!
//! The driver sets the FIFO to the 20-byte packet with 20-bit accel and gyro data, a 16-bit
//! temperature and a 16-bit timestamp. A FIFO count at or above the watermark sets INT1. The
//! decode functions are pure and separate from the bus, so that the tests and the proofs call them
//! directly. [`FifoIntegrityChecker`] finds a corrupt or a stuck packet in a drained batch.
//!
//! The driver holds no time. Each wait of the bring-up comes from the [`DelayNs`] that the caller
//! gives (SPH-LIB-DEV-014).
//!
//! # Identity, read-back and health
//!
//! `configure` reads WHO_AM_I before its first write, and refuses a part that the caller does not
//! accept (SPH-LIB-DEV-031). After the soft reset, WHO_AM_I must give the same part again. After
//! the writes, it reads back each register that it wrote, in banks 0, 1 and 2 (SPH-LIB-DEV-032).
//! [`Health::health`] reads the bank 0 configuration only, with no write and no wait
//! (SPH-LIB-DEV-033). On the ICM-42688-P and the IIM-42652 it also compares INTF_CONFIG1, which holds
//! AFSR off (SPH-LIB-DEV-048). The read-back and `health` do not compare TMST_CONFIG: the driver sets its
//! reserved bit 5, and it is not known whether the part keeps that bit.
//!
//! # Blocking time
//!
//! The figures take an SPI clock of 1 MHz or more. The part accepts up to 24 MHz. Each figure
//! gives the SPI transfers the time of their clock bits, and adds the rest of 1 ms or 2 ms for the
//! chip-select framing.
//!
//! - `configure` blocks for at most 392 ms on the ICM-42688-P and the IIM-42652: 390 ms of waits
//!   and 2 ms for 57 SPI transfers of at most 2 bytes (0.9 ms of clock). The waits are 105 ms in
//!   the reset (5 + 100), 145 ms for the filters (13 writes at 5 ms and 4 steps at 20 ms), 25 ms
//!   for the interrupts (5 writes at 5 ms), 35 ms for the FIFO (6 writes at 5 ms and 5 ms), 5 ms
//!   to turn AFSR off (1 write, with a read before it and a read-back), and 75 ms to turn on the
//!   sensors (3 writes at 5 ms and 3 steps at 20 ms).
//! - `configure` blocks for at most 402 ms on the IIM-42653: 400 ms of waits and 2 ms for 60 SPI
//!   transfers of at most 2 bytes (1.0 ms of clock). It does not turn AFSR off. The 3 AUX1
//!   registers add 3 writes at 5 ms, and 3 reads of the read-back.
//! - `read_fifo` does not wait. It blocks for at most 18 ms: 2 count reads of 2 bytes, and one
//!   transfer of 2081 bytes, 16.7 ms of clock in all. The transfer holds the address and the
//!   largest FIFO content, 2080 bytes (data sheet section 6.3). A smaller buffer makes it shorter.
//!   A count above 2080 bytes is a fault of the part, and the transfer is then as long as the
//!   buffer, at 8 µs for each byte.
//! - `health` does not wait. It blocks for at most 1 ms: 15 SPI transfers of 2 bytes on the
//!   ICM-42688-P and the IIM-42652, and 14 on the IIM-42653 (0.3 ms of clock).
//! - `flush_fifo` blocks for at most 7 ms: 6 ms of waits (5 + 1) and 3 SPI transfers of 2 bytes.
//!   `self_test` blocks for at most 7 ms: the flush and 3 more transfers of 2 bytes.
//!
//! # FIFO
//!
//! The driver sets the FIFO to STOP-on-FULL mode (FIFO_CONFIG = 0x80). A full FIFO keeps the
//! packets that it holds and drops each new packet. The FIFO holds 2040 bytes of 20-byte packets,
//! and one more packet in the read cache during a read (data sheet section 6.3). This is 103
//! packets, or 52 ms of samples at the output rate of 2 kHz (103 / 2000 Hz = 51.5 ms).
//!
//! The oldest packet of a read is therefore at most 52 ms older than the newest packet of the same
//! read. After a late read, the FIFO holds the packets that follow the previous read. Each later
//! sample is lost, and the oldest packet is as old as the time since the previous read.
//! [`Icm42688p::fifo_overflowed`] reports a full FIFO.
//!
//! # Freshness
//!
//! [`Icm42688p::read_fifo`] reads only the whole packets that the FIFO holds, so each packet is a
//! new sample, and an empty FIFO gives 0 packets (SPH-LIB-DEV-034). [`parse_fifo_packet`] gives
//! `Ok(None)` for a packet with the empty-FIFO header. The count bytes come from one latch: a read
//! of FIFO_COUNTL latches both bytes, so the driver reads it first (SPH-LIB-DEV-035).
//!
//! # Range and saturation
//!
//! With the 20-bit FIFO format, the full scale of each part is fixed, whatever the range
//! registers hold (section 6.1 of each data sheet): ±16 g and ±2000 dps on the ICM-42688-P and
//! the IIM-42652, and ±32 g and ±4000 dps on the IIM-42653. Each decoded value is inside the full
//! scale of its part and finite.
//!
//! The driver leaves FIFO_HOLD_LAST_DATA_EN at its reset value 0, so the part writes the code
//! -524288 for an invalid sample. Section 12.8 of each data sheet gives the same values of a valid
//! sample in the 20-bit packet: accel from -524256 to +524284, and gyro from -524256 to +524286.
//! [`parse_fifo_packet`] refuses a packet with an axis outside this range, the invalid code
//! included, with [`IntegrityError::AccelOutOfRange`] or [`IntegrityError::GyroOutOfRange`]
//! (SPH-LIB-DEV-036).
//!
//! A value at an end of the valid range can be a value that the part clipped. [`parse_fifo_packet`]
//! refuses such a packet with [`IntegrityError::Saturated`] (SPH-LIB-DEV-062). The `channels`
//! mask names each saturated axis in the order of [`Imu`]:
//!
//! | Bits | Channels | Limits refused as a saturation |
//! | --- | --- | --- |
//! | 0, 1, 2 | Accel X, Y, Z | -524256 and +524284 |
//! | 3, 4, 5 | Gyro X, Y, Z | -524256 and +524286 |
//!
//! An axis outside the range wins over a saturated axis.
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes these registers only, each R/W (SIGNAL_PATH_RESET W/C) in the register
//! descriptions of the data sheet of each part:
//!
//! | Bank | Register | Address | Values |
//! | --- | --- | --- | --- |
//! | Each | REG_BANK_SEL | 0x76 | 0, 1, 2 |
//! | 0 | DEVICE_CONFIG | 0x11 | 0x01, the soft reset |
//! | 0 | INT_CONFIG | 0x14 | 0x03: INT1 pulsed, push-pull, active high |
//! | 0 | FIFO_CONFIG | 0x16 | 0x80, STOP-on-FULL |
//! | 0 | SIGNAL_PATH_RESET | 0x4B | 0x02, the FIFO flush |
//! | 0 | INTF_CONFIG1 | 0x4D | bits 7:6 at 0b01 and bits 5:0 as read, on the ICM-42688-P and the IIM-42652 |
//! | 0 | PWR_MGMT0 | 0x4E | 0x00, then 0x0F |
//! | 0 | GYRO_CONFIG0, ACCEL_CONFIG0 | 0x4F, 0x50 | 0x05 |
//! | 0 | GYRO_ACCEL_CONFIG0 | 0x52 | 0xFF |
//! | 0 | TMST_CONFIG | 0x54 | 0x25 |
//! | 0 | FIFO_CONFIG1 to FIFO_CONFIG3 | 0x5F to 0x61 | 0x17 and the watermark |
//! | 0 | INT_CONFIG0, INT_CONFIG1 | 0x63, 0x64 | 0x0C, 0x00 |
//! | 0 | INT_SOURCE0, INT_SOURCE1 | 0x65, 0x66 | 0x00 then 0x04, 0x00 |
//! | 1 | GYRO_CONFIG_STATIC2 to STATIC5 | 0x0B to 0x0E | 0xA0, 0x0D, 0xAA, 0x80 |
//! | 2 | ACCEL_CONFIG_STATIC2 to STATIC4 | 0x03 to 0x05 | 0x1A, 0xAA, 0x80 |
//! | 2 | AUX1_SPI_REG1 to AUX1_SPI_REG3 | 0x71 to 0x73 | 0x01, on the IIM-42653 |
//!
//! Each reserved bit keeps its reset value: 0, except bit 5 of TMST_CONFIG (reset value 0x23) and
//! bits 7 and 5 of GYRO_CONFIG_STATIC2 (reset value 0xA0), which are 1. Bits 7 and 6 of
//! INTF_CONFIG1 are reserved, and SPH-LIB-DEV-048 states their value.
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The driver applies no correction from samples and writes no offset register. The anti-alias
//! and UI filters are filters of the part.
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! The part has a self-test (section 4.9, SELF_TEST_CONFIG). The data sheet DS-000347 defines the
//! self-test response as the output with the self-test on minus the output with it off, and gives
//! no limits for it. The driver therefore gives no self-test of the part. [`Icm42688p::self_test`]
//! checks the identity, the FIFO count and the flush only; it does not move the sensing element.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! `configure` routes the FIFO threshold interrupt, the data-ready signal of the FIFO, to INT1.
//! INT_CONFIG sets INT1 to pulsed mode, push-pull and active high (section 14.3). The pulse is
//! 100 µs long (INT_CONFIG1 at 0, section 14.50).
//!
//! # Sample type
//!
//! [`convert`] gives the shared [`Imu`] sample, in m/s² and rad/s (SPH-LIB-DEV-040).
//! [`FifoPacket`] holds the `Imu` with the two values that the shared type does not hold: the die
//! temperature in degrees Celsius and the timestamp field in microseconds.
//!
//! # Axes
//!
//! The data sheets (DS-000347, DS-000440 and DS-000529, section 10.1, figure 15) mark the axes in
//! the same way, against the pin 1 identifier: +Z points out of the top face, and +X and +Y lie in
//! the plane of the package. The axes form a right-handed set, and a positive rotation obeys the
//! right-hand rule about each axis. The driver gives the axes X, Y and Z of the part in this order,
//! with their sign, and rotates nothing (SPH-LIB-DEV-041).

use embedded_hal::delay::DelayNs;
use embedded_hal::spi::{Operation, SpiDevice};

use crate::health::Health;
use crate::sensor::{saturated_channels, Imu, Sensor};

/// The length of one FIFO packet: header, accel, gyro, temperature, timestamp and the 20-bit
/// extension.
pub const FIFO_PACKET_LEN: usize = 20;

/// The watermark, in packets, that [`Sensor::configure`] sets.
pub const DEFAULT_WATERMARK: u16 = 10;

/// The largest watermark, in packets. The FIFO holds 2048 bytes, so a larger watermark can be
/// out of reach, and the 12-bit watermark register cannot hold more than 204 packets.
pub const MAX_WATERMARK: u16 = 100;

// Bank 0 registers.
const REG_DEVICE_CONFIG: u8 = 0x11; // bit0 = soft reset
const REG_INT_CONFIG: u8 = 0x14; // INT1 and INT2 pin configuration
const REG_FIFO_CONFIG: u8 = 0x16; // [7:6] FIFO mode
const REG_INT_STATUS: u8 = 0x2D; // read to clear
const REG_FIFO_COUNTH: u8 = 0x2E; // count [15:8], bytes
const REG_FIFO_COUNTL: u8 = 0x2F; // count [7:0]
const REG_FIFO_DATA: u8 = 0x30; // FIFO read port
const REG_SIGNAL_PATH_RESET: u8 = 0x4B; // bit1 = FIFO flush
const REG_INTF_CONFIG1: u8 = 0x4D; // [7:6] AFSR, not documented
const REG_PWR_MGMT0: u8 = 0x4E; // [3:2] gyro mode, [1:0] accel mode
const REG_GYRO_CONFIG0: u8 = 0x4F; // [7:5] FS_SEL, [3:0] ODR
const REG_ACCEL_CONFIG0: u8 = 0x50; // [7:5] FS_SEL, [3:0] ODR
const REG_GYRO_ACCEL_CONFIG0: u8 = 0x52; // UI filter bandwidth
const REG_TMST_CONFIG: u8 = 0x54; // timestamp configuration
const REG_FIFO_CONFIG1: u8 = 0x5F; // FIFO content
const REG_FIFO_CONFIG2: u8 = 0x60; // watermark [7:0]
const REG_FIFO_CONFIG3: u8 = 0x61; // watermark [11:8]
const REG_INT_CONFIG0: u8 = 0x63; // interrupt clear options
const REG_INT_CONFIG1: u8 = 0x64; // bit4 = INT_ASYNC_RESET
const REG_INT_SOURCE0: u8 = 0x65; // INT1 sources
const REG_INT_SOURCE1: u8 = 0x66; // INT1 sources
const REG_WHO_AM_I: u8 = 0x75;
const REG_BANK_SEL: u8 = 0x76; // reachable from each bank

// Bank 1 registers: the gyro anti-alias filter.
const REG_GYRO_CONFIG_STATIC2: u8 = 0x0B;
const REG_GYRO_CONFIG_STATIC3: u8 = 0x0C;
const REG_GYRO_CONFIG_STATIC4: u8 = 0x0D;
const REG_GYRO_CONFIG_STATIC5: u8 = 0x0E;

// Bank 2 registers: the accel anti-alias filter.
const REG_ACCEL_CONFIG_STATIC2: u8 = 0x03;
const REG_ACCEL_CONFIG_STATIC3: u8 = 0x04;
const REG_ACCEL_CONFIG_STATIC4: u8 = 0x05;
// Bank 2 registers of the IIM-42653 only: the pins of the AUX1 interface.
const REG_AUX1_SPI_REG1: u8 = 0x71;
const REG_AUX1_SPI_REG2: u8 = 0x72;
const REG_AUX1_SPI_REG3: u8 = 0x73;

const BANK_0: u8 = 0x00;
const BANK_1: u8 = 0x01;
const BANK_2: u8 = 0x02;

// Register values of the bring-up. The context record gives the open questions about
// INT_CONFIG, FIFO_CONFIG and TMST_CONFIG.
const SOFT_RESET: u8 = 0x01;
const GYRO_STATIC2_VALUE: u8 = 0xA0;
const GYRO_STATIC3_VALUE: u8 = 0x0D;
const GYRO_STATIC4_VALUE: u8 = 0xAA;
const GYRO_STATIC5_VALUE: u8 = 0x80;
const ACCEL_STATIC2_VALUE: u8 = 0x1A;
const ACCEL_STATIC3_VALUE: u8 = 0xAA;
const ACCEL_STATIC4_VALUE: u8 = 0x80;
// AUX1_SPI_REGn [1:0] = 01: the AUX1 system is off.
const AUX1_SPI_OFF: u8 = 0x01;
const UI_FILT_BW_VALUE: u8 = 0xFF;
// INT1 pulsed (bit 2 clear), push-pull (bit 1) and active high (bit 0).
const INT_CONFIG_VALUE: u8 = 0x03;
const FIFO_THS_INT_CLEAR_ON_BOTH: u8 = 0x0C; // INT_CONFIG0 [3:2] = 0b11
const FIFO_CONFIG_VALUE: u8 = 0x80;
const TMST_CONFIG_VALUE: u8 = 0x25;
// FIFO_HIRES_EN | FIFO_TEMP_EN | FIFO_GYRO_EN | FIFO_ACCEL_EN.
const FIFO_CONFIG1_VALUE: u8 = 0x17;
const FIFO_THS_INT1_EN: u8 = 0x04; // INT_SOURCE0 bit2
const INT_SOURCE0_OFF: u8 = 0x00;
const INT_SOURCE1_VALUE: u8 = 0x00; // each INT1 source of INT_SOURCE1 off
const INT_CONFIG1_VALUE: u8 = 0x00; // INT_ASYNC_RESET = 0
const PWR_MGMT0_OFF: u8 = 0x00;
const PWR_MGMT0_LOW_NOISE: u8 = 0x0F; // gyro and accel low-noise, temperature on

// FS_SEL 0 and 2 kHz. FS_SEL 0 is the largest full scale of each part, the only full scale that
// the 20-bit FIFO format gives.
const GYRO_CONFIG0_VALUE: u8 = 0x05;
const ACCEL_CONFIG0_VALUE: u8 = 0x05;
const FIFO_FLUSH: u8 = 0x02; // SIGNAL_PATH_RESET bit1
const INT_STATUS_FIFO_FULL: u8 = 0x02;

// Waits of the bring-up, in milliseconds. Each register write is followed by a settle time.
const WRITE_SETTLE_MS: u32 = 5;
const RESET_MS: u32 = 100;
const STEP_MS: u32 = 20;
const WATERMARK_SETTLE_MS: u32 = 5;
const FLUSH_MS: u32 = 1;

// A FIFO that holds more bytes than this after a flush did not flush.
const FLUSH_RESIDUE_LIMIT: u16 = 500;

const READ: u8 = 0x80;

// The values of a valid sample in the 20-bit FIFO packet (data sheet section 12.8). The ends of
// each range are the values that the part clips to.
const ACCEL_VALID_MIN: i32 = -524_256;
const ACCEL_VALID_MAX: i32 = 524_284;
const GYRO_VALID_MIN: i32 = -524_256;
const GYRO_VALID_MAX: i32 = 524_286;

// The first bit of the gyro axes in the mask of a saturated packet.
const GYRO_CHANNEL_SHIFT: u32 = 3;

// FIFO header bits.
const HEADER_MSG: u8 = 0x80; // the FIFO is empty
const HEADER_ACCEL_GYRO: u8 = 0x60; // accel or gyro data have a location in the packet

// A 20-bit count of 2^19 is the full scale of the part. On the ICM-42688-P this gives
// 32768 LSB/g and 262.144 LSB/dps.
const FULL_SCALE_COUNTS: f32 = 524_288.0;
const STANDARD_GRAVITY_M_S2: f32 = 9.806_65;
const DEG_TO_RAD: f32 = core::f32::consts::PI / 180.0;
const TEMP_LSB_PER_C: f32 = 132.48;
const TEMP_OFFSET_C: f32 = 25.0;

/// A part of the ICM-426xx family that the driver serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Part {
    /// TDK ICM-42688-P.
    Icm42688p,
    /// TDK IIM-42652.
    Iim42652,
    /// TDK IIM-42653, the part with the extended full scale.
    Iim42653,
}

/// WHO_AM_I of the ICM-42688-P (DS-000347, section 14.40).
pub const WHO_AM_I_ICM42688P: u8 = 0x47;
/// WHO_AM_I of the IIM-42652 (DS-000440).
pub const WHO_AM_I_IIM42652: u8 = 0x6F;
/// WHO_AM_I of the IIM-42653 (DS-000529).
pub const WHO_AM_I_IIM42653: u8 = 0x56;

/// Bits 7:6 of INTF_CONFIG1: the adaptive full scale range (AFSR) of the gyroscope, which the data
/// sheet marks as reserved (SPH-LIB-DEV-048).
const INTF_CONFIG1_AFSR_MASK: u8 = 0xC0;
/// The value of bits 7:6 that turns AFSR off (ArduPilot commit 792d8a4cb8).
const INTF_CONFIG1_AFSR_OFF: u8 = 0x40;

/// Gives INTF_CONFIG1 with AFSR off and the other bits of `value` (SPH-LIB-DEV-048).
pub const fn afsr_off(value: u8) -> u8 {
    (value & !INTF_CONFIG1_AFSR_MASK) | INTF_CONFIG1_AFSR_OFF
}

/// The facts of one part.
struct Spec {
    who_am_i: u8,
    /// The full scale of the 20-bit FIFO format.
    accel_full_scale_g: f32,
    gyro_full_scale_dps: f32,
    /// The raw temperature at the top of the operating range of the part.
    temp_raw_max: i16,
    /// The bank 2 registers that only this part needs, with their values.
    bank2_extra: &'static [(u8, u8)],
    /// True when the part has the AFSR defect, so that `configure` turns AFSR off.
    afsr_off: bool,
}

const ICM42688P: Spec = Spec {
    who_am_i: WHO_AM_I_ICM42688P,
    accel_full_scale_g: 16.0,
    gyro_full_scale_dps: 2000.0,
    temp_raw_max: TEMP_RAW_MAX_85_C,
    bank2_extra: &[],
    afsr_off: true,
};

const IIM42652: Spec = Spec {
    who_am_i: WHO_AM_I_IIM42652,
    temp_raw_max: TEMP_RAW_MAX_105_C,
    ..ICM42688P
};

const IIM42653: Spec = Spec {
    who_am_i: WHO_AM_I_IIM42653,
    accel_full_scale_g: 32.0,
    gyro_full_scale_dps: 4000.0,
    temp_raw_max: TEMP_RAW_MAX_105_C,
    bank2_extra: &IIM42653_BANK_2,
    // No source states the AFSR defect for this part, so the driver keeps its reset value.
    afsr_off: false,
};

/// The IIM-42653 has a second SPI interface, AUX1, that the driver does not use. Its data sheet
/// (DS-000529, AUX1_SPI_REG1 to AUX1_SPI_REG3) tells the host to write 01 to these fields while
/// the AUX1 system is off, so that the AUX1 lines do not float and cause a leakage current. The PX4
/// driver also writes AUX1_CONFIG1 and AUX1_CONFIG2. The bits that it changes there already have
/// the reset values (0x00 and 0x40), and the bring-up resets the part, so this driver does not
/// write them.
const IIM42653_BANK_2: [(u8, u8); 3] = [
    (REG_AUX1_SPI_REG1, AUX1_SPI_OFF),
    (REG_AUX1_SPI_REG2, AUX1_SPI_OFF),
    (REG_AUX1_SPI_REG3, AUX1_SPI_OFF),
];

impl Part {
    /// Each part that the driver serves.
    pub const ALL: [Part; 3] = [Part::Icm42688p, Part::Iim42652, Part::Iim42653];

    const fn spec(self) -> &'static Spec {
        match self {
            Part::Icm42688p => &ICM42688P,
            Part::Iim42652 => &IIM42652,
            Part::Iim42653 => &IIM42653,
        }
    }

    /// The value of WHO_AM_I on this part.
    pub const fn who_am_i(self) -> u8 {
        self.spec().who_am_i
    }

    /// The accel full scale of the 20-bit FIFO format, in g.
    pub const fn accel_full_scale_g(self) -> f32 {
        self.spec().accel_full_scale_g
    }

    /// The gyro full scale of the 20-bit FIFO format, in degrees per second.
    pub const fn gyro_full_scale_dps(self) -> f32 {
        self.spec().gyro_full_scale_dps
    }
}

/// Give the first part of `accepted` whose WHO_AM_I value is `who_am_i`, or `None`.
pub fn identify(accepted: &[Part], who_am_i: u8) -> Option<Part> {
    accepted
        .iter()
        .copied()
        .find(|part| part.who_am_i() == who_am_i)
}

/// One FIFO packet in SI units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FifoPacket {
    /// The accel and gyro sample, on the axes of the part.
    pub imu: Imu,
    /// The temperature of the die, in degrees Celsius.
    pub die_temperature_celsius: f32,
    /// The timestamp field: the time since the previous sample, in microseconds, because the
    /// bring-up sets the delta mode and the resolution of 1 µs. The value is the raw field, with
    /// no scale.
    pub dt_us: u16,
}

/// A failure of the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The SPI device failed.
    Bus(E),
    /// WHO_AM_I holds this value. No part that the caller accepts has this value, or the value
    /// after the soft reset is not the value before it.
    Identity(u8),
    /// A register did not hold the value that `configure` wrote, when `configure` read it back.
    Readback {
        /// The register bank: 0, 1 or 2.
        bank: u8,
        /// The register address in the bank.
        register: u8,
        /// The value that `configure` wrote.
        expected: u8,
        /// The value that the read gave.
        actual: u8,
    },
    /// A bank 0 register no longer holds the value that `configure` wrote, for example after a
    /// reset of the part. [`Health::health`] gives it.
    ConfigurationLost {
        /// The register address in bank 0.
        register: u8,
        /// The value that `configure` wrote.
        expected: u8,
        /// The value that the read gave.
        actual: u8,
    },
    /// [`Health::health`] ran before a `configure` that succeeded.
    NotConfigured,
    /// The watermark is zero or above [`MAX_WATERMARK`]. The driver wrote no register.
    Watermark(u16),
    /// The FIFO holds this number of bytes after a flush.
    FlushIncomplete(u16),
}

/// The part that the last successful `configure` identified, and the watermark registers that it
/// wrote.
#[derive(Clone, Copy)]
struct Configured {
    part: Part,
    threshold: [u8; 2],
    /// The INTF_CONFIG1 value that turned AFSR off, on a part with the AFSR defect.
    intf_config1: Option<u8>,
}

/// A part of the ICM-426xx family over a blocking `SpiDevice` (the device frames chip-select).
pub struct Icm42688p<SPI> {
    spi: SPI,
    /// The parts that `configure` accepts.
    accepted: &'static [Part],
    /// `health` compares the part against the configuration that this gives.
    configured: Option<Configured>,
}

impl<SPI: SpiDevice> Icm42688p<SPI> {
    /// Wrap an owned `SpiDevice`, for a position that can hold each part of `accepted`. No bus
    /// traffic until a read or configure call.
    pub fn new(spi: SPI, accepted: &'static [Part]) -> Self {
        Self {
            spi,
            accepted,
            configured: None,
        }
    }

    /// The part that the last successful `configure` identified. Give it to
    /// [`parse_fifo_packet`] and to [`FifoIntegrityChecker::new`].
    pub fn part(&self) -> Option<Part> {
        self.configured.map(|configured| configured.part)
    }

    /// Recover the underlying `SpiDevice`.
    pub fn release(self) -> SPI {
        self.spi
    }

    /// Write one register, then wait the settle time of a write.
    fn write_reg<D: DelayNs>(
        &mut self,
        delay: &mut D,
        reg: u8,
        val: u8,
    ) -> Result<(), Error<SPI::Error>> {
        self.spi.write(&[reg & !READ, val]).map_err(Error::Bus)?;
        delay.delay_ms(WRITE_SETTLE_MS);
        Ok(())
    }

    fn read_regs(&mut self, reg: u8, out: &mut [u8]) -> Result<(), Error<SPI::Error>> {
        // One chip-select-framed transaction: send the read address, then clock
        // `out.len()` data bytes in.
        self.spi
            .transaction(&mut [Operation::Write(&[reg | READ]), Operation::Read(out)])
            .map_err(Error::Bus)
    }

    fn read_reg(&mut self, reg: u8) -> Result<u8, Error<SPI::Error>> {
        let mut b = [0u8; 1];
        self.read_regs(reg, &mut b)?;
        Ok(b[0])
    }

    /// Read WHO_AM_I. [`Part::who_am_i`] gives the value of each part.
    pub fn who_am_i(&mut self) -> Result<u8, Error<SPI::Error>> {
        self.read_reg(REG_WHO_AM_I)
    }

    /// Read WHO_AM_I, and give the accepted part that has this value.
    fn read_identity(&mut self) -> Result<Part, Error<SPI::Error>> {
        let who = self.who_am_i()?;
        identify(self.accepted, who).ok_or(Error::Identity(who))
    }

    /// Write the soft reset, and wait for the reset to end.
    fn soft_reset<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        self.write_reg(delay, REG_DEVICE_CONFIG, SOFT_RESET)?;
        delay.delay_ms(RESET_MS);
        Ok(())
    }

    /// Read back each register of `expected` in the selected bank, and refuse the first value that
    /// differs.
    fn read_back(&mut self, bank: u8, expected: &[(u8, u8)]) -> Result<(), Error<SPI::Error>> {
        for &(register, value) in expected {
            let actual = self.read_reg(register)?;
            if actual != value {
                return Err(Error::Readback {
                    bank,
                    register,
                    expected: value,
                    actual,
                });
            }
        }
        Ok(())
    }

    /// Reset the device, wait for the reset to end, and check that it is an accepted part.
    pub fn reset<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        self.soft_reset(delay)?;
        self.read_identity().map(|_| ())
    }

    /// Check the identity, reset the device and configure it: accel and gyro at 2 kHz in
    /// low-noise mode, 20-byte packets into the FIFO with delta timestamps, and INT1 when the FIFO
    /// holds `watermark` packets or more. Then read back each register that it wrote.
    ///
    /// The watermark must be in `1..=MAX_WATERMARK`; the driver checks it before any bus traffic.
    /// It refuses a part that the caller does not accept with [`Error::Identity`] before the first
    /// write (SPH-LIB-DEV-031), and a register that does not read back with [`Error::Readback`]
    /// (SPH-LIB-DEV-032). [`Icm42688p::part`] then gives the part.
    pub fn configure_fifo<D: DelayNs>(
        &mut self,
        delay: &mut D,
        watermark: u16,
    ) -> Result<(), Error<SPI::Error>> {
        let threshold = watermark_registers(watermark).ok_or(Error::Watermark(watermark))?;
        self.configured = None;
        let part = self.read_identity()?;
        self.soft_reset(delay)?;
        let who = self.who_am_i()?;
        if who != part.who_am_i() {
            return Err(Error::Identity(who));
        }
        self.configure_filters(delay, part)?;
        self.configure_interrupts(delay)?;
        self.configure_fifo_content(delay, threshold)?;
        let intf_config1 = self.turn_afsr_off(delay, part)?;
        self.enable_sensors(delay)?;
        self.read_back(BANK_0, &bank0_configuration(threshold))?;
        self.configured = Some(Configured {
            part,
            threshold,
            intf_config1,
        });
        Ok(())
    }

    /// Turn the sensors off, then set the anti-alias filters (banks 1 and 2), the bank 2
    /// registers of the part, and the UI filter.
    fn configure_filters<D: DelayNs>(
        &mut self,
        delay: &mut D,
        part: Part,
    ) -> Result<(), Error<SPI::Error>> {
        self.write_reg(delay, REG_BANK_SEL, BANK_0)?;
        self.write_reg(delay, REG_PWR_MGMT0, PWR_MGMT0_OFF)?;
        delay.delay_ms(STEP_MS);

        self.write_reg(delay, REG_BANK_SEL, BANK_1)?;
        self.write_reg(delay, REG_GYRO_CONFIG_STATIC2, GYRO_STATIC2_VALUE)?;
        self.write_reg(delay, REG_GYRO_CONFIG_STATIC3, GYRO_STATIC3_VALUE)?;
        self.write_reg(delay, REG_GYRO_CONFIG_STATIC4, GYRO_STATIC4_VALUE)?;
        self.write_reg(delay, REG_GYRO_CONFIG_STATIC5, GYRO_STATIC5_VALUE)?;
        delay.delay_ms(STEP_MS);
        // The read-back of a bank uses the bank selection of its writes, so it needs no extra
        // bank write.
        self.read_back(BANK_1, &BANK_1_CONFIGURATION)?;

        self.write_reg(delay, REG_BANK_SEL, BANK_2)?;
        self.write_reg(delay, REG_ACCEL_CONFIG_STATIC2, ACCEL_STATIC2_VALUE)?;
        self.write_reg(delay, REG_ACCEL_CONFIG_STATIC3, ACCEL_STATIC3_VALUE)?;
        self.write_reg(delay, REG_ACCEL_CONFIG_STATIC4, ACCEL_STATIC4_VALUE)?;
        let extra = part.spec().bank2_extra;
        for &(register, value) in extra {
            self.write_reg(delay, register, value)?;
        }
        delay.delay_ms(STEP_MS);
        self.read_back(BANK_2, &BANK_2_CONFIGURATION)?;
        self.read_back(BANK_2, extra)?;

        self.write_reg(delay, REG_BANK_SEL, BANK_0)?;
        self.write_reg(delay, REG_GYRO_ACCEL_CONFIG0, UI_FILT_BW_VALUE)?;
        delay.delay_ms(STEP_MS);
        Ok(())
    }

    /// Set the INT1 pin and the clear options, and disable each interrupt source. The watermark
    /// registers accept a write only while the FIFO threshold source is off.
    fn configure_interrupts<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        self.write_reg(delay, REG_INT_CONFIG, INT_CONFIG_VALUE)?;
        self.write_reg(delay, REG_INT_CONFIG0, FIFO_THS_INT_CLEAR_ON_BOTH)?;
        self.write_reg(delay, REG_INT_CONFIG1, INT_CONFIG1_VALUE)?;
        self.write_reg(delay, REG_INT_SOURCE0, INT_SOURCE0_OFF)?;
        self.write_reg(delay, REG_INT_SOURCE1, INT_SOURCE1_VALUE)
    }

    /// Set the FIFO mode, the timestamp, the watermark and the FIFO content. Then route the FIFO
    /// threshold to INT1, and clear the pending reset-done status.
    fn configure_fifo_content<D: DelayNs>(
        &mut self,
        delay: &mut D,
        [low, high]: [u8; 2],
    ) -> Result<(), Error<SPI::Error>> {
        self.write_reg(delay, REG_FIFO_CONFIG, FIFO_CONFIG_VALUE)?;
        self.write_reg(delay, REG_TMST_CONFIG, TMST_CONFIG_VALUE)?;
        self.write_reg(delay, REG_FIFO_CONFIG2, low)?;
        self.write_reg(delay, REG_FIFO_CONFIG3, high)?;
        self.write_reg(delay, REG_FIFO_CONFIG1, FIFO_CONFIG1_VALUE)?;
        delay.delay_ms(WATERMARK_SETTLE_MS);
        self.write_reg(delay, REG_INT_SOURCE0, FIFO_THS_INT1_EN)?;
        // INT_STATUS clears when read. The value is not necessary.
        self.read_reg(REG_INT_STATUS)?;
        Ok(())
    }

    /// On a part with the AFSR defect, write INTF_CONFIG1 with AFSR off and the other bits as the
    /// part gives them, and read it back (SPH-LIB-DEV-048). The bits are not documented, so the
    /// read-back shows that the part keeps them. Gives the value written, which `health` compares,
    /// or `None` on a part that keeps its reset value.
    fn turn_afsr_off<D: DelayNs>(
        &mut self,
        delay: &mut D,
        part: Part,
    ) -> Result<Option<u8>, Error<SPI::Error>> {
        if !part.spec().afsr_off {
            return Ok(None);
        }
        let value = afsr_off(self.read_reg(REG_INTF_CONFIG1)?);
        self.write_reg(delay, REG_INTF_CONFIG1, value)?;
        self.read_back(BANK_0, &[(REG_INTF_CONFIG1, value)])?;
        Ok(Some(value))
    }

    /// Read a bank 0 register, and give `Error::ConfigurationLost` when it does not hold
    /// `expected`.
    fn compare_reg(&mut self, register: u8, expected: u8) -> Result<(), Error<SPI::Error>> {
        let actual = self.read_reg(register)?;
        if actual != expected {
            return Err(Error::ConfigurationLost {
                register,
                expected,
                actual,
            });
        }
        Ok(())
    }

    /// Turn on the sensors in low-noise mode, then set the range and the data rate of each.
    fn enable_sensors<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        self.write_reg(delay, REG_PWR_MGMT0, PWR_MGMT0_LOW_NOISE)?;
        delay.delay_ms(STEP_MS);
        self.write_reg(delay, REG_GYRO_CONFIG0, GYRO_CONFIG0_VALUE)?;
        delay.delay_ms(STEP_MS);
        self.write_reg(delay, REG_ACCEL_CONFIG0, ACCEL_CONFIG0_VALUE)?;
        delay.delay_ms(STEP_MS);
        Ok(())
    }

    /// Read the number of bytes in the FIFO.
    ///
    /// A read of FIFO_COUNTL latches both count bytes, so the driver reads it first and then reads
    /// the latched FIFO_COUNTH. In the other order the high byte can come from an older count.
    pub fn fifo_count(&mut self) -> Result<u16, Error<SPI::Error>> {
        let low = self.read_reg(REG_FIFO_COUNTL)?;
        let high = self.read_reg(REG_FIFO_COUNTH)?;
        Ok(u16::from_be_bytes([high, low]))
    }

    /// Drain up to `out.len() / FIFO_PACKET_LEN` packets from the FIFO into `out`, and give the
    /// number of packets read. It reads the count first, and reads only the whole packets that
    /// are in the FIFO and that fit. A part of a packet stays in the FIFO.
    pub fn read_fifo(&mut self, out: &mut [u8]) -> Result<usize, Error<SPI::Error>> {
        let available = usize::from(self.fifo_count()?) / FIFO_PACKET_LEN;
        let n = available.min(out.len() / FIFO_PACKET_LEN);
        if n == 0 {
            return Ok(0);
        }
        // `n` packets fit in `out`, so the product is at most `out.len()`.
        let len = n.saturating_mul(FIFO_PACKET_LEN);
        self.read_regs(REG_FIFO_DATA, &mut out[..len])?;
        Ok(n)
    }

    /// Flush the FIFO, and check that the FIFO holds no more than a few packets after it.
    pub fn flush_fifo<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        self.write_reg(delay, REG_SIGNAL_PATH_RESET, FIFO_FLUSH)?;
        delay.delay_ms(FLUSH_MS);
        let count = self.fifo_count()?;
        if count > FLUSH_RESIDUE_LIMIT {
            return Err(Error::FlushIncomplete(count));
        }
        Ok(())
    }

    /// Read INT_STATUS. The read clears each status bit.
    pub fn interrupt_status(&mut self) -> Result<u8, Error<SPI::Error>> {
        self.read_reg(REG_INT_STATUS)
    }

    /// Read INT_STATUS, and give `true` if the FIFO became full. The read clears each status bit.
    pub fn fifo_overflowed(&mut self) -> Result<bool, Error<SPI::Error>> {
        Ok(self.interrupt_status()? & INT_STATUS_FIFO_FULL != 0)
    }

    /// Check that the part is an accepted part, read the FIFO count, and flush the FIFO. Each step
    /// runs, also after a failure, and the result is the first failure. This is not the self-test
    /// of the part: the data sheets give no limits for it (module documentation, SPH-LIB-DEV-059).
    pub fn self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        let identity = self.read_identity().map(|_| ());
        let count = self.fifo_count().map(|_| ());
        let flush = self.flush_fifo(delay);
        identity.and(count).and(flush)
    }
}

impl<SPI: SpiDevice> Sensor for Icm42688p<SPI> {
    type Error = Error<SPI::Error>;

    fn probe(&mut self) -> Result<u8, Self::Error> {
        self.who_am_i()
    }

    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.configure_fifo(delay, DEFAULT_WATERMARK)
    }
}

impl<SPI: SpiDevice> Health for Icm42688p<SPI> {
    type Error = Error<SPI::Error>;

    /// Read REG_BANK_SEL and the bank 0 registers that `configure` wrote, and compare each with
    /// the value that `configure` wrote (SPH-LIB-DEV-033). On a part with the AFSR defect, this
    /// includes INTF_CONFIG1, so that a part that turns AFSR on again fails (SPH-LIB-DEV-048).
    ///
    /// The call writes nothing and does not wait. It does not read banks 1 and 2, because that
    /// needs a write of REG_BANK_SEL. It does not read INT_STATUS, because that read clears each
    /// status bit.
    fn health(&mut self) -> Result<(), Self::Error> {
        let configured = self.configured.ok_or(Error::NotConfigured)?;
        for (register, expected) in bank0_configuration(configured.threshold) {
            self.compare_reg(register, expected)?;
        }
        if let Some(expected) = configured.intf_config1 {
            self.compare_reg(REG_INTF_CONFIG1, expected)?;
        }
        Ok(())
    }
}

/// The bank 1 registers that `configure` writes, with their values: the gyro anti-alias filter.
const BANK_1_CONFIGURATION: [(u8, u8); 5] = [
    (REG_BANK_SEL, BANK_1),
    (REG_GYRO_CONFIG_STATIC2, GYRO_STATIC2_VALUE),
    (REG_GYRO_CONFIG_STATIC3, GYRO_STATIC3_VALUE),
    (REG_GYRO_CONFIG_STATIC4, GYRO_STATIC4_VALUE),
    (REG_GYRO_CONFIG_STATIC5, GYRO_STATIC5_VALUE),
];

/// The bank 2 registers that `configure` writes on each part, with their values: the accel
/// anti-alias filter.
const BANK_2_CONFIGURATION: [(u8, u8); 4] = [
    (REG_BANK_SEL, BANK_2),
    (REG_ACCEL_CONFIG_STATIC2, ACCEL_STATIC2_VALUE),
    (REG_ACCEL_CONFIG_STATIC3, ACCEL_STATIC3_VALUE),
    (REG_ACCEL_CONFIG_STATIC4, ACCEL_STATIC4_VALUE),
];

/// The bank 0 registers that `configure` writes, with the last value that it writes, for the
/// watermark registers `[low, high]`.
///
/// REG_BANK_SEL is first, so that a part in another bank fails here and not on a later register.
/// The list leaves out DEVICE_CONFIG, because its soft reset bit clears by itself. It also leaves
/// out TMST_CONFIG, because the driver sets its reserved bit 5, and it is not known whether the
/// part keeps that bit.
fn bank0_configuration([low, high]: [u8; 2]) -> [(u8, u8); 14] {
    [
        (REG_BANK_SEL, BANK_0),
        (REG_PWR_MGMT0, PWR_MGMT0_LOW_NOISE),
        (REG_GYRO_CONFIG0, GYRO_CONFIG0_VALUE),
        (REG_ACCEL_CONFIG0, ACCEL_CONFIG0_VALUE),
        (REG_GYRO_ACCEL_CONFIG0, UI_FILT_BW_VALUE),
        (REG_INT_CONFIG, INT_CONFIG_VALUE),
        (REG_INT_CONFIG0, FIFO_THS_INT_CLEAR_ON_BOTH),
        (REG_INT_CONFIG1, INT_CONFIG1_VALUE),
        (REG_INT_SOURCE0, FIFO_THS_INT1_EN),
        (REG_INT_SOURCE1, INT_SOURCE1_VALUE),
        (REG_FIFO_CONFIG, FIFO_CONFIG_VALUE),
        (REG_FIFO_CONFIG1, FIFO_CONFIG1_VALUE),
        (REG_FIFO_CONFIG2, low),
        (REG_FIFO_CONFIG3, high),
    ]
}

/// Give the FIFO_CONFIG2 and FIFO_CONFIG3 values for a watermark in packets: the threshold in
/// bytes, low byte and then bits 11:8. Give `None` for a watermark of zero or above
/// [`MAX_WATERMARK`].
pub fn watermark_registers(watermark: u16) -> Option<[u8; 2]> {
    if watermark == 0 || watermark > MAX_WATERMARK {
        return None;
    }
    // FIFO_PACKET_LEN is 20, so the cast is exact, and 100 * 20 is far below u16::MAX.
    let bytes = watermark.checked_mul(FIFO_PACKET_LEN as u16)?;
    let [high, low] = bytes.to_be_bytes();
    Some([low, high & 0x0F])
}

/// Assemble a 20-bit two's-complement value from bits 19:12, bits 11:4 and a nibble that holds
/// bits 3:0. Bit 7 of `msb` is the sign.
fn raw20(msb: u8, lsb: u8, nibble: u8) -> i32 {
    let high = i32::from(i8::from_be_bytes([msb]));
    (high << 12) | (i32::from(lsb) << 4) | i32::from(nibble & 0x0F)
}

/// Read the big-endian 16-bit word at `offset` and `offset + 1`.
fn word(p: &[u8; FIFO_PACKET_LEN], offset: usize) -> i16 {
    i16::from_be_bytes([p[offset], p[offset + 1]])
}

/// The six axes as 20-bit values: accel X, Y, Z, then gyro X, Y, Z. The high nibble of each
/// extension byte holds accel bits 3:0, and the low nibble holds gyro bits 3:0.
fn axes(p: &[u8; FIFO_PACKET_LEN]) -> [i32; 6] {
    [
        raw20(p[1], p[2], p[17] >> 4),
        raw20(p[3], p[4], p[18] >> 4),
        raw20(p[5], p[6], p[19] >> 4),
        raw20(p[7], p[8], p[17]),
        raw20(p[9], p[10], p[18]),
        raw20(p[11], p[12], p[19]),
    ]
}

/// Convert the accel and gyro data of one FIFO packet of `part` to SI units, with the full scale
/// of the part. It does not read the header; [`parse_fifo_packet`] checks it.
pub fn convert(part: Part, p: &[u8; FIFO_PACKET_LEN]) -> Imu {
    let [ax, ay, az, gx, gy, gz] = axes(p);
    let spec = part.spec();
    // Each full scale is a power of two times its count of LSB, so each scale is exact.
    let accel_m_s2_per_lsb = spec.accel_full_scale_g * STANDARD_GRAVITY_M_S2 / FULL_SCALE_COUNTS;
    let gyro_dps_per_lsb = spec.gyro_full_scale_dps / FULL_SCALE_COUNTS;
    // A 20-bit value fits in the 24-bit mantissa of an f32, so each cast is exact.
    let accel = |raw: i32| raw as f32 * accel_m_s2_per_lsb;
    let gyro = |raw: i32| raw as f32 * gyro_dps_per_lsb * DEG_TO_RAD;
    Imu {
        acceleration_m_s2: [accel(ax), accel(ay), accel(az)],
        rotation_rad_s: [gyro(gx), gyro(gy), gyro(gz)],
    }
}

/// Convert the 16-bit temperature of one FIFO packet to the temperature of the die, in degrees
/// Celsius. The shared [`Imu`] type holds no temperature, so the driver gives it here.
pub fn die_temperature_celsius(p: &[u8; FIFO_PACKET_LEN]) -> f32 {
    f32::from(word(p, 13)) / TEMP_LSB_PER_C + TEMP_OFFSET_C
}

/// Give the raw 16-bit timestamp field of one FIFO packet: the time since the previous sample,
/// in microseconds, with no scale. A sample holds no time, so the driver gives it here.
pub fn timestamp_us(p: &[u8; FIFO_PACKET_LEN]) -> u16 {
    u16::from_be_bytes([p[15], p[16]])
}

/// Give `true` if the header marks a packet with sensor data: the FIFO is not empty, and the
/// packet holds accel data or gyro data or both.
fn header_has_data(header: u8) -> bool {
    header & HEADER_MSG == 0 && header & HEADER_ACCEL_GYRO != 0
}

/// Parse one 20-byte FIFO packet of `part`.
///
/// It gives `Ok(None)` if the header marks an empty FIFO (bit 7): the part holds no new sample. An
/// empty FIFO reads as 0xFF, so this check stops such a read from becoming a sample. It refuses a
/// packet whose header marks neither accel nor gyro data with [`IntegrityError::InvalidHeader`],
/// a packet with an axis outside the valid range with [`IntegrityError::AccelOutOfRange`] or
/// [`IntegrityError::GyroOutOfRange`] (SPH-LIB-DEV-036), and a packet with an axis at an end of it
/// with [`IntegrityError::Saturated`] (SPH-LIB-DEV-062).
pub fn parse_fifo_packet(
    part: Part,
    p: &[u8; FIFO_PACKET_LEN],
) -> Result<Option<FifoPacket>, IntegrityError> {
    if p[0] & HEADER_MSG != 0 {
        return Ok(None);
    }
    if !header_has_data(p[0]) {
        return Err(IntegrityError::InvalidHeader);
    }
    check_range(p)?;
    Ok(Some(FifoPacket {
        imu: convert(part, p),
        die_temperature_celsius: die_temperature_celsius(p),
        dt_us: timestamp_us(p),
    }))
}

/// Refuse a packet with an accel or a gyro axis outside the valid range of the 20-bit format, and
/// then a packet with an axis at an end of that range.
///
/// The 20-bit format holds 2^19 counts for the full scale of each part, so each decoded value is
/// inside the full scale and is finite. The valid range of a count is the same on each part.
fn check_range(p: &[u8; FIFO_PACKET_LEN]) -> Result<(), IntegrityError> {
    check_axes(&axes(p))
}

/// Give true when `value` is outside `min` to `max`.
const fn outside(value: i32, min: i32, max: i32) -> bool {
    value < min || value > max
}

/// Refuse an axis outside the valid range, then an axis at an end of it.
fn check_axes(values: &[i32; 6]) -> Result<(), IntegrityError> {
    let [ax, ay, az, gx, gy, gz] = *values;
    let accel_fault = outside(ax, ACCEL_VALID_MIN, ACCEL_VALID_MAX)
        || outside(ay, ACCEL_VALID_MIN, ACCEL_VALID_MAX)
        || outside(az, ACCEL_VALID_MIN, ACCEL_VALID_MAX);
    if accel_fault {
        return Err(IntegrityError::AccelOutOfRange);
    }
    let gyro_fault = outside(gx, GYRO_VALID_MIN, GYRO_VALID_MAX)
        || outside(gy, GYRO_VALID_MIN, GYRO_VALID_MAX)
        || outside(gz, GYRO_VALID_MIN, GYRO_VALID_MAX);
    if gyro_fault {
        return Err(IntegrityError::GyroOutOfRange);
    }
    let channels = saturated_axes(values);
    if channels != 0 {
        return Err(IntegrityError::Saturated { channels });
    }
    Ok(())
}

/// Give the mask of the axes at an end of the valid range: bits 0 to 2 are accel X, Y and Z, and
/// bits 3 to 5 are gyro X, Y and Z.
pub fn saturated_axes(values: &[i32; 6]) -> u8 {
    let [ax, ay, az, gx, gy, gz] = *values;
    let accel = saturated_channels(&[ax, ay, az], ACCEL_VALID_MIN, ACCEL_VALID_MAX);
    let gyro = saturated_channels(&[gx, gy, gz], GYRO_VALID_MIN, GYRO_VALID_MAX);
    accel | gyro.wrapping_shl(GYRO_CHANNEL_SHIFT)
}

/// The number of identical packets, this one included, that marks the data as stuck.
pub const STUCK_SAMPLE_THRESHOLD: usize = 10;
/// The largest timestamp step, in either direction, between two packets.
pub const MAX_TIMESTAMP_DELTA: u16 = 1000;

// The raw temperatures of -40 °C, 85 °C and 105 °C: (-40 - 25) * 132.48 = -8611.2,
// (85 - 25) * 132.48 = 7948.8 and (105 - 25) * 132.48 = 10598.4. An integer compare gives the
// same result as the formula and has no rounding.
const TEMP_RAW_MIN: i16 = -8611;
const TEMP_RAW_MAX_85_C: i16 = 7948;
const TEMP_RAW_MAX_105_C: i16 = 10598;

/// Why [`FifoIntegrityChecker`] or [`parse_fifo_packet`] rejected a packet. The discriminant is a
/// stable code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum IntegrityError {
    /// Header bit 7: the FIFO is empty.
    FifoEmpty = 1,
    /// The temperature is outside the operating range of the part.
    TemperatureOutOfRange = 2,
    /// The timestamp moved by more than [`MAX_TIMESTAMP_DELTA`] from the previous packet.
    TimestampDiscontinuity = 3,
    /// The data equal those of the previous packets ([`STUCK_SAMPLE_THRESHOLD`]).
    StuckValues = 4,
    /// An accel axis is outside the valid range of the 20-bit format, or holds the invalid code.
    AccelOutOfRange = 5,
    /// A gyro axis is outside the valid range of the 20-bit format, or holds the invalid code.
    GyroOutOfRange = 6,
    /// The header marks neither accel nor gyro data.
    InvalidHeader = 7,
    /// An axis is at an end of the valid range, where the part clips.
    Saturated {
        /// One bit for each saturated axis: bits 0 to 2 are accel X, Y and Z, bits 3 to 5 are
        /// gyro X, Y and Z.
        channels: u8,
    } = 8,
}

/// The counts of [`FifoIntegrityChecker`]. A reset of the checker keeps them.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct IntegrityStatistics {
    /// The packets that the checker examined.
    pub total_packets_checked: u64,
    /// The packets that failed a check of any kind.
    pub packets_failed: u64,
    /// The packets with a temperature out of range.
    pub temperature_errors: u64,
    /// The packets with a timestamp jump.
    pub timestamp_errors: u64,
    /// The packets with stuck data.
    pub stuck_value_errors: u64,
    /// The packets with an accel or a gyro axis outside the valid range.
    pub range_errors: u64,
    /// The packets with an axis at an end of the valid range.
    pub saturation_errors: u64,
}

/// The part of a packet that the stuck check compares: the high 16 bits of each axis and the low
/// byte of the temperature.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Snapshot {
    words: [i16; 6],
    temp_low: u8,
}

impl Snapshot {
    fn of(p: &[u8; FIFO_PACKET_LEN]) -> Self {
        Self {
            words: [
                word(p, 1),
                word(p, 3),
                word(p, 5),
                word(p, 7),
                word(p, 9),
                word(p, 11),
            ],
            temp_low: p[14],
        }
    }
}

/// Checks each packet of a drained FIFO for an empty or invalid header, a temperature out of
/// range, a timestamp jump, stuck data and data at a rail. It holds the last packets, so one
/// checker serves one device. Reset it after a FIFO flush.
#[derive(Clone, Debug)]
pub struct FifoIntegrityChecker {
    temp_raw_max: i16,
    history: [Snapshot; STUCK_SAMPLE_THRESHOLD],
    history_len: usize,
    last_timestamp: u16,
    first_packet: bool,
    stats: IntegrityStatistics,
}

impl FifoIntegrityChecker {
    /// A checker for the packets of `part`, with no packet history and zero statistics. The
    /// temperature check uses the operating range of the part.
    pub const fn new(part: Part) -> Self {
        Self {
            temp_raw_max: part.spec().temp_raw_max,
            history: [Snapshot {
                words: [0; 6],
                temp_low: 0,
            }; STUCK_SAMPLE_THRESHOLD],
            history_len: 0,
            last_timestamp: 0,
            first_packet: true,
            stats: IntegrityStatistics {
                total_packets_checked: 0,
                packets_failed: 0,
                temperature_errors: 0,
                timestamp_errors: 0,
                stuck_value_errors: 0,
                range_errors: 0,
                saturation_errors: 0,
            },
        }
    }

    /// Forget the packet history and the last timestamp. The statistics stay.
    pub fn reset(&mut self) {
        self.history_len = 0;
        self.last_timestamp = 0;
        self.first_packet = true;
    }

    /// The counts of the packets that the checker examined and of the failures.
    pub fn statistics(&self) -> IntegrityStatistics {
        self.stats
    }

    /// Check one packet. The checks run in a fixed order, and the first failure is the result.
    pub fn validate_packet(&mut self, p: &[u8; FIFO_PACKET_LEN]) -> Result<(), IntegrityError> {
        self.stats.total_packets_checked = self.stats.total_packets_checked.saturating_add(1);
        let result = self.check(p);
        if let Err(error) = result {
            self.count_failure(error);
        }
        result
    }

    /// Check each packet of a batch in order. Give the index of the first bad packet and its
    /// error.
    pub fn validate_batch(
        &mut self,
        packets: &[[u8; FIFO_PACKET_LEN]],
    ) -> Result<(), (usize, IntegrityError)> {
        for (index, p) in packets.iter().enumerate() {
            self.validate_packet(p).map_err(|error| (index, error))?;
        }
        Ok(())
    }

    fn check(&mut self, p: &[u8; FIFO_PACKET_LEN]) -> Result<(), IntegrityError> {
        if p[0] & HEADER_MSG != 0 {
            return Err(IntegrityError::FifoEmpty);
        }
        if p[0] & HEADER_ACCEL_GYRO == 0 {
            return Err(IntegrityError::InvalidHeader);
        }
        let temp = word(p, 13);
        if !(TEMP_RAW_MIN..=self.temp_raw_max).contains(&temp) {
            return Err(IntegrityError::TemperatureOutOfRange);
        }
        self.check_timestamp(timestamp_us(p))?;
        let snapshot = Snapshot::of(p);
        if self.record_and_count_stuck(snapshot) {
            return Err(IntegrityError::StuckValues);
        }
        check_range(p)
    }

    /// Compare the timestamp with the previous one, modulo 2^16, so that a wrap passes. A
    /// timestamp that fails the check does not replace the previous one.
    fn check_timestamp(&mut self, current: u16) -> Result<(), IntegrityError> {
        let delta = current.wrapping_sub(self.last_timestamp);
        let jump = delta > MAX_TIMESTAMP_DELTA && delta < MAX_TIMESTAMP_DELTA.wrapping_neg();
        if !self.first_packet && jump {
            return Err(IntegrityError::TimestampDiscontinuity);
        }
        self.last_timestamp = current;
        self.first_packet = false;
        Ok(())
    }

    /// Count the stored packets that equal `current`, then store `current`. Give `true` if all
    /// the other packets of a full history are equal to it.
    fn record_and_count_stuck(&mut self, current: Snapshot) -> bool {
        let identical = self
            .history
            .iter()
            .rev()
            .take(self.history_len)
            .filter(|stored| **stored == current)
            .count();
        // The newest packet goes to the end; the oldest drops off the start.
        self.history.rotate_left(1);
        self.history[STUCK_SAMPLE_THRESHOLD - 1] = current;
        self.history_len = self
            .history_len
            .saturating_add(1)
            .min(STUCK_SAMPLE_THRESHOLD);
        identical >= STUCK_SAMPLE_THRESHOLD - 1
    }

    fn count_failure(&mut self, error: IntegrityError) {
        let stats = &mut self.stats;
        stats.packets_failed = stats.packets_failed.saturating_add(1);
        let counter = match error {
            IntegrityError::FifoEmpty | IntegrityError::InvalidHeader => return,
            IntegrityError::TemperatureOutOfRange => &mut stats.temperature_errors,
            IntegrityError::TimestampDiscontinuity => &mut stats.timestamp_errors,
            IntegrityError::StuckValues => &mut stats.stuck_value_errors,
            IntegrityError::AccelOutOfRange | IntegrityError::GyroOutOfRange => {
                &mut stats.range_errors
            }
            IntegrityError::Saturated { .. } => &mut stats.saturation_errors,
        };
        *counter = counter.saturating_add(1);
    }
}

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
