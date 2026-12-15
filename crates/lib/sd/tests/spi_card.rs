// @relation(SPH-LIB-SD-005, SPH-LIB-SD-006, SPH-LIB-SD-007, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of a card in SPI mode as a split-phase block device (SPH-LIB-SD-006), against a model of a
//! card that answers each byte on the bus as the SD Physical Layer Simplified Specification,
//! section 7.3, states.
#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use core::convert::Infallible;
use embedded_hal::digital::{ErrorType as PinErrorType, OutputPin};
use embedded_hal::spi::{ErrorType, SpiBus};
use hs_sophron_block_device::{A4, Aligned, Progress, SplitDevice, Started};
use hs_sophron_sd::spi::{SpiCommand, SpiResponse, crc_byte, crc16};
use hs_sophron_sd::spi_card::{
    MAX_READ_QUESTIONS, MAX_WRITE_QUESTIONS, PAUSE_US, SpiCard, SpiLink,
};
use hs_sophron_sd::{Card, Error, LinkError};
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

/// A card on the bus. Each byte that the host sends gives the next byte of `out`, or 0xFF.
#[derive(Default)]
struct Model {
    out: VecDeque<u8>,
    frame: Vec<u8>,
    /// True while the host sends a written block.
    receiving: bool,
    received: Vec<u8>,
    write_address: u32,
    blocks: BTreeMap<u32, [u8; 512]>,
    /// Commands, by index and argument.
    commands: Vec<(u8, u32)>,
    /// 0xFF bytes before the start token of a read; `None` gives no token.
    token_delay: Option<usize>,
    /// Zero bytes of the busy signal after an accepted block; `None` stays busy.
    busy: Option<usize>,
    corrupt_crc: bool,
    /// The register that CMD9 gives.
    register: Option<[u8; 16]>,
    selected: bool,
    bytes: usize,
    /// The next block of an open multiple-block read.
    reading: Option<u32>,
    /// The step between two blocks: 1 block on a high capacity card, 512 bytes on a standard one.
    stride: u32,
}

impl Model {
    fn exchange(&mut self, input: u8) -> u8 {
        self.bytes += 1;
        self.continue_read();
        let output = self.out.pop_front().unwrap_or(0xFF);
        if self.receiving {
            self.receive(input);
            return output;
        }
        if self.frame.is_empty() && input & 0xC0 != 0x40 {
            return output;
        }
        self.frame.push(input);
        if self.frame.len() == 6 {
            self.command();
        }
        output
    }

    fn command(&mut self) {
        let index = self.frame[0] & 0x3F;
        let argument =
            u32::from_be_bytes([self.frame[1], self.frame[2], self.frame[3], self.frame[4]]);
        assert_eq!(
            self.frame[5],
            crc_byte(index, argument),
            "the CRC byte of CMD{index}"
        );
        self.frame.clear();
        self.commands.push((index, argument));
        if index == 12 {
            // CMD12: one stuff byte, R1, then a short busy signal.
            self.reading = None;
            self.out.clear();
            self.out.extend([0xFF, 0x00, 0x00, 0x00, 0xFF]);
            return;
        }
        self.out.push_back(0xFF);
        self.out.push_back(0x00);
        if index == 17 || index == 18 {
            self.read_block(argument);
            if index == 18 {
                self.reading = Some(argument.wrapping_add(self.stride.max(1)));
            }
        }
        if index == 24 {
            self.write_address = argument;
            self.receiving = true;
            self.received.clear();
        }
        if let (9, Some(register)) = (index, self.register) {
            self.out.push_back(0xFE);
            self.out.extend(register);
            self.out.extend(crc16(&register).to_be_bytes());
        }
    }

    /// An open multiple-block read sends its next data block when the last one is out.
    fn continue_read(&mut self) {
        if !self.out.is_empty() {
            return;
        }
        if let Some(next) = self.reading {
            self.read_block(next);
            self.reading = Some(next.wrapping_add(self.stride.max(1)));
        }
    }

    fn read_block(&mut self, argument: u32) {
        let Some(delay) = self.token_delay else {
            return;
        };
        self.out.extend(std::iter::repeat_n(0xFF, delay));
        self.out.push_back(0xFE);
        let block = *self.blocks.get(&argument).unwrap_or(&[0; 512]);
        self.out.extend(block);
        let mut crc = crc16(&block);
        if self.corrupt_crc {
            crc ^= 1;
        }
        self.out.extend(crc.to_be_bytes());
    }

    fn receive(&mut self, input: u8) {
        if self.received.is_empty() && input != 0xFE {
            return;
        }
        self.received.push(input);
        if self.received.len() < 1 + 512 + 2 {
            return;
        }
        self.receiving = false;
        let mut block = [0u8; 512];
        block.copy_from_slice(&self.received[1..513]);
        let crc = u16::from_be_bytes([self.received[513], self.received[514]]);
        if crc != crc16(&block) || self.corrupt_crc {
            self.out.push_back(0xEB);
            return;
        }
        self.blocks.insert(self.write_address, block);
        self.out.push_back(0xE5);
        match self.busy {
            Some(zeros) => self.out.extend(std::iter::repeat_n(0x00, zeros)),
            None => self.out.extend(std::iter::repeat_n(0x00, 1_000_000)),
        }
    }
}

#[derive(Clone)]
struct Bus(Rc<RefCell<Model>>);

impl ErrorType for Bus {
    type Error = Infallible;
}

impl SpiBus for Bus {
    fn read(&mut self, words: &mut [u8]) -> Result<(), Infallible> {
        for word in words {
            *word = self.0.borrow_mut().exchange(0xFF);
        }
        Ok(())
    }

    fn write(&mut self, words: &[u8]) -> Result<(), Infallible> {
        for word in words {
            self.0.borrow_mut().exchange(*word);
        }
        Ok(())
    }

    fn transfer(&mut self, read: &mut [u8], write: &[u8]) -> Result<(), Infallible> {
        for (index, word) in write.iter().enumerate() {
            let value = self.0.borrow_mut().exchange(*word);
            if let Some(slot) = read.get_mut(index) {
                *slot = value;
            }
        }
        Ok(())
    }

    fn transfer_in_place(&mut self, words: &mut [u8]) -> Result<(), Infallible> {
        for word in words {
            *word = self.0.borrow_mut().exchange(*word);
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Infallible> {
        Ok(())
    }
}

#[derive(Clone)]
struct Select(Rc<RefCell<Model>>);

impl PinErrorType for Select {
    type Error = Infallible;
}

impl OutputPin for Select {
    fn set_low(&mut self) -> Result<(), Infallible> {
        self.0.borrow_mut().selected = true;
        Ok(())
    }

    fn set_high(&mut self) -> Result<(), Infallible> {
        self.0.borrow_mut().selected = false;
        Ok(())
    }
}

const HIGH: Card = Card {
    rca: 0,
    high_capacity: true,
    blocks: 1000,
};

fn card_with(model: Model, card: Card) -> (Rc<RefCell<Model>>, SpiCard<Bus, Select>) {
    let shared = Rc::new(RefCell::new(model));
    let link = SpiLink::new(Bus(shared.clone()), Select(shared.clone()));
    (shared, SpiCard::new(link, card))
}

fn ready() -> Model {
    Model {
        token_delay: Some(3),
        busy: Some(5),
        ..Model::default()
    }
}

/// Asks for progress until the operation ends, and gives the result and the number of questions
/// that asked for a pause.
fn finish(card: &mut SpiCard<Bus, Select>) -> (Result<(), Error>, u32) {
    let mut pauses = 0;
    for _ in 0..1_000_000 {
        match card.progress() {
            Progress::Done(result) => return (result, pauses),
            Progress::Wait(us) => {
                assert_eq!(us, PAUSE_US);
                pauses += 1;
            }
            Progress::Busy | Progress::Idle => panic!("the operation stopped without an end"),
        }
    }
    panic!("the operation did not end");
}

fn pattern(seed: u8) -> Aligned<A4, [u8; 512]> {
    let mut block = [0u8; 512];
    for (index, byte) in block.iter_mut().enumerate() {
        *byte = seed.wrapping_add(index as u8);
    }
    Aligned(block)
}

/// @relation(SPH-LIB-SD-006, scope=function, role=Verifies)
#[test]
fn a_written_block_reads_back() {
    let (model, mut card) = card_with(ready(), HIGH);
    card.start_write(7, &pattern(3)).expect("start");
    assert_eq!(finish(&mut card).0, Ok(()));
    card.start_read(7).expect("start");
    assert_eq!(finish(&mut card).0, Ok(()));
    let mut read = Aligned([0u8; 512]);
    card.take_read(&mut read);
    assert_eq!(*read, *pattern(3));
    let model = model.borrow();
    assert_eq!(model.commands, vec![(24, 7), (18, 7)]);
}

/// @relation(SPH-LIB-SD-006, scope=function, role=Verifies)
#[test]
fn an_operation_returns_at_its_start_and_pauses_while_the_card_works() {
    let model = Model {
        token_delay: Some(4000),
        busy: Some(4000),
        ..Model::default()
    };
    let (model, mut card) = card_with(model, HIGH);
    card.start_write(1, &pattern(9)).expect("start");
    assert_eq!(model.borrow().bytes, 0, "a start moves no byte");
    let (result, pauses) = finish(&mut card);
    assert_eq!(result, Ok(()));
    assert!(
        pauses >= 10,
        "the busy signal of 4000 bytes takes pauses: {pauses}"
    );
    card.start_read(1).expect("start");
    let (result, pauses) = finish(&mut card);
    assert_eq!(result, Ok(()));
    assert!(pauses >= 10, "a late start token takes pauses: {pauses}");
}

/// @relation(SPH-LIB-SD-006, scope=function, role=Verifies)
#[test]
fn a_read_without_a_start_token_times_out_after_100_ms() {
    let model = Model {
        token_delay: None,
        ..ready()
    };
    let (_, mut card) = card_with(model, HIGH);
    card.start_read(2).expect("start");
    let (result, pauses) = finish(&mut card);
    assert_eq!(result, Err(Error::Link(LinkError::Timeout)));
    assert_eq!(pauses, MAX_READ_QUESTIONS - 1);
    assert_eq!(MAX_READ_QUESTIONS * PAUSE_US, 100_000);
}

/// @relation(SPH-LIB-SD-006, scope=function, role=Verifies)
#[test]
fn a_write_that_stays_busy_times_out_after_250_ms() {
    let model = Model {
        busy: None,
        ..ready()
    };
    let (_, mut card) = card_with(model, HIGH);
    card.start_write(2, &pattern(1)).expect("start");
    let (result, pauses) = finish(&mut card);
    assert_eq!(result, Err(Error::Link(LinkError::Timeout)));
    assert_eq!(pauses, MAX_WRITE_QUESTIONS - 1);
    assert_eq!(MAX_WRITE_QUESTIONS * PAUSE_US, 250_000);
}

/// @relation(SPH-LIB-SD-005, scope=function, role=Verifies)
#[test]
fn a_wrong_crc16_fails_a_read_and_a_refused_write() {
    let model = Model {
        corrupt_crc: true,
        ..ready()
    };
    let (_, mut card) = card_with(model, HIGH);
    card.start_read(4).expect("start");
    assert_eq!(finish(&mut card).0, Err(Error::Link(LinkError::Crc)));
    card.start_write(4, &pattern(2)).expect("start");
    assert_eq!(finish(&mut card).0, Err(Error::Link(LinkError::Crc)));
}

/// @relation(SPH-LIB-SD-006, scope=function, role=Verifies)
#[test]
fn a_block_outside_the_card_fails_with_no_bus_traffic() {
    let (model, mut card) = card_with(ready(), HIGH);
    card.start_read(1000).expect("start");
    assert_eq!(finish(&mut card).0, Err(Error::OutOfRange));
    card.start_write(5000, &pattern(0)).expect("start");
    assert_eq!(finish(&mut card).0, Err(Error::OutOfRange));
    assert!(model.borrow().commands.is_empty());
}

/// @relation(SPH-LIB-SD-006, scope=function, role=Verifies)
#[test]
fn a_second_start_is_refused_while_an_operation_runs() {
    let (_, mut card) = card_with(ready(), HIGH);
    card.start_read(0).expect("start");
    assert_eq!(card.start_write(1, &pattern(0)), Err(Started));
    assert_eq!(card.start_size(), Err(Started));
    assert_eq!(finish(&mut card).0, Ok(()));
    card.start_size().expect("start");
    assert_eq!(finish(&mut card).0, Ok(()));
    assert_eq!(card.take_size(), 1000 * 512);
    assert_eq!(card.progress(), Progress::Idle);
}

/// @relation(SPH-LIB-SD-006, scope=function, role=Verifies)
#[test]
fn a_standard_capacity_card_takes_byte_addresses() {
    let standard = Card {
        high_capacity: false,
        ..HIGH
    };
    let model = Model {
        stride: 512,
        ..ready()
    };
    let (model, mut card) = card_with(model, standard);
    card.start_read(3).expect("start");
    assert_eq!(finish(&mut card).0, Ok(()));
    assert_eq!(model.borrow().commands, vec![(18, 3 * 512)]);
}

/// @relation(SPH-LIB-SD-005, scope=function, role=Verifies)
#[test]
fn the_link_reads_a_register_and_checks_its_crc16() {
    let csd: [u8; 16] = [
        0x40, 0x0E, 0, 0x32, 0x5B, 0x59, 0, 0, 0x3B, 0x5F, 0x7F, 0x80, 0x0A, 0x40, 0x40, 0,
    ];
    let shared = Rc::new(RefCell::new(Model {
        register: Some(csd),
        ..Model::default()
    }));
    let mut link = SpiLink::new(Bus(shared.clone()), Select(shared.clone()));
    let response = link.answer(&SpiCommand::send_csd()).expect("a register");
    let SpiResponse::Register(r1, words) = response else {
        panic!("a register response");
    };
    assert_eq!(r1, 0);
    assert_eq!(words[0], 0x400E_0032);
    assert!(!shared.borrow().selected);
}

fn read_block(card: &mut SpiCard<Bus, Select>, address: u32) -> [u8; 512] {
    card.start_read(address).expect("start");
    assert_eq!(finish(card).0, Ok(()), "block {address}");
    let mut block = Aligned([0u8; 512]);
    card.take_read(&mut block);
    *block
}

/// @relation(SPH-LIB-SD-007, scope=function, role=Verifies)
#[test]
fn sequential_reads_continue_one_multiple_block_read() {
    let mut model = ready();
    for address in 10..14u32 {
        model.blocks.insert(address, *pattern(address as u8));
    }
    let (model, mut card) = card_with(model, HIGH);
    for address in 10..14u32 {
        assert_eq!(read_block(&mut card, address), *pattern(address as u8));
    }
    assert_eq!(
        model.borrow().commands,
        vec![(18, 10)],
        "the blocks after the first take no command"
    );
    assert!(
        model.borrow().selected,
        "the open read keeps the card selected"
    );
}

/// @relation(SPH-LIB-SD-007, scope=function, role=Verifies)
#[test]
fn another_operation_ends_the_open_read_with_cmd12() {
    let (model, mut card) = card_with(ready(), HIGH);
    let _ = read_block(&mut card, 20);
    let _ = read_block(&mut card, 30);
    card.start_write(31, &pattern(5)).expect("start");
    assert_eq!(finish(&mut card).0, Ok(()));
    let model = model.borrow();
    assert_eq!(
        model.commands,
        vec![(18, 20), (12, 0), (18, 30), (12, 0), (24, 31)],
        "a jump and a write each end the open read first"
    );
    assert!(!model.selected, "the card is released after the write");
}

/// The model, the card on it, and a caller block.
type Written = (
    Rc<RefCell<Model>>,
    SpiCard<Bus, Select>,
    Aligned<A4, [u8; 512]>,
);

/// A card whose block 7 holds the pattern 3, and a caller block that holds the pattern 0xAA, so
/// that a take that gives no block shows.
fn written() -> Written {
    let mut model = ready();
    model.blocks.insert(7, *pattern(3));
    let (model, card) = card_with(model, HIGH);
    (model, card, Aligned([0xAA; 512]))
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_before_any_operation_gives_zeros() {
    let (_, mut card, mut block) = written();
    card.take_read(&mut block);
    assert_eq!(*block, [0; 512]);
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_after_a_failed_read_gives_zeros() {
    let (model, mut card, mut block) = written();
    assert_eq!(read_block(&mut card, 7), *pattern(3));
    model.borrow_mut().token_delay = None;
    card.start_read(30).expect("start");
    assert_eq!(finish(&mut card).0, Err(Error::Link(LinkError::Timeout)));
    card.take_read(&mut block);
    assert_eq!(*block, [0; 512], "not the block of the read before");
    model.borrow_mut().token_delay = Some(3);
    model.borrow_mut().corrupt_crc = true;
    model.borrow_mut().blocks.insert(31, *pattern(5));
    card.start_read(31).expect("start");
    assert_eq!(finish(&mut card).0, Err(Error::Link(LinkError::Crc)));
    card.take_read(&mut block);
    assert_eq!(*block, [0; 512], "not the block with the wrong CRC16");
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_after_a_write_gives_zeros() {
    let (_, mut card, mut block) = written();
    assert_eq!(read_block(&mut card, 7), *pattern(3));
    card.start_write(8, &pattern(9)).expect("start");
    assert_eq!(finish(&mut card).0, Ok(()));
    card.take_read(&mut block);
    assert_eq!(
        *block, [0; 512],
        "neither the block read nor the block written"
    );
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_after_a_size_question_gives_zeros() {
    let (_, mut card, mut block) = written();
    assert_eq!(read_block(&mut card, 7), *pattern(3));
    card.start_size().expect("start");
    assert_eq!(finish(&mut card).0, Ok(()));
    card.take_read(&mut block);
    assert_eq!(*block, [0; 512]);
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_after_a_read_that_succeeded_gives_the_block() {
    let (_, mut card, mut block) = written();
    card.start_read(7).expect("start");
    assert_eq!(finish(&mut card).0, Ok(()));
    card.take_read(&mut block);
    assert_eq!(*block, *pattern(3));
}
