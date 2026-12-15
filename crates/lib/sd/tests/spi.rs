// @relation(SPH-LIB-SD-004, SPH-LIB-SD-005, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the card initialisation in SPI mode (SPH-LIB-SD-004), against a model of a card that
//! answers each command as the SD Physical Layer Simplified Specification, section 7.3, states.
#![allow(
    clippy::panic,
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_sd::spi::{
    DataResponse, MAX_GO_IDLE, R1_IDLE, R1_ILLEGAL, START_TOKEN, SpiCommand, SpiInit, SpiResponse,
    SpiStep, crc16,
};
use hs_sophron_sd::{Card, Error, LinkError, MAX_READY_POLLS};

/// A CSD of structure version 2 with C_SIZE 15199: (15199 + 1) × 1024 blocks.
const CSD_V2: [u32; 4] = [0x400E_0032, 0x5B59_0000, 0x3B5F_7F80, 0x0A40_4000];

/// A card model: `busy` ACMD41 answers in the idle state before it is ready, and `high` capacity.
struct CardModel {
    busy: u32,
    high: bool,
    commands: Vec<u8>,
}

impl CardModel {
    fn answer(&mut self, command: SpiCommand) -> Result<SpiResponse, LinkError> {
        self.commands.push(command.index);
        let response = match command.index {
            0 => SpiResponse::R1(R1_IDLE),
            8 => SpiResponse::R7(R1_IDLE, 0x1AA),
            55 => SpiResponse::R1(R1_IDLE),
            41 => {
                if self.busy > 0 {
                    self.busy -= 1;
                    SpiResponse::R1(R1_IDLE)
                } else {
                    SpiResponse::R1(0)
                }
            }
            58 => SpiResponse::R3(0, if self.high { 0xC0FF_8000 } else { 0x80FF_8000 }),
            59 | 16 => SpiResponse::R1(0),
            9 => SpiResponse::Register(0, CSD_V2),
            _ => SpiResponse::R1(R1_ILLEGAL),
        };
        Ok(response)
    }
}

/// Runs the initialisation against `model`, with each pause skipped.
fn run(model: &mut CardModel) -> Result<Card, Error> {
    let (mut init, mut step) = SpiInit::start();
    for _ in 0..10_000 {
        step = match step {
            SpiStep::Command(command) => init.answer(model.answer(command)),
            SpiStep::Pause(_) | SpiStep::Fast => init.resume(),
            SpiStep::Done(result) => return result,
        };
    }
    panic!("the initialisation did not end");
}

/// @relation(SPH-LIB-SD-004, scope=function, role=Verifies)
#[test]
fn a_high_capacity_card_starts_with_the_spi_sequence() {
    let mut model = CardModel {
        busy: 3,
        high: true,
        commands: Vec::new(),
    };
    let card = run(&mut model).expect("a card");
    assert!(card.high_capacity);
    assert_eq!(card.blocks, (15_199 + 1) * 1024);
    assert_eq!(card.rca, 0, "SPI mode has no relative address");
    // CMD0, CMD8, then CMD55 and ACMD41 four times, CMD58, CMD59 and CMD9. No CMD2, CMD3 or CMD7,
    // which SPI mode does not have, and no CMD16 on a high capacity card.
    assert_eq!(
        model.commands,
        vec![0, 8, 55, 41, 55, 41, 55, 41, 55, 41, 58, 59, 9]
    );
}

/// @relation(SPH-LIB-SD-004, scope=function, role=Verifies)
#[test]
fn a_standard_capacity_card_gets_512_byte_blocks() {
    let mut model = CardModel {
        busy: 0,
        high: false,
        commands: Vec::new(),
    };
    let card = run(&mut model).expect("a card");
    assert!(!card.high_capacity);
    assert_eq!(
        model.commands.last(),
        Some(&16),
        "CMD16 sets 512-byte blocks"
    );
}

/// @relation(SPH-LIB-SD-004, scope=function, role=Verifies)
#[test]
fn an_empty_slot_or_a_version_1_card_is_no_card() {
    let (mut init, _) = SpiInit::start();
    let _ = init.answer(Ok(SpiResponse::R1(R1_IDLE)));
    assert_eq!(
        init.answer(Err(LinkError::Timeout)),
        SpiStep::Done(Err(Error::NoCard))
    );
    let (mut init, _) = SpiInit::start();
    let _ = init.answer(Ok(SpiResponse::R1(R1_IDLE)));
    let version_1 = init.answer(Ok(SpiResponse::R1(R1_IDLE | R1_ILLEGAL)));
    assert_eq!(
        version_1,
        SpiStep::Done(Err(Error::NoCard)),
        "CMD8 is illegal on version 1"
    );
}

/// @relation(SPH-LIB-SD-004, scope=function, role=Verifies)
#[test]
fn a_card_that_never_becomes_ready_is_refused_after_the_bound() {
    let mut model = CardModel {
        busy: u32::MAX,
        high: true,
        commands: Vec::new(),
    };
    assert_eq!(run(&mut model), Err(Error::NotReady));
    let polls = model.commands.iter().filter(|index| **index == 41).count();
    assert_eq!(polls, MAX_READY_POLLS as usize);
}

/// @relation(SPH-LIB-SD-004, scope=function, role=Verifies)
#[test]
fn a_wrong_echo_or_an_error_bit_is_a_bad_response() {
    let (mut init, _) = SpiInit::start();
    let _ = init.answer(Ok(SpiResponse::R1(R1_IDLE)));
    let wrong = init.answer(Ok(SpiResponse::R7(R1_IDLE, 0x155)));
    assert_eq!(wrong, SpiStep::Done(Err(Error::BadResponse)));
}

/// Block commands use the same arguments as in SD mode.
/// @relation(SPH-LIB-SD-004, SPH-LIB-SD-003, scope=function, role=Verifies)
#[test]
fn a_block_read_command_takes_the_block_argument() {
    let card = Card {
        rca: 0,
        high_capacity: true,
        blocks: 100,
    };
    let command = SpiCommand::read_block(&card, 7).expect("in range");
    assert_eq!((command.index, command.argument), (17, 7));
    assert!(SpiCommand::read_block(&card, 100).is_none());
    assert_eq!(
        SpiCommand::go_idle().crc,
        0x95,
        "CMD0 needs its CRC before CRCs are on"
    );
    assert_eq!(SpiCommand::send_if_cond().crc, 0x87, "and so does CMD8");
}

/// @relation(SPH-LIB-SD-005, scope=function, role=Verifies)
#[test]
fn the_crc16_of_a_block_matches_the_specification_example() {
    // SD Physical Layer Simplified Specification, section 4.5: 512 bytes of 0xFF give 0x7FA1.
    assert_eq!(crc16(&[0xFF; 512]), 0x7FA1);
    assert_eq!(crc16(b"123456789"), 0x31C3, "the CRC-16/XMODEM check value");
    assert_eq!(crc16(&[]), 0);
    assert_eq!(START_TOKEN, 0xFE);
}

/// @relation(SPH-LIB-SD-005, scope=function, role=Verifies)
#[test]
fn a_data_response_token_decodes_to_its_status() {
    assert_eq!(DataResponse::decode(0xE5), Some(DataResponse::Accepted));
    assert_eq!(DataResponse::decode(0x05), Some(DataResponse::Accepted));
    assert_eq!(DataResponse::decode(0xEB), Some(DataResponse::CrcError));
    assert_eq!(DataResponse::decode(0xED), Some(DataResponse::WriteError));
    assert_eq!(DataResponse::decode(0xFF), None);
    assert_eq!(DataResponse::decode(0x00), None);
}

/// @relation(SPH-LIB-SD-004, scope=function, role=Verifies)
#[test]
fn a_card_in_a_transfer_gets_cmd0_again_within_the_bound() {
    let (mut init, first) = SpiInit::start();
    assert_eq!(first, SpiStep::Command(SpiCommand::go_idle()));
    // A card in a read answers with data bytes, then with the idle state.
    assert_eq!(
        init.answer(Ok(SpiResponse::R1(0x00))),
        SpiStep::Command(SpiCommand::go_idle())
    );
    assert_eq!(
        init.answer(Err(LinkError::Timeout)),
        SpiStep::Command(SpiCommand::go_idle())
    );
    assert_eq!(
        init.answer(Ok(SpiResponse::R1(R1_IDLE))),
        SpiStep::Command(SpiCommand::send_if_cond())
    );

    let (mut init, _) = SpiInit::start();
    for _ in 1..MAX_GO_IDLE {
        assert_eq!(
            init.answer(Ok(SpiResponse::R1(0x00))),
            SpiStep::Command(SpiCommand::go_idle())
        );
    }
    assert_eq!(
        init.answer(Ok(SpiResponse::R1(0x00))),
        SpiStep::Done(Err(Error::BadResponse)),
        "the card is refused after the bound"
    );
}
