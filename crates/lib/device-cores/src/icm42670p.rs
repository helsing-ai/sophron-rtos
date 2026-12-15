// @relation(SPH-LIB-DEV-019, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-040, SPH-LIB-DEV-034, SPH-LIB-DEV-036, SPH-LIB-DEV-035, SPH-LIB-DEV-037, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! ICM-42670-P IMU driver (SPI, mode 0 or mode 3).
//!
//! The part is a sibling of the ICM-42688-P with a different register map. Bank 0 holds the user
//! registers. Three indirect banks, MREG1 to MREG3, hold the others. The driver writes MREG1
//! through `BLK_SEL_W`, `MADDR_W` and `M_W`, and reads it through `BLK_SEL_R`, `MADDR_R` and
//! `M_R`, each with the 10 µs wait of an MREG access.
//!
//! The driver sets the FIFO to the 20-byte packet 4 with 20-bit accel and gyro data, a 16-bit
//! temperature and a 16-bit delta timestamp, and counts the FIFO in packets. A FIFO count equal
//! to the watermark sets INT1. The decode functions are pure and separate from the bus, so that
//! the tests and the proofs call them directly. [`parse_fifo_packet`] gives each packet as the
//! shared [`Imu`] type, gives `None` for an empty FIFO, and refuses a value outside the range of
//! the part. [`FifoIntegrityChecker`] also finds a timestamp jump and stuck data in a drained
//! batch.
//!
//! # Identity, read-back and health
//!
//! [`Sensor::configure`] reads WHO_AM_I before its first write, and refuses a different part.
//! After the writes, it reads back each register that keeps the value that it wrote.
//! [`Health::health`] reads the bank 0 registers of that list again, with no write and no wait.
//!
//! # Worst-case blocking time
//!
//! The driver holds no time. Each wait comes from the [`DelayNs`] that the caller gives
//! (SPH-LIB-DEV-014). The bus transfers add to these figures.
//!
//! - [`Sensor::configure`] and [`Icm42670p::configure_fifo`]: 81.09 ms. The sum is 1 ms after the
//!   reset write, 4 × 10 ms for a reset that ends at the fifth and last poll, 30 ms after
//!   `PWR_MGMT0`, 3 × 10 µs for the MREG1 writes, 10 ms of settle time, and 3 × 20 µs for the
//!   MREG1 read-back. A reset that does not end gives an error after 1 ms + 5 × 10 ms = 51 ms.
//! - [`Icm42670p::reset`]: 51 ms, the same sum as the failed reset above.
//! - [`Icm42670p::read_fifo`], [`Icm42670p::fifo_count`], [`Icm42670p::interrupt_status`],
//!   [`Icm42670p::fifo_overflowed`] and [`Health::health`]: 0 ms. They do not wait.
//! - [`Icm42670p::flush_fifo`] and [`Icm42670p::self_test`]: 0.01 ms, five polls 2 µs apart.
//!
//! # Full FIFO
//!
//! The driver sets STOP-on-FULL (`FIFO_CONFIG1` = 0x02). When the FIFO is full, the part writes no
//! new packet, keeps the packets that it holds, and sets `FIFO_FULL_INT` in INT_STATUS.
//! [`Icm42670p::fifo_overflowed`] reports it. The FIFO holds [`MAX_WATERMARK`] = 50 packets, and
//! the read cache holds up to 2 more ("Maximum FIFO storage", DS-000451 page 27). So a full FIFO
//! holds the packets of the first 50 to 52 sample periods after the last drain, which is 31.25 ms
//! to 32.5 ms at 1.6 kHz.
//!
//! The oldest packet that a read gives is the first packet after the last drain or flush. Its age
//! is the time since that drain, with no limit, and the newest packet of a full FIFO is at most
//! 32.5 ms younger. Each packet that the part measures while the FIFO is full is lost. The delta
//! timestamp is the time since the previous sample period, so it does not show the gap. A task
//! that reads late reads [`Icm42670p::fifo_overflowed`].
//!
//! # Range and saturation
//!
//! The 20-bit packet holds ±16 g and ±2000 dps. Its accel value has 18 bits of data and two low
//! bits at 0, and its gyro value 19 bits of data and a low bit at 0 ("Packet structure",
//! DS-000451 page 24). So an accel value is -524288 to +524284 and a gyro value -524288 to
//! +524286. [`parse_fifo_packet`] refuses a value above the top of its format with
//! [`IntegrityError::AccelOutOfRange`] or [`IntegrityError::GyroOutOfRange`], and a temperature
//! outside -40 °C to 85 °C with [`IntegrityError::TemperatureOutOfRange`] (SPH-LIB-DEV-036).
//!
//! A value at a limit of its format can be a value that the part clipped. [`parse_fifo_packet`]
//! refuses such a packet with [`IntegrityError::Saturated`] (SPH-LIB-DEV-062). The `channels`
//! mask names each saturated axis in the order of [`Imu`]:
//!
//! | Bits | Channels | Limits refused as a saturation |
//! | --- | --- | --- |
//! | 0, 1, 2 | Accel X, Y, Z | -524288 and +524284 |
//! | 3, 4, 5 | Gyro X, Y, Z | -524288 and +524286 |
//!
//! A value out of range wins over a saturated axis.
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes these registers only, each R/W in the register descriptions of DS-000451:
//!
//! | Bank | Register | Address | Values |
//! | --- | --- | --- | --- |
//! | 0 | SIGNAL_PATH_RESET | 0x02 | 0x10 soft reset, 0x04 FIFO flush |
//! | 0 | INT_CONFIG | 0x06 | 0x03: INT1 pulsed, push-pull, active high |
//! | 0 | PWR_MGMT0 | 0x1F | 0x0F |
//! | 0 | GYRO_CONFIG0, ACCEL_CONFIG0 | 0x20, 0x21 | 0x05 |
//! | 0 | GYRO_CONFIG1 | 0x23 | 0x30: UI filter bypassed, reserved bits 5 and 4 at their reset value 1 |
//! | 0 | ACCEL_CONFIG1 | 0x24 | 0x00 |
//! | 0 | FIFO_CONFIG1 to FIFO_CONFIG3 | 0x28 to 0x2A | 0x02 and the watermark |
//! | 0 | INT_SOURCE0 | 0x2B | 0x04 |
//! | 0 | INTF_CONFIG0 | 0x35 | 0x70 |
//! | 0 | BLK_SEL_W, MADDR_W, M_W | 0x79 to 0x7B | The MREG1 access |
//! | 0 | BLK_SEL_R, MADDR_R | 0x7C, 0x7D | The MREG1 read |
//! | MREG1 | TMST_CONFIG1 | 0x00 | 0x05 |
//! | MREG1 | FIFO_CONFIG5 | 0x01 | 0x0B |
//! | MREG1 | INT_CONFIG0 | 0x04 | 0x00 |
//!
//! The data sheet requires each reserved field to keep its reset value. Each reserved bit that the
//! driver writes is 0 at reset, except bits 5 and 4 of GYRO_CONFIG1, which the driver writes as 1.
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The driver applies no correction from samples and writes no offset register.
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! The part has a self-test ("Self-Test", DS-000451 page 21, and the SELFTEST register). The data
//! sheet defines the self-test response and gives no limits for it. The driver therefore gives no
//! self-test of the part. [`Icm42670p::self_test`] checks the identity, the FIFO count and the
//! flush only.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! `configure` routes the FIFO threshold interrupt, the data-ready signal of the FIFO, to INT1.
//! INT_CONFIG sets INT1 to pulsed mode, push-pull and active high. The pulse is 100 µs long
//! (INT_CONFIG1 at its reset value, INT_TPULSE_DURATION = 0).
//!
//! # Axes
//!
//! Figure 15, "Orientation of Axes of Sensitivity and Polarity of Rotation" (DS-000451 page 36),
//! marks the axes on the package: +Z points out of the top face, which carries the pin 1
//! identifier, and +X and +Y lie in the plane of the package, with X × Y = Z. A positive rotation
//! about each axis is right-handed. The driver gives the axes X, Y and Z of the part, with their
//! sign, in the packet order, and rotates nothing. The task that knows the mounting rotates them.

use embedded_hal::delay::DelayNs;
use embedded_hal::spi::{Operation, SpiDevice};

use crate::health::Health;
use crate::sensor::{saturated_channels, Imu, Sensor};

/// WHO_AM_I value for the ICM-42670-P.
pub const WHO_AM_I_VALUE: u8 = 0x67;

/// The length of one FIFO packet: header, accel, gyro, temperature, timestamp and the 20-bit
/// extension.
pub const FIFO_PACKET_LEN: usize = 20;

/// The watermark, in packets, that [`Sensor::configure`] sets.
pub const DEFAULT_WATERMARK: u16 = 8;

/// The largest watermark, in packets, that the driver accepts: the packets that the FIFO holds in
/// the configuration that [`Sensor::configure`] writes.
///
/// The driver leaves the APEX features on, so the FIFO has 1 Kbyte of SRAM. The part reserves one
/// packet of it, so it holds (1024 - 20) / 20 = 50 packets of 20 bytes ("FIFO" and "Maximum FIFO
/// storage", DS-000451 pages 24 and 27). The read cache of two packets is not counted, because the
/// data sheet does not say that the FIFO count includes it. A larger watermark can be one that the
/// count never reaches, and then INT1 never fires.
pub const MAX_WATERMARK: u16 = 50;

// Bank 0 registers.
const REG_SIGNAL_PATH_RESET: u8 = 0x02; // bit4 = soft reset, bit2 = FIFO flush
const REG_INT_CONFIG: u8 = 0x06; // INT1 and INT2 pin configuration
const REG_PWR_MGMT0: u8 = 0x1F; // [3:2] gyro mode, [1:0] accel mode
const REG_GYRO_CONFIG0: u8 = 0x20; // [6:5] FS_SEL, [3:0] ODR
const REG_ACCEL_CONFIG0: u8 = 0x21; // [6:5] FS_SEL, [3:0] ODR
const REG_GYRO_CONFIG1: u8 = 0x23; // [2:0] UI filter bandwidth
const REG_ACCEL_CONFIG1: u8 = 0x24; // [6:4] LP averaging, [2:0] UI filter bandwidth
const REG_FIFO_CONFIG1: u8 = 0x28; // bit1 = STOP-on-FULL, bit0 = bypass
const REG_FIFO_CONFIG2: u8 = 0x29; // watermark [7:0]
const REG_FIFO_CONFIG3: u8 = 0x2A; // watermark [11:8]
const REG_INT_SOURCE0: u8 = 0x2B; // INT1 sources
const REG_INTF_CONFIG0: u8 = 0x35; // FIFO count format and byte order
const REG_INT_STATUS: u8 = 0x3A; // read to clear
const REG_FIFO_COUNTH: u8 = 0x3D; // count [15:8]
const REG_FIFO_COUNTL: u8 = 0x3E; // count [7:0]
const REG_FIFO_DATA: u8 = 0x3F; // FIFO read port
const REG_WHO_AM_I: u8 = 0x75;
const REG_BLK_SEL_W: u8 = 0x79; // MREG block of a write
const REG_MADDR_W: u8 = 0x7A; // MREG address of a write
const REG_M_W: u8 = 0x7B; // MREG value of a write
const REG_BLK_SEL_R: u8 = 0x7C; // MREG block of a read
const REG_MADDR_R: u8 = 0x7D; // MREG address of a read
const REG_M_R: u8 = 0x7E; // MREG value of a read

// MREG1 registers.
const MREG1_BLOCK: u8 = 0x00;
const MREG1_TMST_CONFIG1: u8 = 0x00;
const MREG1_FIFO_CONFIG5: u8 = 0x01;
const MREG1_INT_CONFIG0: u8 = 0x04;

// Register values of the bring-up. The context record gives the open questions about them.
const SOFT_RESET: u8 = 0x10; // SIGNAL_PATH_RESET bit4
const FIFO_FLUSH: u8 = 0x04; // SIGNAL_PATH_RESET bit2
const PWR_MGMT0_LOW_NOISE: u8 = 0x0F; // gyro and accel low-noise
                                      // INT1 pulsed (bit 2 clear), push-pull (bit 1) and active high (bit 0).
const INT_CONFIG_VALUE: u8 = 0x03;
const GYRO_CONFIG0_VALUE: u8 = 0x05; // +-2000 dps, 1.6 kHz
const ACCEL_CONFIG0_VALUE: u8 = 0x05; // +-16 g, 1.6 kHz
                                      // The UI filters bypassed. Bits 5 and 4 of GYRO_CONFIG1 are reserved, and keep their reset value 1.
const GYRO_CONFIG1_VALUE: u8 = 0x30;
const ACCEL_CONFIG1_VALUE: u8 = 0x00;
const FIFO_STOP_ON_FULL: u8 = 0x02; // FIFO_CONFIG1, FIFO not bypassed
const INTF_CONFIG0_VALUE: u8 = 0x70; // count in records, big-endian count and data
const FIFO_THS_INT1_EN: u8 = 0x04; // INT_SOURCE0 bit2
const TMST_CONFIG1_VALUE: u8 = 0x05; // TMST_EN | TMST_DELTA_EN, 1 us resolution
                                     // FIFO_HIRES_EN | FIFO_GYRO_EN | FIFO_ACCEL_EN, with FIFO_WM_GT_TH clear.
const FIFO_CONFIG5_VALUE: u8 = 0x0B;
const INT_CONFIG0_CLEAR_ON_STATUS_READ: u8 = 0x00;
const INT_STATUS_RESET_DONE: u8 = 0x10;
const INT_STATUS_FIFO_FULL: u8 = 0x02;

// Waits of the bring-up.
const RESET_MS: u32 = 1;
const RESET_POLL_MS: u32 = 10;
const RESET_POLL_ATTEMPTS: u32 = 5;
const POWER_ON_MS: u32 = 30;
const CONFIGURE_SETTLE_MS: u32 = 10;
const MREG_ACCESS_US: u32 = 10;
const FLUSH_US: u32 = 2;
const FLUSH_POLL_ATTEMPTS: u32 = 5;

const READ: u8 = 0x80;

/// A failure of the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The SPI device failed.
    Bus(E),
    /// WHO_AM_I holds this value, not [`WHO_AM_I_VALUE`]. After a reset, it is the value of the
    /// last poll.
    Identity(u8),
    /// The watermark is zero or above [`MAX_WATERMARK`]. The driver wrote no register.
    Watermark(u16),
    /// The identity is correct, but the reset did not end within the bounded poll: the reset bit
    /// stays set, or the reset-done status stays clear.
    ResetIncomplete,
    /// The FIFO flush bit stays set after the bounded poll.
    FlushIncomplete,
    /// After `configure` wrote it, the register holds `read`, not `wrote`. The part did not take
    /// the write.
    ReadBack {
        /// The register that does not read back.
        register: Register,
        /// The value that the driver wrote.
        wrote: u8,
        /// The value that the driver read back.
        read: u8,
    },
    /// The health check found a register that does not hold the value that `configure` wrote,
    /// for example after a reset of the part. The part needs a new `configure`.
    ConfigurationLost {
        /// The register that changed.
        register: Register,
        /// The value that `configure` wrote.
        wrote: u8,
        /// The value that the health check read.
        read: u8,
    },
    /// The health check ran before a `configure` that read back, so there is no configuration
    /// to compare.
    NotConfigured,
}

/// A register of the part: its bank and its address in that bank.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Register {
    /// A register of bank 0, which the driver reads directly.
    Bank0(u8),
    /// A register of MREG1, which the driver reads through `BLK_SEL_R`, `MADDR_R` and `M_R`.
    Mreg1(u8),
}

/// The MREG1 registers that `configure` writes, with the value that it writes.
const MREG1_CONFIGURATION: [(u8, u8); 3] = [
    (MREG1_TMST_CONFIG1, TMST_CONFIG1_VALUE),
    (MREG1_FIFO_CONFIG5, FIFO_CONFIG5_VALUE),
    (MREG1_INT_CONFIG0, INT_CONFIG0_CLEAR_ON_STATUS_READ),
];

/// ICM-42670-P over a blocking `SpiDevice` (the device frames chip-select).
pub struct Icm42670p<SPI> {
    spi: SPI,
    /// The `FIFO_CONFIG2` and `FIFO_CONFIG3` values of the last `configure` that read back, or
    /// `None` before it.
    watermark: Option<[u8; 2]>,
}

impl<SPI: SpiDevice> Icm42670p<SPI> {
    /// Wrap an owned `SpiDevice`. No bus traffic until a read or configure call.
    pub fn new(spi: SPI) -> Self {
        Self {
            spi,
            watermark: None,
        }
    }

    /// Recover the underlying `SpiDevice`.
    pub fn release(self) -> SPI {
        self.spi
    }

    fn write_reg(&mut self, reg: u8, val: u8) -> Result<(), Error<SPI::Error>> {
        self.spi.write(&[reg & !READ, val]).map_err(Error::Bus)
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

    /// Write one MREG1 register through the indirect access of bank 0. The device accepts no
    /// register access for 10 µs after the write of `M_W`, so the wait is part of the access.
    fn write_mreg1<D: DelayNs>(
        &mut self,
        delay: &mut D,
        reg: u8,
        val: u8,
    ) -> Result<(), Error<SPI::Error>> {
        self.write_reg(REG_BLK_SEL_W, MREG1_BLOCK)?;
        self.write_reg(REG_MADDR_W, reg)?;
        self.write_reg(REG_M_W, val)?;
        delay.delay_us(MREG_ACCESS_US);
        Ok(())
    }

    /// Read one MREG1 register through the indirect access of bank 0. The device accepts no other
    /// register access for 10 µs after the address write and after the read of `M_R`.
    fn read_mreg1<D: DelayNs>(&mut self, delay: &mut D, reg: u8) -> Result<u8, Error<SPI::Error>> {
        self.write_reg(REG_BLK_SEL_R, MREG1_BLOCK)?;
        self.write_reg(REG_MADDR_R, reg)?;
        delay.delay_us(MREG_ACCESS_US);
        let value = self.read_reg(REG_M_R)?;
        delay.delay_us(MREG_ACCESS_US);
        Ok(value)
    }

    /// Read WHO_AM_I (expect [`WHO_AM_I_VALUE`]).
    pub fn who_am_i(&mut self) -> Result<u8, Error<SPI::Error>> {
        self.read_reg(REG_WHO_AM_I)
    }

    /// Read WHO_AM_I, and refuse a value that is not [`WHO_AM_I_VALUE`].
    fn check_identity(&mut self) -> Result<(), Error<SPI::Error>> {
        match self.who_am_i()? {
            WHO_AM_I_VALUE => Ok(()),
            who => Err(Error::Identity(who)),
        }
    }

    /// Reset the device, and poll until the reset ends. The reset ends when WHO_AM_I holds
    /// [`WHO_AM_I_VALUE`], the reset bit is clear, and INT_STATUS reports reset-done. The poll
    /// makes at most five attempts, 10 ms apart.
    pub fn reset<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        self.write_reg(REG_SIGNAL_PATH_RESET, SOFT_RESET)?;
        delay.delay_ms(RESET_MS);
        let mut who = 0;
        for _ in 0..RESET_POLL_ATTEMPTS {
            who = self.who_am_i()?;
            // INT_STATUS clears when read, so each attempt sees only a new reset-done status.
            let status = self.read_reg(REG_INT_STATUS)?;
            let reset_reg = self.read_reg(REG_SIGNAL_PATH_RESET)?;
            if who == WHO_AM_I_VALUE && reset_reg == 0 && status & INT_STATUS_RESET_DONE != 0 {
                return Ok(());
            }
            delay.delay_ms(RESET_POLL_MS);
        }
        if who != WHO_AM_I_VALUE {
            return Err(Error::Identity(who));
        }
        Err(Error::ResetIncomplete)
    }

    /// Check the identity, reset the device and configure it: accel and gyro at 1.6 kHz in
    /// low-noise mode, 20-byte packets into the FIFO with delta timestamps, and INT1 when the FIFO
    /// holds `watermark` packets. The watermark must be in `1..=MAX_WATERMARK`; the driver checks
    /// it before any bus traffic. A part with a different identity receives no write.
    pub fn configure_fifo<D: DelayNs>(
        &mut self,
        delay: &mut D,
        watermark: u16,
    ) -> Result<(), Error<SPI::Error>> {
        let threshold = watermark_registers(watermark).ok_or(Error::Watermark(watermark))?;
        self.watermark = None;
        self.check_identity()?;
        self.reset(delay)?;
        self.configure_sensors(delay)?;
        self.configure_fifo_and_interrupt(threshold)?;
        self.configure_mreg1(delay)?;
        self.read_back(delay, threshold)?;
        self.watermark = Some(threshold);
        Ok(())
    }

    /// Read back each register that `configure` wrote and that keeps its value, and refuse a
    /// difference.
    fn read_back<D: DelayNs>(
        &mut self,
        delay: &mut D,
        threshold: [u8; 2],
    ) -> Result<(), Error<SPI::Error>> {
        for (reg, wrote) in bank0_configuration(threshold) {
            let read = self.read_reg(reg)?;
            if read != wrote {
                let register = Register::Bank0(reg);
                return Err(Error::ReadBack {
                    register,
                    wrote,
                    read,
                });
            }
        }
        for (reg, wrote) in MREG1_CONFIGURATION {
            let read = self.read_mreg1(delay, reg)?;
            if read != wrote {
                let register = Register::Mreg1(reg);
                return Err(Error::ReadBack {
                    register,
                    wrote,
                    read,
                });
            }
        }
        Ok(())
    }

    /// Turn on the sensors in low-noise mode, set the INT1 pin, and set the range, the data rate
    /// and the UI filter of each sensor.
    fn configure_sensors<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        self.write_reg(REG_PWR_MGMT0, PWR_MGMT0_LOW_NOISE)?;
        delay.delay_ms(POWER_ON_MS);
        self.write_reg(REG_INT_CONFIG, INT_CONFIG_VALUE)?;
        self.write_reg(REG_GYRO_CONFIG0, GYRO_CONFIG0_VALUE)?;
        self.write_reg(REG_ACCEL_CONFIG0, ACCEL_CONFIG0_VALUE)?;
        self.write_reg(REG_GYRO_CONFIG1, GYRO_CONFIG1_VALUE)?;
        self.write_reg(REG_ACCEL_CONFIG1, ACCEL_CONFIG1_VALUE)
    }

    /// Set the FIFO mode, the count in packets, and the watermark. Then route the FIFO threshold
    /// to INT1, and clear the pending reset-done status. The watermark registers accept a write
    /// only while the FIFO threshold source is off.
    fn configure_fifo_and_interrupt(
        &mut self,
        [low, high]: [u8; 2],
    ) -> Result<(), Error<SPI::Error>> {
        self.write_reg(REG_FIFO_CONFIG1, FIFO_STOP_ON_FULL)?;
        self.write_reg(REG_INTF_CONFIG0, INTF_CONFIG0_VALUE)?;
        self.write_reg(REG_FIFO_CONFIG2, low)?;
        self.write_reg(REG_FIFO_CONFIG3, high)?;
        self.write_reg(REG_INT_SOURCE0, FIFO_THS_INT1_EN)?;
        // INT_STATUS clears when read. The value is not necessary.
        self.read_reg(REG_INT_STATUS)?;
        Ok(())
    }

    /// Set the delta timestamp, the FIFO content and the interrupt clear option in MREG1, then
    /// wait for the configuration to settle.
    fn configure_mreg1<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        for (reg, value) in MREG1_CONFIGURATION {
            self.write_mreg1(delay, reg, value)?;
        }
        delay.delay_ms(CONFIGURE_SETTLE_MS);
        Ok(())
    }

    /// Read the number of packets in the FIFO. A read of FIFO_COUNTL latches both count bytes,
    /// so the driver reads the low byte first and then the high byte of the same count.
    pub fn fifo_count(&mut self) -> Result<u16, Error<SPI::Error>> {
        let low = self.read_reg(REG_FIFO_COUNTL)?;
        let high = self.read_reg(REG_FIFO_COUNTH)?;
        Ok(u16::from_be_bytes([high, low]))
    }

    /// Drain up to `out.len() / FIFO_PACKET_LEN` packets from the FIFO into `out`, and give the
    /// number of packets read. It reads the count first, and reads only the packets that are in
    /// the FIFO and that fit.
    pub fn read_fifo(&mut self, out: &mut [u8]) -> Result<usize, Error<SPI::Error>> {
        let available = usize::from(self.fifo_count()?);
        let n = available.min(out.len() / FIFO_PACKET_LEN);
        if n == 0 {
            return Ok(0);
        }
        // `n` packets fit in `out`, so the product is at most `out.len()`.
        let len = n.saturating_mul(FIFO_PACKET_LEN);
        self.read_regs(REG_FIFO_DATA, &mut out[..len])?;
        Ok(n)
    }

    /// Flush the FIFO, and poll until the device clears the flush bit. The poll makes at most
    /// five attempts, 2 µs apart.
    pub fn flush_fifo<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        self.write_reg(REG_SIGNAL_PATH_RESET, FIFO_FLUSH)?;
        for _ in 0..FLUSH_POLL_ATTEMPTS {
            delay.delay_us(FLUSH_US);
            if self.read_reg(REG_SIGNAL_PATH_RESET)? & FIFO_FLUSH == 0 {
                return Ok(());
            }
        }
        Err(Error::FlushIncomplete)
    }

    /// Read INT_STATUS. The read clears each status bit.
    pub fn interrupt_status(&mut self) -> Result<u8, Error<SPI::Error>> {
        self.read_reg(REG_INT_STATUS)
    }

    /// Read INT_STATUS, and give `true` if the FIFO became full. The read clears each status bit.
    pub fn fifo_overflowed(&mut self) -> Result<bool, Error<SPI::Error>> {
        Ok(self.interrupt_status()? & INT_STATUS_FIFO_FULL != 0)
    }

    /// Check the identity, read the FIFO count, and flush the FIFO. Each step runs, also after a
    /// failure, and the result is the first failure. This is not the self-test of the part: the
    /// data sheet gives no limits for it (module documentation, SPH-LIB-DEV-059).
    pub fn self_test<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        let identity = self.check_identity();
        let count = self.fifo_count().map(|_| ());
        let flush = self.flush_fifo(delay);
        identity.and(count).and(flush)
    }
}

impl<SPI: SpiDevice> Health for Icm42670p<SPI> {
    type Error = Error<SPI::Error>;

    /// Read the bank 0 registers that `configure` wrote, and refuse a value that differs. The
    /// check reads no MREG1 register, because that access writes the block and address registers
    /// and waits. It does not read `INT_STATUS`, because that read clears the status.
    fn health(&mut self) -> Result<(), Self::Error> {
        let threshold = self.watermark.ok_or(Error::NotConfigured)?;
        for (reg, wrote) in bank0_configuration(threshold) {
            let read = self.read_reg(reg)?;
            if read != wrote {
                let register = Register::Bank0(reg);
                return Err(Error::ConfigurationLost {
                    register,
                    wrote,
                    read,
                });
            }
        }
        Ok(())
    }
}

impl<SPI: SpiDevice> Sensor for Icm42670p<SPI> {
    type Error = Error<SPI::Error>;

    fn probe(&mut self) -> Result<u8, Self::Error> {
        self.who_am_i()
    }

    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.configure_fifo(delay, DEFAULT_WATERMARK)
    }
}

/// The bank 0 registers that `configure` writes and that keep the value that it wrote, with that
/// value, for the watermark registers `threshold`.
///
/// `GYRO_CONFIG1` and `ACCEL_CONFIG1` are not in the list, as in the C++ driver. `SIGNAL_PATH_RESET` is not in the
/// list: its bits clear by themselves. `INT_STATUS` is not in the list: the driver does not write
/// it, and a read clears it.
fn bank0_configuration([low, high]: [u8; 2]) -> [(u8, u8); 9] {
    [
        (REG_PWR_MGMT0, PWR_MGMT0_LOW_NOISE),
        (REG_INT_CONFIG, INT_CONFIG_VALUE),
        (REG_GYRO_CONFIG0, GYRO_CONFIG0_VALUE),
        (REG_ACCEL_CONFIG0, ACCEL_CONFIG0_VALUE),
        (REG_FIFO_CONFIG1, FIFO_STOP_ON_FULL),
        (REG_INTF_CONFIG0, INTF_CONFIG0_VALUE),
        (REG_FIFO_CONFIG2, low),
        (REG_FIFO_CONFIG3, high),
        (REG_INT_SOURCE0, FIFO_THS_INT1_EN),
    ]
}

/// Give the FIFO_CONFIG2 and FIFO_CONFIG3 values for a watermark in packets: the low byte, and
/// then bits 11:8. The driver counts the FIFO in packets, so the threshold is the watermark. Give
/// `None` for a watermark of zero or above [`MAX_WATERMARK`].
pub fn watermark_registers(watermark: u16) -> Option<[u8; 2]> {
    if watermark == 0 || watermark > MAX_WATERMARK {
        return None;
    }
    let [high, low] = watermark.to_be_bytes();
    Some([low, high & 0x0F])
}

// FIFO header bits.
const HEADER_MSG: u8 = 0x80; // the FIFO is empty
const HEADER_ACCEL: u8 = 0x40; // accel data have a location in the packet
const HEADER_GYRO: u8 = 0x20; // gyro data have a location in the packet
const HEADER_20: u8 = 0x10; // the packet holds new and valid 20-bit extension data
const HEADER_PACKET_4: u8 = HEADER_ACCEL | HEADER_GYRO | HEADER_20;

// The 20-bit format gives 524288 / 16 = 32768 LSB/g for accel, and 524288 / 2000 LSB/dps for gyro.
const ACCEL_M_S2_PER_LSB: f32 = 9.806_65 * 16.0 / 524_288.0;
const GYRO_DPS_PER_LSB: f32 = 2000.0 / 524_288.0;
const DEG_TO_RAD: f32 = core::f32::consts::PI / 180.0;
const TEMP_LSB_PER_C: f32 = 128.0;
const TEMP_OFFSET_C: f32 = 25.0;

/// One FIFO packet: the IMU sample in the shared type, and the two values of the packet that
/// the shared type does not hold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FifoPacket {
    /// The acceleration in m/s² and the rotation rate in rad/s, on the axes of the part.
    pub sample: Imu,
    /// Die temperature, in °C.
    pub temp_c: f32,
    /// The timestamp field: the time since the previous sample, in µs, because the bring-up sets
    /// the delta mode with the 1 µs resolution. The value is the raw field, with no scale.
    pub dt_us: u16,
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

/// Convert the accel and gyro data of one FIFO packet to the shared IMU type, in m/s² and rad/s.
/// It does not read the header; [`parse_fifo_packet`] checks it.
pub fn convert(p: &[u8; FIFO_PACKET_LEN]) -> Imu {
    let [ax, ay, az, gx, gy, gz] = axes(p);
    // A 20-bit value fits in the 24-bit mantissa of an f32, so each cast is exact.
    let accel = |raw: i32| raw as f32 * ACCEL_M_S2_PER_LSB;
    let gyro = |raw: i32| raw as f32 * GYRO_DPS_PER_LSB * DEG_TO_RAD;
    Imu {
        acceleration_m_s2: [accel(ax), accel(ay), accel(az)],
        rotation_rad_s: [gyro(gx), gyro(gy), gyro(gz)],
    }
}

/// Convert the 16-bit temperature of one FIFO packet to °C.
pub fn temperature_c(p: &[u8; FIFO_PACKET_LEN]) -> f32 {
    f32::from(word(p, 13)) / TEMP_LSB_PER_C + TEMP_OFFSET_C
}

/// Give the 16-bit timestamp field of one FIFO packet: the time since the previous sample, in µs,
/// because the bring-up sets the delta mode with the 1 µs resolution.
pub fn timestamp_us(p: &[u8; FIFO_PACKET_LEN]) -> u16 {
    u16::from_be_bytes([p[15], p[16]])
}

/// Check the header of one packet: `Ok(false)` for an empty FIFO (bit 7), `Ok(true)` for a full
/// packet 4, and an error if one of the accel, gyro and 20-bit bits (bits 6, 5 and 4) is clear.
fn check_header(header: u8) -> Result<bool, IntegrityError> {
    if header & HEADER_MSG != 0 {
        return Ok(false);
    }
    if header & HEADER_PACKET_4 != HEADER_PACKET_4 {
        return Err(IntegrityError::InvalidHeader);
    }
    Ok(true)
}

/// Refuse a packet whose value is outside the measuring range of the part: a temperature outside
/// -40 °C to 85 °C, or an accel or a gyro axis above the top of its format. Then refuse a packet
/// with an axis at a limit of its format.
///
/// The 20-bit format holds ±16 g and ±2000 dps exactly, so a decoded axis is never outside the
/// configured range and is always finite.
fn check_range(p: &[u8; FIFO_PACKET_LEN]) -> Result<(), IntegrityError> {
    if !(TEMP_RAW_MIN..=TEMP_RAW_MAX).contains(&word(p, 13)) {
        return Err(IntegrityError::TemperatureOutOfRange);
    }
    check_axes(&axes(p))
}

// The limits of the accel and the gyro values of the 20-bit packet: 18 and 19 bits of data, with
// the low bits at 0.
const ACCEL_FORMAT_MIN: i32 = -524_288;
const ACCEL_FORMAT_MAX: i32 = 524_284;
const GYRO_FORMAT_MIN: i32 = -524_288;
const GYRO_FORMAT_MAX: i32 = 524_286;

// The first bit of the gyro axes in the mask of a saturated packet.
const GYRO_CHANNEL_SHIFT: u32 = 3;

/// Refuse an axis above the top of its format, then an axis at a limit of it.
fn check_axes(values: &[i32; 6]) -> Result<(), IntegrityError> {
    let [ax, ay, az, gx, gy, gz] = *values;
    if ax > ACCEL_FORMAT_MAX || ay > ACCEL_FORMAT_MAX || az > ACCEL_FORMAT_MAX {
        return Err(IntegrityError::AccelOutOfRange);
    }
    if gx > GYRO_FORMAT_MAX || gy > GYRO_FORMAT_MAX || gz > GYRO_FORMAT_MAX {
        return Err(IntegrityError::GyroOutOfRange);
    }
    let channels = saturated_axes(values);
    if channels != 0 {
        return Err(IntegrityError::Saturated { channels });
    }
    Ok(())
}

/// Give the mask of the axes at a limit of their format: bits 0 to 2 are accel X, Y and Z, and
/// bits 3 to 5 are gyro X, Y and Z.
pub fn saturated_axes(values: &[i32; 6]) -> u8 {
    let [ax, ay, az, gx, gy, gz] = *values;
    let accel = saturated_channels(&[ax, ay, az], ACCEL_FORMAT_MIN, ACCEL_FORMAT_MAX);
    let gyro = saturated_channels(&[gx, gy, gz], GYRO_FORMAT_MIN, GYRO_FORMAT_MAX);
    accel | gyro.wrapping_shl(GYRO_CHANNEL_SHIFT)
}

/// Parse one 20-byte FIFO packet. Give `Ok(None)` if the header marks an empty FIFO (bit 7): the
/// part has no new sample, and an empty FIFO reads as 0xFF. Give an error for a header without
/// the accel, gyro and 20-bit bits, and for a value outside the range of the part.
pub fn parse_fifo_packet(p: &[u8; FIFO_PACKET_LEN]) -> Result<Option<FifoPacket>, IntegrityError> {
    if !check_header(p[0])? {
        return Ok(None);
    }
    check_range(p)?;
    Ok(Some(FifoPacket {
        sample: convert(p),
        temp_c: temperature_c(p),
        dt_us: timestamp_us(p),
    }))
}

/// The number of identical packets, this one included, that marks the data as stuck.
pub const STUCK_SAMPLE_THRESHOLD: usize = 10;
/// The largest forward timestamp step between two packets.
pub const MAX_TIMESTAMP_DELTA: u16 = 1000;

// The raw temperatures of -40 °C and 85 °C: (-40 - 25) * 128 = -8320 and (85 - 25) * 128 = 7680.
// The scale is a power of two, so the integer compare gives the same result as the formula.
const TEMP_RAW_MIN: i16 = -8320;
const TEMP_RAW_MAX: i16 = 7680;

/// Why [`FifoIntegrityChecker`] or [`parse_fifo_packet`] rejected a packet. The discriminant is a
/// stable code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum IntegrityError {
    /// Header bit 7: the FIFO is empty.
    FifoEmpty = 1,
    /// The temperature is outside -40 °C to 85 °C.
    TemperatureOutOfRange = 2,
    /// The timestamp did not move forward by 0 to [`MAX_TIMESTAMP_DELTA`] from the previous
    /// packet.
    TimestampDiscontinuity = 3,
    /// The data equal those of the previous packets ([`STUCK_SAMPLE_THRESHOLD`]).
    StuckValues = 4,
    /// An accel axis is above the top of its 20-bit format.
    AccelOutOfRange = 5,
    /// A gyro axis is above the top of its 20-bit format.
    GyroOutOfRange = 6,
    /// The header does not mark accel, gyro and 20-bit data together.
    InvalidHeader = 7,
    /// An axis is at a limit of its format, where the part clips.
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
    /// The packets with an accel or a gyro axis above the top of its format.
    pub range_errors: u64,
    /// The packets with an axis at a limit of its format.
    pub saturation_errors: u64,
}

/// The part of a packet that the stuck check compares: the high 16 bits of each axis and the
/// 16-bit temperature.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Snapshot {
    words: [i16; 6],
    temp: i16,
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
            temp: word(p, 13),
        }
    }
}

/// Checks each packet of a drained FIFO for an empty or invalid header, a temperature out of
/// range, a timestamp jump, data at a rail and stuck data. It holds the last packets, so one
/// checker serves one device. Reset it after a FIFO flush.
#[derive(Clone, Debug)]
pub struct FifoIntegrityChecker {
    history: [Snapshot; STUCK_SAMPLE_THRESHOLD],
    history_len: usize,
    last_timestamp: u16,
    first_packet: bool,
    stats: IntegrityStatistics,
}

impl Default for FifoIntegrityChecker {
    fn default() -> Self {
        Self::new()
    }
}

impl FifoIntegrityChecker {
    /// A checker with no packet history and zero statistics.
    pub const fn new() -> Self {
        Self {
            history: [Snapshot {
                words: [0; 6],
                temp: 0,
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

    /// The order is that of the C++ driver: a packet at a rail fails before the stuck check, so
    /// it does not go into the history.
    fn check(&mut self, p: &[u8; FIFO_PACKET_LEN]) -> Result<(), IntegrityError> {
        if p[0] & HEADER_MSG != 0 {
            return Err(IntegrityError::FifoEmpty);
        }
        if p[0] & HEADER_PACKET_4 != HEADER_PACKET_4 {
            return Err(IntegrityError::InvalidHeader);
        }
        let temp = word(p, 13);
        if !(TEMP_RAW_MIN..=TEMP_RAW_MAX).contains(&temp) {
            return Err(IntegrityError::TemperatureOutOfRange);
        }
        self.check_timestamp(timestamp_us(p))?;
        let snapshot = Snapshot::of(p);
        check_axes(&axes(p))?;
        if self.record_and_count_stuck(snapshot) {
            return Err(IntegrityError::StuckValues);
        }
        Ok(())
    }

    /// Accept a forward step of 0 to [`MAX_TIMESTAMP_DELTA`], modulo 2^16, so that a wrap passes.
    /// A timestamp that fails the check does not replace the previous one.
    fn check_timestamp(&mut self, current: u16) -> Result<(), IntegrityError> {
        let step = current.wrapping_sub(self.last_timestamp);
        if !self.first_packet && step > MAX_TIMESTAMP_DELTA {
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
