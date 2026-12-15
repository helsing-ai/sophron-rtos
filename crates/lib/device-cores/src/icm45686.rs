// @relation(SPH-LIB-DEV-010, SPH-LIB-DEV-011, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! ICM-45686 IMU driver (SPI, mode 3).
//!
//! It is the ICM-456xx register family, distinct from the ICM-426xx: WHO_AM_I at 0x72,
//! PWR_MGMT0 at 0x10, and the accel and gyro configuration at 0x1B and 0x1C. Some registers are
//! indirect registers (IREG), which the driver reaches through IREG_ADDR and IREG_DATA (data sheet
//! DS-000577 revision 1.0, section 14).
//!
//! The driver reads each sample from the FIFO, in 16-byte packets with 16-bit accel and gyro data
//! and a 16-bit timestamp. The driver holds no time and no GPIO: each wait comes from the
//! [`DelayNs`] that the caller gives (SPH-LIB-DEV-014), and the `SpiDevice` frames chip-select.
//!
//! # Identity, read-back and health
//!
//! [`Icm45686::configure_fifo`] reads WHO_AM_I before its first write, and refuses a different
//! part with [`Error::Identity`] (SPH-LIB-DEV-031). After the writes, it reads back each register
//! that it wrote, the indirect registers included, and refuses a difference with
//! [`Error::ReadBack`] (SPH-LIB-DEV-032). It does not compare REG_MISC2, whose soft reset bit
//! clears by itself. [`Health::health`] reads the user bank 0 registers of the configuration, with
//! no write and no wait (SPH-LIB-DEV-033). It does not read the indirect registers, because that
//! needs a write of IREG_ADDR, and it does not read INT1_STATUS0, because that read clears it.
//!
//! # Blocking time
//!
//! The figures take an SPI clock of 1 MHz or more. The part accepts up to 24 MHz.
//!
//! - `configure_fifo` blocks for at most 19 ms: 12.15 ms of waits, and 155 SPI transfers of at
//!   most 4 bytes (5 ms of clock) with 1 ms for the chip-select framing. The waits are 2 ms after
//!   the soft reset, 9 ms for at most 9 more polls of the reset, 1 ms after the sensors start, and
//!   10 µs after each of the 15 accesses of an indirect register. The transfers count each poll
//!   of IREG_DONE that the driver allows, 16 for each indirect read.
//! - [`Sensor::configure`] blocks for at most 89 ms: `configure_fifo`, then 70 ms for the start-up
//!   of the gyro (35 ms in section 3.1, table 1).
//! - `read_fifo` does not wait. It blocks for at most 18 ms: 2 count reads of 2 bytes, and one
//!   transfer of the packets that the FIFO holds and that fit in the buffer, at most 127 packets
//!   of 16 bytes (16.3 ms of clock). A smaller buffer makes it shorter. A count above 128 packets
//!   is a fault of the part, and the transfer is then as long as the buffer, at 8 µs for each
//!   byte.
//! - `health` does not wait. It blocks for at most 1 ms: 13 SPI transfers of 2 bytes.
//!
//! # FIFO
//!
//! The driver sets the FIFO to stream mode with a depth of 2 KB (FIFO_CONFIG0 = 0x47, section
//! 17.28). A full FIFO overwrites its oldest packet with each new packet. The FIFO holds 2048 / 16 =
//! 128 packets, which is 80 ms of samples at the output rate of 1.6 kHz. The oldest packet of a read
//! is therefore at most 80 ms older than the newest packet of the same read. After a late read, the
//! packets before the last 80 ms are lost.
//!
//! # Freshness and latch
//!
//! [`Icm45686::read_fifo`] reads only the packets that the FIFO count gives, so each packet is a
//! new sample, and an empty FIFO gives 0 packets (SPH-LIB-DEV-034). The count bytes come in one
//! burst read (SPH-LIB-DEV-035). The driver reads the count two times and uses the second value,
//! and in stream mode it reads one packet less than the count. Both are workarounds of the TDK
//! errata AN-000364, as the TDK reference driver applies them (`inv_imu_get_frame_count` and
//! `inv_imu_adv_get_data_from_fifo`). Without the second, the last packet of a read in stream mode
//! can be incomplete.
//!
//! # Range and saturation
//!
//! The configuration is ±32 g and ±4000 dps (FS_SEL = 0), which fills the 16-bit format. The part
//! writes -32768 for an invalid sample, for example a gyro sample during its start-up. DS-000577
//! does not give the range of a valid FIFO value. The driver takes the range of the same FIFO
//! format of the ICM-42688-P, -32766 to +32767 (DS-000347, section 12.8), and the invalid code of
//! the TDK reference driver (`INVALID_VALUE_FIFO`). [`parse_fifo_packet`] refuses an axis below
//! -32766 with [`PacketError::OutOfRange`] (SPH-LIB-DEV-036). A count at an end of the valid range
//! can be a value that the part clipped, and [`parse_fifo_packet`] refuses it with
//! [`PacketError::Saturated`] (SPH-LIB-DEV-062). The `channels` mask names each saturated axis in
//! the order of [`Imu`]:
//!
//! | Bits | Channels | Limits refused as a saturation |
//! | --- | --- | --- |
//! | 0, 1, 2 | Accel X, Y, Z | -32766 and +32767 |
//! | 3, 4, 5 | Gyro X, Y, Z | -32766 and +32767 |
//!
//! An axis outside the range wins over a saturated axis. Each decoded value comes from an `i16`,
//! so it is finite and inside ±32 g and ±4000 dps.
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes these registers only, each R/W in the register descriptions of the data sheet
//! (sections 17, 20, 21 and 22):
//!
//! | Bank | Register | Address | Values |
//! | --- | --- | --- | --- |
//! | 0 | PWR_MGMT0 | 0x10 | 0x0F: gyro and accel in low-noise mode, after each other write |
//! | 0 | INT1_CONFIG0 | 0x16 | 0x00, then 0x04 (data-ready) or 0x02 (FIFO threshold) |
//! | 0 | INT1_CONFIG2 | 0x18 | 0x01: push-pull, pulse, active high |
//! | 0 | ACCEL_CONFIG0, GYRO_CONFIG0 | 0x1B, 0x1C | 0x05: ±32 g and ±4000 dps, 1.6 kHz |
//! | 0 | FIFO_CONFIG0 | 0x1D | 0x07 (bypass), then 0x47 (stream); depth 2 KB |
//! | 0 | FIFO_CONFIG1_0, FIFO_CONFIG1_1 | 0x1E, 0x1F | The watermark, low byte first |
//! | 0 | FIFO_CONFIG2 | 0x20 | 0x28, and 0xA8 to flush |
//! | 0 | FIFO_CONFIG3 | 0x21 | 0x00, 0x06, then 0x07 |
//! | 0 | FIFO_CONFIG4 | 0x22 | 0x02: the timestamp in each packet |
//! | 0 | TMST_WOM_CONFIG | 0x23 | 0x40: delta timestamp, 1 µs resolution |
//! | 0 | PWR_MGMT_AUX1 | 0x54 | 0x00: the AUX1 path off |
//! | 0 | IREG_ADDR_15_8, IREG_ADDR_7_0, IREG_DATA | 0x7C to 0x7E | The indirect access |
//! | 0 | REG_MISC2 | 0x7F | 0x02, the soft reset |
//! | IPREG_TOP1 | SMC_CONTROL_0 | 0xA258 | TMST_EN set, each other bit as read |
//! | IPREG_SYS1 | IPREG_SYS1_REG_166 | 0xA4A6 | GYRO_SRC_CTRL = 2, each other bit as read |
//! | IPREG_SYS2 | IPREG_SYS2_REG_123 | 0xA57B | ACCEL_SRC_CTRL = 2, each other bit as read |
//!
//! The data sheet requires each reserved field to keep its reset value (page 67). Each reserved
//! bit that the driver writes is 0, except bit 5 of FIFO_CONFIG2 (reset value 0x20), which is 1.
//! The indirect registers are read, changed in their own field and written back, so their
//! reserved bits keep the value of the part.
//!
//! The data sheet permits a change of most fields only while the sensors are off (page 67). The
//! soft reset turns the sensors off (PWR_MGMT0 reset value 0x00), and the driver turns them on with
//! its last write.
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The driver applies no correction from samples and writes no user offset register, such as
//! GYRO_X_OFFUSER of IPREG_SYS1. The interpolator and the FIR filter (GYRO_SRC_CTRL,
//! ACCEL_SRC_CTRL) are the anti-alias filters of the part.
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! The part has a self-test (section 4.13), which its eDMP runs. The data sheet gives the result
//! and parameter registers (IMEM_SRAM_REG_56, 57, 64 and 68, section 18), but not the procedure
//! that starts the test, and no absolute limits: the part compares its response with its factory
//! trim, with a tolerance that the host selects. The driver therefore gives no self-test. The
//! context record gives the open facts.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! `configure_fifo` routes the UI data-ready signal (watermark 0) or the FIFO threshold signal to
//! INT1. INT1_CONFIG2 sets INT1 to push-pull, pulse mode and active high (section 17.23). The
//! driver writes INT1_CONFIG2 while each INT1 source is off, as the data sheet requires. The
//! minimum pulse is 8 µs at the reset value of INT_PULSE_MIN_ON_INTF1 (section 20.53).
//!
//! # Sample type
//!
//! [`parse_fifo_packet`] gives the shared [`Imu`] sample, in m/s² and rad/s (SPH-LIB-DEV-040).
//! [`FifoPacket`] holds the `Imu` and the timestamp field in microseconds, which the shared type
//! does not hold.
//!
//! # Axes
//!
//! The data sheet (section 11.1, figure 14) marks the axes against the pin 1 identifier: +Z points
//! out of the top face, and +X and +Y lie in the plane of the package. The driver gives the axes X,
//! Y and Z of the part in this order, with their sign, and rotates nothing (SPH-LIB-DEV-041).

use embedded_hal::delay::DelayNs;
use embedded_hal::spi::{Operation, SpiDevice};

use crate::health::Health;
use crate::sensor::{saturated_channels, Imu, Sensor};

/// WHO_AM_I value for the ICM-45686.
pub const WHO_AM_I_VALUE: u8 = 0xE9;

/// One FIFO packet: header, accel, gyro, temperature and timestamp.
pub const FIFO_PACKET_LEN: usize = 16;

/// The lowest count of a valid sample in the 16-bit FIFO format. The part writes -32768 for an
/// invalid sample.
pub const COUNT_VALID_MIN: i16 = -32766;

/// The highest count of the 16-bit FIFO format.
pub const COUNT_MAX: i16 = 32767;

// User bank 0 registers.
const REG_PWR_MGMT0: u8 = 0x10;
const REG_FIFO_COUNT_0: u8 = 0x12; // FIFO_COUNT_0 and FIFO_COUNT_1, packets, little-endian
const REG_FIFO_DATA: u8 = 0x14;
const REG_INT1_CONFIG0: u8 = 0x16;
const REG_INT1_CONFIG2: u8 = 0x18;
const REG_INT1_STATUS0: u8 = 0x19;
const REG_ACCEL_CONFIG0: u8 = 0x1B;
const REG_GYRO_CONFIG0: u8 = 0x1C;
const REG_FIFO_CONFIG0: u8 = 0x1D;
const REG_FIFO_CONFIG1_0: u8 = 0x1E; // the threshold takes effect on the write of FIFO_CONFIG1_1
const REG_FIFO_CONFIG1_1: u8 = 0x1F;
const REG_FIFO_CONFIG2: u8 = 0x20;
const REG_FIFO_CONFIG3: u8 = 0x21;
const REG_FIFO_CONFIG4: u8 = 0x22;
const REG_TMST_WOM_CONFIG: u8 = 0x23;
const REG_PWR_MGMT_AUX1: u8 = 0x54;
const REG_WHO_AM_I: u8 = 0x72;
const REG_IREG_ADDR_15_8: u8 = 0x7C; // IREG_ADDR_7_0 and IREG_DATA follow in one burst write
const REG_IREG_DATA: u8 = 0x7E;
const REG_MISC2: u8 = 0x7F;

// Indirect registers: the base of the bank plus the address in the bank (section 14.4).
const IREG_SMC_CONTROL_0: u16 = 0xA200 + 0x58;
const IREG_GYRO_SRC_CTRL: u16 = 0xA400 + 0xA6;
const IREG_ACCEL_SRC_CTRL: u16 = 0xA500 + 0x7B;

// Register values and fields.
const MISC2_SOFT_RESET: u8 = 0x02;
const MISC2_IREG_DONE: u8 = 0x01;
const INT1_STATUS0_RESET_DONE: u8 = 0x80;
const PWR_MGMT_AUX1_OFF: u8 = 0x00;
const PWR_MGMT0_LOW_NOISE: u8 = 0x0F; // GYRO_MODE = 11, ACCEL_MODE = 11
const ODR_1600HZ_FS_MAX: u8 = 0x05; // FS_SEL = 0, ODR = 1.6 kHz
const FIFO_CONFIG0_BYPASS: u8 = 0x07; // FIFO_MODE = bypass, FIFO_DEPTH = 2 KB
const FIFO_CONFIG0_STREAM: u8 = 0x47; // FIFO_MODE = stream, FIFO_DEPTH = 2 KB
const FIFO_CONFIG2_RESERVED: u8 = 0x20; // reserved bit 5, 1 at reset
const FIFO_CONFIG2_WM_GT_TH: u8 = 0x08; // a count at or above the threshold
const FIFO_CONFIG2_FLUSH: u8 = 0x80;
const FIFO_CONFIG2_VALUE: u8 = FIFO_CONFIG2_RESERVED | FIFO_CONFIG2_WM_GT_TH;
const FIFO_CONFIG3_OFF: u8 = 0x00;
const FIFO_CONFIG3_ACCEL_GYRO: u8 = 0x06; // FIFO_GYRO_EN | FIFO_ACCEL_EN
const FIFO_CONFIG3_IF_EN: u8 = 0x01;
const FIFO_CONFIG4_TMST: u8 = 0x02; // FIFO_TMST_FSYNC_EN
const TMST_WOM_DELTA_1US: u8 = 0x40; // TMST_DELTA_EN, TMST_RESOL = 1 µs
const INT1_SOURCES_OFF: u8 = 0x00;
const INT1_EN_DRDY: u8 = 0x04;
const INT1_EN_FIFO_THS: u8 = 0x02;
// INT1_DRIVE = 0 (push-pull), INT1_MODE = 0 (pulse), INT1_POLARITY = 1 (active high).
const INT1_PUSH_PULL_PULSE_HIGH: u8 = 0x01;
const SMC_TMST_EN: u8 = 0x01;
const GYRO_SRC_CTRL_MASK: u8 = 0x60;
const GYRO_SRC_INTERPOLATOR_FIR: u8 = 0x40; // GYRO_SRC_CTRL = 2
const ACCEL_SRC_CTRL_MASK: u8 = 0x03;
const ACCEL_SRC_INTERPOLATOR_FIR: u8 = 0x02; // ACCEL_SRC_CTRL = 2

const READ: u8 = 0x80;

// Waits, from the data sheet and the reference drivers.
const RESET_MS: u32 = 2;
const RESET_POLLS: u32 = 10;
const RESET_POLL_MS: u32 = 1;
const SENSOR_ON_MS: u32 = 1;
// The minimum gap between two indirect accesses is 4 µs (section 14.3).
const IREG_GAP_US: u32 = 10;
const IREG_POLLS: u32 = 16;
// The gyro start-up is 35 ms (table 1); the driver waits twice that before the first sample.
const GYRO_START_MS: u32 = 70;

// FIFO header (section 6.2): EXT_HEADER 0, ACCEL_EN 1, GYRO_EN 1, HIRES_EN 0, TMST_FIELD_EN 1,
// FSYNC_TAG_EN 0. Bits 1 and 0 flag a change of output rate and are free.
const HEADER_MASK: u8 = 0xFC;
const HEADER_ACCEL_GYRO_TMST: u8 = 0x68;

// The first bit of the gyro axes in the mask of a saturated packet.
const GYRO_CHANNEL_SHIFT: u32 = 3;

// FS_SEL = 0: 1024 LSB/g and 8.192 LSB/dps (32768 / 4000; table 1 rounds it to 8.2).
const ACCEL_LSB_PER_G: f32 = 32768.0 / 32.0;
const GYRO_LSB_PER_DPS: f32 = 32768.0 / 4000.0;
const G_TO_M_S2: f32 = 9.806_65;
const DEG_TO_RAD: f32 = core::f32::consts::PI / 180.0;

/// One parsed FIFO packet: a sample plus its differential timestamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FifoPacket {
    /// The accel and gyro sample, on the axes of the part.
    pub imu: Imu,
    /// The timestamp field: the time since the previous sample, in microseconds, because the
    /// bring-up sets the delta mode and the resolution of 1 µs.
    pub dt_us: u16,
}

/// Why [`parse_fifo_packet`] refused a packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketError {
    /// The header is not the accel, gyro and timestamp header: a framing error. The field is the
    /// header.
    InvalidHeader(u8),
    /// An axis is below [`COUNT_VALID_MIN`]: the invalid code, or a value outside the format.
    OutOfRange,
    /// An axis is at [`COUNT_VALID_MIN`] or [`COUNT_MAX`].
    Saturated {
        /// One bit for each saturated axis: bits 0 to 2 are accel X, Y and Z, and bits 3 to 5 are
        /// gyro X, Y and Z.
        channels: u8,
    },
}

/// A failure of the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The SPI device failed.
    Bus(E),
    /// WHO_AM_I holds this value, not [`WHO_AM_I_VALUE`]: the part is not an ICM-45686.
    Identity(u8),
    /// The part did not report the end of its soft reset.
    ResetIncomplete,
    /// The part did not report the end of an indirect register access.
    IregNotReady,
    /// A register did not hold the value that `configure_fifo` wrote, when it read it back. An
    /// address above 0xFF is an indirect register.
    ReadBack {
        /// The register address.
        register: u16,
        /// The value that `configure_fifo` wrote.
        expected: u8,
        /// The value that the read gave.
        actual: u8,
    },
    /// A user bank 0 register no longer holds the value that `configure_fifo` wrote, for example
    /// after a reset of the part. [`Health::health`] gives it.
    ConfigurationLost {
        /// The register address.
        register: u8,
        /// The value that `configure_fifo` wrote.
        expected: u8,
        /// The value that the read gave.
        actual: u8,
    },
    /// [`Health::health`] ran before a `configure_fifo` that succeeded.
    NotConfigured,
}

impl<E> From<E> for Error<E> {
    fn from(e: E) -> Self {
        Self::Bus(e)
    }
}

/// ICM-45686 over a blocking `SpiDevice` (the device frames chip-select).
pub struct Icm45686<SPI> {
    spi: SPI,
    /// The watermark of the last `configure_fifo` that succeeded. `health` compares the part with
    /// the configuration that it gives.
    configured: Option<u16>,
}

impl<SPI: SpiDevice> Icm45686<SPI> {
    /// Wrap an owned `SpiDevice`. No bus traffic until a read or configure call.
    pub fn new(spi: SPI) -> Self {
        Self {
            spi,
            configured: None,
        }
    }

    /// Recover the underlying `SpiDevice`.
    pub fn release(self) -> SPI {
        self.spi
    }

    fn write_reg(&mut self, reg: u8, val: u8) -> Result<(), SPI::Error> {
        self.spi.write(&[reg & !READ, val])
    }

    fn read_regs(&mut self, reg: u8, out: &mut [u8]) -> Result<(), SPI::Error> {
        // One chip-select-framed transaction: send the read address, then clock `out.len()`
        // data bytes in.
        self.spi
            .transaction(&mut [Operation::Write(&[reg | READ]), Operation::Read(out)])
    }

    fn read_reg(&mut self, reg: u8) -> Result<u8, SPI::Error> {
        let mut b = [0u8; 1];
        self.read_regs(reg, &mut b)?;
        Ok(b[0])
    }

    /// Read WHO_AM_I (expect [`WHO_AM_I_VALUE`]).
    pub fn who_am_i(&mut self) -> Result<u8, Error<SPI::Error>> {
        Ok(self.read_reg(REG_WHO_AM_I)?)
    }

    /// Write one indirect register: the address and the data in one burst write, so that the
    /// part does not start a read pre-fetch (section 14.4). Then wait the gap of an indirect
    /// access.
    fn write_ireg<D: DelayNs>(
        &mut self,
        delay: &mut D,
        address: u16,
        value: u8,
    ) -> Result<(), SPI::Error> {
        let [high, low] = address.to_be_bytes();
        self.spi.write(&[REG_IREG_ADDR_15_8, high, low, value])?;
        delay.delay_us(IREG_GAP_US);
        Ok(())
    }

    /// Read one indirect register: write the address, which starts the read pre-fetch, wait the
    /// gap, check IREG_DONE, then read IREG_DATA and wait the gap again (section 14.5).
    fn read_ireg<D: DelayNs>(
        &mut self,
        delay: &mut D,
        address: u16,
    ) -> Result<u8, Error<SPI::Error>> {
        let [high, low] = address.to_be_bytes();
        self.spi.write(&[REG_IREG_ADDR_15_8, high, low])?;
        delay.delay_us(IREG_GAP_US);
        let mut done = false;
        for _ in 0..IREG_POLLS {
            if self.read_reg(REG_MISC2)? & MISC2_IREG_DONE != 0 {
                done = true;
                break;
            }
        }
        if !done {
            return Err(Error::IregNotReady);
        }
        let value = self.read_reg(REG_IREG_DATA)?;
        delay.delay_us(IREG_GAP_US);
        Ok(value)
    }

    /// Set the bits `set` in the field `mask` of an indirect register, keep each other bit as the
    /// part holds it, and give the value written.
    fn update_ireg<D: DelayNs>(
        &mut self,
        delay: &mut D,
        address: u16,
        mask: u8,
        set: u8,
    ) -> Result<u8, Error<SPI::Error>> {
        let value = (self.read_ireg(delay, address)? & !mask) | set;
        self.write_ireg(delay, address, value)?;
        Ok(value)
    }

    /// Soft reset the part and wait for it to report the end of the reset.
    fn reset<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        self.write_reg(REG_MISC2, MISC2_SOFT_RESET)?;
        delay.delay_ms(RESET_MS);
        for poll in 0..RESET_POLLS {
            if poll > 0 {
                delay.delay_ms(RESET_POLL_MS);
            }
            if self.read_reg(REG_INT1_STATUS0)? & INT1_STATUS0_RESET_DONE != 0 {
                return Ok(());
            }
        }
        Err(Error::ResetIncomplete)
    }

    /// Check the identity, reset the part and configure it: accel and gyro at 1.6 kHz in
    /// low-noise mode, 16-byte packets in the FIFO in stream mode with delta timestamps (1 µs),
    /// and INT1 for each new sample (a `watermark` of 0) or for a FIFO count at or above
    /// `watermark` packets (SPH-LIB-DEV-011). Then read back each register that it wrote.
    ///
    /// It refuses a different part with [`Error::Identity`] before the first write
    /// (SPH-LIB-DEV-031), and a register that does not read back with [`Error::ReadBack`]
    /// (SPH-LIB-DEV-032). The caller waits the start-up of the gyro before it trusts a sample.
    pub fn configure_fifo<D: DelayNs>(
        &mut self,
        delay: &mut D,
        watermark: u16,
    ) -> Result<(), Error<SPI::Error>> {
        self.configured = None;
        let who = self.who_am_i()?;
        if who != WHO_AM_I_VALUE {
            return Err(Error::Identity(who));
        }
        self.reset(delay)?;
        self.write_reg(REG_PWR_MGMT_AUX1, PWR_MGMT_AUX1_OFF)?;
        self.write_reg(REG_GYRO_CONFIG0, ODR_1600HZ_FS_MAX)?;
        self.write_reg(REG_ACCEL_CONFIG0, ODR_1600HZ_FS_MAX)?;

        // The watermark comparison and the depth change only in bypass mode.
        self.write_reg(REG_FIFO_CONFIG3, FIFO_CONFIG3_OFF)?;
        self.write_reg(REG_FIFO_CONFIG0, FIFO_CONFIG0_BYPASS)?;
        self.write_reg(REG_FIFO_CONFIG2, FIFO_CONFIG2_VALUE)?;
        let [low, high] = watermark.to_le_bytes();
        self.write_reg(REG_FIFO_CONFIG1_0, low)?;
        self.write_reg(REG_FIFO_CONFIG1_1, high)?;

        let smc = self.update_ireg(delay, IREG_SMC_CONTROL_0, SMC_TMST_EN, SMC_TMST_EN)?;
        self.write_reg(REG_FIFO_CONFIG4, FIFO_CONFIG4_TMST)?;
        self.write_reg(REG_TMST_WOM_CONFIG, TMST_WOM_DELTA_1US)?;
        let gyro_src = self.update_ireg(
            delay,
            IREG_GYRO_SRC_CTRL,
            GYRO_SRC_CTRL_MASK,
            GYRO_SRC_INTERPOLATOR_FIR,
        )?;
        let accel_src = self.update_ireg(
            delay,
            IREG_ACCEL_SRC_CTRL,
            ACCEL_SRC_CTRL_MASK,
            ACCEL_SRC_INTERPOLATOR_FIR,
        )?;

        // Stream mode overwrites the oldest packet, so a drain that falls behind recovers, where
        // stop-on-full would keep old packets and drop each new one. The interface comes on after
        // the FIFO (section 17.32).
        self.write_reg(REG_FIFO_CONFIG3, FIFO_CONFIG3_ACCEL_GYRO)?;
        self.write_reg(REG_FIFO_CONFIG0, FIFO_CONFIG0_STREAM)?;
        self.write_reg(
            REG_FIFO_CONFIG3,
            FIFO_CONFIG3_ACCEL_GYRO | FIFO_CONFIG3_IF_EN,
        )?;

        // INT1_CONFIG2 changes only while each INT1 source is off.
        self.write_reg(REG_INT1_CONFIG0, INT1_SOURCES_OFF)?;
        self.write_reg(REG_INT1_CONFIG2, INT1_PUSH_PULL_PULSE_HIGH)?;
        self.write_reg(REG_INT1_CONFIG0, int1_source(watermark))?;
        self.write_reg(REG_FIFO_CONFIG2, FIFO_CONFIG2_VALUE | FIFO_CONFIG2_FLUSH)?;
        self.write_reg(REG_FIFO_CONFIG2, FIFO_CONFIG2_VALUE)?;

        self.write_reg(REG_PWR_MGMT0, PWR_MGMT0_LOW_NOISE)?;
        delay.delay_ms(SENSOR_ON_MS);

        self.read_back_bank0(watermark)?;
        for (register, expected) in [
            (IREG_SMC_CONTROL_0, smc),
            (IREG_GYRO_SRC_CTRL, gyro_src),
            (IREG_ACCEL_SRC_CTRL, accel_src),
        ] {
            let actual = self.read_ireg(delay, register)?;
            if actual != expected {
                return Err(Error::ReadBack {
                    register,
                    expected,
                    actual,
                });
            }
        }
        self.configured = Some(watermark);
        Ok(())
    }

    /// Read back each user bank 0 register of the configuration, and refuse the first value that
    /// differs.
    fn read_back_bank0(&mut self, watermark: u16) -> Result<(), Error<SPI::Error>> {
        if let Some((register, expected, actual)) = self.first_difference(watermark)? {
            return Err(Error::ReadBack {
                register: u16::from(register),
                expected,
                actual,
            });
        }
        Ok(())
    }

    /// Read each user bank 0 register of the configuration, and give the first that differs, as
    /// (register, expected, actual).
    fn first_difference(&mut self, watermark: u16) -> Result<Option<(u8, u8, u8)>, SPI::Error> {
        for (register, expected) in bank0_configuration(watermark) {
            let actual = self.read_reg(register)?;
            if actual != expected {
                return Ok(Some((register, expected, actual)));
            }
        }
        Ok(None)
    }

    /// Read the number of packets in the FIFO.
    ///
    /// The two count bytes come in one burst read. The driver reads the count two times and uses
    /// the second value, as the TDK reference driver does for the errata AN-000364.
    pub fn fifo_count(&mut self) -> Result<u16, Error<SPI::Error>> {
        let mut count = [0u8; 2];
        self.read_regs(REG_FIFO_COUNT_0, &mut count)?;
        self.read_regs(REG_FIFO_COUNT_0, &mut count)?;
        Ok(u16::from_le_bytes(count))
    }

    /// Drain packets from the FIFO into `out`, and give the number of packets read. It reads the
    /// count first, and then one transfer of the packets that are in the FIFO and that fit,
    /// less one: in stream mode the last packet can be incomplete (errata AN-000364).
    pub fn read_fifo(&mut self, out: &mut [u8]) -> Result<usize, Error<SPI::Error>> {
        let complete = usize::from(self.fifo_count()?.saturating_sub(1));
        let n = complete.min(out.len() / FIFO_PACKET_LEN);
        if n == 0 {
            return Ok(0);
        }
        // `n` packets fit in `out`, so the length is at most `out.len()`.
        let len = n.saturating_mul(FIFO_PACKET_LEN);
        let Some(bytes) = out.get_mut(..len) else {
            return Ok(0);
        };
        self.read_regs(REG_FIFO_DATA, bytes)?;
        Ok(n)
    }
}

impl<SPI: SpiDevice> Sensor for Icm45686<SPI> {
    type Error = Error<SPI::Error>;

    fn probe(&mut self) -> Result<u8, Self::Error> {
        self.who_am_i()
    }

    /// Configure the FIFO with data-ready on INT1, then wait for the start-up of the gyro.
    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.configure_fifo(delay, 0)?;
        delay.delay_ms(GYRO_START_MS);
        Ok(())
    }
}

impl<SPI: SpiDevice> Health for Icm45686<SPI> {
    type Error = Error<SPI::Error>;

    /// Read the user bank 0 registers that `configure_fifo` wrote, and compare each with the value
    /// that it wrote (SPH-LIB-DEV-033). The call writes nothing and does not wait.
    fn health(&mut self) -> Result<(), Self::Error> {
        let watermark = self.configured.ok_or(Error::NotConfigured)?;
        if let Some((register, expected, actual)) = self.first_difference(watermark)? {
            return Err(Error::ConfigurationLost {
                register,
                expected,
                actual,
            });
        }
        Ok(())
    }
}

/// The INT1 source for a watermark: data-ready for 0, the FIFO threshold otherwise.
const fn int1_source(watermark: u16) -> u8 {
    if watermark == 0 {
        INT1_EN_DRDY
    } else {
        INT1_EN_FIFO_THS
    }
}

/// The user bank 0 registers that `configure_fifo` writes, with the last value that it writes.
/// REG_MISC2 is not in the list: its soft reset bit clears by itself.
fn bank0_configuration(watermark: u16) -> [(u8, u8); 13] {
    let [low, high] = watermark.to_le_bytes();
    [
        (REG_PWR_MGMT0, PWR_MGMT0_LOW_NOISE),
        (REG_PWR_MGMT_AUX1, PWR_MGMT_AUX1_OFF),
        (REG_GYRO_CONFIG0, ODR_1600HZ_FS_MAX),
        (REG_ACCEL_CONFIG0, ODR_1600HZ_FS_MAX),
        (REG_FIFO_CONFIG0, FIFO_CONFIG0_STREAM),
        (REG_FIFO_CONFIG1_0, low),
        (REG_FIFO_CONFIG1_1, high),
        (REG_FIFO_CONFIG2, FIFO_CONFIG2_VALUE),
        (
            REG_FIFO_CONFIG3,
            FIFO_CONFIG3_ACCEL_GYRO | FIFO_CONFIG3_IF_EN,
        ),
        (REG_FIFO_CONFIG4, FIFO_CONFIG4_TMST),
        (REG_TMST_WOM_CONFIG, TMST_WOM_DELTA_1US),
        (REG_INT1_CONFIG0, int1_source(watermark)),
        (REG_INT1_CONFIG2, INT1_PUSH_PULL_PULSE_HIGH),
    ]
}

/// The accel and gyro counts of a packet, little-endian (section 15), in the order accel X, Y, Z
/// and gyro X, Y, Z.
pub fn packet_counts(p: &[u8; FIFO_PACKET_LEN]) -> [i16; 6] {
    let [_, ax0, ax1, ay0, ay1, az0, az1, gx0, gx1, gy0, gy1, gz0, gz1, _, _, _] = *p;
    [
        i16::from_le_bytes([ax0, ax1]),
        i16::from_le_bytes([ay0, ay1]),
        i16::from_le_bytes([az0, az1]),
        i16::from_le_bytes([gx0, gx1]),
        i16::from_le_bytes([gy0, gy1]),
        i16::from_le_bytes([gz0, gz1]),
    ]
}

/// Give the mask of the axes at [`COUNT_VALID_MIN`] or [`COUNT_MAX`]: bits 0 to 2 are accel X, Y
/// and Z, and bits 3 to 5 are gyro X, Y and Z.
pub fn saturated_axes(counts: &[i16; 6]) -> u8 {
    let [ax, ay, az, gx, gy, gz] = counts.map(i32::from);
    let min = i32::from(COUNT_VALID_MIN);
    let max = i32::from(COUNT_MAX);
    let accel = saturated_channels(&[ax, ay, az], min, max);
    let gyro = saturated_channels(&[gx, gy, gz], min, max);
    accel | gyro.wrapping_shl(GYRO_CHANNEL_SHIFT)
}

/// Refuse an axis below the valid range, then an axis at an end of it.
fn check_counts(counts: &[i16; 6]) -> Result<(), PacketError> {
    let mut below = false;
    for count in counts {
        if *count < COUNT_VALID_MIN {
            below = true;
        }
    }
    if below {
        return Err(PacketError::OutOfRange);
    }
    let channels = saturated_axes(counts);
    if channels != 0 {
        return Err(PacketError::Saturated { channels });
    }
    Ok(())
}

/// Convert the six counts of a packet to SI units, in the order of [`packet_counts`].
fn decode(counts: &[i16; 6]) -> Imu {
    let [ax, ay, az, gx, gy, gz] = counts.map(f32::from);
    let accel = |c: f32| c / ACCEL_LSB_PER_G * G_TO_M_S2;
    let gyro = |c: f32| c / GYRO_LSB_PER_DPS * DEG_TO_RAD;
    Imu {
        acceleration_m_s2: [accel(ax), accel(ay), accel(az)],
        rotation_rad_s: [gyro(gx), gyro(gy), gyro(gz)],
    }
}

/// Parse one 16-byte FIFO packet: the header, the accel and gyro axes as little-endian `i16`, the
/// temperature byte and the timestamp as a little-endian `u16`.
///
/// It refuses a packet whose header is not the accel, gyro and timestamp header with
/// [`PacketError::InvalidHeader`], a packet with an axis below the valid range with
/// [`PacketError::OutOfRange`] (SPH-LIB-DEV-036), and a packet with an axis at an end of it with
/// [`PacketError::Saturated`] (SPH-LIB-DEV-062).
pub fn parse_fifo_packet(p: &[u8; FIFO_PACKET_LEN]) -> Result<FifoPacket, PacketError> {
    let [header, .., t0, t1] = *p;
    if header & HEADER_MASK != HEADER_ACCEL_GYRO_TMST {
        return Err(PacketError::InvalidHeader(header));
    }
    let counts = packet_counts(p);
    check_counts(&counts)?;
    Ok(FifoPacket {
        imu: decode(&counts),
        dt_us: u16::from_le_bytes([t0, t1]),
    })
}

#[cfg(kani)]
mod proofs;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
