// @relation(SPH-PORT-030, SPH-DRV-STM32H7-001, SPH-DRV-STM32H7-006, SPH-DRV-STM32H7-007, SPH-DRV-STM32H7-008, SPH-DRV-STM32H7-009, SPH-DRV-STM32H7-010, SPH-DRV-STM32H7-011, SPH-DRV-STM32H7-012, SPH-DRV-STM32H7-013, SPH-DRV-STM32H7-014, SPH-DRV-STM32H7-015, SPH-DRV-STM32H7-016, SPH-DRV-STM32H7-057, SPH-PORT-039, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the serial peripheral interface of the STM32H7 family as the controller (SPH-DRV-STM32H7-001),
//! for 8-bit words.
//!
//! The driver implements the `embedded-hal` `SpiBus` trait. It is a Safety crate, because a local
//! sensor of a flight controller can carry a safety function through it.
//!
//! # Use
//!
//! One driver serves each instance of the design. The base address is a parameter, and the driver
//! holds no address of a board (SPH-PORT-030).
//!
//! - Implement [`Registers`] for the registers of the instance. A task gives the peripheral handle that
//!   its start code creates, so the driver holds no `unsafe` code (SPH-PORT-042). The host tests give
//!   a model of the device.
//! - Call [`Spi::start`] with the registers, the clock mode and a [`Divider`]. The kernel clock and the
//!   pins are the work of the chip layer.
//! - Use the [`Spi`] value as an `embedded_hal::spi::SpiBus`.
//! - Call [`Spi::health`] in the period of the task. It states whether `SPI_CFG1` and `SPI_CFG2`
//!   equal the values of `start` (SPH-DRV-STM32H7-057).
//! - The chip select is not part of the bus. An `SpiDevice` frames each transaction with it.
//!
//! # Rules
//!
//! - Each wait for a status ends after [`MAX_POLLS`] reads with [`Error::Timeout`]. One operation
//!   reads the status at most [`max_status_reads`] times.
//! - An operation does not start while the receive FIFO holds a byte. It then ends with
//!   [`Error::Stale`], so a caller never gets a byte of an earlier operation.
//! - After each error the driver waits for the end of the frame on the bus, disables the peripheral,
//!   which empties both FIFOs, clears each flag and enables it again with the configuration of its
//!   start (RM0433, section 50.4.12). Each read buffer of the operation then holds zero.
//! - CFG1.CRCSIZE stays at its reset value 00111 (ES0392, section 2.22.5), and TSIZE stays 0, so
//!   the peripheral makes no end-of-transfer event (ES0392, section 2.22.2).
//!
//! # Features
//!
//! - `task`: implements [`Registers`] for the peripheral handle of the `hs-sophron-task-rt` crate
//!   (SPH-PORT-042).
//!
//! # Example
//!
//! A model of the registers that returns each byte that the driver sends, as a loopback wire does.
//!
//! ```rust
//! use embedded_hal::spi::{MODE_0, SpiBus};
//! use hs_sophron_stm32h7_spi::{Divider, Registers, SR_RXP, SR_TXC, SR_TXP, Spi};
//!
//! #[derive(Default)]
//! struct Loopback {
//!     last: Option<u8>,
//! }
//!
//! impl Registers for Loopback {
//!     fn read(&mut self, _offset: u32) -> u32 {
//!         // The transmit FIFO always has space; a byte that the wire returned waits to be read.
//!         let mut status = SR_TXP | SR_TXC;
//!         if self.last.is_some() {
//!             status |= SR_RXP;
//!         }
//!         status
//!     }
//!     fn write(&mut self, _offset: u32, _value: u32) {}
//!     fn read_byte(&mut self, _offset: u32) -> u8 {
//!         self.last.take().unwrap_or(0)
//!     }
//!     fn write_byte(&mut self, _offset: u32, value: u8) {
//!         self.last = Some(value);
//!     }
//! }
//!
//! fn main() -> Result<(), hs_sophron_stm32h7_spi::Error> {
//!     let mut spi = Spi::start(Loopback::default(), MODE_0, Divider::By8);
//!     let mut received = [0u8; 3];
//!     spi.transfer(&mut received, &[1, 2, 3])?;
//!     assert_eq!(received, [1, 2, 3]);
//!     spi.flush()?;
//!     Ok(())
//! }
//! ```
//!
//! # Requirements
//!
//! SPH-PORT-030, SPH-DRV-STM32H7-001, SPH-DRV-STM32H7-006 to SPH-DRV-STM32H7-016, SPH-DRV-STM32H7-057 and SPH-PORT-039.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::float_arithmetic,
    clippy::integer_division,
    clippy::large_stack_arrays,
    clippy::mem_forget,
    clippy::string_slice
)]

use embedded_hal::spi::{ErrorKind, ErrorType, Mode, Phase, Polarity, SpiBus};

/// The offset of SPI_CR1.
pub const CR1: u32 = 0x00;
/// The offset of SPI_CR2.
pub const CR2: u32 = 0x04;
/// The offset of SPI_CFG1.
pub const CFG1: u32 = 0x08;
/// The offset of SPI_CFG2.
pub const CFG2: u32 = 0x0C;
/// The offset of SPI_SR.
pub const SR: u32 = 0x14;
/// The offset of SPI_IFCR.
pub const IFCR: u32 = 0x18;
/// The offset of SPI_TXDR. The driver writes one byte at a time.
pub const TXDR: u32 = 0x20;
/// The offset of SPI_RXDR. The driver reads one byte at a time.
pub const RXDR: u32 = 0x30;

/// CR1.SPE: the peripheral is enabled.
pub const CR1_SPE: u32 = 1;
/// CR1.CSTART: the controller starts the transfer.
pub const CR1_CSTART: u32 = 1 << 9;
/// CR1.SSI: the internal level of the select input, high so that the controller does not fault.
pub const CR1_SSI: u32 = 1 << 12;
/// CFG1.DSIZE for 8-bit words: the size minus one.
const CFG1_DSIZE_8: u32 = 7;
/// CFG1.CRCSIZE at its reset value 00111, which RM0433 section 50.11.3 needs while CRCEN is 0.
pub const CFG1_CRCSIZE_RESET: u32 = 7 << 16;
/// CFG2.MASTER: the peripheral is the controller.
pub const CFG2_MASTER: u32 = 1 << 22;
/// CFG2.CPHA.
const CFG2_CPHA: u32 = 1 << 24;
/// CFG2.CPOL.
const CFG2_CPOL: u32 = 1 << 25;
/// CFG2.SSM: the select input is internal, from CR1.SSI.
pub const CFG2_SSM: u32 = 1 << 26;
/// CFG2.AFCNTR: the peripheral keeps control of its pins when it is disabled, so the clock line
/// keeps its idle level between transactions.
const CFG2_AFCNTR: u32 = 1 << 31;
/// SR.RXP: a received byte is in the receive FIFO.
pub const SR_RXP: u32 = 1;
/// SR.TXP: the transmit FIFO has space for a byte.
pub const SR_TXP: u32 = 1 << 1;
/// SR.OVR: the receive FIFO overflowed.
pub const SR_OVR: u32 = 1 << 6;
/// SR.MODF: a mode fault.
pub const SR_MODF: u32 = 1 << 9;
/// SR.TXC: each byte has left the shift register, and the bus is idle.
pub const SR_TXC: u32 = 1 << 12;
/// Each flag that IFCR clears.
pub const IFCR_ALL: u32 = 0x0FF8;

/// The number of status reads after which a wait ends with [`Error::Timeout`] (SPH-DRV-STM32H7-007).
/// One byte at the slowest clock divider of 256 from a kernel clock of 64 MHz takes 32 µs, which is
/// fewer status reads than this bound at any processor clock of the family.
pub const MAX_POLLS: u32 = 100_000;

/// Word access to the registers of one instance, at offsets from its base address.
pub trait Registers {
    /// Reads the register at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the register at `offset`.
    fn write(&mut self, offset: u32, value: u32);
    /// Reads the byte register at `offset`.
    fn read_byte(&mut self, offset: u32) -> u8;
    /// Writes the byte register at `offset`.
    fn write_byte(&mut self, offset: u32, value: u8);
}

/// The clock divider of the bus clock from the kernel clock: CFG1.MBR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Divider {
    /// Divided by 2.
    By2,
    /// Divided by 4.
    By4,
    /// Divided by 8.
    By8,
    /// Divided by 16.
    By16,
    /// Divided by 32.
    By32,
    /// Divided by 64.
    By64,
    /// Divided by 128.
    By128,
    /// Divided by 256.
    By256,
}

/// Each divider, at the index that is its value of CFG1.MBR.
const DIVIDERS: [Divider; 8] = [
    Divider::By2,
    Divider::By4,
    Divider::By8,
    Divider::By16,
    Divider::By32,
    Divider::By64,
    Divider::By128,
    Divider::By256,
];

/// An error of the bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The receive FIFO overflowed.
    Overrun,
    /// The peripheral reported a mode fault.
    ModeFault,
    /// A status did not arrive within [`MAX_POLLS`] reads (SPH-DRV-STM32H7-007).
    Timeout,
    /// The receive FIFO held a byte before the operation started (SPH-DRV-STM32H7-012).
    Stale,
}

impl embedded_hal::spi::Error for Error {
    fn kind(&self) -> ErrorKind {
        if let Error::Overrun = self {
            return ErrorKind::Overrun;
        }
        if let Error::ModeFault = self {
            return ErrorKind::ModeFault;
        }
        ErrorKind::Other
    }
}

/// Gives SPI_CFG2 for a clock mode: the controller, with an internal select input.
pub fn cfg2(mode: Mode) -> u32 {
    let mut value = CFG2_MASTER | CFG2_SSM | CFG2_AFCNTR;
    if let Phase::CaptureOnSecondTransition = mode.phase {
        value |= CFG2_CPHA;
    }
    if let Polarity::IdleHigh = mode.polarity {
        value |= CFG2_CPOL;
    }
    value
}

/// Gives the value of CFG1.MBR for a divider.
fn mbr(divider: Divider) -> u32 {
    for (value, candidate) in (0_u32..).zip(DIVIDERS) {
        if candidate == divider {
            return value;
        }
    }
    0
}

/// Gives SPI_CFG1 for a clock divider: 8-bit words, a FIFO threshold of one byte, and CRCSIZE at its
/// reset value (SPH-DRV-STM32H7-014).
pub fn cfg1(divider: Divider) -> u32 {
    (mbr(divider) << 28) | CFG1_CRCSIZE_RESET | CFG1_DSIZE_8
}

/// Gives the most status reads of one operation of `bytes` bytes (SPH-DRV-STM32H7-008). A byte has
/// two waits, `flush` has one, and an error adds the wait for the end of the frame. The check of the
/// receive FIFO before the first byte is one read.
pub fn max_status_reads(bytes: usize) -> u64 {
    status_read_bound(MAX_POLLS, bytes)
}

fn status_read_bound(polls: u32, bytes: usize) -> u64 {
    let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
    let waits = bytes.saturating_mul(2).saturating_add(2);
    u64::from(polls).saturating_mul(waits).saturating_add(1)
}

/// The configuration state of an instance (SPH-DRV-STM32H7-057).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Health {
    /// SPI_CFG1 equals the value that `start` wrote.
    pub cfg1_intact: bool,
    /// SPI_CFG2 equals the value that `start` wrote.
    pub cfg2_intact: bool,
}

/// One instance as the bus controller.
pub struct Spi<R: Registers> {
    registers: R,
    cfg1: u32,
    cfg2: u32,
    /// The status reads of one wait: [`MAX_POLLS`], and a small value in the proofs.
    polls: u32,
}

impl<R: Registers> Spi<R> {
    /// Configures the instance as the controller with the clock mode and the clock divider, and
    /// enables it (SPH-DRV-STM32H7-006). The kernel clock and the pins are the work of the chip layer.
    pub fn start(registers: R, mode: Mode, divider: Divider) -> Spi<R> {
        let mut spi = Spi {
            registers,
            cfg1: cfg1(divider),
            cfg2: cfg2(mode),
            polls: MAX_POLLS,
        };
        spi.configure();
        spi
    }

    /// Reads SPI_CFG1 and SPI_CFG2 and states whether each equals the value of `start`
    /// (SPH-DRV-STM32H7-057). The function writes no register, reads no status and gives no policy:
    /// the task decides what a changed register means.
    ///
    /// @relation(SPH-DRV-STM32H7-057, SPH-PORT-089, SPH-PORT-090, scope=function)
    pub fn health(&mut self) -> Health {
        let cfg1 = self.registers.read(CFG1);
        let cfg2 = self.registers.read(CFG2);
        Health {
            cfg1_intact: cfg1 == self.cfg1,
            cfg2_intact: cfg2 == self.cfg2,
        }
    }

    /// Gives the register access back.
    pub fn release(self) -> R {
        self.registers
    }

    /// Writes the configuration with the peripheral disabled, which empties both FIFOs, and enables
    /// it. CR2.TSIZE is 0, so no end-of-transfer event occurs (SPH-DRV-STM32H7-015).
    fn configure(&mut self) {
        self.registers.write(CR1, CR1_SSI);
        self.registers.write(IFCR, IFCR_ALL);
        self.registers.write(CFG2, self.cfg2);
        self.registers.write(CFG1, self.cfg1);
        self.registers.write(CR2, 0);
        self.registers.write(CR1, CR1_SSI | CR1_SPE);
    }

    /// Brings the peripheral to its state after `start` after an error (SPH-DRV-STM32H7-011). The
    /// frame on the bus ends before SPE goes low (ES0392, section 2.22.6), unless the wait for its end
    /// times out (SPH-DRV-STM32H7-016).
    fn recover(&mut self) {
        self.wait_idle();
        self.configure();
    }

    /// Waits for SR.TXC, at most `polls` status reads. An error flag does not end the wait, because
    /// the frame on the bus goes on after an overrun.
    fn wait_idle(&mut self) {
        for _ in 0..self.polls {
            if self.registers.read(SR) & SR_TXC != 0 {
                return;
            }
        }
    }

    /// Waits until each bit of `mask` is set in SR, or for an error flag.
    fn wait_for(&mut self, mask: u32) -> Result<(), Error> {
        for _ in 0..self.polls {
            let status = self.registers.read(SR);
            if status & SR_OVR != 0 {
                return Err(Error::Overrun);
            }
            if status & SR_MODF != 0 {
                return Err(Error::ModeFault);
            }
            if status & mask == mask {
                return Ok(());
            }
        }
        Err(Error::Timeout)
    }

    /// Refuses to start an operation while the receive FIFO holds a byte (SPH-DRV-STM32H7-012).
    fn check_empty(&mut self) -> Result<(), Error> {
        if self.registers.read(SR) & SR_RXP != 0 {
            return Err(Error::Stale);
        }
        Ok(())
    }

    /// Sends one byte, and writes the byte that arrived at the same time to `received`.
    fn exchange(&mut self, byte: u8, received: &mut u8) -> Result<(), Error> {
        if let Err(error) = self.wait_for(SR_TXP) {
            return Err(error);
        }
        self.registers.write_byte(TXDR, byte);
        self.registers.write(CR1, CR1_SSI | CR1_SPE | CR1_CSTART);
        if let Err(error) = self.wait_for(SR_RXP) {
            return Err(error);
        }
        *received = self.registers.read_byte(RXDR);
        Ok(())
    }

    fn exchange_each(&mut self, read: &mut [u8], write: &[u8]) -> Result<(), Error> {
        if let Err(error) = self.check_empty() {
            return Err(error);
        }
        let length = read.len().max(write.len());
        for index in 0..length {
            let byte = write.get(index).copied().unwrap_or(0);
            let mut received = 0;
            if let Err(error) = self.exchange(byte, &mut received) {
                return Err(error);
            }
            if let Some(slot) = read.get_mut(index) {
                *slot = received;
            }
        }
        Ok(())
    }

    fn exchange_in_place(&mut self, words: &mut [u8]) -> Result<(), Error> {
        if let Err(error) = self.check_empty() {
            return Err(error);
        }
        for word in words.iter_mut() {
            let byte = *word;
            if let Err(error) = self.exchange(byte, word) {
                return Err(error);
            }
        }
        Ok(())
    }

    /// Ends a failed operation: the peripheral returns to its state after `start`, and the read
    /// buffer holds zero (SPH-DRV-STM32H7-013).
    fn end(&mut self, result: Result<(), Error>, read: &mut [u8]) -> Result<(), Error> {
        if let Err(error) = result {
            self.recover();
            read.fill(0);
            return Err(error);
        }
        Ok(())
    }
}

impl<R: Registers> ErrorType for Spi<R> {
    type Error = Error;
}

impl<R: Registers> SpiBus for Spi<R> {
    fn read(&mut self, words: &mut [u8]) -> Result<(), Error> {
        let result = self.exchange_each(words, &[]);
        self.end(result, words)
    }

    fn write(&mut self, words: &[u8]) -> Result<(), Error> {
        let result = self.exchange_each(&mut [], words);
        self.end(result, &mut [])
    }

    fn transfer(&mut self, read: &mut [u8], write: &[u8]) -> Result<(), Error> {
        let result = self.exchange_each(read, write);
        self.end(result, read)
    }

    fn transfer_in_place(&mut self, words: &mut [u8]) -> Result<(), Error> {
        let result = self.exchange_in_place(words);
        self.end(result, words)
    }

    fn flush(&mut self) -> Result<(), Error> {
        let result = self.wait_for(SR_TXC);
        self.end(result, &mut [])
    }
}

/// The handle of the peripheral region that the start code gives the task that owns the instance
/// (SPH-PORT-042).
#[cfg(feature = "task")]
impl Registers for hs_sophron_task_rt::Region {
    fn read(&mut self, offset: u32) -> u32 {
        hs_sophron_task_rt::Region::read(self, offset)
    }

    fn write(&mut self, offset: u32, value: u32) {
        hs_sophron_task_rt::Region::write(self, offset, value);
    }

    fn read_byte(&mut self, offset: u32) -> u8 {
        hs_sophron_task_rt::Region::read_byte(self, offset)
    }

    fn write_byte(&mut self, offset: u32, value: u8) {
        hs_sophron_task_rt::Region::write_byte(self, offset, value);
    }
}

#[cfg(kani)]
mod proofs;
