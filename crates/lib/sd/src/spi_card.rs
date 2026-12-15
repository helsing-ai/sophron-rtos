// @relation(SPH-LIB-SD-005, SPH-LIB-SD-006, SPH-LIB-SD-007, SPH-PORT-051, SPH-PORT-039, SPH-LIB-BLK-005, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A card in SPI mode on an `embedded-hal` 1.0 `SpiBus`, with an `OutputPin` as its chip select.
//!
//! [`SpiLink`] sends a command frame and reads the response of its kind, for the initialisation of
//! [`crate::spi::SpiInit`] (SPH-LIB-SD-004). [`SpiCard`] then serves the identified card as a
//! split-phase block device (SPH-LIB-SD-006): each operation returns at its start, and each progress
//! question moves at most a bounded number of bytes. While the card has no data or is busy, the
//! question asks to be asked again after [`PAUSE_US`].
//!
//! A read is a multiple-block read, CMD18, which stays open after its block: a read of the next
//! block takes the next data block with no command, and any other operation first ends the read
//! with CMD12 (SPH-LIB-SD-007).

use crate::spi::{DataResponse, START_TOKEN, SpiCommand, SpiResponse, SpiResponseKind, crc16};
use crate::{Card, Error, LinkError, block_argument};
use embedded_hal::digital::OutputPin;
use embedded_hal::spi::SpiBus;
use hs_sophron_block_device::{A4, Aligned, Progress, SplitDevice, Started};

/// The size of a block.
const BLOCK: usize = 512;
/// The bound of the wait for an R1 byte, in bytes on the bus (SD Physical Layer Simplified
/// Specification, section 7.5.4: at most 8 bytes).
const MAX_R1_BYTES: u32 = 8;
/// The bound of the wait for the data response token of a written block, in bytes on the bus.
const MAX_RESPONSE_BYTES: u32 = 8;
/// The bytes that one progress question reads while it waits for a start token or for the end of
/// the busy signal.
pub const BYTES_PER_QUESTION: u32 = 256;
/// The pause that a progress question asks for while the card has no data or is busy.
pub const PAUSE_US: u32 = 100;
/// The progress questions of a read before it ends with a time-out: 100 ms of pauses.
pub const MAX_READ_QUESTIONS: u32 = 100_000 / PAUSE_US;
/// The progress questions of a write before it ends with a time-out: 250 ms of pauses.
pub const MAX_WRITE_QUESTIONS: u32 = 250_000 / PAUSE_US;
/// The bytes in which the card shall end its busy signal after CMD12, before the device gives a
/// time-out.
const MAX_STOP_BUSY_BYTES: u32 = 100_000;

/// The chip select and the bus of a card in SPI mode.
pub struct SpiLink<B: SpiBus, P: OutputPin> {
    bus: B,
    select: P,
}

impl<B: SpiBus, P: OutputPin> SpiLink<B, P> {
    /// Creates the link. The chip select goes high at [`SpiLink::power_up`].
    pub fn new(bus: B, select: P) -> SpiLink<B, P> {
        SpiLink { bus, select }
    }

    /// Gives the bus, to change its clock after [`crate::spi::SpiStep::Fast`].
    pub fn bus_mut(&mut self) -> &mut B {
        &mut self.bus
    }

    /// Gives the card at least 74 clocks with the chip select high (SD Physical Layer Simplified
    /// Specification, section 6.4.1.1).
    ///
    /// # Errors
    ///
    /// Gives [`LinkError::Transfer`] when the bus fails.
    pub fn power_up(&mut self) -> Result<(), LinkError> {
        self.deselect();
        for _ in 0..10 {
            self.byte(0xFF)?;
        }
        Ok(())
    }

    /// Sends a command of the initialisation and reads the response of its kind, then releases the
    /// card.
    ///
    /// # Errors
    ///
    /// Gives the failure of the link.
    pub fn answer(&mut self, command: &SpiCommand) -> Result<SpiResponse, LinkError> {
        let result = self.response(command);
        self.end();
        result
    }

    fn response(&mut self, command: &SpiCommand) -> Result<SpiResponse, LinkError> {
        let r1 = self.send(command)?;
        match command.response {
            SpiResponseKind::R1 => Ok(SpiResponse::R1(r1)),
            SpiResponseKind::R3 => Ok(SpiResponse::R3(r1, self.word()?)),
            SpiResponseKind::R7 => Ok(SpiResponse::R7(r1, self.word()?)),
            SpiResponseKind::Register => {
                let mut bytes = [0u8; 16];
                self.register(&mut bytes)?;
                let mut words = [0u32; 4];
                for (word, chunk) in words.iter_mut().zip(bytes.chunks_exact(4)) {
                    let mut four = [0u8; 4];
                    four.copy_from_slice(chunk);
                    *word = u32::from_be_bytes(four);
                }
                Ok(SpiResponse::Register(r1, words))
            }
        }
    }

    /// Reads a register in a data block: the start token within the bound of a read, the bytes and
    /// the CRC16.
    fn register(&mut self, bytes: &mut [u8]) -> Result<(), LinkError> {
        let limit = MAX_READ_QUESTIONS.saturating_mul(BYTES_PER_QUESTION);
        for _ in 0..limit {
            let token = self.byte(0xFF)?;
            if token == START_TOKEN {
                return self.data(bytes);
            }
            if token != 0xFF {
                return Err(LinkError::Transfer);
            }
        }
        Err(LinkError::Timeout)
    }

    /// Selects the card, sends one command frame and gives its R1. The card stays selected.
    fn send(&mut self, command: &SpiCommand) -> Result<u8, LinkError> {
        self.select.set_low().map_err(|_| LinkError::Transfer)?;
        self.byte(0xFF)?;
        self.byte(0x40 | command.index)?;
        for byte in command.argument.to_be_bytes() {
            self.byte(byte)?;
        }
        self.byte(command.crc)?;
        for _ in 0..MAX_R1_BYTES {
            let r1 = self.byte(0xFF)?;
            if r1 & 0x80 == 0 {
                return Ok(r1);
            }
        }
        Err(LinkError::Timeout)
    }

    /// Sends a command that the card answers after one stuff byte, CMD12 in SPI mode, and gives its
    /// R1. The card is already selected.
    fn send_after_stuff(&mut self, command: &SpiCommand) -> Result<u8, LinkError> {
        self.byte(0x40 | command.index)?;
        for byte in command.argument.to_be_bytes() {
            self.byte(byte)?;
        }
        self.byte(command.crc)?;
        self.byte(0xFF)?;
        for _ in 0..MAX_R1_BYTES {
            let r1 = self.byte(0xFF)?;
            if r1 & 0x80 == 0 {
                return Ok(r1);
            }
        }
        Err(LinkError::Timeout)
    }

    /// Waits until the card releases its data output, which it holds low while it is busy, for at
    /// most `limit` bytes.
    fn wait_ready(&mut self, limit: u32) -> Result<(), LinkError> {
        for _ in 0..limit {
            if self.byte(0xFF)? == 0xFF {
                return Ok(());
            }
        }
        Err(LinkError::Timeout)
    }

    /// Reads the bytes of a data block after its start token, and checks its CRC16. The block and
    /// its CRC move in one bus transfer, so the bus controller can keep its FIFO filled.
    fn data(&mut self, bytes: &mut [u8]) -> Result<(), LinkError> {
        for byte in bytes.iter_mut() {
            *byte = 0xFF;
        }
        self.bus
            .transfer_in_place(bytes)
            .map_err(|_| LinkError::Transfer)?;
        let mut crc = [0xFF; 2];
        self.bus
            .transfer_in_place(&mut crc)
            .map_err(|_| LinkError::Transfer)?;
        if u16::from_be_bytes(crc) != crc16(bytes) {
            return Err(LinkError::Crc);
        }
        Ok(())
    }

    /// Writes `bytes` in one bus transfer.
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), LinkError> {
        self.bus.write(bytes).map_err(|_| LinkError::Transfer)
    }

    fn word(&mut self) -> Result<u32, LinkError> {
        let mut bytes = [0u8; 4];
        for byte in &mut bytes {
            *byte = self.byte(0xFF)?;
        }
        Ok(u32::from_be_bytes(bytes))
    }

    fn byte(&mut self, value: u8) -> Result<u8, LinkError> {
        let mut word = [value];
        self.bus
            .transfer_in_place(&mut word)
            .map_err(|_| LinkError::Transfer)?;
        let [read] = word;
        Ok(read)
    }

    fn deselect(&mut self) {
        let _ = self.select.set_high();
    }

    /// Releases the card: the chip select high, and one byte so that the card frees its data
    /// output.
    fn end(&mut self) {
        self.deselect();
        let _ = self.byte(0xFF);
    }
}

/// The operation that runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operation {
    Idle,
    /// A read whose command is not sent: the command argument.
    ReadCommand(u32),
    /// A read that waits for its start token: the questions so far.
    ReadToken(u32),
    /// A write whose command is not sent: the command argument.
    WriteCommand(u32),
    /// A write that waits while the card programs the block: the questions so far.
    WriteBusy(u32),
    /// The operation ended; the next question reports it.
    Ended(Result<(), Error>),
}

/// The step of a question: the operation ended, or it waits for the next question.
enum Next {
    End(Result<(), Error>),
    Wait(Operation),
}

/// A card in SPI mode as a split-phase block device of 512-byte blocks (SPH-LIB-SD-006).
pub struct SpiCard<B: SpiBus, P: OutputPin> {
    link: SpiLink<B, P>,
    card: Card,
    operation: Operation,
    block: Aligned<A4, [u8; BLOCK]>,
    /// True when the last operation was a read that ended without an error (SPH-LIB-BLK-005).
    read_done: bool,
    /// The block that the open multiple-block read gives next, while one is open
    /// (SPH-LIB-SD-007).
    open_read: Option<u32>,
}

impl<B: SpiBus, P: OutputPin> SpiCard<B, P> {
    /// Serves `card`, which the SPI mode initialisation identified on `link`.
    pub fn new(link: SpiLink<B, P>, card: Card) -> SpiCard<B, P> {
        SpiCard {
            link,
            card,
            operation: Operation::Idle,
            block: Aligned([0; BLOCK]),
            read_done: false,
            open_read: None,
        }
    }

    /// Gives the card.
    pub fn card(&self) -> Card {
        self.card
    }

    /// Starts an operation, or ends it at once with the error of a block outside the card. A read
    /// of the block that the open read gives next continues it; any other operation ends the open
    /// read first (SPH-LIB-SD-007).
    fn begin(&mut self, block_address: u32, write: bool) -> Result<(), Started> {
        if self.operation != Operation::Idle {
            return Err(Started);
        }
        self.read_done = false;
        let continues = !write && self.open_read == Some(block_address);
        if continues {
            self.operation = Operation::ReadToken(0);
            return Ok(());
        }
        if let Err(error) = self.stop_read() {
            self.operation = Operation::Ended(Err(error));
            return Ok(());
        }
        let Some(argument) = block_argument(&self.card, block_address) else {
            self.operation = Operation::Ended(Err(Error::OutOfRange));
            return Ok(());
        };
        self.operation = if write {
            Operation::WriteCommand(argument)
        } else {
            self.open_read = Some(block_address);
            Operation::ReadCommand(argument)
        };
        Ok(())
    }

    /// Ends the open multiple-block read with CMD12, and waits with a bound while the card is
    /// busy. In SPI mode the card sends one stuff byte after CMD12, before its R1.
    fn stop_read(&mut self) -> Result<(), Error> {
        if self.open_read.take().is_none() {
            return Ok(());
        }
        let command = SpiCommand::new(12, 0, SpiResponseKind::R1);
        let result = self.link.send_after_stuff(&command).map_err(Error::Link);
        let busy = self
            .link
            .wait_ready(MAX_STOP_BUSY_BYTES)
            .map_err(Error::Link);
        self.link.end();
        result.and(busy).map(|_| ())
    }

    fn step(&mut self) -> Next {
        match self.operation {
            Operation::Idle => Next::Wait(Operation::Idle),
            Operation::Ended(result) => Next::End(result),
            Operation::ReadCommand(argument) => self.read_command(argument),
            Operation::ReadToken(questions) => self.read_token(questions),
            Operation::WriteCommand(argument) => self.write_command(argument),
            Operation::WriteBusy(questions) => self.write_busy(questions),
        }
    }

    /// CMD18, then the first look for the start token.
    fn read_command(&mut self, argument: u32) -> Next {
        let command = SpiCommand::new(18, argument, SpiResponseKind::R1);
        if let Err(error) = self.command(&command) {
            return Next::End(Err(error));
        }
        self.read_token(0)
    }

    /// Looks for the start token in [`BYTES_PER_QUESTION`] bytes, and reads the block after it.
    fn read_token(&mut self, questions: u32) -> Next {
        for _ in 0..BYTES_PER_QUESTION {
            let token = match self.link.byte(0xFF) {
                Ok(token) => token,
                Err(error) => return Next::End(Err(Error::Link(error))),
            };
            if token == START_TOKEN {
                let result = self.link.data(&mut *self.block).map_err(Error::Link);
                self.read_done = result.is_ok();
                self.open_read = self.open_read.and_then(|block| block.checked_add(1));
                return Next::End(result);
            }
            if token != 0xFF {
                // A data error token: the bits of the error.
                return Next::End(Err(Error::Card(u32::from(token))));
            }
        }
        let questions = questions.saturating_add(1);
        if questions >= MAX_READ_QUESTIONS {
            return Next::End(Err(Error::Link(LinkError::Timeout)));
        }
        Next::Wait(Operation::ReadToken(questions))
    }

    /// CMD24, the data block and its data response, then the first look for the end of the busy
    /// signal.
    fn write_command(&mut self, argument: u32) -> Next {
        let command = SpiCommand::new(24, argument, SpiResponseKind::R1);
        if let Err(error) = self.command(&command) {
            return Next::End(Err(error));
        }
        if let Err(error) = self.send_block() {
            return Next::End(Err(Error::Link(error)));
        }
        match self.data_response() {
            Ok(DataResponse::Accepted) => self.write_busy(0),
            Ok(DataResponse::CrcError) => Next::End(Err(Error::Link(LinkError::Crc))),
            Ok(DataResponse::WriteError) => Next::End(Err(Error::Card(0x0D))),
            Err(error) => Next::End(Err(Error::Link(error))),
        }
    }

    /// Sends a command whose R1 shall be zero.
    fn command(&mut self, command: &SpiCommand) -> Result<(), Error> {
        let r1 = self.link.send(command).map_err(Error::Link)?;
        if r1 != 0 {
            return Err(Error::Card(u32::from(r1)));
        }
        Ok(())
    }

    /// One byte of gap, the start token, the block and its CRC16.
    fn send_block(&mut self) -> Result<(), LinkError> {
        self.link.write_all(&[0xFF, START_TOKEN])?;
        self.link.write_all(&*self.block)?;
        self.link.write_all(&crc16(&*self.block).to_be_bytes())
    }

    /// Reads the data response token: the first byte of the form `xxx0sss1`.
    fn data_response(&mut self) -> Result<DataResponse, LinkError> {
        for _ in 0..MAX_RESPONSE_BYTES {
            let token = self.link.byte(0xFF)?;
            if token & 0x11 == 0x01 {
                return DataResponse::decode(token).ok_or(LinkError::Transfer);
            }
        }
        Err(LinkError::Timeout)
    }

    /// Looks for the end of the busy signal in [`BYTES_PER_QUESTION`] bytes: the card holds its
    /// data output low while it programs the block.
    fn write_busy(&mut self, questions: u32) -> Next {
        for _ in 0..BYTES_PER_QUESTION {
            match self.link.byte(0xFF) {
                Ok(0) => {}
                Ok(_) => return Next::End(Ok(())),
                Err(error) => return Next::End(Err(Error::Link(error))),
            }
        }
        let questions = questions.saturating_add(1);
        if questions >= MAX_WRITE_QUESTIONS {
            return Next::End(Err(Error::Link(LinkError::Timeout)));
        }
        Next::Wait(Operation::WriteBusy(questions))
    }
}

impl<B: SpiBus, P: OutputPin> SplitDevice<BLOCK> for SpiCard<B, P> {
    type Error = Error;
    type Align = A4;

    fn start_read(&mut self, block_address: u32) -> Result<(), Started> {
        self.begin(block_address, false)
    }

    fn start_write(
        &mut self,
        block_address: u32,
        data: &Aligned<A4, [u8; BLOCK]>,
    ) -> Result<(), Started> {
        self.begin(block_address, true)?;
        if matches!(self.operation, Operation::WriteCommand(_)) {
            *self.block = **data;
        }
        Ok(())
    }

    /// The size is known from the initialisation, so the question ends at once.
    fn start_size(&mut self) -> Result<(), Started> {
        if self.operation != Operation::Idle {
            return Err(Started);
        }
        self.read_done = false;
        self.operation = Operation::Ended(Ok(()));
        Ok(())
    }

    fn progress(&mut self) -> Progress<Error> {
        if self.operation == Operation::Idle {
            return Progress::Idle;
        }
        match self.step() {
            Next::End(result) => {
                if result.is_err() {
                    let _ = self.stop_read();
                }
                if self.open_read.is_none() {
                    self.link.end();
                }
                self.operation = Operation::Idle;
                Progress::Done(result)
            }
            Next::Wait(operation) => {
                self.operation = operation;
                Progress::Wait(PAUSE_US)
            }
        }
    }

    /// Gives the block of the last read, or zeros when the last operation was not a read that
    /// ended without an error.
    ///
    /// @relation(SPH-LIB-BLK-005, scope=function)
    fn take_read(&mut self, data: &mut Aligned<A4, [u8; BLOCK]>) {
        if !self.read_done {
            **data = [0; BLOCK];
            return;
        }
        **data = *self.block;
    }

    fn take_size(&self) -> u64 {
        self.card.blocks.saturating_mul(512)
    }
}
