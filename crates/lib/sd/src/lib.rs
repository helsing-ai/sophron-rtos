// @relation(SPH-LIB-SD-001, SPH-LIB-SD-002, SPH-LIB-SD-003, SPH-LIB-SD-004, SPH-LIB-SD-005, SPH-LIB-SD-006, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Protocol core of an SD memory card in SD mode with a 4-bit bus (SPH-LIB-SD-001), and in SPI
//! mode in the module [`spi`] (SPH-LIB-SD-004, SPH-LIB-SD-005). With the feature `spi-card`, the module
//! `spi_card` serves a card on an `embedded-hal` SPI bus as a split-phase block device
//! (SPH-LIB-SD-006).
//!
//! The crate gives the commands and their arguments, the decoding of the responses, and the order of
//! the card initialisation of the SD Physical Layer Simplified Specification, section 4.2
//! (SPH-LIB-SD-002). It holds no register, no detail of one controller and no wait. The host tests give
//! a model of a card.
//!
//! # Use
//!
//! Use the crate in the driver of a card controller. The driver sends each command, and gives back the
//! response or the failure of the link.
//!
//! 1. Call [`Init::start`] with the bus set to [`Bus::Identification`]. It gives the first [`Step`].
//! 2. Act on the step. For a [`Step::Command`], send the command and call [`Init::answer`] with its
//!    response. For a [`Step::Pause`] or a [`Step::Bus`], wait or set the bus, then call
//!    [`Init::resume`].
//! 3. Stop at [`Step::Done`]. It holds the [`Card`] or the [`Error`].
//! 4. For each block read or write, take the command argument from [`block_argument`]
//!    (SPH-LIB-SD-003). A high capacity card takes a block address and a standard capacity card takes
//!    a byte address.
//!
//! # Example
//!
//! A slot with no card: no response comes to CMD8, so the initialisation ends with [`Error::NoCard`].
//!
//! ```rust
//! use hs_sophron_sd::{Card, Error, Init, LinkError, Response, Step, block_argument};
//!
//! let (mut init, first) = Init::start();
//! // CMD0 has no response.
//! assert!(matches!(first, Step::Command(_)));
//! let second = init.answer(Ok(Response::None));
//! // CMD8 gets no answer from an empty slot.
//! assert!(matches!(second, Step::Command(_)));
//! let end = init.answer(Err(LinkError::Timeout));
//! assert_eq!(end, Step::Done(Err(Error::NoCard)));
//!
//! // The argument of a block command depends on the capacity class.
//! let standard = Card { rca: 1, high_capacity: false, blocks: 100 };
//! assert_eq!(block_argument(&standard, 2), Some(1024));
//! let high = Card { rca: 1, high_capacity: true, blocks: 100 };
//! assert_eq!(block_argument(&high, 2), Some(2));
//! assert_eq!(block_argument(&high, 100), None);
//! ```
//!
//! # Requirements
//!
//! SPH-LIB-SD-001 to SPH-LIB-SD-006.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

pub mod spi;
#[cfg(feature = "spi-card")]
pub mod spi_card;

/// The size of a block in bytes. A high capacity card has this block size; a standard capacity
/// card gets it with CMD16.
pub const BLOCK_BYTES: u32 = 512;

/// The largest number of ACMD41 commands in the initialisation. With a pause of [`READY_PAUSE_US`]
/// between two, it is the 1 s in which a card shall become ready (SD Physical Layer Specification,
/// section 4.2.3).
pub const MAX_READY_POLLS: u32 = 1000;
/// The pause between two ACMD41 commands, in microseconds.
pub const READY_PAUSE_US: u32 = 1000;

/// The response that a command expects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseKind {
    /// No response.
    None,
    /// A 48-bit response with a CRC.
    Short,
    /// A 48-bit response with no valid CRC: R3, the OCR.
    ShortNoCrc,
    /// A 136-bit response: R2, the CID or the CSD.
    Long,
}

/// The data transfer that a command starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Data {
    /// No data.
    None,
    /// One block from the card.
    Read,
    /// One block to the card.
    Write,
}

/// One command to the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    /// The command index.
    pub index: u8,
    /// The argument.
    pub argument: u32,
    /// The response that the command expects.
    pub response: ResponseKind,
    /// The data transfer that the command starts.
    pub data: Data,
}

impl Command {
    const fn new(index: u8, argument: u32, response: ResponseKind) -> Command {
        Command {
            index,
            argument,
            response,
            data: Data::None,
        }
    }

    /// CMD0: puts each card in the idle state.
    pub const fn go_idle() -> Command {
        Command::new(0, 0, ResponseKind::None)
    }

    /// CMD8: states the host supply of 2.7 V to 3.6 V and a check pattern. A card of version 2 or
    /// later echoes both.
    pub const fn send_if_cond() -> Command {
        Command::new(8, 0x1AA, ResponseKind::Short)
    }

    /// CMD55: the next command is an application command, for the card of address `rca`.
    pub const fn app_command(rca: u16) -> Command {
        Command::new(55, (rca as u32) << 16, ResponseKind::Short)
    }

    /// ACMD41: asks the card to start, with the high capacity support bit and a supply of 2.7 V
    /// to 3.6 V.
    pub const fn send_op_cond() -> Command {
        Command::new(41, 1 << 30 | 0x00FF_8000, ResponseKind::ShortNoCrc)
    }

    /// CMD2: asks the card for its CID.
    pub const fn all_send_cid() -> Command {
        Command::new(2, 0, ResponseKind::Long)
    }

    /// CMD3: asks the card for its relative address.
    pub const fn send_relative_address() -> Command {
        Command::new(3, 0, ResponseKind::Short)
    }

    /// CMD9: asks the card of address `rca` for its CSD.
    pub const fn send_csd(rca: u16) -> Command {
        Command::new(9, (rca as u32) << 16, ResponseKind::Long)
    }

    /// CMD7: selects the card of address `rca`, which enters the transfer state.
    pub const fn select(rca: u16) -> Command {
        Command::new(7, (rca as u32) << 16, ResponseKind::Short)
    }

    /// ACMD6: sets the 4-bit bus.
    pub const fn four_bit_bus() -> Command {
        Command::new(6, 2, ResponseKind::Short)
    }

    /// CMD16: sets blocks of [`BLOCK_BYTES`] on a standard capacity card.
    pub const fn set_block_length() -> Command {
        Command::new(16, BLOCK_BYTES, ResponseKind::Short)
    }

    /// CMD13: asks the card of address `rca` for its status.
    pub const fn send_status(rca: u16) -> Command {
        Command::new(13, (rca as u32) << 16, ResponseKind::Short)
    }

    /// CMD17: reads one block at the argument that [`block_argument`] gives.
    pub const fn read_block(argument: u32) -> Command {
        Command {
            data: Data::Read,
            ..Command::new(17, argument, ResponseKind::Short)
        }
    }

    /// CMD24: writes one block at the argument that [`block_argument`] gives.
    pub const fn write_block(argument: u32) -> Command {
        Command {
            data: Data::Write,
            ..Command::new(24, argument, ResponseKind::Short)
        }
    }

    /// Tells whether the command reads a block from the card.
    pub fn reads_data(&self) -> bool {
        self.data == Data::Read
    }

    /// Tells whether the command writes a block to the card.
    pub fn writes_data(&self) -> bool {
        self.data == Data::Write
    }
}

/// The response of a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Response {
    /// No response.
    None,
    /// The 32 bits of a short response.
    Short(u32),
    /// The 128 bits of a long response, bits 127 to 96 first. Bit 0 is zero.
    Long([u32; 4]),
}

/// A failure of the link to the card, as the controller reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkError {
    /// No response, or no data, within the time of the controller.
    Timeout,
    /// The CRC of a response or of a data block is wrong.
    Crc,
    /// The controller could not move the data in time, or its DMA failed.
    Transfer,
}

/// A failure of the card protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// No card answers CMD8: the slot is empty, or the card is of version 1.
    NoCard,
    /// The card is not ready after [`MAX_READY_POLLS`] ACMD41 commands.
    NotReady,
    /// A response does not decode.
    BadResponse,
    /// The card status of a response holds an error: the bits of the status.
    Card(u32),
    /// The block address is at or past the capacity of the card.
    OutOfRange,
    /// The link failed.
    Link(LinkError),
}

/// The bus setting of the controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bus {
    /// A 1-bit bus at 400 kHz or less, for the identification.
    Identification,
    /// A 4-bit bus at the default speed of 25 MHz or less, for the data transfer.
    Transfer,
}

/// The status of a card, as an R1 response gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardStatus(pub u32);

impl CardStatus {
    /// The error bits: out of range, address, block length, erase sequence, erase parameter, write
    /// protect, lock failure, command CRC, illegal command, card ECC, controller, general error,
    /// CSD overwrite and authentication sequence.
    const ERRORS: u32 = 0xFDF9_0008;

    /// Gives the error bits of the status, or `None` when it holds no error.
    pub fn error(&self) -> Option<u32> {
        let bits = self.0 & CardStatus::ERRORS;
        if bits == 0 {
            return None;
        }
        Some(bits)
    }

    /// Gives the current state: 4 is the transfer state, 7 the programming state.
    pub fn state(&self) -> u32 {
        (self.0 >> 9) & 0xF
    }

    /// Tells whether the card takes a new data block.
    pub fn ready_for_data(&self) -> bool {
        self.0 & 1 << 8 != 0
    }
}

/// A card that the initialisation identified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    /// The relative card address.
    pub rca: u16,
    /// True for a high capacity card, which takes block addresses.
    pub high_capacity: bool,
    /// The capacity in blocks of [`BLOCK_BYTES`].
    pub blocks: u64,
}

/// Gives the argument of a block read or write: the block address on a high capacity card, the
/// byte address on a standard capacity card (SPH-LIB-SD-003). Gives `None` for a block at or past the
/// capacity of the card.
pub fn block_argument(card: &Card, block: u32) -> Option<u32> {
    if u64::from(block) >= card.blocks {
        return None;
    }
    if card.high_capacity {
        return Some(block);
    }
    block.checked_mul(BLOCK_BYTES)
}

/// What the controller does next in the initialisation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Send the command, and give its response to [`Init::answer`].
    Command(Command),
    /// Wait this number of microseconds, then call [`Init::resume`].
    Pause(u32),
    /// Set the bus, then call [`Init::resume`]. The initialisation starts on
    /// [`Bus::Identification`], which the controller sets before [`Init::start`].
    Bus(Bus),
    /// The initialisation ended with this result.
    Done(Result<Card, Error>),
}

/// The place of the initialisation in its sequence: the command whose response it waits for, or
/// the step that it waits to resume after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    GoIdle,
    Interface,
    AppForReady(u32),
    OpCond(u32),
    ReadyPause(u32),
    Cid,
    Address,
    Csd,
    Select,
    AppForBus,
    BusWidth,
    BlockLength,
    TransferBus,
    Ended(Result<Card, Error>),
}

/// The card initialisation as a machine of steps (SPH-LIB-SD-002). Each step returns at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Init {
    stage: Stage,
    high_capacity: bool,
    rca: u16,
    blocks: u64,
}

impl Init {
    /// Starts the initialisation, and gives its first step: CMD0.
    pub fn start() -> (Init, Step) {
        let init = Init {
            stage: Stage::GoIdle,
            high_capacity: false,
            rca: 0,
            blocks: 0,
        };
        (init, Step::Command(Command::go_idle()))
    }

    /// Takes the response to the command of the last step, and gives the next step.
    pub fn answer(&mut self, response: Result<Response, LinkError>) -> Step {
        let next = self.next(response);
        if let Step::Done(result) = next {
            self.stage = Stage::Ended(result);
        }
        next
    }

    /// Continues after a pause or a change of the bus, and gives the next step.
    pub fn resume(&mut self) -> Step {
        match self.stage {
            Stage::ReadyPause(polls) => self.go(Stage::AppForReady(polls), Command::app_command(0)),
            Stage::TransferBus => self.end(Ok(Card {
                rca: self.rca,
                high_capacity: self.high_capacity,
                blocks: self.blocks,
            })),
            Stage::Ended(result) => Step::Done(result),
            _ => self.end(Err(Error::BadResponse)),
        }
    }

    fn go(&mut self, stage: Stage, command: Command) -> Step {
        self.stage = stage;
        Step::Command(command)
    }

    fn end(&mut self, result: Result<Card, Error>) -> Step {
        self.stage = Stage::Ended(result);
        Step::Done(result)
    }

    fn next(&mut self, response: Result<Response, LinkError>) -> Step {
        if let Stage::Ended(result) = self.stage {
            return Step::Done(result);
        }
        if let Stage::Interface = self.stage {
            return self.interface(response);
        }
        let Ok(response) = response else {
            return self.end(Err(Error::Link(link_error(response))));
        };
        if let Stage::GoIdle = self.stage {
            return self.go(Stage::Interface, Command::send_if_cond());
        }
        if let Stage::OpCond(polls) = self.stage {
            return self.op_cond(response, polls);
        }
        if let Stage::Cid = self.stage {
            return self.go(Stage::Address, Command::send_relative_address());
        }
        if let Stage::Address = self.stage {
            return self.address(response);
        }
        if let Stage::Csd = self.stage {
            return self.csd(response);
        }
        self.status_stage(response)
    }

    /// The stages whose response is a card status.
    fn status_stage(&mut self, response: Response) -> Step {
        let Response::Short(bits) = response else {
            return self.end(Err(Error::BadResponse));
        };
        if let Some(error) = CardStatus(bits).error() {
            return self.end(Err(Error::Card(error)));
        }
        match self.stage {
            Stage::AppForReady(polls) => self.go(Stage::OpCond(polls), Command::send_op_cond()),
            Stage::Select => self.go(Stage::AppForBus, Command::app_command(self.rca)),
            Stage::AppForBus => self.go(Stage::BusWidth, Command::four_bit_bus()),
            Stage::BusWidth if !self.high_capacity => {
                self.go(Stage::BlockLength, Command::set_block_length())
            }
            Stage::BusWidth | Stage::BlockLength => {
                self.stage = Stage::TransferBus;
                Step::Bus(Bus::Transfer)
            }
            _ => self.end(Err(Error::BadResponse)),
        }
    }

    /// The response to CMD8: a card that does not answer is not there, or is of version 1.
    fn interface(&mut self, response: Result<Response, LinkError>) -> Step {
        if response == Err(LinkError::Timeout) {
            return self.end(Err(Error::NoCard));
        }
        let Ok(Response::Short(echo)) = response else {
            return self.end(Err(Error::Link(link_error(response))));
        };
        if echo & 0xFFF != Command::send_if_cond().argument {
            return self.end(Err(Error::BadResponse));
        }
        self.go(Stage::AppForReady(1), Command::app_command(0))
    }

    /// The response to ACMD41: ready, or a pause and another poll, for at most
    /// [`MAX_READY_POLLS`] polls.
    fn op_cond(&mut self, response: Response, polls: u32) -> Step {
        let Response::Short(ocr) = response else {
            return self.end(Err(Error::BadResponse));
        };
        if ocr & 1 << 31 != 0 {
            self.high_capacity = ocr & 1 << 30 != 0;
            return self.go(Stage::Cid, Command::all_send_cid());
        }
        if polls >= MAX_READY_POLLS {
            return self.end(Err(Error::NotReady));
        }
        self.stage = Stage::ReadyPause(polls.saturating_add(1));
        Step::Pause(READY_PAUSE_US)
    }

    /// The response to CMD3: the relative address. An address of zero does not decode.
    fn address(&mut self, response: Response) -> Step {
        let Response::Short(bits) = response else {
            return self.end(Err(Error::BadResponse));
        };
        let Ok(rca) = u16::try_from(bits >> 16) else {
            return self.end(Err(Error::BadResponse));
        };
        if rca == 0 {
            return self.end(Err(Error::BadResponse));
        }
        self.rca = rca;
        self.go(Stage::Csd, Command::send_csd(rca))
    }

    /// The response to CMD9: the capacity.
    fn csd(&mut self, response: Response) -> Step {
        let Response::Long(csd) = response else {
            return self.end(Err(Error::BadResponse));
        };
        let Some(blocks) = capacity(&csd) else {
            return self.end(Err(Error::BadResponse));
        };
        self.blocks = blocks;
        self.go(Stage::Select, Command::select(self.rca))
    }
}

fn link_error(result: Result<Response, LinkError>) -> LinkError {
    let Err(error) = result else {
        return LinkError::Transfer;
    };
    error
}

/// Gives the capacity in blocks of a CSD, of structure version 1 or 2, or `None` for a CSD that
/// does not decode.
pub(crate) fn capacity(csd: &[u32; 4]) -> Option<u64> {
    let [high, upper, lower, _] = *csd;
    let structure = high >> 30;
    if structure == 1 {
        // C_SIZE, bits 69 to 48, counts units of 512 KiB.
        let size = u64::from(((upper & 0x3F) << 16) | (lower >> 16));
        return size.checked_add(1)?.checked_mul(1024);
    }
    if structure != 0 {
        return None;
    }
    // READ_BL_LEN, bits 83 to 80; C_SIZE, bits 73 to 62; C_SIZE_MULT, bits 49 to 47.
    let read_bl_len = (upper >> 16) & 0xF;
    if !(9..=11).contains(&read_bl_len) {
        return None;
    }
    let size = u64::from(((upper & 0x3FF) << 2) | (lower >> 30));
    let mult = (lower >> 15) & 0x7;
    let shift = mult + 2 + read_bl_len - 9;
    size.checked_add(1)?.checked_shl(shift)
}
