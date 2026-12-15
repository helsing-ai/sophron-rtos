// @relation(SPH-LIB-DEV-030, SPH-LIB-DEV-042, SPH-LIB-DEV-043, SPH-LIB-DEV-044, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-035, SPH-LIB-DEV-037, SPH-LIB-DEV-014, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The MCP2518FD CAN FD controller on an `embedded-hal` `SpiDevice` (SPH-LIB-DEV-030).
//!
//! The task that owns the chip owns the SPI device, the interrupt pin and the time. The driver
//! holds no time: each wait comes from a blocking [`DelayNs`] that the caller gives, and each poll
//! of a status ends after a fixed number of reads with [`Error::Timeout`].
//!
//! The driver sets up one transmit FIFO (FIFO 2), the transmit event FIFO of the same depth, and
//! one receive FIFO (FIFO 1) that filter 0 fills. The caller gives the system clock, the nominal
//! and the data bit timing, the depth and the payload of each FIFO, and the [`Filter`] in a
//! [`Config`].
//!
//! The encode and decode of the SPI instruction header ([`regs::instruction`]), of the message
//! objects ([`encode_object`], [`decode_object`]) and of the bit timing ([`BitTiming`]) are pure
//! functions with no bus.
//!
//! # Identity, read-back and health
//!
//! After RESET, [`Mcp2518fd::start`] compares OSC and C1CON with their reset values, and refuses a
//! device that does not hold them with [`Error::Identity`]. It then reads DEVID (data sheet
//! register 3-6) and keeps the device ID and the revision for [`Mcp2518fd::device_id`]. The data
//! sheet gives no DEVID value, so the driver refuses no ID: the reset values identify the part, and
//! do not tell the MCP2518FD from the MCP2517FD. After the configuration, `start` reads back each
//! register of [`Plan::written`] and refuses a difference with [`Error::Readback`]. [`Mcp2518fd::health`] reads the same registers again, then ECCSTAT,
//! writes nothing and does not wait.
//!
//! # RAM ECC
//!
//! The bring-up turns on the RAM ECC with SECIE and DEDIE before it clears the RAM
//! (SPH-LIB-DEV-044). The health check reports a double-bit error and a single-bit error with
//! [`Error::Ram`] and the address of the word, because the single-error correction does not work in
//! all cases (errata DS80000789F, item 2). The flags stay set until
//! [`Mcp2518fd::clear_ram_errors`]. ECCIE of C1INT stays off, so a RAM error does not hold the
//! interrupt line: the owning task finds it with the health check.
//!
//! # Worst-case wait
//!
//! Each figure is the sum of the waits that the call asks of the [`DelayNs`]. The SPI transfers
//! add to it at the clock of the SPI device.
//!
//! - [`Mcp2518fd::start`] and [`Mcp2518fd::recover`]: 2012 ms ([`START_WORST_CASE_MS`]). This is
//!   the reset, plus 9 waits of 1 ms in the oscillator poll, plus 100 waits of 10 ms in the poll
//!   for Normal CAN FD mode. With a controller that answers at the first read, the waits are
//!   23 ms.
//! - [`Mcp2518fd::reset`]: 1003 ms ([`RESET_WORST_CASE_MS`]): 100 waits of 10 ms in the poll for
//!   Configuration mode, then 3 ms after RESET.
//! - [`Mcp2518fd::stop`] and [`Mcp2518fd::enter_mode`]: 1000 ms ([`MODE_WORST_CASE_MS`]), 100 waits
//!   of 10 ms.
//! - [`Mcp2518fd::transmit`]: 2012 ms when the controller is not in Normal CAN FD mode, because the
//!   call runs `recover`. Else 0.1 ms ([`FIFO_RESET_WORST_CASE_US`]), the poll for the clear of
//!   FRESET after the reset of a full transmit FIFO.
//! - [`Mcp2518fd::receive`], [`Mcp2518fd::health`], [`Mcp2518fd::service_interrupt`],
//!   [`Mcp2518fd::bus_status`] and [`Mcp2518fd::dump`]: 0 ms. They do not wait.
//!   `service_interrupt` makes at most [`TEF_DRAIN_LIMIT`] increments of the transmit event FIFO.
//!
//! Each register read is one 4-byte burst, and each message object is one burst, so the bytes of a
//! value come from one state of the controller.
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes these registers, each R/W, S/HC or HS/C in its register description of the
//! data sheet DS20006027, and the message RAM from 0x400 to 0xBFF:
//!
//! | Register | Address | Values |
//! | --- | --- | --- |
//! | C1CON | 0x000 | `C1CON_CONFIGURED`, and the REQOP field of a mode request |
//! | C1NBTCFG, C1DBTCFG, C1TDC | 0x004 to 0x00C | The bit timing of the [`Config`] |
//! | C1INT | 0x01C | `C1INT_INIT`; then a 0 in each HS/C flag to clear it, bytes 0 and 1 only |
//! | C1BDIAG0, C1BDIAG1 | 0x038, 0x03C | 0 |
//! | C1TEFCON | 0x040 | The transmit event FIFO, with UINC |
//! | C1FIFOCON1, C1FIFOCON2 | 0x05C, 0x068 | The FIFOs, with UINC, TXREQ and FRESET |
//! | C1FLTCON0, C1FLTOBJ0, C1MASK0 | 0x1D0, 0x1F0, 0x1F4 | Filter 0 into FIFO 1 |
//! | IOCON | 0xE07 | Byte 3: INTOD, PM1, PM0 |
//! | CRC | 0xE0A | Byte 2: 0, which clears CRCERRIF and FERRIF |
//! | ECCCON | 0xE0C | ECCEN, SECIE, DEDIE |
//! | ECCSTAT | 0xE10 | Byte 0: 0, which clears DEDIF and SECIF |
//!
//! Each bit that a register description marks as unimplemented is written as 0. The flags of a
//! C1INT clear hold 1 only in the implemented flags, so the write puts 0 in the unimplemented bits
//! 7 to 5.
//!
//! # SPI
//!
//! Each register and RAM read uses READ_CRC (SPH-LIB-DEV-043). A read whose CRC does not match is
//! read again one time, because a READ can give wrong data from a glitch on SDO (errata
//! DS80000789F, item 1). A second mismatch gives [`Error::ReadCrc`]. A write of one byte uses
//! WRITE_SAFE, and a longer write uses WRITE_CRC. After each write the driver reads the CRC
//! register: a CRC mismatch or a short instruction gives [`Error::WriteCrc`]. The CRC is
//! [`regs::crc16`]. One read path and one write path hold the CRC; no access goes around them.
//!
//! The SPI device must use SPI mode 0 or 3, and a clock of at most 0.85 times half the system
//! clock: 17 MHz from a 40 MHz crystal. A faster clock can write bad data to the RAM while the bus
//! is busy (errata DS80000789F, item 4).

use embedded_hal::delay::DelayNs;
use embedded_hal::spi::{Operation, SpiDevice};

use crate::health::Health;

mod frame;
pub mod regs;
mod timing;

pub use frame::{
    decode_object, dlc_of, encode_object, length_of, word_bytes, Format, Frame, Id, FD_LENGTHS,
    HEADER_BYTES, MAX_CLASSIC_DATA, MAX_DATA, MAX_EXTENDED_ID, MAX_OBJECT_BYTES, MAX_STANDARD_ID,
};
pub use timing::BitTiming;

use regs::*;

/// The wait after RESET. The oscillator is stable within 3 ms of a reset (data sheet table 7-3).
pub const RESET_WAIT_MS: u32 = 3;
/// The most reads of OSC before the oscillator check fails.
pub const OSC_POLLS: u32 = 10;
/// The wait between two reads of OSC.
pub const OSC_POLL_MS: u32 = 1;
/// The most reads of C1CON before a change of mode fails.
pub const MODE_POLLS: u32 = 100;
/// The wait before each read of C1CON in a change of mode.
pub const MODE_POLL_MS: u32 = 10;
/// The most reads of C1FIFOCON2 after the reset of a full transmit FIFO, before the poll for the
/// clear of FRESET fails.
pub const FIFO_RESET_POLLS: u32 = 11;
/// The wait between two reads of C1FIFOCON2 in the poll for the clear of FRESET.
pub const FIFO_RESET_POLL_US: u32 = 10;
/// The most time that the reset of a full transmit FIFO waits, in microseconds.
pub const FIFO_RESET_WORST_CASE_US: u32 = (FIFO_RESET_POLLS - 1) * FIFO_RESET_POLL_US;
/// The most READ_CRC transfers of one read: the first read and one read again (errata item 1).
pub const READ_CRC_ATTEMPTS: u32 = 2;
/// The most increments of the transmit event FIFO in one service call: the deepest FIFO.
pub const TEF_DRAIN_LIMIT: u32 = 32;
/// The most time that [`Mcp2518fd::enter_mode`] and [`Mcp2518fd::stop`] wait, in ms.
pub const MODE_WORST_CASE_MS: u32 = MODE_POLLS * MODE_POLL_MS;
/// The most time that [`Mcp2518fd::reset`] waits, in ms: the change to Configuration mode and the
/// wait after RESET.
pub const RESET_WORST_CASE_MS: u32 = MODE_WORST_CASE_MS + RESET_WAIT_MS;
/// The most time that [`Mcp2518fd::start`] and [`Mcp2518fd::recover`] wait, in ms: the reset, the
/// waits between the reads of OSC, and the waits of the change to Normal CAN FD mode.
pub const START_WORST_CASE_MS: u32 =
    RESET_WORST_CASE_MS + (OSC_POLLS - 1) * OSC_POLL_MS + MODE_WORST_CASE_MS;
/// The bytes of one write when the RAM is cleared.
const RAM_CLEAR_BLOCK: usize = 64;

/// The operation mode of the controller: C1CON.OPMOD and C1CON.REQOP (register 3-7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Mode {
    /// Normal CAN FD mode: CAN FD and classic frames.
    NormalFd,
    /// Sleep mode.
    Sleep,
    /// Internal loopback mode.
    InternalLoopback,
    /// Listen-only mode.
    ListenOnly,
    /// Configuration mode.
    Configuration,
    /// External loopback mode.
    ExternalLoopback,
    /// Normal CAN 2.0 mode.
    Normal20,
    /// Restricted operation mode.
    Restricted,
}

impl Mode {
    /// Gives the mode of the three bits of OPMOD or REQOP. Bits above bit 2 are ignored.
    pub fn from_bits(bits: u32) -> Mode {
        match bits & 0x7 {
            0 => Mode::NormalFd,
            1 => Mode::Sleep,
            2 => Mode::InternalLoopback,
            3 => Mode::ListenOnly,
            4 => Mode::Configuration,
            5 => Mode::ExternalLoopback,
            6 => Mode::Normal20,
            _ => Mode::Restricted,
        }
    }

    /// Gives the three bits of the mode.
    pub fn bits(self) -> u32 {
        match self {
            Mode::NormalFd => 0,
            Mode::Sleep => 1,
            Mode::InternalLoopback => 2,
            Mode::ListenOnly => 3,
            Mode::Configuration => 4,
            Mode::ExternalLoopback => 5,
            Mode::Normal20 => 6,
            Mode::Restricted => 7,
        }
    }

    /// Gives the mode that a value of C1CON reports in OPMOD.
    pub fn of_c1con(c1con: u32) -> Mode {
        Mode::from_bits((c1con & C1CON_OPMOD_MASK) >> C1CON_OPMOD_SHIFT)
    }
}

/// The payload of each object of a FIFO: FIFOCON.PLSIZE (register 3-29).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Payload {
    /// 8 data bytes.
    Bytes8,
    /// 12 data bytes.
    Bytes12,
    /// 16 data bytes.
    Bytes16,
    /// 20 data bytes.
    Bytes20,
    /// 24 data bytes.
    Bytes24,
    /// 32 data bytes.
    Bytes32,
    /// 48 data bytes.
    Bytes48,
    /// 64 data bytes.
    Bytes64,
}

impl Payload {
    /// Gives the data bytes of one object.
    pub fn bytes(self) -> usize {
        match self {
            Payload::Bytes8 => 8,
            Payload::Bytes12 => 12,
            Payload::Bytes16 => 16,
            Payload::Bytes20 => 20,
            Payload::Bytes24 => 24,
            Payload::Bytes32 => 32,
            Payload::Bytes48 => 48,
            Payload::Bytes64 => 64,
        }
    }

    /// Gives the value of the PLSIZE field.
    pub fn code(self) -> u32 {
        match self {
            Payload::Bytes8 => 0,
            Payload::Bytes12 => 1,
            Payload::Bytes16 => 2,
            Payload::Bytes20 => 3,
            Payload::Bytes24 => 4,
            Payload::Bytes32 => 5,
            Payload::Bytes48 => 6,
            Payload::Bytes64 => 7,
        }
    }
}

/// The depth and the payload of one FIFO.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fifo {
    /// The number of message objects, from 1 to 32.
    pub depth: u8,
    /// The data bytes of each object.
    pub payload: Payload,
}

/// The frames that filter 0 puts into the receive FIFO. The filter compares no identifier bit, so
/// each frame of the chosen kind matches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Filter {
    /// Each frame: MASK.MIDE = 0 matches standard and extended frames.
    #[default]
    All,
    /// Only frames with a standard identifier: MIDE = 1 and FLTOBJ.EXIDE = 0.
    Standard,
    /// Only frames with an extended identifier: MIDE = 1 and FLTOBJ.EXIDE = 1.
    Extended,
}

impl Filter {
    /// Gives the values of C1FLTOBJ0 and C1MASK0 (data sheet registers 3-33 and 3-34).
    pub fn registers(self) -> (u32, u32) {
        match self {
            Filter::All => (0, 0),
            Filter::Standard => (0, MASK_MIDE),
            Filter::Extended => (FLTOBJ_EXIDE, MASK_MIDE),
        }
    }
}

/// The configuration of the controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// The system clock of the controller in Hz: the crystal, or the crystal times 10 with the PLL.
    /// The driver uses it to find the data bit rate for the transmitter delay compensation.
    pub clock_hz: u32,
    /// The nominal bit timing, for the arbitration phase and for classic frames.
    pub nominal: BitTiming,
    /// The data bit timing, for the data phase of a CAN FD frame with bit rate switching.
    pub data: BitTiming,
    /// The transmit FIFO. The transmit event FIFO has the same depth.
    pub tx: Fifo,
    /// The receive FIFO.
    pub rx: Fifo,
    /// The frames that the receive FIFO takes.
    pub filter: Filter,
}

/// An error in a [`Config`], found before any bus traffic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// A bit timing does not fit its register.
    Timing,
    /// A FIFO depth is outside 1 to 32, or the objects do not fit the 2 KiB of RAM.
    Layout,
}

/// The register values that a [`Config`] gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct Plan {
    /// C1NBTCFG.
    pub nbtcfg: u32,
    /// C1DBTCFG.
    pub dbtcfg: u32,
    /// C1TDC.
    pub tdc: u32,
    /// C1TEFCON.
    pub tefcon: u32,
    /// C1FIFOCON2, the transmit FIFO.
    pub tx_fifocon: u32,
    /// C1FIFOCON1, the receive FIFO.
    pub rx_fifocon: u32,
    /// C1FLTOBJ0.
    pub fltobj: u32,
    /// C1MASK0.
    pub mask: u32,
}

/// The bytes of the RAM.
const RAM_BYTES: usize = 2048;
/// The 40 MHz system clock of the presets: a 40 MHz crystal without the PLL.
pub const CLOCK_40MHZ: u32 = 40_000_000;
/// The data bit rate in bit/s at and below which the transmitter delay compensation is off.
pub const TDC_MIN_BIT_RATE: u32 = 1_000_000;
/// The bytes of one transmit event object without a time stamp.
const TEF_OBJECT_BYTES: usize = 8;
/// The deepest FIFO.
const MAX_DEPTH: u8 = 32;

impl Config {
    /// Gives the configuration of the C++ driver: a 40 MHz system clock, the preset for `kbit_s` as
    /// both the nominal and the data bit timing, a transmit FIFO of 7 objects and a receive FIFO of
    /// 32 objects, each with 8 data bytes. Gives `None` for a bit rate that has no preset.
    pub fn classic_40mhz(kbit_s: u32) -> Option<Config> {
        let timing = BitTiming::preset_40mhz(kbit_s)?;
        Some(Config {
            clock_hz: CLOCK_40MHZ,
            nominal: timing,
            data: timing,
            tx: Fifo {
                depth: 7,
                payload: Payload::Bytes8,
            },
            rx: Fifo {
                depth: 32,
                payload: Payload::Bytes8,
            },
            filter: Filter::All,
        })
    }

    /// Gives the register values of the configuration, or the first error in it.
    pub fn plan(&self) -> Result<Plan, ConfigError> {
        let nbtcfg = self.nominal.nbtcfg().ok_or(ConfigError::Timing)?;
        let dbtcfg = self.data.dbtcfg().ok_or(ConfigError::Timing)?;
        let tdc = self.tdc()?;
        let (fltobj, mask) = self.filter.registers();
        let tx_size = fsize(self.tx.depth)?;
        let rx_size = fsize(self.rx.depth)?;
        if self.ram_bytes() > RAM_BYTES {
            return Err(ConfigError::Layout);
        }
        Ok(Plan {
            nbtcfg,
            dbtcfg,
            tdc,
            tefcon: (tx_size << FIFOCON_FSIZE_SHIFT) | TEFCON_TEFNEIE,
            tx_fifocon: (self.tx.payload.code() << FIFOCON_PLSIZE_SHIFT)
                | (tx_size << FIFOCON_FSIZE_SHIFT)
                | FIFOCON_TXEN,
            rx_fifocon: (self.rx.payload.code() << FIFOCON_PLSIZE_SHIFT)
                | (rx_size << FIFOCON_FSIZE_SHIFT)
                | FIFOCON_TFNRFNIE,
            fltobj,
            mask,
        })
    }

    /// Gives the value of C1TDC. Above a data bit rate of [`TDC_MIN_BIT_RATE`] the transmitter
    /// delay compensation is automatic, its reset mode, and TDCO is the prescaler times segment 1
    /// of the data timing, in system clocks: the secondary sample point then sits at the sample
    /// point of the data bit, after the measured delay. The Linux driver `mcp251xfd` uses the same
    /// offset. At [`TDC_MIN_BIT_RATE`] and below the compensation is off (data sheet register
    /// 3-10). Gives [`ConfigError::Timing`] for a zero clock and for a TDCO above 63.
    fn tdc(&self) -> Result<u32, ConfigError> {
        if self.clock_hz == 0 {
            return Err(ConfigError::Timing);
        }
        let bit_rate = self
            .data
            .bit_rate(self.clock_hz)
            .ok_or(ConfigError::Timing)?;
        if bit_rate <= TDC_MIN_BIT_RATE {
            return Ok(0);
        }
        let offset = self
            .data
            .prescaler
            .checked_mul(self.data.segment1)
            .ok_or(ConfigError::Timing)?;
        if offset > TDC_TDCO_MAX {
            return Err(ConfigError::Timing);
        }
        Ok(TDC_TDCMOD_AUTO | (offset << TDC_TDCO_SHIFT))
    }

    /// Gives the RAM bytes of the objects: the transmit event FIFO, then the transmit FIFO, then
    /// the receive FIFO (data sheet section 3.3).
    pub fn ram_bytes(&self) -> usize {
        let tx_depth = usize::from(self.tx.depth);
        let rx_depth = usize::from(self.rx.depth);
        let tef = tx_depth.saturating_mul(TEF_OBJECT_BYTES);
        let tx = tx_depth.saturating_mul(HEADER_BYTES.saturating_add(self.tx.payload.bytes()));
        let rx = rx_depth.saturating_mul(HEADER_BYTES.saturating_add(self.rx.payload.bytes()));
        tef.saturating_add(tx).saturating_add(rx)
    }
}

/// Gives the FSIZE field of a depth from 1 to 32.
fn fsize(depth: u8) -> Result<u32, ConfigError> {
    if depth > MAX_DEPTH {
        return Err(ConfigError::Layout);
    }
    let size = depth.checked_sub(1).ok_or(ConfigError::Layout)?;
    Ok(u32::from(size))
}

/// The status that a wait polls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// OSC.OSCRDY after the reset.
    Oscillator,
    /// C1CON.OPMOD after a request of a mode.
    Mode(Mode),
    /// The transmit event FIFO did not become empty.
    TransmitEvents,
    /// FRESET of the transmit FIFO did not clear after its reset.
    FifoReset,
}

/// An error of the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The SPI device gave an error.
    Spi(E),
    /// The configuration is not valid.
    Config(ConfigError),
    /// A status did not arrive within its number of reads.
    Timeout(Wait),
    /// The controller is not in the mode that the driver expects.
    Mode {
        /// The mode that the driver expects.
        expected: Mode,
        /// The mode that C1CON.OPMOD reports.
        actual: Mode,
    },
    /// The device does not hold the reset values of an MCP2518FD after RESET: a different part, no
    /// part, or a bus fault.
    Identity {
        /// The address of the register that differs.
        register: u16,
        /// The reset value of the compared bits.
        expected: u32,
        /// The compared bits that the device gives.
        actual: u32,
    },
    /// A register read back after the configuration differs from the value that the driver wrote.
    Readback {
        /// The address of the register.
        register: u16,
        /// The compared bits that the driver wrote.
        expected: u32,
        /// The compared bits that the register holds.
        actual: u32,
    },
    /// A register no longer holds the value that the bring-up wrote, for example after a reset of
    /// the controller.
    ConfigurationLost {
        /// The address of the register.
        register: u16,
        /// The compared bits that the bring-up wrote.
        expected: u32,
        /// The compared bits that the register holds.
        actual: u32,
    },
    /// The health check ran before a bring-up that ended its read-back, or after a reset.
    NotConfigured,
    /// The controller was not in Normal CAN FD mode at a transmission. The driver ran the bring-up
    /// again, and did not send the frame.
    Offline(Mode),
    /// The transmit FIFO stayed full after its reset.
    Full,
    /// The frame has more data bytes than the payload of the transmit FIFO.
    TooLong,
    /// A FIFO user address points outside the RAM.
    Address(u32),
    /// A received object holds more data than the payload of the receive FIFO.
    Object,
    /// The CRC of a READ_CRC did not match, at each of [`READ_CRC_ATTEMPTS`] reads.
    ReadCrc {
        /// The address of the read.
        address: u16,
    },
    /// The device reported a CRC mismatch or a short instruction after a write: CRCERRIF or FERRIF
    /// of the CRC register. A WRITE_CRC writes each byte before the device checks the CRC, so the
    /// register or the RAM can hold wrong data.
    WriteCrc {
        /// The address of the write.
        address: u16,
        /// The flags of the CRC register: [`CRC_CRCERRIF`] and [`CRC_FERRIF`].
        flags: u32,
    },
    /// A transfer length that the length field of a CRC instruction cannot hold, or a RAM transfer
    /// that is not whole words.
    Length(usize),
    /// The RAM ECC found an error in a RAM word: a double-bit error, or a single-bit error, whose
    /// correction does not work in all cases (errata item 2). The word can hold wrong data.
    Ram {
        /// ERRADDR: the address of the last RAM word with an error.
        address: u16,
        /// The flags of ECCSTAT: [`ECCSTAT_DEDIF`] and [`ECCSTAT_SECIF`].
        flags: u32,
    },
}

/// The error state of the controller (data sheet register 3-20).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorState {
    /// The controller is in Configuration mode and not on the bus. TXBO reads 1 in this mode, so
    /// the error flags do not tell the state.
    Configuration,
    /// Each error counter is 127 or less.
    Active,
    /// An error counter is above 127.
    Passive,
    /// The transmitter is off the bus.
    BusOff,
}

/// The operation mode, and the error counters and the error flags of C1TREC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusStatus {
    /// OPMOD of C1CON.
    pub mode: Mode,
    /// TEC: the transmit error counter.
    pub transmit_errors: u8,
    /// REC: the receive error counter.
    pub receive_errors: u8,
    /// EWARN: the transmitter or the receiver is in the error warning state.
    pub warning: bool,
    /// TXWARN: the transmitter is in the error warning state.
    pub transmit_warning: bool,
    /// RXWARN: the receiver is in the error warning state.
    pub receive_warning: bool,
    /// TXBP: the transmitter is error passive.
    pub transmit_passive: bool,
    /// RXBP: the receiver is error passive.
    pub receive_passive: bool,
    /// TEC is 255.
    pub bus_off: bool,
    /// TXBO: the transmitter is in the bus-off state. TXBO is also 1 in Configuration mode, where
    /// the controller is not on the bus.
    pub transmit_bus_off: bool,
}

impl BusStatus {
    /// Gives the status that a value of C1CON and a value of C1TREC hold.
    pub fn from_registers(c1con: u32, trec: u32) -> BusStatus {
        let [receive_errors, transmit_errors, _, _] = trec.to_le_bytes();
        BusStatus {
            mode: Mode::of_c1con(c1con),
            transmit_errors,
            receive_errors,
            warning: trec & C1TREC_EWARN != 0,
            transmit_warning: trec & C1TREC_TXWARN != 0,
            receive_warning: trec & C1TREC_RXWARN != 0,
            transmit_passive: trec & C1TREC_TXBP != 0,
            receive_passive: trec & C1TREC_RXBP != 0,
            bus_off: transmit_errors == u8::MAX,
            transmit_bus_off: trec & C1TREC_TXBO != 0,
        }
    }

    /// Gives the error state: Configuration in Configuration mode, else bus-off when TEC is 255 or
    /// TXBO is 1, then error passive, then error active.
    pub fn state(&self) -> ErrorState {
        if self.mode == Mode::Configuration {
            return ErrorState::Configuration;
        }
        if self.bus_off || self.transmit_bus_off {
            return ErrorState::BusOff;
        }
        if self.transmit_passive || self.receive_passive {
            return ErrorState::Passive;
        }
        ErrorState::Active
    }
}

/// The device ID and the silicon revision of DEVID (data sheet register 3-6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceId {
    /// ID, bits 7:4.
    pub id: u8,
    /// REV, bits 3:0.
    pub revision: u8,
}

impl DeviceId {
    /// Gives the device ID and the revision of a value of DEVID. Bits above bit 7 are ignored.
    pub fn from_devid(devid: u32) -> DeviceId {
        let [low, _, _, _] = devid.to_le_bytes();
        DeviceId {
            id: low >> 4,
            revision: low & 0x0F,
        }
    }
}

/// A copy of the registers that tell the state of the controller, for a diagnostic line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RegisterDump {
    /// C1CON.
    pub c1con: u32,
    /// C1INT.
    pub c1int: u32,
    /// C1TREC.
    pub c1trec: u32,
    /// C1FIFOCON1, the receive FIFO.
    pub rx_fifocon: u32,
    /// C1FIFOSTA1.
    pub rx_fifosta: u32,
    /// C1FIFOCON2, the transmit FIFO.
    pub tx_fifocon: u32,
    /// C1FIFOSTA2.
    pub tx_fifosta: u32,
}

/// Gives the RAM address of a FIFO user address, when an object of `bytes` bytes at it fits the
/// RAM. The user address is an offset from the base of the RAM (register 3-31).
pub fn object_address(user_address: u32, bytes: usize) -> Option<u16> {
    let offset = u16::try_from(user_address & u32::from(ADDRESS_MAX)).ok()?;
    let address = RAM_BASE.checked_add(offset)?;
    let end = usize::from(address).checked_add(bytes)?;
    if end > usize::from(RAM_END) {
        return None;
    }
    Some(address)
}

/// One register that the bring-up writes, with the bits that the read-back and the health check
/// compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Written {
    /// The address of the register.
    pub register: u16,
    /// The value of the compared bits.
    pub value: u32,
    /// The compared bits. A bit that the controller changes by itself is 0.
    pub mask: u32,
}

impl Written {
    /// The entry of `register`, with `value` the value of the compared bits in `mask`.
    const fn of(register: u16, value: u32, mask: u32) -> Self {
        Self {
            register,
            value,
            mask,
        }
    }
}

/// The number of registers that the read-back compares.
pub const WRITTEN_REGISTERS: usize = 12;

impl Plan {
    /// Gives each register that the bring-up writes and that the read-back compares, in the
    /// order of the writes. The list leaves out C1TDC, because the data sheet facts for the read
    /// value of TDCV are not known, and the RAM, C1BDIAG0 and C1BDIAG1, which the controller
    /// changes. Of IOCON it compares byte 3, the byte that the bring-up writes: the GPIO bits of
    /// byte 2 follow the pins.
    pub fn written(&self) -> [Written; WRITTEN_REGISTERS] {
        let full = u32::MAX;
        [
            Written::of(C1CON, C1CON_CONFIGURED & C1CON_CONTROL, C1CON_CONTROL),
            Written::of(IOCON, IOCON_CONFIGURED, IOCON_BYTE3_MASK),
            Written::of(C1NBTCFG, self.nbtcfg, full),
            Written::of(C1DBTCFG, self.dbtcfg, full),
            Written::of(C1TEFCON, self.tefcon & FIFOCON_CONTROL, FIFOCON_CONTROL),
            Written::of(
                C1FIFOCON2,
                self.tx_fifocon & FIFOCON_CONTROL,
                FIFOCON_CONTROL,
            ),
            Written::of(
                C1FIFOCON1,
                self.rx_fifocon & FIFOCON_CONTROL,
                FIFOCON_CONTROL,
            ),
            Written::of(C1FLTOBJ0, self.fltobj, full),
            Written::of(C1MASK0, self.mask, full),
            Written::of(C1FLTCON0, FLTCON0_FLTEN0 | FLTCON0_FIFO1, full),
            Written::of(ECCCON, ECCCON_CONFIGURED, full),
            Written::of(C1INT, C1INT_INIT, C1INT_ENABLES),
        ]
    }
}

/// The MCP2518FD on one SPI device.
pub struct Mcp2518fd<SPI> {
    spi: SPI,
    config: Config,
    /// The register values of the last bring-up that ended its read-back. `None` before it and
    /// after a reset.
    configured: Option<Plan>,
    /// The mode of the last mode request, or Configuration mode after a reset.
    requested: Mode,
    /// The DEVID of the last identity check that passed.
    device_id: Option<DeviceId>,
}

impl<SPI: SpiDevice> Mcp2518fd<SPI> {
    /// Takes the SPI device and the configuration. No bus traffic happens until a call.
    pub fn new(spi: SPI, config: Config) -> Self {
        Self {
            spi,
            config,
            configured: None,
            requested: Mode::Configuration,
            device_id: None,
        }
    }

    /// Gives the device ID and the revision that the last identity check read, or `None` before
    /// it. The driver keeps them for the record and does not compare the ID, because the data
    /// sheet gives no ID value.
    pub fn device_id(&self) -> Option<DeviceId> {
        self.device_id
    }

    /// Gives back the SPI device.
    pub fn release(self) -> SPI {
        self.spi
    }

    /// Gives the configuration.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Runs the whole bring-up: reset, the check of the oscillator and of Configuration mode, the
    /// configuration, and Normal CAN FD mode. The configuration is checked before the first
    /// transfer.
    pub fn start<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        let plan = self.config.plan().map_err(Error::Config)?;
        self.reset(delay)?;
        self.check_oscillator(delay)?;
        self.check_identity()?;
        self.configure(&plan)?;
        self.enter_mode(Mode::NormalFd, delay)
    }

    /// Requests Configuration mode and waits for it, as [`Mcp2518fd::enter_mode`] does. The
    /// controller leaves the bus.
    pub fn stop<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        self.enter_mode(Mode::Configuration, delay)
    }

    /// Reads the operation mode one time, and gives [`Error::Mode`] when it is not `expected`. The
    /// device enters Configuration mode at the end of RESET (data sheet section 4.1.1), so a check
    /// after the reset needs no wait.
    pub fn check_mode(&mut self, expected: Mode) -> Result<(), Error<SPI::Error>> {
        let actual = self.mode()?;
        if actual != expected {
            return Err(Error::Mode { expected, actual });
        }
        Ok(())
    }

    /// Requests Configuration mode and waits for it, as [`Mcp2518fd::enter_mode`] does, then sends
    /// RESET and waits for the oscillator to start. RESET goes only after the controller reports
    /// Configuration mode (data sheet section 4.1.1). The device loses its configuration, so
    /// [`Mcp2518fd::health`] gives [`Error::NotConfigured`] until the next bring-up.
    pub fn reset<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        self.configured = None;
        self.enter_mode(Mode::Configuration, delay)?;
        self.spi
            .write(&instruction(CMD_RESET, 0))
            .map_err(Error::Spi)?;
        delay.delay_ms(RESET_WAIT_MS);
        Ok(())
    }

    /// Polls OSC until OSCRDY is 1, with at most [`OSC_POLLS`] reads.
    pub fn check_oscillator<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        for poll in 0..OSC_POLLS {
            if poll > 0 {
                delay.delay_ms(OSC_POLL_MS);
            }
            if self.read_reg(OSC)? & OSC_OSCRDY != 0 {
                return Ok(());
            }
        }
        Err(Error::Timeout(Wait::Oscillator))
    }

    /// Reads OSC, C1CON and DEVID one time each. OSC must hold OSCRDY = 1, PLLRDY = 0 and
    /// CLKODIV = 11. C1CON must report Configuration mode, else the call gives [`Error::Mode`],
    /// and must then hold [`C1CON_RESET`], BUSY excluded. DEVID must read 0 in its unimplemented
    /// bits 31:8. Any other value gives [`Error::Identity`]. The call gives the device ID and the
    /// revision of DEVID, and keeps them for [`Mcp2518fd::device_id`].
    ///
    /// The data sheet gives no DEVID value for the MCP2518FD, so the call refuses no ID. The OSC and
    /// C1CON reset values identify the part; they do not tell the MCP2518FD from the MCP2517FD.
    pub fn check_identity(&mut self) -> Result<DeviceId, Error<SPI::Error>> {
        let osc = self.read_reg(OSC)? & OSC_IDENTITY_MASK;
        if osc != OSC_RESET {
            return Err(Error::Identity {
                register: OSC,
                expected: OSC_RESET,
                actual: osc,
            });
        }
        let c1con = self.read_reg(C1CON)?;
        let actual = Mode::of_c1con(c1con);
        if actual != Mode::Configuration {
            return Err(Error::Mode {
                expected: Mode::Configuration,
                actual,
            });
        }
        let c1con = c1con & !C1CON_BUSY;
        if c1con != C1CON_RESET {
            return Err(Error::Identity {
                register: C1CON,
                expected: C1CON_RESET,
                actual: c1con,
            });
        }
        let devid = self.read_reg(DEVID)?;
        let unimplemented = devid & !DEVID_MASK;
        if unimplemented != 0 {
            return Err(Error::Identity {
                register: DEVID,
                expected: 0,
                actual: unimplemented,
            });
        }
        let id = DeviceId::from_devid(devid);
        self.device_id = Some(id);
        Ok(id)
    }

    /// Reads the operation mode.
    pub fn mode(&mut self) -> Result<Mode, Error<SPI::Error>> {
        Ok(Mode::of_c1con(self.read_reg(C1CON)?))
    }

    /// Requests `mode` in C1CON.REQOP, and keeps each other bit of C1CON. Then polls OPMOD with at
    /// most [`MODE_POLLS`] reads, [`MODE_POLL_MS`] apart.
    pub fn enter_mode<D: DelayNs>(
        &mut self,
        mode: Mode,
        delay: &mut D,
    ) -> Result<(), Error<SPI::Error>> {
        let c1con = self.read_reg(C1CON)?;
        let request = (c1con & !C1CON_REQOP_MASK) | (mode.bits() << C1CON_REQOP_SHIFT);
        self.write_reg(C1CON, request)?;
        self.requested = mode;
        self.wait_mode(mode, delay)
    }

    /// Writes the configuration in Configuration mode, in the order of the bring-up: C1CON,
    /// IOCON, the bit timing, the FIFOs, the filter, the RAM clear and the interrupts. Then reads
    /// back each register of [`Plan::written`].
    fn configure(&mut self, plan: &Plan) -> Result<(), Error<SPI::Error>> {
        // A full write sets each control bit of C1CON to a known value, whatever the reset left.
        self.write_reg(C1CON, C1CON_CONFIGURED)?;
        // A write of IOCON must be one byte for each field byte (data sheet register 3-2, note 2;
        // errata item 5).
        let [_, _, _, iocon_byte3] = IOCON_CONFIGURED.to_le_bytes();
        self.write_byte(IOCON.saturating_add(3), iocon_byte3)?;
        self.write_reg(C1NBTCFG, plan.nbtcfg)?;
        self.write_reg(C1DBTCFG, plan.dbtcfg)?;
        self.write_reg(C1TDC, plan.tdc)?;
        self.configure_fifos(plan)?;
        self.configure_filter(plan)?;
        self.clear_ram()?;
        self.write_reg(C1INT, C1INT_INIT)?;
        self.read_back(plan)?;
        self.configured = Some(*plan);
        Ok(())
    }

    /// Writes the transmit event FIFO and the FIFOs. The write of C1CON turned on the transmit
    /// event FIFO and turned off the transmit queue before.
    fn configure_fifos(&mut self, plan: &Plan) -> Result<(), Error<SPI::Error>> {
        self.write_reg(C1TEFCON, plan.tefcon)?;
        self.write_reg(C1FIFOCON2, plan.tx_fifocon)?;
        self.write_reg(C1FIFOCON1, plan.rx_fifocon)
    }

    /// Sets filter 0 into FIFO 1, with the [`Filter`] of the configuration. The filter object and
    /// the mask take a write only while the filter is off, and FLTEN0 is 0 after the reset.
    fn configure_filter(&mut self, plan: &Plan) -> Result<(), Error<SPI::Error>> {
        self.write_reg(C1FLTOBJ0, plan.fltobj)?;
        self.write_reg(C1MASK0, plan.mask)?;
        self.write_reg(C1FLTCON0, FLTCON0_FLTEN0 | FLTCON0_FIFO1)
    }

    /// Turns on the RAM ECC, writes zero to each byte of the RAM, then clears the bus diagnostic
    /// counters. The ECC is on before the clear, so that each RAM word gets its parity bits
    /// (SPH-LIB-DEV-044).
    fn clear_ram(&mut self) -> Result<(), Error<SPI::Error>> {
        self.write_reg(ECCCON, ECCCON_CONFIGURED)?;
        let zeros = [0u8; RAM_CLEAR_BLOCK];
        for address in (RAM_BASE..RAM_END).step_by(RAM_CLEAR_BLOCK) {
            self.write_ram(address, &zeros)?;
        }
        self.write_reg(C1BDIAG0, 0)?;
        self.write_reg(C1BDIAG1, 0)
    }

    /// Reads back each register of [`Plan::written`], and gives [`Error::Readback`] for the first
    /// one whose compared bits differ.
    fn read_back(&mut self, plan: &Plan) -> Result<(), Error<SPI::Error>> {
        for written in plan.written() {
            let actual = self.read_reg(written.register)? & written.mask;
            if actual != written.value {
                return Err(Error::Readback {
                    register: written.register,
                    expected: written.value,
                    actual,
                });
            }
        }
        Ok(())
    }

    /// Runs the bring-up again from the reset: a bus-off leaves the FIFOs and the filter in a state
    /// that a change of mode alone does not repair.
    pub fn recover<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<SPI::Error>> {
        self.start(delay)
    }

    /// Puts `frame` into the transmit FIFO and requests its transmission. The call does not wait
    /// for the end of the transmission: the transmit event flag of [`Mcp2518fd::service_interrupt`]
    /// reports it.
    ///
    /// When the controller is not in Normal CAN FD mode, the call runs [`Mcp2518fd::recover`] and
    /// gives [`Error::Offline`]. When the FIFO is full, the call resets the FIFO one time and polls
    /// FRESET until it clears, with at most [`FIFO_RESET_POLLS`] reads. The reset discards each
    /// frame in the FIFO that the controller did not send, with no report of the frames; a frame
    /// that the controller sent before the reset is in the transmit event FIFO.
    pub fn transmit<D: DelayNs>(
        &mut self,
        frame: &Frame,
        delay: &mut D,
    ) -> Result<(), Error<SPI::Error>> {
        if frame.len() > self.config.tx.payload.bytes() {
            return Err(Error::TooLong);
        }
        let mode = self.mode()?;
        if mode != Mode::NormalFd {
            self.recover(delay)?;
            return Err(Error::Offline(mode));
        }
        let plan = self.config.plan().map_err(Error::Config)?;
        if !self.tx_not_full()? {
            self.reset_tx_fifo(&plan, delay)?;
            if !self.tx_not_full()? {
                return Err(Error::Full);
            }
        }
        let mut object = [0u8; MAX_OBJECT_BYTES];
        encode_object(frame, &mut object);
        // The write fills the whole object of the FIFO; the bytes after the data hold zero.
        let bytes = HEADER_BYTES.saturating_add(self.config.tx.payload.bytes());
        let user_address = self.read_reg(C1FIFOUA2)?;
        let address = object_address(user_address, bytes).ok_or(Error::Address(user_address))?;
        let written = object.get(..bytes).ok_or(Error::TooLong)?;
        self.write_ram(address, written)?;
        self.write_reg(C1FIFOCON2, plan.tx_fifocon | FIFOCON_UINC | FIFOCON_TXREQ)
    }

    /// Sets FRESET of the transmit FIFO, then polls it until the controller clears it, with at most
    /// [`FIFO_RESET_POLLS`] reads, [`FIFO_RESET_POLL_US`] apart (data sheet register 3-29).
    fn reset_tx_fifo<D: DelayNs>(
        &mut self,
        plan: &Plan,
        delay: &mut D,
    ) -> Result<(), Error<SPI::Error>> {
        self.write_reg(C1FIFOCON2, plan.tx_fifocon | FIFOCON_FRESET)?;
        for poll in 0..FIFO_RESET_POLLS {
            if poll > 0 {
                delay.delay_us(FIFO_RESET_POLL_US);
            }
            if self.read_reg(C1FIFOCON2)? & FIFOCON_FRESET == 0 {
                return Ok(());
            }
        }
        Err(Error::Timeout(Wait::FifoReset))
    }

    fn tx_not_full(&mut self) -> Result<bool, Error<SPI::Error>> {
        Ok(self.read_reg(C1FIFOSTA2)? & FIFOSTA_TFNRFNIF != 0)
    }

    /// Takes the oldest frame from the receive FIFO, or gives `None` when the FIFO is empty.
    pub fn receive(&mut self) -> Result<Option<Frame>, Error<SPI::Error>> {
        if !self.rx_pending()? {
            return Ok(None);
        }
        let payload = self.config.rx.payload.bytes();
        let bytes = HEADER_BYTES.saturating_add(payload);
        let user_address = self.read_reg(C1FIFOUA1)?;
        let address = object_address(user_address, bytes).ok_or(Error::Address(user_address))?;
        let mut object = [0u8; MAX_OBJECT_BYTES];
        let buffer = object.get_mut(..bytes).ok_or(Error::Object)?;
        self.read_ram(address, buffer)?;
        // The tail moves on before the decode, so that an object that does not decode does not
        // stop the FIFO.
        self.write_byte(C1FIFOCON1.saturating_add(1), FIFOCON_BYTE1_UINC)?;
        let (header, data) = object
            .split_first_chunk::<HEADER_BYTES>()
            .ok_or(Error::Object)?;
        let data = data.get(..payload).ok_or(Error::Object)?;
        decode_object(header, data).map(Some).ok_or(Error::Object)
    }

    /// Tells whether the receive FIFO holds a frame: C1FIFOSTA1.TFNRFNIF.
    pub fn rx_pending(&mut self) -> Result<bool, Error<SPI::Error>> {
        Ok(self.read_reg(C1FIFOSTA1)? & FIFOSTA_TFNRFNIF != 0)
    }

    /// Reads ECCSTAT one time, and gives [`Error::Ram`] when DEDIF or SECIF is set. The read
    /// changes no flag.
    pub fn check_ram(&mut self) -> Result<(), Error<SPI::Error>> {
        let eccstat = self.read_reg(ECCSTAT)?;
        let flags = eccstat & ECCSTAT_FLAGS;
        if flags == 0 {
            return Ok(());
        }
        let field = (eccstat >> ECCSTAT_ERRADDR_SHIFT) & ECCSTAT_ERRADDR_MASK;
        let address = u16::try_from(field).map_err(|_| Error::Address(field))?;
        Err(Error::Ram { address, flags })
    }

    /// Clears DEDIF and SECIF of ECCSTAT with a write of 0 to its byte 0: the flags are HS/C, and
    /// the other bits of the byte are unimplemented (data sheet register 3-5). The owning task
    /// calls it after it handled an [`Error::Ram`], so that the next health check reports only a
    /// new error.
    pub fn clear_ram_errors(&mut self) -> Result<(), Error<SPI::Error>> {
        self.write_byte(ECCSTAT, 0)
    }

    /// Reads the operation mode, the error counters and the error state.
    pub fn bus_status(&mut self) -> Result<BusStatus, Error<SPI::Error>> {
        let c1con = self.read_reg(C1CON)?;
        let trec = self.read_reg(C1TREC)?;
        Ok(BusStatus::from_registers(c1con, trec))
    }

    /// Reads the interrupt flags of C1INT, bits 15:0. The read changes no flag.
    pub fn interrupt_flags(&mut self) -> Result<u32, Error<SPI::Error>> {
        Ok(self.read_reg(C1INT)? & C1INT_FLAGS)
    }

    /// Clears the interrupt flags in `flags`. The write puts 0 in each of these flags and 1 in
    /// each other flag, in the two low bytes of C1INT only: a flag that the controller sets during
    /// the write stays set, and the enables do not change. Only the flags of [`C1INT_CLEARABLE`]
    /// clear; the other flags are read-only and follow their source.
    pub fn clear_interrupt_flags(&mut self, flags: u32) -> Result<(), Error<SPI::Error>> {
        let [low, high, _, _] = (!flags & C1INT_FLAGS).to_le_bytes();
        self.write(C1INT, &[low, high])
    }

    /// Services the interrupt line: reads C1INT, clears each HS/C flag that is set, and empties
    /// the transmit event FIFO when TEFIF is set. Gives the flags that were read, so that the
    /// caller acts on each of them.
    ///
    /// The clear writes 0 to each set flag of [`C1INT_CLEARABLE`] only, as
    /// [`Mcp2518fd::clear_interrupt_flags`] does, so that the interrupt line releases (data sheet
    /// register 3-14). The call writes nothing to C1INT when no such flag is set.
    pub fn service_interrupt(&mut self) -> Result<u32, Error<SPI::Error>> {
        let flags = self.read_reg(C1INT)? & C1INT_FLAGS;
        let clearable = flags & C1INT_CLEARABLE;
        if clearable != 0 {
            self.clear_interrupt_flags(clearable)?;
        }
        if flags & C1INT_TEFIF != 0 {
            self.drain_transmit_events()?;
        }
        Ok(flags)
    }

    /// Moves the tail of the transmit event FIFO until the FIFO is empty, with at most
    /// [`TEF_DRAIN_LIMIT`] increments. The driver does not read the events.
    fn drain_transmit_events(&mut self) -> Result<(), Error<SPI::Error>> {
        let plan = self.config.plan().map_err(Error::Config)?;
        for _ in 0..TEF_DRAIN_LIMIT {
            if self.read_reg(C1TEFSTA)? & TEFSTA_TEFNEIF == 0 {
                return Ok(());
            }
            self.write_reg(C1TEFCON, plan.tefcon | TEFCON_UINC)?;
        }
        if self.read_reg(C1TEFSTA)? & TEFSTA_TEFNEIF == 0 {
            return Ok(());
        }
        Err(Error::Timeout(Wait::TransmitEvents))
    }

    /// Reads the registers of a [`RegisterDump`].
    pub fn dump(&mut self) -> Result<RegisterDump, Error<SPI::Error>> {
        Ok(RegisterDump {
            c1con: self.read_reg(C1CON)?,
            c1int: self.read_reg(C1INT)?,
            c1trec: self.read_reg(C1TREC)?,
            rx_fifocon: self.read_reg(C1FIFOCON1)?,
            rx_fifosta: self.read_reg(C1FIFOSTA1)?,
            tx_fifocon: self.read_reg(C1FIFOCON2)?,
            tx_fifosta: self.read_reg(C1FIFOSTA2)?,
        })
    }

    /// Polls OPMOD until it reports `mode`, with at most [`MODE_POLLS`] reads, each after a wait of
    /// [`MODE_POLL_MS`].
    fn wait_mode<D: DelayNs>(
        &mut self,
        mode: Mode,
        delay: &mut D,
    ) -> Result<(), Error<SPI::Error>> {
        for _ in 0..MODE_POLLS {
            delay.delay_ms(MODE_POLL_MS);
            if self.mode()? == mode {
                return Ok(());
            }
        }
        Err(Error::Timeout(Wait::Mode(mode)))
    }

    fn read_reg(&mut self, address: u16) -> Result<u32, Error<SPI::Error>> {
        let mut value = [0u8; 4];
        self.read(address, &mut value)?;
        Ok(u32::from_le_bytes(value))
    }

    fn write_reg(&mut self, address: u16, value: u32) -> Result<(), Error<SPI::Error>> {
        self.write(address, &value.to_le_bytes())
    }

    fn write_byte(&mut self, address: u16, value: u8) -> Result<(), Error<SPI::Error>> {
        self.write(address, &[value])
    }

    fn read_ram(&mut self, address: u16, out: &mut [u8]) -> Result<(), Error<SPI::Error>> {
        self.read(address, out)
    }

    fn write_ram(&mut self, address: u16, data: &[u8]) -> Result<(), Error<SPI::Error>> {
        self.write(address, data)
    }

    /// Reads `out.len()` bytes from `address` with READ_CRC, the one read path of the driver
    /// (SPH-LIB-DEV-043). A read whose CRC does not match is read again, at most
    /// [`READ_CRC_ATTEMPTS`] times in all, and then gives [`Error::ReadCrc`]. A READ can give
    /// wrong data from a glitch on SDO, and a second READ_CRC is the workaround (errata item 1).
    fn read(&mut self, address: u16, out: &mut [u8]) -> Result<(), Error<SPI::Error>> {
        let header =
            crc_header(CMD_READ_CRC, address, out.len()).ok_or(Error::Length(out.len()))?;
        for _ in 0..READ_CRC_ATTEMPTS {
            let mut crc = [0u8; CRC_BYTES];
            self.spi
                .transaction(&mut [
                    Operation::Write(&header),
                    Operation::Read(out),
                    Operation::Read(&mut crc),
                ])
                .map_err(Error::Spi)?;
            if crc16_update(crc16(&header), out) == u16::from_be_bytes(crc) {
                return Ok(());
            }
        }
        Err(Error::ReadCrc { address })
    }

    /// Writes `data` to `address`, the one write path of the driver (SPH-LIB-DEV-043). One byte
    /// goes with WRITE_SAFE, which the device writes only when the CRC matches. A longer block
    /// goes with WRITE_CRC: the device writes each byte, then checks the CRC. The device reports a
    /// CRC mismatch or a short instruction in the CRC register, so the call reads it after the
    /// write, clears a set flag and gives [`Error::WriteCrc`].
    fn write(&mut self, address: u16, data: &[u8]) -> Result<(), Error<SPI::Error>> {
        self.transfer_write(address, data)?;
        let flags = self.read_reg(CRC)? & CRC_FLAGS;
        if flags != 0 {
            // CRCERRIF and FERRIF are HS/C: a write of 0 to byte 2 clears both.
            self.transfer_write(CRC.saturating_add(2), &[0])?;
            return Err(Error::WriteCrc { address, flags });
        }
        Ok(())
    }

    /// Sends one WRITE_SAFE or WRITE_CRC instruction with its CRC, without the check of the CRC
    /// register.
    fn transfer_write(&mut self, address: u16, data: &[u8]) -> Result<(), Error<SPI::Error>> {
        if let [byte] = data {
            let header = instruction(CMD_WRITE_SAFE, address);
            let crc = crc16_update(crc16(&header), data).to_be_bytes();
            let [first, low] = header;
            let [crc_high, crc_low] = crc;
            return self
                .spi
                .write(&[first, low, *byte, crc_high, crc_low])
                .map_err(Error::Spi);
        }
        let header =
            crc_header(CMD_WRITE_CRC, address, data.len()).ok_or(Error::Length(data.len()))?;
        let crc = crc16_update(crc16(&header), data).to_be_bytes();
        self.spi
            .transaction(&mut [
                Operation::Write(&header),
                Operation::Write(data),
                Operation::Write(&crc),
            ])
            .map_err(Error::Spi)
    }
}

impl<SPI: SpiDevice> Health for Mcp2518fd<SPI> {
    type Error = Error<SPI::Error>;

    /// Checks that the controller still holds the configuration of the last bring-up, and that
    /// the RAM reports no error. The call reads C1CON, each register of [`Plan::written`] and
    /// ECCSTAT one time, writes nothing and does not wait (SPH-LIB-DEV-033).
    ///
    /// It gives [`Error::NotConfigured`] before a bring-up that ended its read-back, and after a
    /// reset. It gives [`Error::Mode`] when OPMOD is not the mode of the last mode request: a reset
    /// of the controller leaves it in Configuration mode, and a system error moves it to Listen
    /// Only or Restricted mode. It gives [`Error::ConfigurationLost`] for the first register whose
    /// compared bits differ from the value of the bring-up. It gives [`Error::Ram`] when ECCSTAT
    /// reports a double-bit or a single-bit error (SPH-LIB-DEV-044). The flags stay set until
    /// [`Mcp2518fd::clear_ram_errors`], because the check writes nothing.
    fn health(&mut self) -> Result<(), Self::Error> {
        let plan = self.configured.ok_or(Error::NotConfigured)?;
        self.check_mode(self.requested)?;
        for written in plan.written() {
            let actual = self.read_reg(written.register)? & written.mask;
            if actual != written.value {
                return Err(Error::ConfigurationLost {
                    register: written.register,
                    expected: written.value,
                    actual,
                });
            }
        }
        self.check_ram()
    }
}

#[cfg(kani)]
mod proofs;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
