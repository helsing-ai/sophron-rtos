// @relation(SPH-LIB-SD-004, SPH-LIB-SD-003, SPH-LIB-SD-005, SPH-PORT-039, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The card initialisation in SPI mode (SPH-LIB-SD-004), from the SD Physical Layer Simplified
//! Specification, section 7.
//!
//! In SPI mode the card answers each command with an R1 byte, and some commands with 4 more bytes
//! (R3, R7) or with a register in a data block (CMD9). SPI mode has no CMD2, CMD3 or CMD7, and gives
//! the capacity class through CMD58. The driver of the bus sends each command with its CRC, reads
//! the response of the kind that the command names, and gives it back. The machine holds no wait.
//!
//! A block moves in a data block: the [`START_TOKEN`], 512 bytes and their [`crc16`]. The card
//! answers a written block with a token that [`DataResponse::decode`] reads (SPH-LIB-SD-005).

use crate::{
    BLOCK_BYTES, Card, Error, LinkError, MAX_READY_POLLS, READY_PAUSE_US, block_argument, capacity,
};

/// The most CMD0 commands of one initialisation. A card that a reset of the processor left in a
/// transfer answers CMD0 after it ends the transfer (SPH-LIB-SD-004).
pub const MAX_GO_IDLE: u32 = 8;
/// R1: the card is in the idle state.
pub const R1_IDLE: u8 = 1;
/// R1: the command is illegal. A card of version 1 answers CMD8 with it.
pub const R1_ILLEGAL: u8 = 1 << 2;
/// The bits of R1 that report an error: erase reset, illegal command, CRC error, erase sequence
/// error, address error and parameter error.
const R1_ERRORS: u8 = 0x7E;

/// The response that a command expects in SPI mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpiResponseKind {
    /// R1: one byte.
    R1,
    /// R3: R1 and the OCR.
    R3,
    /// R7: R1 and the echo of the interface condition.
    R7,
    /// R1 and a register of 16 bytes in a data block, the CSD of CMD9.
    Register,
}

/// One command in SPI mode, with its CRC byte: the CRC7 and the end bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpiCommand {
    /// The command index.
    pub index: u8,
    /// The argument.
    pub argument: u32,
    /// The last byte of the command frame: the CRC7 in bits 7 to 1 and the end bit.
    pub crc: u8,
    /// The response that the command expects.
    pub response: SpiResponseKind,
}

impl SpiCommand {
    pub(crate) const fn new(index: u8, argument: u32, response: SpiResponseKind) -> SpiCommand {
        SpiCommand {
            index,
            argument,
            crc: crc_byte(index, argument),
            response,
        }
    }

    /// CMD0 with the chip select low: the card enters SPI mode and the idle state.
    pub const fn go_idle() -> SpiCommand {
        SpiCommand::new(0, 0, SpiResponseKind::R1)
    }

    /// CMD8: the host supply of 2.7 V to 3.6 V and the check pattern.
    pub const fn send_if_cond() -> SpiCommand {
        SpiCommand::new(8, 0x1AA, SpiResponseKind::R7)
    }

    /// CMD55: the next command is an application command.
    pub const fn app_command() -> SpiCommand {
        SpiCommand::new(55, 0, SpiResponseKind::R1)
    }

    /// ACMD41 with the high capacity support bit.
    pub const fn send_op_cond() -> SpiCommand {
        SpiCommand::new(41, 1 << 30, SpiResponseKind::R1)
    }

    /// CMD58: reads the OCR, with the capacity class.
    pub const fn read_ocr() -> SpiCommand {
        SpiCommand::new(58, 0, SpiResponseKind::R3)
    }

    /// CMD59: turns the CRC check of the card on.
    pub const fn crc_on() -> SpiCommand {
        SpiCommand::new(59, 1, SpiResponseKind::R1)
    }

    /// CMD9: reads the CSD in a data block.
    pub const fn send_csd() -> SpiCommand {
        SpiCommand::new(9, 0, SpiResponseKind::Register)
    }

    /// CMD16: blocks of 512 bytes on a standard capacity card.
    pub const fn set_block_length() -> SpiCommand {
        SpiCommand::new(16, BLOCK_BYTES, SpiResponseKind::R1)
    }

    /// CMD17: reads one block, with the argument of [`block_argument`] (SPH-LIB-SD-003). Gives `None`
    /// for a block at or past the capacity of the card.
    pub fn read_block(card: &Card, block: u32) -> Option<SpiCommand> {
        Some(SpiCommand::new(
            17,
            block_argument(card, block)?,
            SpiResponseKind::R1,
        ))
    }

    /// CMD24: writes one block, with the argument of [`block_argument`] (SPH-LIB-SD-003).
    pub fn write_block(card: &Card, block: u32) -> Option<SpiCommand> {
        Some(SpiCommand::new(
            24,
            block_argument(card, block)?,
            SpiResponseKind::R1,
        ))
    }
}

/// The token that starts a data block of a single block read or write (SD Physical Layer
/// Simplified Specification, section 7.3.3.2).
pub const START_TOKEN: u8 = 0xFE;

/// Gives the CRC16 of a data block, with the polynomial x^16 + x^12 + x^5 + 1 and a start value of
/// zero (SPH-LIB-SD-005).
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for byte in data {
        crc ^= u16::from(*byte) << 8;
        for _ in 0..8 {
            let carry = crc & 0x8000 != 0;
            crc <<= 1;
            if carry {
                crc ^= 0x1021;
            }
        }
    }
    crc
}

/// The answer of a card to a written data block (SD Physical Layer Simplified Specification,
/// section 7.3.3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataResponse {
    /// The card took the block. It holds its data output low while it programs the block.
    Accepted,
    /// The card refused the block for a wrong CRC16.
    CrcError,
    /// The card refused the block for a write error.
    WriteError,
}

impl DataResponse {
    /// Reads a data response token, or gives `None` for a byte that is no data response token.
    pub const fn decode(token: u8) -> Option<DataResponse> {
        match token & 0x1F {
            0x05 => Some(DataResponse::Accepted),
            0x0B => Some(DataResponse::CrcError),
            0x0D => Some(DataResponse::WriteError),
            _ => None,
        }
    }
}

/// Gives the CRC byte of a command frame: the CRC7 of the start bits, the index and the argument,
/// with the polynomial x^7 + x^3 + 1, in bits 7 to 1, and the end bit.
pub const fn crc_byte(index: u8, argument: u32) -> u8 {
    let bytes = argument.to_be_bytes();
    let frame = [
        0x40 | (index & 0x3F),
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
    ];
    let mut crc: u8 = 0;
    let mut byte = 0;
    // HA-ALLOW(HA-BOUNDED-LOOP): five bytes of eight bits.
    while byte < frame.len() {
        let mut bit = 0;
        while bit < 8 {
            let input = (frame[byte] >> (7 - bit)) & 1;
            let feedback = ((crc >> 6) & 1) ^ input;
            crc = (crc << 1) & 0x7F;
            if feedback != 0 {
                crc ^= 0x09;
            }
            bit += 1;
        }
        byte += 1;
    }
    (crc << 1) | 1
}

/// The response of a card in SPI mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpiResponse {
    /// R1.
    R1(u8),
    /// R1 and the OCR.
    R3(u8, u32),
    /// R1 and the echo of CMD8.
    R7(u8, u32),
    /// R1 and the 128 bits of a register, bits 127 to 96 first.
    Register(u8, [u32; 4]),
}

impl SpiResponse {
    fn r1(&self) -> u8 {
        match *self {
            SpiResponse::R1(r1)
            | SpiResponse::R3(r1, _)
            | SpiResponse::R7(r1, _)
            | SpiResponse::Register(r1, _) => r1,
        }
    }
}

/// What the driver does next in the initialisation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpiStep {
    /// Send the command, and give its response to [`SpiInit::answer`].
    Command(SpiCommand),
    /// Wait this number of microseconds, then call [`SpiInit::resume`].
    Pause(u32),
    /// Set the clock of the data transfer, 25 MHz or less, then call [`SpiInit::resume`]. The
    /// initialisation starts at 400 kHz or less, with at least 74 clocks and the chip select high.
    Fast,
    /// The initialisation ended with this result.
    Done(Result<Card, Error>),
}

/// The place of the initialisation in its sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// CMD0, with the number of attempts so far.
    GoIdle(u32),
    Interface,
    AppForReady(u32),
    OpCond(u32),
    ReadyPause(u32),
    Ocr,
    Crc,
    Csd,
    BlockLength,
    FastBus,
    Ended(Result<Card, Error>),
}

/// The card initialisation in SPI mode as a machine of steps (SPH-LIB-SD-004). Each step returns at
/// once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpiInit {
    stage: Stage,
    high_capacity: bool,
    blocks: u64,
}

impl SpiInit {
    /// Starts the initialisation, and gives its first step: CMD0.
    pub fn start() -> (SpiInit, SpiStep) {
        let init = SpiInit {
            stage: Stage::GoIdle(1),
            high_capacity: false,
            blocks: 0,
        };
        (init, SpiStep::Command(SpiCommand::go_idle()))
    }

    /// Takes the response to the command of the last step, and gives the next step.
    pub fn answer(&mut self, response: Result<SpiResponse, LinkError>) -> SpiStep {
        if let Stage::Ended(result) = self.stage {
            return SpiStep::Done(result);
        }
        if let Stage::Interface = self.stage {
            return self.interface(response);
        }
        if let (Stage::GoIdle(attempts), Err(_)) = (self.stage, response) {
            return self.go_idle_again(attempts);
        }
        let response = match response {
            Ok(response) => response,
            Err(error) => return self.end(Err(Error::Link(error))),
        };
        if let Stage::GoIdle(attempts) = self.stage {
            if response.r1() != R1_IDLE {
                return self.go_idle_again(attempts);
            }
            return self.go(Stage::Interface, SpiCommand::send_if_cond());
        }
        let r1 = response.r1();
        if r1 & R1_ERRORS != 0 {
            return self.end(Err(Error::Card(u32::from(r1))));
        }
        match (self.stage, response) {
            (Stage::AppForReady(polls), _) => {
                self.go(Stage::OpCond(polls), SpiCommand::send_op_cond())
            }
            (Stage::OpCond(polls), _) => self.op_cond(r1, polls),
            (Stage::Ocr, SpiResponse::R3(_, ocr)) => self.ocr(ocr),
            (Stage::Crc, _) => self.go(Stage::Csd, SpiCommand::send_csd()),
            (Stage::Csd, SpiResponse::Register(_, csd)) => self.csd(&csd),
            (Stage::BlockLength, _) => self.fast(),
            _ => self.end(Err(Error::BadResponse)),
        }
    }

    /// Continues after a pause or a change of the clock, and gives the next step.
    pub fn resume(&mut self) -> SpiStep {
        match self.stage {
            Stage::ReadyPause(polls) => {
                self.go(Stage::AppForReady(polls), SpiCommand::app_command())
            }
            Stage::FastBus => self.end(Ok(Card {
                rca: 0,
                high_capacity: self.high_capacity,
                blocks: self.blocks,
            })),
            Stage::Ended(result) => SpiStep::Done(result),
            _ => self.end(Err(Error::BadResponse)),
        }
    }

    /// Sends CMD0 again, or refuses the card after [`MAX_GO_IDLE`] attempts.
    fn go_idle_again(&mut self, attempts: u32) -> SpiStep {
        if attempts >= MAX_GO_IDLE {
            return self.end(Err(Error::BadResponse));
        }
        self.go(
            Stage::GoIdle(attempts.saturating_add(1)),
            SpiCommand::go_idle(),
        )
    }

    fn go(&mut self, stage: Stage, command: SpiCommand) -> SpiStep {
        self.stage = stage;
        SpiStep::Command(command)
    }

    fn end(&mut self, result: Result<Card, Error>) -> SpiStep {
        self.stage = Stage::Ended(result);
        SpiStep::Done(result)
    }

    fn fast(&mut self) -> SpiStep {
        self.stage = Stage::FastBus;
        SpiStep::Fast
    }

    /// The response to CMD8: no answer or an illegal command is an empty slot or a card of version
    /// 1, and the echo must give back the check pattern.
    fn interface(&mut self, response: Result<SpiResponse, LinkError>) -> SpiStep {
        let response = match response {
            Ok(response) => response,
            Err(LinkError::Timeout) => return self.end(Err(Error::NoCard)),
            Err(error) => return self.end(Err(Error::Link(error))),
        };
        if response.r1() & R1_ILLEGAL != 0 {
            return self.end(Err(Error::NoCard));
        }
        let SpiResponse::R7(_, echo) = response else {
            return self.end(Err(Error::BadResponse));
        };
        if echo & 0xFFF != SpiCommand::send_if_cond().argument {
            return self.end(Err(Error::BadResponse));
        }
        self.go(Stage::AppForReady(1), SpiCommand::app_command())
    }

    /// The response to ACMD41: ready when the card left the idle state, else a pause and another
    /// poll, for at most [`MAX_READY_POLLS`] polls.
    fn op_cond(&mut self, r1: u8, polls: u32) -> SpiStep {
        if r1 & R1_IDLE == 0 {
            return self.go(Stage::Ocr, SpiCommand::read_ocr());
        }
        if polls >= MAX_READY_POLLS {
            return self.end(Err(Error::NotReady));
        }
        self.stage = Stage::ReadyPause(polls.saturating_add(1));
        SpiStep::Pause(READY_PAUSE_US)
    }

    /// The response to CMD58: the card must report that it finished its start, and gives its
    /// capacity class.
    fn ocr(&mut self, ocr: u32) -> SpiStep {
        if ocr & 1 << 31 == 0 {
            return self.end(Err(Error::BadResponse));
        }
        self.high_capacity = ocr & 1 << 30 != 0;
        self.go(Stage::Crc, SpiCommand::crc_on())
    }

    /// The response to CMD9: the capacity, then CMD16 on a standard capacity card.
    fn csd(&mut self, csd: &[u32; 4]) -> SpiStep {
        let Some(blocks) = capacity(csd) else {
            return self.end(Err(Error::BadResponse));
        };
        self.blocks = blocks;
        if self.high_capacity {
            return self.fast();
        }
        self.go(Stage::BlockLength, SpiCommand::set_block_length())
    }
}
