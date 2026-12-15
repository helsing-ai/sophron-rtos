// @relation(SPH-DRV-STM32H7-003, SPH-DRV-STM32H7-004, SPH-PORT-039, SPH-LIB-BLK-003, SPH-PORT-057, SPH-LIB-BLK-005, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the SDMMC peripheral of the STM32H7 family for an SD card, behind the split-phase block
//! device interface (SPH-DRV-STM32H7-003, SPH-LIB-BLK-003).
//!
//! One driver serves each instance of the peripheral. The registers, the DMA buffer, the card detect
//! switch and the kernel clock are parameters, and the driver holds no address of a board. The protocol
//! core gives the commands and the card initialisation as steps (SPH-LIB-SD-002). The internal DMA moves
//! each block to and from a DMA buffer of the task, which is not cached (SPH-BLD-018).
//!
//! # Use
//!
//! Use [`Sdmmc`] in the task that owns the peripheral. The driver implements `SplitDevice`, so a block
//! driver task or a storage crate sees a split-phase device.
//!
//! The driver never waits for the card. A start sets up the operation. Each progress question runs at
//! most one step: it reads the end of the last command or of the data transfer, and sends the next
//! command. A pause that the specification requires is a [`Progress::Wait`], which the task spends in a
//! receive. The peripheral sets its end flag after the card leaves the busy state of a write, so the
//! driver asks the card for no status.
//!
//! The driver identifies the card at its first operation, and again after an operation fails
//! (SPH-DRV-STM32H7-004). The one loop waits for the command path to become idle before a command, and ends
//! after a bounded number of reads (SPH-PORT-039).
//!
//! # Features
//!
//! - `task`: the register access and the DMA buffer through the handles that the start code gives a
//!   task (SPH-PORT-042, SPH-BLD-018).
//! - `model`: the access of a test to its model of the peripheral while the driver holds it.
//!
//! # Example
//!
//! The driver on a board with a card detect switch and no card in the slot. The operation ends at the
//! first progress question with [`Error::NoCard`], which is a normal state.
//!
//! ```rust
//! use hs_sophron_block_device::{Progress, SplitDevice};
//! use hs_sophron_stm32h7_sdmmc::{CardDetect, Config, DmaBlock, Error, Registers, Sdmmc};
//!
//! struct Unused;
//!
//! impl Registers for Unused {
//!     fn read(&mut self, _offset: u32) -> u32 {
//!         0
//!     }
//!     fn write(&mut self, _offset: u32, _value: u32) {}
//! }
//!
//! struct Buffer([u8; 512]);
//!
//! impl DmaBlock for Buffer {
//!     fn address(&self) -> u32 {
//!         0x2400_0000
//!     }
//!     fn load(&mut self, block: &[u8; 512]) {
//!         self.0 = *block;
//!     }
//!     fn store(&mut self, block: &mut [u8; 512]) {
//!         *block = self.0;
//!     }
//! }
//!
//! struct EmptySlot;
//!
//! impl CardDetect for EmptySlot {
//!     fn present(&mut self) -> bool {
//!         false
//!     }
//! }
//!
//! let config = Config { kernel_hz: 240_000_000 };
//! let mut sdmmc = Sdmmc::new(Unused, Buffer([0; 512]), EmptySlot, config);
//! assert!(sdmmc.start_read(0).is_ok());
//! assert_eq!(sdmmc.progress(), Progress::Done(Err(Error::NoCard)));
//! ```
//!
//! # Requirements
//!
//! SPH-DRV-STM32H7-003, SPH-DRV-STM32H7-004, SPH-PORT-039 and SPH-LIB-BLK-003.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

pub mod registers;

use hs_sophron_block_device::{A4, Aligned, Progress, SplitDevice, Started};
use hs_sophron_sd::{
    Bus, Card, CardStatus, Command, Init, LinkError, Response, ResponseKind, Step, block_argument,
};
use registers::*;

/// The size of a block in bytes.
const BLOCK: usize = 512;
/// The largest bus clock of the identification (SD Physical Layer Specification, section 6.4.1).
const IDENTIFICATION_HZ: u32 = 400_000;
/// The largest bus clock of the default speed.
const TRANSFER_HZ: u32 = 25_000_000;
/// The largest number of status reads in a wait for the command path to become idle.
const MAX_POLLS: u32 = 1_000;
/// The data timeout in card clock periods: 250 ms at 25 MHz, the write timeout of the SD
/// specification, section 4.6.2.2. The peripheral ends a transfer with a timeout error when the
/// card holds the data line busy longer.
const DATA_TIMEOUT: u32 = 6_250_000;
/// The microseconds of 74 card clock periods at the identification clock, after power-on
/// (section 6.4.1.1).
const POWER_UP_US: u32 = 74 * 1_000_000 / IDENTIFICATION_HZ + 1;
/// The flags of SDMMC_STAR of an error of a data transfer.
const DATA_FAILURES: u32 = STA_DCRCFAIL | STA_DTIMEOUT | STA_TXUNDERR | STA_RXOVERR | STA_IDMATE;
/// The flags of SDMMC_STAR that end a data transfer: its end, or an error.
const DATA_DONE: u32 = STA_DATAEND | DATA_FAILURES;
/// The interrupts of a data transfer, in SDMMC_MASKR: its end, or an error. The IDMA error has no
/// enable bit; it ends the transfer with a data error.
const DATA_INTERRUPTS: u32 = STA_DATAEND | STA_DCRCFAIL | STA_DTIMEOUT | STA_TXUNDERR | STA_RXOVERR;
/// The flags of SDMMC_STAR that end a command, and its interrupts in SDMMC_MASKR.
const COMMAND_DONE: u32 = STA_CMDSENT | STA_CMDREND | STA_CCRCFAIL | STA_CTIMEOUT;

/// The access to the registers of one SDMMC, at offsets from its base.
pub trait Registers {
    /// Reads the word register at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the word register at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// The DMA buffer of one block, which the internal DMA reads and writes.
pub trait DmaBlock {
    /// The bus address of the buffer, word aligned.
    fn address(&self) -> u32;
    /// Copies `block` into the buffer.
    fn load(&mut self, block: &[u8; BLOCK]);
    /// Copies the buffer into `block`.
    fn store(&mut self, block: &mut [u8; BLOCK]);
}

/// The card detect switch of the board.
pub trait CardDetect {
    /// Tells whether a card is in the slot.
    fn present(&mut self) -> bool;
}

/// No card detect switch: the card shows its presence by its answer to CMD0 and CMD8
/// (SPH-DRV-STM32H7-004).
pub struct NoDetect;

impl CardDetect for NoDetect {
    fn present(&mut self) -> bool {
        true
    }
}

/// The facts of the chip that the driver needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// The kernel clock of the peripheral in hertz.
    pub kernel_hz: u32,
}

/// A failure of an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// No card is in the slot: a normal state, not a fault (SPH-LIB-EXFAT-005).
    NoCard,
    /// The card protocol failed.
    Protocol(hs_sophron_sd::Error),
    /// The link to the card failed.
    Link(LinkError),
}

/// What an operation does after the card is identified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Request {
    Read(u32),
    Write(u32),
    Size,
}

/// The place of the driver in its operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// No operation.
    Idle,
    /// The card clock runs; the next progress question starts the power-up pause.
    PowerUp(Request),
    /// The identification waits for a pause to end, then continues with this step.
    Paused(Request, Step),
    /// A command of the identification runs.
    Command(Request, Command),
    /// The command of a data transfer runs.
    TransferCommand(Command),
    /// The data of a transfer moves: the command that started it.
    Transfer(Command),
    /// The operation ended with this result, which the next progress question gives.
    Ended(Result<(), Error>),
}

/// The SDMMC peripheral with an SD card.
pub struct Sdmmc<R: Registers, B: DmaBlock, D: CardDetect> {
    registers: R,
    buffer: B,
    detect: D,
    config: Config,
    card: Option<Card>,
    init: Option<Init>,
    phase: Phase,
    /// True when the last operation was a read that ended without an error (SPH-LIB-BLK-005).
    read_done: bool,
}

impl<R: Registers, B: DmaBlock, D: CardDetect> Sdmmc<R, B, D> {
    /// Creates the driver. It makes no access before the first operation.
    pub fn new(registers: R, buffer: B, detect: D, config: Config) -> Sdmmc<R, B, D> {
        Sdmmc {
            registers,
            buffer,
            detect,
            config,
            card: None,
            init: None,
            phase: Phase::Idle,
            read_done: false,
        }
    }

    /// Gives the registers, the buffer and the switch back.
    pub fn release(self) -> (R, B, D) {
        (self.registers, self.buffer, self.detect)
    }

    /// Gives `change` the registers, so that a test can change its model between two calls.
    #[cfg(feature = "model")]
    pub fn registers_mut(&mut self, change: impl FnOnce(&mut R)) {
        change(&mut self.registers);
    }

    /// Starts an operation: its transfer when the card is identified, else the identification
    /// first (SPH-DRV-STM32H7-004).
    fn begin(&mut self, request: Request) -> Result<(), Started> {
        if self.phase != Phase::Idle {
            return Err(Started);
        }
        self.read_done = false;
        if !self.detect.present() {
            self.card = None;
            self.phase = Phase::Ended(Err(Error::NoCard));
            return Ok(());
        }
        self.phase = match self.card {
            Some(card) => self.start_request(request, card),
            None => self.power_up(request),
        };
        Ok(())
    }

    /// Starts the card clock at the identification clock.
    fn power_up(&mut self, request: Request) -> Phase {
        self.registers.write(POWER, 0);
        self.set_bus(Bus::Identification);
        self.registers.write(DTIMER, DATA_TIMEOUT);
        self.registers.write(POWER, POWER_ON);
        Phase::PowerUp(request)
    }

    /// Sets the clock and the width of the bus.
    fn set_bus(&mut self, bus: Bus) {
        let (hz, four_bits) = match bus {
            Bus::Identification => (IDENTIFICATION_HZ, false),
            Bus::Transfer => (TRANSFER_HZ, true),
        };
        let divider = clock_divider(self.config.kernel_hz, hz);
        let width = u32::from(four_bits) << CLKCR_WIDBUS_SHIFT;
        self.registers.write(CLKCR, divider | width | CLKCR_HWFC_EN);
    }

    /// Sends a command with the interrupt of its end enabled, and does not wait for its end.
    fn send(&mut self, command: Command) -> Result<(), Error> {
        if !self.idle() {
            return Err(Error::Link(LinkError::Timeout));
        }
        self.registers.write(ICR, ICR_ALL);
        self.registers.write(MASKR, COMMAND_DONE);
        self.registers.write(ARGR, command.argument);
        let data = if command.reads_data() || command.writes_data() {
            CMDR_CMDTRANS
        } else {
            0
        };
        self.registers.write(
            CMDR,
            u32::from(command.index)
                | wait_response(command.response) << CMDR_WAITRESP_SHIFT
                | data
                | CMDR_CPSMEN,
        );
        Ok(())
    }

    /// Tells whether the command path is idle, after a bounded number of reads.
    fn idle(&mut self) -> bool {
        for _ in 0..MAX_POLLS {
            if self.registers.read(STAR) & STA_CPSMACT == 0 {
                return true;
            }
        }
        false
    }

    /// Gives the response of the command that ended, or `None` while it runs.
    fn command_end(&mut self, command: Command) -> Option<Result<Response, LinkError>> {
        let status = self.registers.read(STAR);
        if status & COMMAND_DONE == 0 {
            return None;
        }
        self.registers.write(ICR, COMMAND_DONE);
        if status & STA_CTIMEOUT != 0 {
            return Some(Err(LinkError::Timeout));
        }
        // R3 carries no valid CRC, so the controller reports CCRCFAIL for it.
        let crc_checked = command.response != ResponseKind::ShortNoCrc;
        if crc_checked && status & STA_CCRCFAIL != 0 {
            return Some(Err(LinkError::Crc));
        }
        Some(Ok(self.response(command.response)))
    }

    /// Gives the response registers of a command.
    fn response(&mut self, kind: ResponseKind) -> Response {
        match kind {
            ResponseKind::None => Response::None,
            ResponseKind::Short | ResponseKind::ShortNoCrc => {
                Response::Short(self.registers.read(RESP1))
            }
            ResponseKind::Long => Response::Long([
                self.registers.read(RESP1),
                self.registers.read(RESP2),
                self.registers.read(RESP3),
                self.registers.read(RESP4),
            ]),
        }
    }

    /// Runs one step of the identification, and gives the next phase and the progress.
    ///
    /// A change of the bus needs no wait, so the driver sets it and runs the step after it in
    /// the same call. The sequence holds at most one change of the bus before its end, so a
    /// second one is a fault of the sequence. The step after it is not a recursive call, so the
    /// stack use stays statically bounded.
    fn identify(&mut self, request: Request, step: Step) -> (Phase, Progress<Error>) {
        let step = match step {
            Step::Bus(bus) => {
                self.set_bus(bus);
                let Some(mut init) = self.init else {
                    return self.fail(Error::Protocol(hs_sophron_sd::Error::BadResponse));
                };
                let next = init.resume();
                self.init = Some(init);
                next
            }
            step => step,
        };
        match step {
            Step::Command(command) => match self.send(command) {
                Ok(()) => (Phase::Command(request, command), Progress::Busy),
                Err(error) => self.fail(error),
            },
            Step::Pause(microseconds) => {
                let Some(mut init) = self.init else {
                    return self.fail(Error::Protocol(hs_sophron_sd::Error::BadResponse));
                };
                let next = init.resume();
                self.init = Some(init);
                (Phase::Paused(request, next), Progress::Wait(microseconds))
            }
            Step::Bus(_) => self.fail(Error::Protocol(hs_sophron_sd::Error::BadResponse)),
            Step::Done(Ok(card)) => {
                self.card = Some(card);
                self.init = None;
                let phase = self.start_request(request, card);
                self.settle(phase)
            }
            Step::Done(Err(hs_sophron_sd::Error::NoCard)) => self.fail(Error::NoCard),
            Step::Done(Err(error)) => self.fail(Error::Protocol(error)),
        }
    }

    /// Gives the progress of a phase that the driver just entered: an operation that ended at
    /// once gives its end now.
    fn settle(&mut self, phase: Phase) -> (Phase, Progress<Error>) {
        if let Phase::Ended(result) = phase {
            return (Phase::Idle, Progress::Done(result));
        }
        (phase, Progress::Busy)
    }

    /// Ends the operation with an error, and forgets the card, so that the next operation
    /// identifies it again (SPH-DRV-STM32H7-004).
    fn fail(&mut self, error: Error) -> (Phase, Progress<Error>) {
        self.stop_data();
        self.card = None;
        self.init = None;
        (Phase::Idle, Progress::Done(Err(error)))
    }

    /// Starts the work of a request on an identified card.
    fn start_request(&mut self, request: Request, card: Card) -> Phase {
        let (block, read) = match request {
            Request::Size => return Phase::Ended(Ok(())),
            Request::Read(block) => (block, true),
            Request::Write(block) => (block, false),
        };
        let Some(argument) = block_argument(&card, block) else {
            return Phase::Ended(Err(Error::Protocol(hs_sophron_sd::Error::OutOfRange)));
        };
        self.prepare_data(read);
        let command = if read {
            Command::read_block(argument)
        } else {
            Command::write_block(argument)
        };
        if let Err(error) = self.send(command) {
            self.stop_data();
            self.card = None;
            return Phase::Ended(Err(error));
        }
        Phase::TransferCommand(command)
    }

    /// Sets the data path for one block in the direction of `read`: the length, the internal DMA
    /// and the direction, before the command that starts it (RM0433, section 55.5.6).
    fn prepare_data(&mut self, read: bool) {
        self.registers.write(ICR, ICR_ALL);
        self.registers.write(DTIMER, DATA_TIMEOUT);
        self.registers.write(DLENR, 512);
        let address = self.buffer.address();
        self.registers.write(IDMABASE0R, address);
        self.registers.write(IDMACTRLR, IDMACTRL_IDMAEN);
        let direction = if read { DCTRL_DTDIR } else { 0 };
        self.registers
            .write(DCTRL, 9 << DCTRL_DBLOCKSIZE_SHIFT | direction);
    }

    /// Ends the data path: the internal DMA and the interrupt are off.
    fn stop_data(&mut self) {
        self.registers.write(MASKR, 0);
        self.registers.write(IDMACTRLR, 0);
        self.registers.write(ICR, ICR_ALL);
    }

    /// The step after the response to the command of a data transfer: the data moves, or the
    /// operation ends with the error of the response.
    fn transfer_response(
        &mut self,
        command: Command,
        response: Result<Response, LinkError>,
    ) -> (Phase, Progress<Error>) {
        let Ok(Response::Short(bits)) = response else {
            return self.fail(Error::Link(link_error(response)));
        };
        if let Some(error) = CardStatus(bits).error() {
            return self.fail(Error::Protocol(hs_sophron_sd::Error::Card(error)));
        }
        self.registers.write(MASKR, DATA_INTERRUPTS);
        self.transfer(command)
    }

    /// The progress of the data transfer of `command`. A read that ends without an error makes the
    /// DMA buffer the block that a take gives (SPH-LIB-BLK-005).
    fn transfer(&mut self, command: Command) -> (Phase, Progress<Error>) {
        let status = self.registers.read(STAR);
        if status & DATA_DONE == 0 {
            return (Phase::Transfer(command), Progress::Busy);
        }
        self.stop_data();
        let result = transfer_result(status);
        if result.is_err() {
            self.card = None;
        }
        self.read_done = result.is_ok() && command.reads_data();
        (Phase::Idle, Progress::Done(result))
    }

    /// Runs one step of the operation, and gives the next phase and the progress.
    fn step(&mut self) -> (Phase, Progress<Error>) {
        match self.phase {
            Phase::Idle => (Phase::Idle, Progress::Idle),
            Phase::Ended(result) => (Phase::Idle, Progress::Done(result)),
            Phase::PowerUp(request) => {
                let (init, first) = Init::start();
                self.init = Some(init);
                (Phase::Paused(request, first), Progress::Wait(POWER_UP_US))
            }
            Phase::Paused(request, next) => self.identify(request, next),
            Phase::Command(request, command) => {
                let Some(response) = self.command_end(command) else {
                    return (self.phase, Progress::Busy);
                };
                let Some(mut init) = self.init else {
                    return self.fail(Error::Protocol(hs_sophron_sd::Error::BadResponse));
                };
                let next = init.answer(response);
                self.init = Some(init);
                self.identify(request, next)
            }
            Phase::TransferCommand(command) => {
                let Some(response) = self.command_end(command) else {
                    return (self.phase, Progress::Busy);
                };
                self.transfer_response(command, response)
            }
            Phase::Transfer(command) => self.transfer(command),
        }
    }
}

impl<R: Registers, B: DmaBlock, D: CardDetect> SplitDevice<BLOCK> for Sdmmc<R, B, D> {
    type Error = Error;
    type Align = A4;

    fn start_read(&mut self, block_address: u32) -> Result<(), Started> {
        self.begin(Request::Read(block_address))
    }

    fn start_write(
        &mut self,
        block_address: u32,
        data: &Aligned<A4, [u8; BLOCK]>,
    ) -> Result<(), Started> {
        if self.phase != Phase::Idle {
            return Err(Started);
        }
        self.buffer.load(data);
        self.begin(Request::Write(block_address))
    }

    fn start_size(&mut self) -> Result<(), Started> {
        self.begin(Request::Size)
    }

    fn progress(&mut self) -> Progress<Error> {
        let (phase, progress) = self.step();
        self.phase = phase;
        progress
    }

    /// Gives the block in the DMA buffer, or zeros when the last operation was not a read that
    /// ended without an error.
    ///
    /// @relation(SPH-LIB-BLK-005, scope=function)
    fn take_read(&mut self, data: &mut Aligned<A4, [u8; BLOCK]>) {
        if !self.read_done {
            **data = [0; BLOCK];
            return;
        }
        self.buffer.store(data);
    }

    fn take_size(&self) -> u64 {
        let Some(card) = self.card else {
            return 0;
        };
        card.blocks.saturating_mul(512)
    }
}

/// Gives the result of a transfer whose end flags are set.
fn transfer_result(status: u32) -> Result<(), Error> {
    if status & STA_DCRCFAIL != 0 {
        return Err(Error::Link(LinkError::Crc));
    }
    if status & STA_DTIMEOUT != 0 {
        return Err(Error::Link(LinkError::Timeout));
    }
    if status & DATA_FAILURES != 0 {
        return Err(Error::Link(LinkError::Transfer));
    }
    Ok(())
}

/// Gives the CLKCR divider for a card clock of at most `hz` from `kernel_hz`: the clock is
/// `kernel_hz / (2 × divider)` (RM0433, section 55.10.2).
fn clock_divider(kernel_hz: u32, hz: u32) -> u32 {
    let ratio = kernel_hz.div_ceil(hz.max(1));
    ratio.div_ceil(2).clamp(1, 0x3FF)
}

fn link_error(result: Result<Response, LinkError>) -> LinkError {
    let Err(error) = result else {
        return LinkError::Transfer;
    };
    error
}

/// The WAITRESP field of a response kind.
fn wait_response(kind: ResponseKind) -> u32 {
    match kind {
        ResponseKind::None => 0b00,
        ResponseKind::Short => 0b01,
        ResponseKind::ShortNoCrc => 0b10,
        ResponseKind::Long => 0b11,
    }
}

#[cfg(feature = "task")]
mod task {
    //! The register access and the DMA buffer through the handles that the start code gives a
    //! task (SPH-PORT-042, SPH-BLD-018).

    use crate::{BLOCK, DmaBlock, Registers};
    use hs_sophron_task_rt::{DmaBuffer, Region};

    impl Registers for Region {
        fn read(&mut self, offset: u32) -> u32 {
            Region::read(self, offset)
        }

        fn write(&mut self, offset: u32, value: u32) {
            Region::write(self, offset, value);
        }
    }

    impl DmaBlock for DmaBuffer {
        fn address(&self) -> u32 {
            DmaBuffer::address(self)
        }

        fn load(&mut self, block: &[u8; BLOCK]) {
            if let Some(target) = self.bytes().get_mut(..BLOCK) {
                target.copy_from_slice(block);
            }
        }

        fn store(&mut self, block: &mut [u8; BLOCK]) {
            if let Some(source) = self.bytes().get(..BLOCK) {
                block.copy_from_slice(source);
            }
        }
    }
}
