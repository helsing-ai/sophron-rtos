// @relation(SPH-LIB-SD-001, SPH-LIB-SD-002, SPH-LIB-SD-003, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the SD protocol core against a model of a card.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_sd::{
    Bus, Card, CardStatus, Command, Error, Init, LinkError, MAX_READY_POLLS, READY_PAUSE_US,
    Response, Step, block_argument,
};

/// The CSD of a high capacity card of 15 523 840 blocks (C_SIZE 15 159, about 7.4 GiB), as the four
/// response words of a long response: bits 127 to 96 first.
const CSD_V2: [u32; 4] = [0x400E_0032, 0x5B59_0000, 0x3B37_7F80, 0x0A40_4001];

/// The CSD of a standard capacity card: C_SIZE 4095, C_SIZE_MULT 7, READ_BL_LEN 10, so
/// 4096 × 512 × 1024 bytes, 4 194 304 blocks of 512 bytes.
fn csd_v1() -> [u32; 4] {
    let c_size: u128 = 4095;
    let mult: u128 = 7;
    let read_bl_len: u128 = 10;
    let csd: u128 = (read_bl_len << 80) | (c_size << 62) | (mult << 47);
    [
        (csd >> 96) as u32,
        (csd >> 64) as u32,
        (csd >> 32) as u32,
        csd as u32,
    ]
}

/// A model of a card on the bus: it answers each command as the SD specification gives, and
/// records each command and each change of the bus.
struct Model {
    present: bool,
    version_1: bool,
    high_capacity: bool,
    busy_polls: u32,
    csd: [u32; 4],
    rca: u16,
    log: Vec<(u8, u32)>,
    buses: Vec<Bus>,
    pauses: u32,
    app: bool,
}

impl Model {
    fn card() -> Model {
        Model {
            present: true,
            version_1: false,
            high_capacity: true,
            busy_polls: 3,
            csd: CSD_V2,
            rca: 0x1234,
            log: Vec::new(),
            buses: Vec::new(),
            pauses: 0,
            app: false,
        }
    }

    fn indices(&self) -> Vec<u8> {
        self.log.iter().map(|(index, _)| *index).collect()
    }
}

impl Model {
    fn command(&mut self, command: Command) -> Result<Response, LinkError> {
        self.log.push((command.index, command.argument));
        // CMD0 has no response, so the controller reports it sent whether a card is there or not.
        if !self.present && command.index != 0 {
            return Err(LinkError::Timeout);
        }
        let app = self.app;
        self.app = false;
        let status = 0x0000_0900;
        match (app, command.index) {
            (_, 0) => Ok(Response::None),
            (_, 8) if self.version_1 => Err(LinkError::Timeout),
            (_, 8) => Ok(Response::Short(command.argument & 0xFFF)),
            (_, 55) => {
                self.app = true;
                Ok(Response::Short(status | 1 << 5))
            }
            (true, 41) => {
                if self.busy_polls > 0 {
                    self.busy_polls -= 1;
                    return Ok(Response::Short(0x00FF_8000));
                }
                let ccs = if self.high_capacity { 1 << 30 } else { 0 };
                Ok(Response::Short(1 << 31 | ccs | 0x00FF_8000))
            }
            (_, 2) => Ok(Response::Long([
                0x0353_4453,
                0x4330_3847,
                0x8012_3456,
                0x7801_4E00,
            ])),
            (_, 3) => Ok(Response::Short(u32::from(self.rca) << 16 | 0x0500)),
            (_, 9) => Ok(Response::Long(self.csd)),
            (_, 7) => Ok(Response::Short(0x0000_0700)),
            (true, 6) => Ok(Response::Short(status | 1 << 5)),
            (_, 16) => Ok(Response::Short(status)),
            (_, 13) => Ok(Response::Short(status)),
            (_, index) => panic!("the model has no command {index}"),
        }
    }
}

/// Runs the steps of the initialisation against a responder: each command goes to it, and its
/// response to the next step. Records each change of the bus and each pause in `model`.
fn initialise_with<F: FnMut(&mut Model, Command) -> Result<Response, LinkError>>(
    model: &mut Model,
    mut respond: F,
) -> Result<Card, Error> {
    let (mut init, mut step) = Init::start();
    model.buses.push(Bus::Identification);
    for _ in 0..10_000 {
        step = match step {
            Step::Command(command) => {
                let response = respond(model, command);
                init.answer(response)
            }
            Step::Pause(microseconds) => {
                assert_eq!(microseconds, READY_PAUSE_US);
                model.pauses += 1;
                init.resume()
            }
            Step::Bus(bus) => {
                model.buses.push(bus);
                init.resume()
            }
            Step::Done(result) => return result,
        };
    }
    panic!("the initialisation does not end");
}

fn initialise(model: &mut Model) -> Result<Card, Error> {
    initialise_with(model, Model::command)
}

/// @relation(SPH-LIB-SD-002, scope=function, role=Verifies)
#[test]
fn a_high_capacity_card_is_identified_in_the_order_of_the_specification() {
    let mut model = Model::card();
    let card = initialise(&mut model).expect("the card is identified");
    assert_eq!(
        card,
        Card {
            rca: 0x1234,
            high_capacity: true,
            blocks: 15_523_840,
        }
    );
    assert_eq!(
        model.indices(),
        [0, 8, 55, 41, 55, 41, 55, 41, 55, 41, 2, 3, 9, 7, 55, 6],
        "no CMD16 on a high capacity card"
    );
    assert_eq!(
        model.log[1].1, 0x1AA,
        "CMD8: 2.7 to 3.6 V and the pattern 0xAA"
    );
    assert_eq!(model.log[3].1 & 1 << 30, 1 << 30, "ACMD41 with HCS");
    assert_eq!(
        model.log[13].1,
        0x1234 << 16,
        "CMD7 selects the card by its address"
    );
    assert_eq!(
        model.log[14].1,
        0x1234 << 16,
        "CMD55 before ACMD6 names the card"
    );
    assert_eq!(model.log[15].1, 2, "ACMD6: the 4-bit bus");
    assert_eq!(
        model.buses,
        [Bus::Identification, Bus::Transfer],
        "the clock goes up last"
    );
    assert_eq!(model.pauses, 3, "one pause after each busy ACMD41");
}

/// @relation(SPH-LIB-SD-002, scope=function, role=Verifies)
#[test]
fn a_standard_capacity_card_gets_512_byte_blocks() {
    let mut model = Model::card();
    model.high_capacity = false;
    model.csd = csd_v1();
    let card = initialise(&mut model).expect("the card is identified");
    assert!(!card.high_capacity);
    assert_eq!(card.blocks, 4_194_304);
    assert_eq!(
        model.log.last(),
        Some(&(16, 512)),
        "CMD16 sets 512-byte blocks"
    );
}

/// @relation(SPH-LIB-SD-002, SPH-DRV-STM32H7-004, scope=function, role=Verifies)
#[test]
fn an_empty_slot_or_a_version_1_card_gives_no_card() {
    let mut empty = Model::card();
    empty.present = false;
    assert_eq!(initialise(&mut empty), Err(Error::NoCard));
    assert_eq!(empty.indices(), [0, 8], "CMD0 and CMD8 only");
    let mut old = Model::card();
    old.version_1 = true;
    assert_eq!(initialise(&mut old), Err(Error::NoCard));
}

/// @relation(SPH-LIB-SD-002, scope=function, role=Verifies)
#[test]
fn a_card_that_never_becomes_ready_is_refused_after_a_bound() {
    let mut model = Model::card();
    model.busy_polls = u32::MAX;
    assert_eq!(initialise(&mut model), Err(Error::NotReady));
    let acmd41 = model.log.iter().filter(|(index, _)| *index == 41).count();
    assert_eq!(acmd41, MAX_READY_POLLS as usize);
}

/// @relation(SPH-LIB-SD-002, scope=function, role=Verifies)
#[test]
fn a_response_that_does_not_decode_is_refused() {
    let mut pattern = Model::card();
    let changed = initialise_with(&mut pattern, |model, command| {
        if command.index == 8 {
            return Ok(Response::Short(0x1BB));
        }
        model.command(command)
    });
    assert_eq!(
        changed,
        Err(Error::BadResponse),
        "the check pattern comes back changed"
    );
    let mut reserved = Model::card();
    reserved.csd = [0xC00E_0032, 0, 0, 0];
    assert_eq!(
        initialise(&mut reserved),
        Err(Error::BadResponse),
        "CSD structure 3"
    );
}

/// @relation(SPH-LIB-SD-002, scope=function, role=Verifies)
#[test]
fn a_link_error_ends_the_initialisation() {
    let mut model = Model::card();
    let crc = initialise_with(&mut model, |_, command| {
        if command.index == 0 {
            return Ok(Response::None);
        }
        Err(LinkError::Crc)
    });
    assert_eq!(crc, Err(Error::Link(LinkError::Crc)));
}

/// @relation(SPH-LIB-SD-002, scope=function, role=Verifies)
#[test]
fn a_step_after_the_end_gives_the_end_again() {
    let mut model = Model::card();
    let (mut init, mut step) = Init::start();
    for _ in 0..100 {
        step = match step {
            Step::Command(command) => init.answer(model.command(command)),
            Step::Pause(_) | Step::Bus(_) => init.resume(),
            Step::Done(_) => break,
        };
    }
    let Step::Done(first) = step else {
        panic!("the initialisation ends");
    };
    assert_eq!(init.resume(), Step::Done(first));
    assert_eq!(init.answer(Ok(Response::None)), Step::Done(first));
}

/// @relation(SPH-LIB-SD-003, scope=function, role=Verifies)
#[test]
fn a_block_address_is_a_block_or_a_byte_address_inside_the_card() {
    let high = Card {
        rca: 1,
        high_capacity: true,
        blocks: 1000,
    };
    assert_eq!(block_argument(&high, 999), Some(999));
    assert_eq!(block_argument(&high, 1000), None, "past the end");
    let standard = Card {
        high_capacity: false,
        ..high
    };
    assert_eq!(block_argument(&standard, 3), Some(3 * 512));
    assert_eq!(block_argument(&standard, 1000), None);
}

/// @relation(SPH-LIB-SD-001, scope=function, role=Verifies)
#[test]
fn the_transfer_commands_carry_their_responses_and_directions() {
    let read = Command::read_block(0x55);
    assert_eq!((read.index, read.argument), (17, 0x55));
    assert!(read.reads_data());
    let write = Command::write_block(7);
    assert_eq!((write.index, write.argument), (24, 7));
    assert!(write.writes_data());
    let status = Command::send_status(0x1234);
    assert_eq!((status.index, status.argument), (13, 0x1234 << 16));
    assert!(!status.reads_data() && !status.writes_data());
}

/// @relation(SPH-LIB-SD-001, scope=function, role=Verifies)
#[test]
fn the_card_status_gives_its_errors_its_state_and_readiness() {
    let ready = CardStatus(0x0000_0900);
    assert!(ready.ready_for_data());
    assert_eq!(ready.state(), 4, "transfer state");
    assert_eq!(ready.error(), None);
    let programming = CardStatus(0x0000_0E00);
    assert!(!programming.ready_for_data());
    assert_eq!(programming.state(), 7);
    for bit in [31, 30, 22, 19, 3] {
        assert!(CardStatus(1 << bit).error().is_some(), "bit {bit}");
    }
    assert_eq!(
        CardStatus(1 << 25).error(),
        None,
        "a locked card is a state, not an error"
    );
}
