// @relation(SPH-LIB-DEV-013, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! ICP-20100 barometer driver (SPI, mode 0 or mode 3).
//!
//! The ICP-201xx SPI interface does not use the `reg | 0x80` read convention. Each access is
//! framed by a command byte (data sheet DS-000416 revision 1.3, section 4.2): a read sends
//! `[0x3C, reg]` and then clocks the data back, and a write sends `[0x33, reg, val]`. A plain
//! `reg | 0x80` read is an invalid command, and the bus idles high (`0xFF`). After each access the
//! driver sends one byte 0x00 in a frame of its own. Section 4.1 requires a read of register 0x00
//! after each I2C and I3C transaction; the data sheet does not require it for SPI, and the byte is
//! not a command, so the part ignores it. Each wait comes from the [`DelayNs`] that the caller gives
//! (SPH-LIB-DEV-014).
//!
//! The driver runs mode 4 in continuous measurement: 25 Hz, with the FIR and IIR filters off at
//! the default calibration of the part (table 2). Each FIFO packet holds a 20-bit pressure and a
//! 20-bit temperature.
//!
//! # Identity, read-back and health
//!
//! `configure` reads DEVICE_ID (0x0C, value 0x63) before its first write and refuses another value
//! with [`Error::Identity`] (SPH-LIB-DEV-031). The first read after a reset can be wrong, so the
//! driver reads it two times and uses the second value. After the writes, `configure` reads back
//! MODE_SELECT, FIFO_CONFIG and INTERRUPT_MASK, and the boot sequence reads back each TRIM register
//! that it wrote (SPH-LIB-DEV-032). The driver does not compare MASTER_LOCK, which is write-only,
//! FIFO_FILL, whose flush bit acts at once, and the OTP access registers. [`Health::health`] reads
//! MODE_SELECT, FIFO_CONFIG and INTERRUPT_MASK, with no write and no wait (SPH-LIB-DEV-033). In
//! continuous measurement the mode is synchronised, so MODE_SELECT is readable.
//!
//! # Freshness and FIFO
//!
//! [`Icp201xx::read_fifo`] reads FIFO_FILL, and gives `Ok(None)` when the FIFO is empty
//! (SPH-LIB-DEV-034). Otherwise it reads each packet of the FIFO in one burst from PRESS_DATA_0, in
//! the pressure-first read-out mode, and gives the mean of the packets. The part moves its read
//! pointer after TEMP_DATA_2, so the bytes of each packet come from one measurement (section 6.7,
//! SPH-LIB-DEV-035).
//!
//! The FIFO holds 16 packets (section 7). A full FIFO keeps its packets and drops each new one
//! (section 7.2). This is 640 ms of samples at 25 Hz. After a late read, the FIFO holds the 16
//! packets that follow the previous read, each later sample is lost, and the oldest packet is as
//! old as the time since the previous read. A FIFO level above 16 is reserved, and the driver
//! refuses it with [`Error::FifoLevel`].
//!
//! # Range and saturation
//!
//! Each channel is a 20-bit two's complement value: -524288 to +524287 (sections 6.7.1 and
//! 6.7.2). A count at a limit of the format can be a value that the part clipped, and the driver
//! refuses the read with [`Error::Saturated`] (SPH-LIB-DEV-062):
//!
//! | Bit | Channel | Limits refused as a saturation |
//! | --- | --- | --- |
//! | 0 | Pressure | -524288 and +524287 |
//! | 1 | Temperature | -524288 and +524287 |
//!
//! The driver refuses a pressure outside the functional range of 30 kPa to 110 kPa, and a
//! temperature outside the operating range of -40 °C to +85 °C (table 1), with
//! [`Error::OutOfRange`] (SPH-LIB-DEV-036). A channel out of range wins over a saturated channel.
//! A packet that the driver refuses refuses the whole read.
//!
//! # Blocking time
//!
//! The worst case adds the waits that the driver takes from the `delay` to the SPI transfers. Each
//! register access is two frames of at most 3 bytes, about 0.05 ms at 1 MHz.
//!
//! | Function | Worst case | Waits |
//! | --- | --- | --- |
//! | `configure` | 400 ms | 362 ms: 10 after the version read, 49 for each of the 5 waits for the synchronisation of the mode, 2 after the stop, 4 for the OTP power, 0.34 for the OTP reads and the OTP reset, and 100 for the first sample. The transfers, at most 700 register accesses, take 35 ms |
//! | `read_fifo` | 2 ms | none: one register read and one burst of at most 96 bytes |
//! | `health` | 1 ms | none: three register reads |
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes these registers only, each R/W or W in section 13:
//!
//! | Register | Address | Values |
//! | --- | --- | --- |
//! | TRIM1_MSB | 0x05 | PEFE_OFFSET_TRIM from the OTP, bits 7 and 6 as read; version A only |
//! | TRIM2_LSB | 0x06 | HFOSC_TRIM from the OTP, bit 7 as read; version A only |
//! | TRIM2_MSB | 0x07 | PEFE_GAIN_TRIM from the OTP, bits 7 and 3 to 0 as read; version A only |
//! | OTP_CONFIG1 | 0xAC | OTP_ENABLE and OTP_WRITE_SWITCH set, then clear; bits 7 to 2 as read |
//! | OTP_MR_LSB to OTP_MRB_MSB | 0xAD to 0xB2 | The redundant read of section 6.5, step 9 |
//! | OTP_ADDRESS | 0xB5 | 0xF8, 0xF9, 0xFA |
//! | OTP_COMMAND | 0xB6 | 0x10: read |
//! | OTP_DBG2 | 0xBC | RESET set, then clear; bits 6 to 0 as read |
//! | MASTER_LOCK | 0xBE | 0x1F to unlock, then 0x00 |
//! | OTP_STATUS2 | 0xBF | BOOT_UP_STATUS set; bits 7 to 1 as read |
//! | MODE_SELECT | 0xC0 | 0x00 standby, 0x04 power mode, 0x8C mode 4 continuous |
//! | INTERRUPT_MASK | 0xC2 | 0xFF: each interrupt masked |
//! | FIFO_CONFIG | 0xC3 | 0x00 |
//! | FIFO_FILL | 0xC4 | 0x80: flush, in standby only |
//!
//! Bit 7 of INTERRUPT_MASK is reserved with "program to 1". Bit 4 is reserved with no value; the
//! FIR sequence of the data sheet (section 6.3) writes it as 1, and the driver does the same. The
//! TRIM registers mirror the factory OTP trim. The boot sequence of section 6.5 writes them for a
//! part of version A, which does not load them by itself; a part of version B loads them, and the
//! driver does not write them. The driver flushes the FIFO only in standby, because the data sheet
//! forbids a change of FIFO_FLUSH during a measurement (section 13.24).
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The TRIM values are the factory trim of the part. The driver applies no correction from
//! samples.
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! The data sheet describes no self-test, so the driver gives none.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! The interrupt pin of the part is open-drain and active low only: an internal pull-up holds it
//! high, and an interrupt drives it low until the host clears the source (section 8). It cannot be
//! push-pull or active high, so the driver masks each interrupt and gives no data-ready
//! configuration. A task polls [`Icp201xx::read_fifo`].

use embedded_hal::delay::DelayNs;
use embedded_hal::spi::{Operation, SpiDevice};

use crate::health::Health;
use crate::sensor::{saturated_channels, Barometer, Sensor};

/// DEVICE_ID value for the ICP-201xx family.
pub const DEVICE_ID_VALUE: u8 = 0x63;

/// The lowest count of the 20-bit format.
pub const COUNT_MIN: i32 = -524_288;

/// The highest count of the 20-bit format.
pub const COUNT_MAX: i32 = 524_287;

/// The functional pressure range of the part, in pascals (table 1).
pub const PRESSURE_RANGE_PASCALS: (f32, f32) = (30_000.0, 110_000.0);

/// The operating temperature range of the part, in degrees Celsius (table 1).
pub const TEMPERATURE_RANGE_CELSIUS: (f32, f32) = (-40.0, 85.0);

/// The bytes of one FIFO packet: 3 pressure and 3 temperature.
pub const FIFO_BYTES_PER_PACKET: usize = 6;

// SPI command framing (section 4.2.4).
const CMD_READ: u8 = 0x3C;
const CMD_WRITE: u8 = 0x33;
// The byte of the frame after each access.
const FRAME_END: u8 = 0x00;

const REG_TRIM1_MSB: u8 = 0x05;
const REG_TRIM2_LSB: u8 = 0x06;
const REG_TRIM2_MSB: u8 = 0x07;
const REG_DEVICE_ID: u8 = 0x0C;
const REG_OTP_CFG1: u8 = 0xAC;
const REG_OTP_MR_LSB: u8 = 0xAD;
const REG_OTP_MR_MSB: u8 = 0xAE;
const REG_OTP_MRA_LSB: u8 = 0xAF;
const REG_OTP_MRA_MSB: u8 = 0xB0;
const REG_OTP_MRB_LSB: u8 = 0xB1;
const REG_OTP_MRB_MSB: u8 = 0xB2;
const REG_OTP_ADDR: u8 = 0xB5;
const REG_OTP_CMD: u8 = 0xB6;
const REG_OTP_RD_DATA: u8 = 0xB8;
const REG_OTP_STATUS: u8 = 0xB9;
const REG_OTP_DEBUG2: u8 = 0xBC;
const REG_MASTER_LOCK: u8 = 0xBE;
const REG_OTP_STATUS2: u8 = 0xBF;
const REG_MODE_SELECT: u8 = 0xC0;
const REG_INTERRUPT_MASK: u8 = 0xC2;
const REG_FIFO_CONFIG: u8 = 0xC3;
const REG_FIFO_FILL: u8 = 0xC4;
const REG_DEVICE_STATUS: u8 = 0xCD;
const REG_VERSION: u8 = 0xD3;
const REG_FIFO_BASE: u8 = 0xFA;

// A part of version B (0xB2) loads its trim by itself (section 6.5, step 3).
const VERSION_B2: u8 = 0xB2;

// MODE_SELECT: MEAS_CONFIG = mode 4, MEAS_MODE = continuous, POWER_MODE = active, pressure first.
const MODE_OP4_CONTINUOUS_ACTIVE: u8 = 0x8C;
const MODE_STANDBY: u8 = 0x00;
const MODE_POWER: u8 = 0x04;
const DEVICE_STATUS_MODE_SYNC: u8 = 0x01;

const FIFO_FLUSH: u8 = 0x80;
const FIFO_LEVEL_MASK: u8 = 0x1F;
const FIFO_MAX_PACKETS: u8 = 16;
const FIFO_CONFIG_VALUE: u8 = 0x00;
const INTERRUPT_MASK_ALL: u8 = 0xFF;

const MASTER_UNLOCK: u8 = 0x1F;
const MASTER_LOCKED: u8 = 0x00;
const OTP_ENABLE_WRITE_SWITCH: u8 = 0x03;
const OTP_DEBUG2_RESET: u8 = 0x80;
const OTP_STATUS_BUSY: u8 = 0x01;
const OTP_STATUS2_BOOT_DONE: u8 = 0x01;
const OTP_CMD_READ: u8 = 0x10;
const OTP_ADDR_OFFSET: u8 = 0xF8;
const OTP_ADDR_GAIN: u8 = 0xF9;
const OTP_ADDR_HFOSC: u8 = 0xFA;
// The redundant read of section 6.5, step 9, in write order.
const OTP_REDUNDANT_READ: [(u8, u8); 6] = [
    (REG_OTP_MRA_LSB, 0x04),
    (REG_OTP_MRA_MSB, 0x04),
    (REG_OTP_MRB_LSB, 0x21),
    (REG_OTP_MRB_MSB, 0x20),
    (REG_OTP_MR_LSB, 0x10),
    (REG_OTP_MR_MSB, 0x80),
];
const TRIM1_OFFSET_MASK: u8 = 0x3F;
const TRIM2_HFOSC_MASK: u8 = 0x7F;
const TRIM2_GAIN_MASK: u8 = 0x70;
const TRIM2_GAIN_SHIFT: u32 = 4;
const OTP_GAIN_MASK: u8 = 0x07;

// Waits.
const VERSION_MS: u32 = 10;
const MODE_SYNC_POLLS: u32 = 50;
const MODE_SYNC_POLL_MS: u32 = 1;
const STOP_MS: u32 = 2;
const OTP_POWER_MS: u32 = 4;
const OTP_STEP_US: u32 = 10;
const OTP_POLLS: u32 = 100;
const OTP_POLL_US: u32 = 1;
// Mode 4 makes a sample each 40 ms; the driver waits up to 100 ms for the first one.
const FIRST_SAMPLE_POLLS: u32 = 10;
const FIRST_SAMPLE_POLL_MS: u32 = 10;

// The 20-bit value in the low bits of an i32: shift it to the top and back to extend the sign.
const SIGN_SHIFT: u32 = 12;
const DATA_HIGH_MASK: u8 = 0x0F;
// The bits of the pressure and the temperature in the mask of a saturated packet.
const PRESSURE_CHANNEL: u8 = 0x01;
const TEMPERATURE_CHANNEL: u8 = 0x02;

const BUFFER_BYTES: usize = FIFO_MAX_PACKETS as usize * FIFO_BYTES_PER_PACKET;

/// A failure of the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The SPI device failed.
    Bus(E),
    /// DEVICE_ID holds this value, not [`DEVICE_ID_VALUE`].
    Identity(u8),
    /// DEVICE_STATUS did not report the synchronisation of the mode in its allowed time.
    ModeSyncTimeout,
    /// The OTP controller stayed busy.
    OtpTimeout,
    /// The FIFO held no sample after the start of the measurement.
    NotReady,
    /// A register did not hold the value that the driver wrote, when it read it back.
    ReadBack {
        /// The register address.
        register: u8,
        /// The value that the driver wrote.
        expected: u8,
        /// The value that the read gave.
        actual: u8,
    },
    /// A register no longer holds the value that `configure` wrote. [`Health::health`] gives it.
    ConfigurationLost {
        /// The register address.
        register: u8,
        /// The value that `configure` wrote.
        expected: u8,
        /// The value that the read gave.
        actual: u8,
    },
    /// A read or `health` ran before a `configure` that succeeded.
    NotConfigured,
    /// FIFO_LEVEL holds a reserved value above 16.
    FifoLevel(u8),
    /// A pressure or a temperature is outside the range of the part.
    OutOfRange,
    /// A count is at [`COUNT_MIN`] or [`COUNT_MAX`].
    Saturated {
        /// Bit 0 is the pressure, bit 1 is the temperature.
        channels: u8,
    },
}

impl<E> From<E> for Error<E> {
    fn from(e: E) -> Self {
        Self::Bus(e)
    }
}

/// ICP-20100 over a blocking `SpiDevice` (the device frames chip-select).
pub struct Icp201xx<SPI> {
    spi: SPI,
    configured: bool,
}

impl<SPI: SpiDevice> Icp201xx<SPI> {
    /// Wrap an owned `SpiDevice`. No bus traffic until a read or configure call.
    pub fn new(spi: SPI) -> Self {
        Self {
            spi,
            configured: false,
        }
    }

    /// Recover the underlying `SpiDevice`.
    pub fn release(self) -> SPI {
        self.spi
    }

    /// One command-framed read, then the frame end.
    fn read_regs(&mut self, reg: u8, out: &mut [u8]) -> Result<(), SPI::Error> {
        self.spi
            .transaction(&mut [Operation::Write(&[CMD_READ, reg]), Operation::Read(out)])?;
        self.frame_end()
    }

    fn read_reg(&mut self, reg: u8) -> Result<u8, SPI::Error> {
        let mut b = [0u8; 1];
        self.read_regs(reg, &mut b)?;
        Ok(b[0])
    }

    /// One command-framed write, then the frame end.
    fn write_reg(&mut self, reg: u8, val: u8) -> Result<(), SPI::Error> {
        self.spi.write(&[CMD_WRITE, reg, val])?;
        self.frame_end()
    }

    /// The one-byte frame after each access.
    fn frame_end(&mut self) -> Result<(), SPI::Error> {
        self.spi.write(&[FRAME_END])
    }

    /// Write `value` and read it back, before the next access.
    fn write_checked(&mut self, reg: u8, value: u8) -> Result<(), Error<SPI::Error>> {
        self.write_reg(reg, value)?;
        self.expect(reg, value)
    }

    /// Read `reg` and refuse a value other than `expected` with [`Error::ReadBack`].
    fn expect(&mut self, reg: u8, expected: u8) -> Result<(), Error<SPI::Error>> {
        let actual = self.read_reg(reg)?;
        if actual != expected {
            return Err(Error::ReadBack {
                register: reg,
                expected,
                actual,
            });
        }
        Ok(())
    }

    /// Read DEVICE_ID (expect [`DEVICE_ID_VALUE`]). The first read after a reset can be wrong, so
    /// the driver reads it two times and gives the second value.
    pub fn device_id(&mut self) -> Result<u8, Error<SPI::Error>> {
        let _ = self.read_reg(REG_DEVICE_ID)?;
        Ok(self.read_reg(REG_DEVICE_ID)?)
    }

    /// Wait for MODE_SYNC_STATUS: MODE_SELECT is not accessible until it is set (section 13.20).
    fn wait_mode_sync<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        for poll in 0..MODE_SYNC_POLLS {
            if poll > 0 {
                delay.delay_ms(MODE_SYNC_POLL_MS);
            }
            if self.read_reg(REG_DEVICE_STATUS)? & DEVICE_STATUS_MODE_SYNC != 0 {
                return Ok(());
            }
        }
        Err(Error::ModeSyncTimeout)
    }

    /// Wait for the synchronisation of the mode, then write MODE_SELECT.
    fn mode_select<D: DelayNs>(
        &mut self,
        mode: u8,
        delay: &mut D,
    ) -> Result<(), Error<SPI::Error>> {
        self.wait_mode_sync(delay)?;
        Ok(self.write_reg(REG_MODE_SELECT, mode)?)
    }

    /// Stop the measurement, flush the FIFO in standby, and mask each interrupt.
    fn stop<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        self.mode_select(MODE_STANDBY, delay)?;
        delay.delay_ms(STOP_MS);
        self.write_reg(REG_FIFO_FILL, FIFO_FLUSH)?;
        self.write_reg(REG_FIFO_CONFIG, FIFO_CONFIG_VALUE)?;
        Ok(self.write_reg(REG_INTERRUPT_MASK, INTERRUPT_MASK_ALL)?)
    }

    /// Read one OTP byte: write the address and the read command, wait while the OTP controller
    /// is busy, then read the data.
    fn read_otp<D: DelayNs>(&mut self, addr: u8, delay: &mut D) -> Result<u8, Error<SPI::Error>> {
        self.write_reg(REG_OTP_ADDR, addr)?;
        self.write_reg(REG_OTP_CMD, OTP_CMD_READ)?;
        for poll in 0..OTP_POLLS {
            if poll > 0 {
                delay.delay_us(OTP_POLL_US);
            }
            if self.read_reg(REG_OTP_STATUS)? & OTP_STATUS_BUSY == 0 {
                return Ok(self.read_reg(REG_OTP_RD_DATA)?);
            }
        }
        Err(Error::OtpTimeout)
    }

    /// Set the bits `set` in the field `mask` of a register, keep each other bit as read, and read
    /// the value back.
    fn update_checked(&mut self, reg: u8, mask: u8, set: u8) -> Result<(), Error<SPI::Error>> {
        let value = (self.read_reg(reg)? & !mask) | (set & mask);
        self.write_checked(reg, value)
    }

    /// The boot sequence of section 6.5, in its order: it loads the trim of a part of version A
    /// from the OTP into the TRIM registers. A part of version B, and a part that ran the sequence
    /// after its power-on, need nothing.
    fn boot_sequence<D: DelayNs>(
        &mut self,
        version: u8,
        delay: &mut D,
    ) -> Result<(), Error<SPI::Error>> {
        if version == VERSION_B2 || self.read_reg(REG_OTP_STATUS2)? & OTP_STATUS2_BOOT_DONE != 0 {
            return Ok(());
        }
        self.mode_select(MODE_POWER, delay)?;
        delay.delay_ms(OTP_POWER_MS);
        self.write_reg(REG_MASTER_LOCK, MASTER_UNLOCK)?;
        self.update_checked(
            REG_OTP_CFG1,
            OTP_ENABLE_WRITE_SWITCH,
            OTP_ENABLE_WRITE_SWITCH,
        )?;
        delay.delay_us(OTP_STEP_US);
        self.update_checked(REG_OTP_DEBUG2, OTP_DEBUG2_RESET, OTP_DEBUG2_RESET)?;
        delay.delay_us(OTP_STEP_US);
        self.update_checked(REG_OTP_DEBUG2, OTP_DEBUG2_RESET, 0)?;
        delay.delay_us(OTP_STEP_US);
        for (reg, value) in OTP_REDUNDANT_READ {
            self.write_reg(reg, value)?;
        }
        let offset = self.read_otp(OTP_ADDR_OFFSET, delay)?;
        let gain = self.read_otp(OTP_ADDR_GAIN, delay)?;
        let hfosc = self.read_otp(OTP_ADDR_HFOSC, delay)?;
        self.update_checked(REG_OTP_CFG1, OTP_ENABLE_WRITE_SWITCH, 0)?;
        delay.delay_us(OTP_STEP_US);
        self.update_checked(REG_TRIM1_MSB, TRIM1_OFFSET_MASK, offset)?;
        self.update_checked(
            REG_TRIM2_MSB,
            TRIM2_GAIN_MASK,
            (gain & OTP_GAIN_MASK) << TRIM2_GAIN_SHIFT,
        )?;
        self.update_checked(REG_TRIM2_LSB, TRIM2_HFOSC_MASK, hfosc)?;
        self.write_reg(REG_MASTER_LOCK, MASTER_LOCKED)?;
        self.mode_select(MODE_STANDBY, delay)?;
        self.update_checked(
            REG_OTP_STATUS2,
            OTP_STATUS2_BOOT_DONE,
            OTP_STATUS2_BOOT_DONE,
        )
    }

    /// Wait for the first sample after the start of mode 4 and discard it: with the FIR filter
    /// off, the first sample after a change of mode is not valid (section 6.3). The driver reads
    /// the packet out, and does not flush, because a flush during a measurement is not permitted.
    fn discard_first_sample<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        for _ in 0..FIRST_SAMPLE_POLLS {
            delay.delay_ms(FIRST_SAMPLE_POLL_MS);
            if self.read_reg(REG_FIFO_FILL)? & FIFO_LEVEL_MASK != 0 {
                let mut packet = [0u8; FIFO_BYTES_PER_PACKET];
                return Ok(self.read_regs(REG_FIFO_BASE, &mut packet)?);
            }
        }
        Err(Error::NotReady)
    }

    /// Read MODE_SELECT, FIFO_CONFIG and INTERRUPT_MASK, and give the first that differs from the
    /// configuration, as (register, expected, actual).
    fn first_difference(&mut self) -> Result<Option<(u8, u8, u8)>, SPI::Error> {
        for (register, expected) in [
            (REG_MODE_SELECT, MODE_OP4_CONTINUOUS_ACTIVE),
            (REG_FIFO_CONFIG, FIFO_CONFIG_VALUE),
            (REG_INTERRUPT_MASK, INTERRUPT_MASK_ALL),
        ] {
            let actual = self.read_reg(register)?;
            if actual != expected {
                return Ok(Some((register, expected, actual)));
            }
        }
        Ok(None)
    }

    /// Read the packets of the FIFO, and give their mean, or `None` when the FIFO is empty.
    ///
    /// It refuses a reserved FIFO level with [`Error::FifoLevel`], a pressure or a temperature
    /// outside the range of the part with [`Error::OutOfRange`], and a count at a limit of the
    /// format with [`Error::Saturated`]. A refused packet refuses the whole read; the packets are
    /// out of the FIFO.
    pub fn read_fifo(&mut self) -> Result<Option<Barometer>, Error<SPI::Error>> {
        if !self.configured {
            return Err(Error::NotConfigured);
        }
        let level = self.read_reg(REG_FIFO_FILL)? & FIFO_LEVEL_MASK;
        if level == 0 {
            return Ok(None);
        }
        if level > FIFO_MAX_PACKETS {
            return Err(Error::FifoLevel(level));
        }
        let mut buf = [0u8; BUFFER_BYTES];
        let bytes = usize::from(level).saturating_mul(FIFO_BYTES_PER_PACKET);
        let Some(data) = buf.get_mut(..bytes) else {
            return Err(Error::FifoLevel(level));
        };
        self.read_regs(REG_FIFO_BASE, data)?;
        mean_of_packets(data).map(Some)
    }
}

impl<SPI: SpiDevice> Sensor for Icp201xx<SPI> {
    type Error = Error<SPI::Error>;

    fn probe(&mut self) -> Result<u8, Self::Error> {
        self.device_id()
    }

    /// Check DEVICE_ID, stop the measurement, run the boot sequence when the part needs it, start
    /// mode 4 in continuous measurement, discard its first sample and read the configuration back.
    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.configured = false;
        let id = self.device_id()?;
        if id != DEVICE_ID_VALUE {
            return Err(Error::Identity(id));
        }
        let version = self.read_reg(REG_VERSION)?;
        delay.delay_ms(VERSION_MS);
        self.stop(delay)?;
        self.boot_sequence(version, delay)?;
        self.mode_select(MODE_OP4_CONTINUOUS_ACTIVE, delay)?;
        self.discard_first_sample(delay)?;
        self.wait_mode_sync(delay)?;
        if let Some((register, expected, actual)) = self.first_difference()? {
            return Err(Error::ReadBack {
                register,
                expected,
                actual,
            });
        }
        self.configured = true;
        Ok(())
    }
}

impl<SPI: SpiDevice> Health for Icp201xx<SPI> {
    type Error = Error<SPI::Error>;

    /// Read MODE_SELECT, FIFO_CONFIG and INTERRUPT_MASK, and compare each with the configuration
    /// (SPH-LIB-DEV-033). A reset of the part sets each to 0x00. The call writes nothing and does
    /// not wait.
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

/// The pressure and temperature counts of a packet, each 20 bits little-endian, sign-extended
/// from bit 19.
pub fn packet_counts(raw: &[u8; FIFO_BYTES_PER_PACKET]) -> [i32; 2] {
    let [p0, p1, p2, t0, t1, t2] = *raw;
    let extend20 = |lo: u8, mid: u8, hi: u8| -> i32 {
        let v = i32::from_le_bytes([lo, mid, hi & DATA_HIGH_MASK, 0]);
        (v << SIGN_SHIFT) >> SIGN_SHIFT
    };
    [extend20(p0, p1, p2), extend20(t0, t1, t2)]
}

/// Decode one packet to SI units (sections 6.7.1 and 6.7.2):
/// `P = (POUT / 2^17) * 40 kPa + 70 kPa`, `T = (TOUT / 2^18) * 65 °C + 25 °C`.
pub fn convert(raw: &[u8; FIFO_BYTES_PER_PACKET]) -> Barometer {
    let [press, temp] = packet_counts(raw);
    Barometer {
        pressure_pascals: ((press as f32) * 40.0 / 131_072.0 + 70.0) * 1000.0,
        sensor_temperature_celsius: (temp as f32) * 65.0 / 262_144.0 + 25.0,
    }
}

/// Give the mask of the channels at [`COUNT_MIN`] or [`COUNT_MAX`]: bit 0 is the pressure, bit 1
/// is the temperature.
pub fn saturated_channels_of(raw: &[u8; FIFO_BYTES_PER_PACKET]) -> u8 {
    saturated_channels(&packet_counts(raw), COUNT_MIN, COUNT_MAX)
}

/// True when a channel that is not in the saturation mask `channels` is outside the range of the
/// part.
fn range_fault(sample: &Barometer, channels: u8) -> bool {
    let (p_low, p_high) = PRESSURE_RANGE_PASCALS;
    let (t_low, t_high) = TEMPERATURE_RANGE_CELSIUS;
    let p = sample.pressure_pascals;
    let t = sample.sensor_temperature_celsius;
    let pressure_fault = channels & PRESSURE_CHANNEL == 0 && !(p >= p_low && p <= p_high);
    let temperature_fault = channels & TEMPERATURE_CHANNEL == 0 && !(t >= t_low && t <= t_high);
    pressure_fault || temperature_fault
}

/// Check and decode one packet: a channel that is not saturated and is outside the range of the
/// part, then a saturated channel.
pub fn check_packet<E>(raw: &[u8; FIFO_BYTES_PER_PACKET]) -> Result<Barometer, Error<E>> {
    mean_of_packets(raw)
}

/// Check each packet of `data` and give their mean. A packet with a range fault refuses the read
/// with [`Error::OutOfRange`]. Otherwise a saturated channel in any packet refuses it with
/// [`Error::Saturated`], with the channels of each packet.
fn mean_of_packets<E>(data: &[u8]) -> Result<Barometer, Error<E>> {
    let mut pressure = 0.0;
    let mut temperature = 0.0;
    let mut count = 0.0;
    let mut saturated = 0u8;
    for chunk in data.chunks_exact(FIFO_BYTES_PER_PACKET) {
        let Ok(raw) = <&[u8; FIFO_BYTES_PER_PACKET]>::try_from(chunk) else {
            continue;
        };
        let channels = saturated_channels_of(raw);
        let sample = convert(raw);
        if range_fault(&sample, channels) {
            return Err(Error::OutOfRange);
        }
        saturated |= channels;
        pressure += sample.pressure_pascals;
        temperature += sample.sensor_temperature_celsius;
        count += 1.0;
    }
    if saturated != 0 {
        return Err(Error::Saturated {
            channels: saturated,
        });
    }
    if count == 0.0 {
        return Err(Error::OutOfRange);
    }
    Ok(Barometer {
        pressure_pascals: pressure / count,
        sensor_temperature_celsius: temperature / count,
    })
}

#[cfg(kani)]
mod proofs;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
