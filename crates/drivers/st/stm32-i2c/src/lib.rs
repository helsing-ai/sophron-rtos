// @relation(SPH-PORT-030, SPH-DRV-STM32H7-002, SPH-DRV-STM32H7-018, SPH-DRV-STM32H7-019, SPH-DRV-STM32H7-020, SPH-DRV-STM32H7-021, SPH-DRV-STM32H7-022, SPH-DRV-STM32H7-023, SPH-DRV-STM32H7-024, SPH-DRV-STM32H7-025, SPH-DRV-STM32H7-026, SPH-DRV-STM32H7-027, SPH-DRV-STM32H7-028, SPH-DRV-STM32H7-029, SPH-DRV-STM32H7-030, SPH-DRV-STM32H7-031, SPH-DRV-STM32H7-032, SPH-DRV-STM32H7-033, SPH-DRV-STM32H7-057, SPH-DRV-STM32H7-059, SPH-PORT-039, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the I2C peripheral of the STM32H7 and the STM32U5 families as the controller, with
//! 7-bit addresses (SPH-DRV-STM32H7-002).
//!
//! The two families have one design of the peripheral: the registers, the bits and the sequences
//! that the driver uses are the same in RM0433 section 47 and RM0456 section 65. The STM32U5 adds
//! I2C_AUTOCR, which the driver does not write (SPH-DRV-STM32H7-059).
//!
//! The driver implements the `embedded-hal` `I2c` trait. It is a Safety crate, because a local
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
//! - Call [`I2cBus::start`] with the registers and a [`Timing`] for the bus clock. It refuses a
//!   timing that I2C_TIMINGR cannot hold, and then does not enable the instance.
//! - Use the [`I2cBus`] value as an `embedded_hal::i2c::I2c`.
//! - Call [`I2cBus::health`] in the period of the task. It states whether `I2C_TIMINGR` and `I2C_CR1`
//!   equal the values of `start` (SPH-DRV-STM32H7-057).
//!
//! A transaction joins adjacent operations of one direction into one segment, as the `embedded-hal`
//! contract states. Each segment starts with a start or a repeated start, and holds at most
//! [`MAX_SEGMENT`] bytes. The peripheral sends the stop after the last segment.
//!
//! # Rules
//!
//! - The driver checks the address and the length of each segment, and that the bus is free, before
//!   the first start condition.
//! - The first byte of each write segment is in I2C_TXDR before the start (ES0392, section 2.19.9).
//! - A bus error flag alone does not end a transfer (ES0392, section 2.19.4; ES0499, section
//!   2.20.2). The driver clears it.
//! - Each wait for a status ends after [`MAX_POLLS`] reads with [`Error::Timeout`]. One transaction
//!   reads the status at most [`max_status_reads`] times.
//! - After each error the driver resets the peripheral, and each read buffer of the transaction holds
//!   zero. The reset keeps the configuration registers (RM0433, section 47.4.6; RM0456, section
//!   65.4.6).
//! - The driver enables no own address, so no other controller can address the peripheral.
//!
//! # Features
//!
//! - `task`: implements [`Registers`] for the peripheral handle of the `hs-sophron-task-rt` crate
//!   (SPH-PORT-042).
//!
//! # Example
//!
//! A model of a bus on which no target answers. The peripheral reports a NACK and a stop, so the driver
//! reports an address NACK.
//!
//! ```rust
//! use embedded_hal::i2c::{Error as _, ErrorKind, I2c, NoAcknowledgeSource};
//! use hs_sophron_stm32_i2c::{CR1, CR1_PE, I2cBus, ISR, ISR_NACKF, ISR_STOPF, Registers, Timing};
//!
//! #[derive(Default)]
//! struct EmptyBus {
//!     cr1: u32,
//! }
//!
//! impl Registers for EmptyBus {
//!     fn read(&mut self, offset: u32) -> u32 {
//!         if offset == CR1 {
//!             return self.cr1;
//!         }
//!         if offset == ISR && self.cr1 & CR1_PE != 0 {
//!             return ISR_NACKF | ISR_STOPF;
//!         }
//!         0
//!     }
//!     fn write(&mut self, offset: u32, value: u32) {
//!         if offset == CR1 {
//!             self.cr1 = value;
//!         }
//!     }
//! }
//!
//! let timing = Timing { prescaler: 15, scl_delay: 4, sda_delay: 2, scl_high: 15, scl_low: 19 };
//! let mut bus = I2cBus::start(EmptyBus::default(), timing).expect("the timing fits");
//! let mut id = [0xFFu8; 1];
//! let error = bus.write_read(0x14, &[0x00], &mut id).err();
//! assert_eq!(
//!     error.map(|error| error.kind()),
//!     Some(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address))
//! );
//! assert_eq!(id, [0], "a failed read gives zeros");
//! ```
//!
//! # Requirements
//!
//! SPH-PORT-030, SPH-DRV-STM32H7-002, SPH-DRV-STM32H7-018 to SPH-DRV-STM32H7-033 (not -034),
//! SPH-DRV-STM32H7-057, SPH-DRV-STM32H7-059 and SPH-PORT-039.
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

use embedded_hal::i2c::{ErrorKind, ErrorType, I2c, NoAcknowledgeSource, Operation};

/// The offset of I2C_CR1.
pub const CR1: u32 = 0x00;
/// The offset of I2C_CR2.
pub const CR2: u32 = 0x04;
/// The offset of I2C_OAR1.
pub const OAR1: u32 = 0x08;
/// The offset of I2C_OAR2.
pub const OAR2: u32 = 0x0C;
/// The offset of I2C_TIMINGR.
pub const TIMINGR: u32 = 0x10;
/// The offset of I2C_ISR.
pub const ISR: u32 = 0x18;
/// The offset of I2C_ICR.
pub const ICR: u32 = 0x1C;
/// The offset of I2C_RXDR.
pub const RXDR: u32 = 0x24;
/// The offset of I2C_TXDR.
pub const TXDR: u32 = 0x28;

/// CR1.PE: the peripheral is enabled.
pub const CR1_PE: u32 = 1;
/// CR2.RD_WRN: the segment reads.
pub const CR2_READ: u32 = 1 << 10;
/// CR2.START: the controller sends a start or a repeated start.
pub const CR2_START: u32 = 1 << 13;
/// CR2.AUTOEND: the controller sends the stop after the last byte of the segment.
pub const CR2_AUTOEND: u32 = 1 << 25;
/// ISR.TXE: I2C_TXDR is empty.
pub const ISR_TXE: u32 = 1;
/// ISR.TXIS: the controller needs the next byte to send.
pub const ISR_TXIS: u32 = 1 << 1;
/// ISR.RXNE: a received byte is in RXDR.
pub const ISR_RXNE: u32 = 1 << 2;
/// ISR.NACKF: the target did not acknowledge.
pub const ISR_NACKF: u32 = 1 << 4;
/// ISR.STOPF: the controller sent a stop.
pub const ISR_STOPF: u32 = 1 << 5;
/// ISR.TC: the segment is complete, and the controller waits for the next start.
pub const ISR_TC: u32 = 1 << 6;
/// ISR.BERR: a misplaced start or stop.
pub const ISR_BERR: u32 = 1 << 8;
/// ISR.ARLO: the controller lost the arbitration.
pub const ISR_ARLO: u32 = 1 << 9;
/// ISR.BUSY: a start is on the bus, and no stop after it.
pub const ISR_BUSY: u32 = 1 << 15;
/// ICR.STOPCF: clears STOPF.
pub const ICR_STOPCF: u32 = 1 << 5;
/// ICR.BERRCF: clears BERR.
pub const ICR_BERRCF: u32 = 1 << 8;

/// The highest 7-bit address.
pub const MAX_ADDRESS: u8 = 0x7F;
/// The most bytes of one segment: CR2.NBYTES has 8 bits.
pub const MAX_SEGMENT: usize = 255;
/// The highest value of PRESC, SCLDEL and SDADEL, which have four bits.
pub const MAX_FOUR_BITS: u8 = 0xF;
/// The number of status reads after which a wait ends with [`Error::Timeout`] (SPH-DRV-STM32H7-024).
/// One byte at 100 kHz takes 90 µs, which is fewer status reads than this bound at any processor
/// clock of the family. A target can stretch the clock for longer than that.
pub const MAX_POLLS: u32 = 100_000;

/// The fields of I2C_TIMINGR, in periods of the kernel clock divided by `prescaler + 1`. Each field
/// holds its value minus one, as the register does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// PRESC, 0 to 15: the divider of the kernel clock, minus one.
    pub prescaler: u8,
    /// SCLDEL, 0 to 15: the data setup time, minus one.
    pub scl_delay: u8,
    /// SDADEL, 0 to 15: the data hold time.
    pub sda_delay: u8,
    /// SCLH: the high period of the clock, minus one.
    pub scl_high: u8,
    /// SCLL: the low period of the clock, minus one.
    pub scl_low: u8,
}

impl Timing {
    /// Gives the value of I2C_TIMINGR, or `None` when a four-bit field cannot hold its value
    /// (SPH-DRV-STM32H7-019).
    pub fn register(self) -> Option<u32> {
        if self.prescaler > MAX_FOUR_BITS {
            return None;
        }
        if self.scl_delay > MAX_FOUR_BITS {
            return None;
        }
        if self.sda_delay > MAX_FOUR_BITS {
            return None;
        }
        Some(
            (u32::from(self.prescaler) << 28)
                | (u32::from(self.scl_delay) << 20)
                | (u32::from(self.sda_delay) << 16)
                | (u32::from(self.scl_high) << 8)
                | u32::from(self.scl_low),
        )
    }
}

/// Word access to the registers of one instance, at offsets from its base address.
pub trait Registers {
    /// Reads the register at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the register at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// An error of the bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The target did not acknowledge its address.
    AddressNack,
    /// The target did not acknowledge a byte that the controller sent.
    DataNack,
    /// The controller lost the arbitration.
    Arbitration,
    /// A status did not arrive within [`MAX_POLLS`] reads (SPH-DRV-STM32H7-024).
    Timeout,
    /// A segment holds more than [`MAX_SEGMENT`] bytes.
    TooLong,
    /// The address is above [`MAX_ADDRESS`].
    Address,
    /// The bus was busy before the first start condition.
    Busy,
}

impl embedded_hal::i2c::Error for Error {
    fn kind(&self) -> ErrorKind {
        if let Error::AddressNack = self {
            return ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address);
        }
        if let Error::DataNack = self {
            return ErrorKind::NoAcknowledge(NoAcknowledgeSource::Data);
        }
        if let Error::Arbitration = self {
            return ErrorKind::ArbitrationLoss;
        }
        ErrorKind::Other
    }
}

/// Gives CR2 for the start of a segment to `address`, which is at most [`MAX_ADDRESS`].
pub fn segment_start(address: u8, read: bool, length: usize, last: bool) -> u32 {
    let mut value = (u32::from(address) << 1) | CR2_START;
    value |= u32::try_from(length.min(MAX_SEGMENT)).unwrap_or(0) << 16;
    if read {
        value |= CR2_READ;
    }
    if last {
        value |= CR2_AUTOEND;
    }
    value
}

/// Gives the most status reads of one transaction with `bytes` bytes in `segments` segments
/// (SPH-DRV-STM32H7-025). A segment of `n` bytes has at most `n + 1` waits. An error adds at most
/// two waits: the stop after a NACK, and the read-back of the reset. The check of the bus before
/// the first start is one read.
pub fn max_status_reads(bytes: usize, segments: usize) -> u64 {
    status_read_bound(MAX_POLLS, bytes, segments)
}

fn status_read_bound(polls: u32, bytes: usize, segments: usize) -> u64 {
    let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
    let segments = u64::try_from(segments).unwrap_or(u64::MAX);
    let waits = bytes.saturating_add(segments).saturating_add(2);
    u64::from(polls).saturating_mul(waits).saturating_add(1)
}

fn is_read(operation: &Operation<'_>) -> bool {
    if let Operation::Read(_) = operation {
        return true;
    }
    false
}

fn length_of(operation: &Operation<'_>) -> usize {
    let mut length = 0;
    if let Operation::Read(buffer) = operation {
        length = buffer.len();
    }
    if let Operation::Write(buffer) = operation {
        length = buffer.len();
    }
    length
}

/// Gives the first byte of the write operations of `run`.
fn first_byte(run: &[Operation<'_>]) -> Option<u8> {
    for operation in run {
        if let Operation::Write(buffer) = operation {
            if let Some(byte) = buffer.first() {
                return Some(*byte);
            }
        }
    }
    None
}

/// Gives the number of operations at the start of `operations` that read when `read` is true, or
/// write when it is false, and their bytes in all.
fn run_length(read: bool, operations: &[Operation<'_>]) -> (usize, usize) {
    let mut count: usize = 0;
    let mut length: usize = 0;
    for operation in operations {
        if is_read(operation) != read {
            break;
        }
        count = count.saturating_add(1);
        length = length.saturating_add(length_of(operation));
    }
    (count, length)
}

/// Refuses a transaction whose address or segment length the peripheral cannot hold, before any
/// bus activity (SPH-DRV-STM32H7-020, SPH-DRV-STM32H7-026).
fn check(address: u8, operations: &[Operation<'_>]) -> Result<(), Error> {
    if address > MAX_ADDRESS {
        return Err(Error::Address);
    }
    let mut rest = operations;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes at least one operation.
    while let Some(first) = rest.first() {
        let (count, length) = run_length(is_read(first), rest);
        if length > MAX_SEGMENT {
            return Err(Error::TooLong);
        }
        rest = rest.get(count..).unwrap_or(&[]);
    }
    Ok(())
}

/// Writes zero to each byte of each read buffer (SPH-DRV-STM32H7-031).
fn clear_reads(operations: &mut [Operation<'_>]) {
    for operation in operations.iter_mut() {
        if let Operation::Read(buffer) = operation {
            buffer.fill(0);
        }
    }
}

/// The shape of one segment: its direction, its bytes in all, and whether it is the last.
#[derive(Clone, Copy)]
struct Segment {
    read: bool,
    length: usize,
    last: bool,
}

/// The byte that a NACK refers to.
#[derive(Clone, Copy)]
enum NackSource {
    /// The address: the segment reads, or has sent no data byte.
    Address,
    /// The first byte was in I2C_TXDR before the start. When TXDR still holds it, the target refused
    /// the address; when TXDR is empty, the byte went out and the target refused it.
    FirstByte,
    /// A data byte after the first.
    Data,
}

fn nack_error(source: NackSource, status: u32) -> Error {
    if let NackSource::Data = source {
        return Error::DataNack;
    }
    if let NackSource::FirstByte = source {
        if status & ISR_TXE != 0 {
            return Error::DataNack;
        }
    }
    Error::AddressNack
}

/// The configuration state of an instance (SPH-DRV-STM32H7-057).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Health {
    /// I2C_TIMINGR equals the value that `start` wrote.
    pub timingr_intact: bool,
    /// I2C_CR1 equals the value that `start` wrote.
    pub cr1_intact: bool,
}

/// One instance as the bus controller.
pub struct I2cBus<R: Registers> {
    registers: R,
    /// The value of I2C_TIMINGR that `start` wrote.
    timingr: u32,
    /// The status reads of one wait: [`MAX_POLLS`], and a small value in the proofs.
    polls: u32,
}

impl<R: Registers> I2cBus<R> {
    /// Disables the own addresses, sets the timing register and enables the instance. Gives `None`,
    /// with no register access, when I2C_TIMINGR cannot hold the timing (SPH-DRV-STM32H7-019). The
    /// timing depends on the kernel clock and the bus speed. The kernel clock and the pins are the
    /// work of the chip layer.
    pub fn start(registers: R, timing: Timing) -> Option<I2cBus<R>> {
        let Some(value) = timing.register() else {
            return None;
        };
        let mut bus = I2cBus {
            registers,
            timingr: value,
            polls: MAX_POLLS,
        };
        bus.registers.write(CR1, 0);
        bus.registers.write(OAR1, 0);
        bus.registers.write(OAR2, 0);
        bus.registers.write(TIMINGR, value);
        bus.registers.write(CR1, CR1_PE);
        Some(bus)
    }

    /// Reads I2C_TIMINGR and I2C_CR1 and states whether each equals the value of `start`
    /// (SPH-DRV-STM32H7-057). The value of CR1 is PE, the only bit that `start` sets and that a
    /// reset restores. The function writes no register, reads no status and gives no policy: the
    /// task decides what a changed register means.
    ///
    /// @relation(SPH-DRV-STM32H7-057, SPH-PORT-089, SPH-PORT-090, scope=function)
    pub fn health(&mut self) -> Health {
        let timingr = self.registers.read(TIMINGR);
        let cr1 = self.registers.read(CR1);
        Health {
            timingr_intact: timingr == self.timingr,
            cr1_intact: cr1 == CR1_PE,
        }
    }

    /// Gives the register access back.
    pub fn release(self) -> R {
        self.registers
    }

    /// Resets the peripheral: PE low, PE read back as low, PE high (RM0433, section 47.4.6). The
    /// reset ends a transfer, releases the bus lines and clears each flag, and keeps the
    /// configuration (SPH-DRV-STM32H7-027, SPH-DRV-STM32H7-028).
    fn reset(&mut self) {
        self.registers.write(CR1, 0);
        for _ in 0..self.polls {
            if self.registers.read(CR1) & CR1_PE == 0 {
                self.registers.write(CR1, CR1_PE);
                return;
            }
        }
    }

    /// Brings the peripheral to its state after `start` after an error. After a NACK the peripheral
    /// sends the stop itself, so the driver waits for it before the reset.
    fn recover(&mut self, error: Error) {
        if let Error::AddressNack | Error::DataNack = error {
            self.wait_stop();
        }
        self.reset();
    }

    /// Waits for STOPF, at most `polls` status reads.
    fn wait_stop(&mut self) {
        for _ in 0..self.polls {
            if self.registers.read(ISR) & ISR_STOPF != 0 {
                return;
            }
        }
    }

    /// Waits until a bit of `mask` is set in ISR. A target that does not acknowledge ends the wait
    /// with the NACK error of `source`. A bus error flag is cleared, and the wait goes on
    /// (SPH-DRV-STM32H7-023).
    fn wait_for(&mut self, mask: u32, source: NackSource) -> Result<(), Error> {
        for _ in 0..self.polls {
            let status = self.registers.read(ISR);
            if status & ISR_NACKF != 0 {
                return Err(nack_error(source, status));
            }
            if status & ISR_ARLO != 0 {
                return Err(Error::Arbitration);
            }
            if status & ISR_BERR != 0 {
                self.registers.write(ICR, ICR_BERRCF);
            }
            if status & mask != 0 {
                return Ok(());
            }
        }
        Err(Error::Timeout)
    }

    /// Receives the bytes of one read operation. In a read only the address can be refused.
    fn receive(&mut self, buffer: &mut [u8]) -> Result<(), Error> {
        for byte in buffer.iter_mut() {
            if let Err(error) = self.wait_for(ISR_RXNE, NackSource::Address) {
                return Err(error);
            }
            *byte = u8::try_from(self.registers.read(RXDR) & 0xFF).unwrap_or(0);
        }
        Ok(())
    }

    /// Sends the bytes of one write operation. The byte that `preloaded` marks is already in I2C_TXDR.
    /// After each byte that the driver writes, a NACK refers to a data byte.
    fn send(
        &mut self,
        buffer: &[u8],
        preloaded: &mut bool,
        source: &mut NackSource,
    ) -> Result<(), Error> {
        for byte in buffer {
            if *preloaded {
                *preloaded = false;
                continue;
            }
            if let Err(error) = self.wait_for(ISR_TXIS, *source) {
                return Err(error);
            }
            self.registers.write(TXDR, u32::from(*byte));
            *source = NackSource::Data;
        }
        Ok(())
    }

    /// Moves the bytes of one operation of a segment.
    fn transfer(
        &mut self,
        operation: &mut Operation<'_>,
        preloaded: &mut bool,
        source: &mut NackSource,
    ) -> Result<(), Error> {
        let mut result = Ok(());
        if let Operation::Read(buffer) = operation {
            result = self.receive(buffer);
        }
        if let Operation::Write(buffer) = operation {
            result = self.send(buffer, preloaded, source);
        }
        result
    }

    /// Runs the operations `run` as one segment of the shape `shape`. The first byte of a write
    /// segment goes into I2C_TXDR before the start (SPH-DRV-STM32H7-032).
    fn segment(
        &mut self,
        address: u8,
        run: &mut [Operation<'_>],
        shape: Segment,
    ) -> Result<(), Error> {
        let mut source = NackSource::Address;
        let mut preloaded = false;
        if let Some(byte) = first_byte(run) {
            self.registers.write(TXDR, u32::from(byte));
            source = NackSource::FirstByte;
            preloaded = true;
        }
        self.registers.write(
            CR2,
            segment_start(address, shape.read, shape.length, shape.last),
        );
        for operation in run.iter_mut() {
            if let Err(error) = self.transfer(operation, &mut preloaded, &mut source) {
                return Err(error);
            }
        }
        let mut end = ISR_TC;
        if shape.last {
            end = ISR_STOPF;
        }
        if let Err(error) = self.wait_for(end, source) {
            return Err(error);
        }
        if shape.last {
            self.registers.write(ICR, ICR_STOPCF);
        }
        Ok(())
    }

    fn run(&mut self, address: u8, operations: &mut [Operation<'_>]) -> Result<(), Error> {
        if let Err(error) = check(address, operations) {
            return Err(error);
        }
        if self.registers.read(ISR) & ISR_BUSY != 0 {
            return Err(Error::Busy);
        }
        let mut rest = operations;
        // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes at least one operation.
        while let Some(first) = rest.first() {
            let read = is_read(first);
            let (count, length) = run_length(read, rest);
            let (run, tail) = rest.split_at_mut(count);
            let shape = Segment {
                read,
                length,
                last: tail.is_empty(),
            };
            if let Err(error) = self.segment(address, run, shape) {
                return Err(error);
            }
            rest = tail;
        }
        Ok(())
    }
}

impl<R: Registers> ErrorType for I2cBus<R> {
    type Error = Error;
}

impl<R: Registers> I2c for I2cBus<R> {
    fn transaction(&mut self, address: u8, operations: &mut [Operation<'_>]) -> Result<(), Error> {
        let result = self.run(address, operations);
        if let Err(error) = result {
            self.recover(error);
            clear_reads(operations);
        }
        result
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
}

#[cfg(kani)]
mod proofs;
