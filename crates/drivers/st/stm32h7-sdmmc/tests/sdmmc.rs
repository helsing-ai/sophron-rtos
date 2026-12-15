// @relation(SPH-DRV-STM32H7-003, SPH-DRV-STM32H7-004, SPH-LIB-BLK-003, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the SDMMC driver against a model of the peripheral and of a card.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_block_device::{A4, Aligned, Progress, SplitDevice};
use hs_sophron_stm32h7_sdmmc::registers::*;
use hs_sophron_stm32h7_sdmmc::{CardDetect, Config, DmaBlock, Error, NoDetect, Registers, Sdmmc};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

const BLOCK: usize = 512;
const BUFFER_ADDRESS: u32 = 0x2400_1000;
const CONFIG: Config = Config {
    kernel_hz: 240_000_000,
};

/// The memory of the DMA buffer, which the test buffer and the model share.
type Memory = Rc<RefCell<[u8; BLOCK]>>;

/// A model of SDMMC and of a high capacity card of 1024 blocks behind it: C_SIZE 0.
struct Model {
    values: BTreeMap<u32, u32>,
    writes: Vec<(u32, u32)>,
    memory: Memory,
    card: BTreeMap<u32, [u8; BLOCK]>,
    present: bool,
    app: bool,
    fail_next_data: bool,
    /// True when a data transfer runs and has not ended: the test ends it with `finish`.
    deferred: bool,
    /// The flags of the end of the deferred transfer.
    pending: u32,
    /// The number of ACMD41 commands that the card answers busy.
    busy_polls: u32,
    /// The status flags of the end of the last command, which the model sets at the next `finish`:
    /// a command ends after the driver returns, as on the bus.
    command_end: u32,
}

impl Model {
    fn new(memory: Memory) -> Model {
        Model {
            values: BTreeMap::new(),
            writes: Vec::new(),
            memory,
            card: BTreeMap::new(),
            present: true,
            app: false,
            fail_next_data: false,
            deferred: false,
            pending: 0,
            busy_polls: 0,
            command_end: 0,
        }
    }

    fn value(&self, offset: u32) -> u32 {
        self.values.get(&offset).copied().unwrap_or(0)
    }

    /// Ends the deferred data transfer: the controller sets its end flags, after the card left the
    /// busy state of a write.
    fn finish(&mut self) {
        let command_end = std::mem::take(&mut self.command_end);
        let status = self.value(STAR) | command_end;
        self.values.insert(STAR, status);
        if command_end != 0 || !std::mem::take(&mut self.deferred) {
            return;
        }
        let status = self.value(STAR) | self.pending;
        self.values.insert(STAR, status);
    }

    fn commands(&self) -> Vec<u32> {
        self.writes
            .iter()
            .filter(|(at, value)| *at == CMDR && value & CMDR_CPSMEN != 0)
            .map(|(_, value)| value & 0x3F)
            .collect()
    }

    /// Answers a command: the response registers and the status flags.
    fn answer(&mut self, command: u32) {
        let index = command & 0x3F;
        let argument = self.value(ARGR);
        let app = self.app;
        self.app = false;
        let status = 0x0000_0900;
        let mut flags = STA_CMDREND;
        let short = |model: &mut Model, value: u32| {
            model.values.insert(RESP1, value);
        };
        if !self.present && index != 0 {
            self.command_end = STA_CTIMEOUT;
            return;
        }
        match (app, index) {
            (_, 0) => flags = STA_CMDSENT,
            (_, 8) => short(self, argument & 0xFFF),
            (_, 55) => {
                self.app = true;
                short(self, status | 1 << 5);
            }
            (true, 41) if self.busy_polls > 0 => {
                self.busy_polls -= 1;
                short(self, 0x00FF_8000);
                flags = STA_CCRCFAIL;
            }
            (true, 41) => {
                short(self, 1 << 31 | 1 << 30 | 0x00FF_8000);
                // R3 has no CRC: the controller reports CCRCFAIL, and the driver ignores it.
                flags = STA_CCRCFAIL;
            }
            (_, 2) => {}
            (_, 3) => short(self, 0x1234 << 16),
            (_, 9) => {
                for (offset, word) in [RESP1, RESP2, RESP3, RESP4].into_iter().zip([
                    0x400E_0032,
                    0x0000_0000,
                    0x0000_0000,
                    0,
                ]) {
                    self.values.insert(offset, word);
                }
            }
            (_, 7) | (true, 6) | (_, 16) => short(self, status),
            (_, 17) => {
                self.pending = self.read_block(argument);
                self.deferred = true;
            }
            (_, 24) => {
                self.pending = self.write_block(argument);
                self.deferred = true;
            }
            (_, other) => panic!("the model has no command {other}"),
        }
        self.command_end = flags;
    }

    fn read_block(&mut self, block: u32) -> u32 {
        self.check_data_setup(true);
        if std::mem::take(&mut self.fail_next_data) {
            return STA_DCRCFAIL;
        }
        let data = self.card.get(&block).copied().unwrap_or([0; BLOCK]);
        *self.memory.borrow_mut() = data;
        STA_DATAEND
    }

    fn write_block(&mut self, block: u32) -> u32 {
        self.check_data_setup(false);
        let data = *self.memory.borrow();
        self.card.insert(block, data);
        STA_DATAEND
    }

    /// The data path is set before the command: the timer, the length, the DMA and the direction.
    fn check_data_setup(&self, read: bool) {
        assert_ne!(self.value(DTIMER), 0, "a data timeout");
        assert_eq!(self.value(DLENR), 512);
        assert_eq!(self.value(IDMABASE0R), BUFFER_ADDRESS);
        assert_eq!(self.value(IDMACTRLR) & IDMACTRL_IDMAEN, IDMACTRL_IDMAEN);
        let dctrl = self.value(DCTRL);
        assert_eq!((dctrl >> 4) & 0xF, 9, "blocks of 2^9 bytes");
        assert_eq!(dctrl & DCTRL_DTDIR != 0, read);
        assert_ne!(
            self.value(CMDR) & CMDR_CMDTRANS,
            0,
            "the command starts the data"
        );
    }
}

impl Registers for Model {
    fn read(&mut self, offset: u32) -> u32 {
        self.value(offset)
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.writes.push((offset, value));
        if offset == ICR {
            let star = self.value(STAR) & !value;
            self.values.insert(STAR, star);
            return;
        }
        self.values.insert(offset, value);
        if offset == CMDR && value & CMDR_CPSMEN != 0 {
            self.answer(value);
        }
    }
}

/// The DMA buffer of the test: its memory is the model's.
struct Buffer(Memory);

impl DmaBlock for Buffer {
    fn address(&self) -> u32 {
        BUFFER_ADDRESS
    }

    fn load(&mut self, block: &[u8; BLOCK]) {
        *self.0.borrow_mut() = *block;
    }

    fn store(&mut self, block: &mut [u8; BLOCK]) {
        *block = *self.0.borrow();
    }
}

/// A card detect switch that the test sets.
struct Switch(Rc<RefCell<bool>>);

impl CardDetect for Switch {
    fn present(&mut self) -> bool {
        *self.0.borrow()
    }
}

fn driver() -> Sdmmc<Model, Buffer, NoDetect> {
    let memory = Rc::new(RefCell::new([0; BLOCK]));
    Sdmmc::new(Model::new(memory.clone()), Buffer(memory), NoDetect, CONFIG)
}

fn block(fill: u8) -> Aligned<A4, [u8; BLOCK]> {
    Aligned([fill; BLOCK])
}

/// Runs the operation that the driver started to its end, as the task does at each interrupt or
/// expiry of its timer: it ends each transfer that the model holds, and asks for progress. Gives
/// the end, and the sum of the pauses that the driver asked for.
fn run<D: CardDetect>(sdmmc: &mut Sdmmc<Model, Buffer, D>) -> (Progress<Error>, u64) {
    let mut paused = 0;
    for _ in 0..100_000 {
        sdmmc.registers_mut(Model::finish);
        match sdmmc.progress() {
            Progress::Busy => {}
            Progress::Wait(microseconds) => paused += u64::from(microseconds),
            end => return (end, paused),
        }
    }
    panic!("the operation does not end");
}

fn finish<D: CardDetect>(sdmmc: &mut Sdmmc<Model, Buffer, D>) -> Progress<Error> {
    run(sdmmc).0
}

/// Gives the size of the card, through a size question run to its end.
fn size<D: CardDetect>(sdmmc: &mut Sdmmc<Model, Buffer, D>) -> Result<u64, Error> {
    let started = sdmmc.start_size();
    assert_eq!(started, Ok(()), "the driver is idle");
    match finish(sdmmc) {
        Progress::Done(Ok(())) => Ok(sdmmc.take_size()),
        Progress::Done(Err(error)) => Err(error),
        other => panic!("{other:?}"),
    }
}

/// @relation(SPH-DRV-STM32H7-003, scope=function, role=Verifies)
#[test]
fn the_first_operation_identifies_the_card_at_400_khz_then_runs_at_24_mhz() {
    let mut sdmmc = driver();
    assert_eq!(size(&mut sdmmc), Ok(1024 * 512));
    let model = sdmmc.release().0;
    let clkcr: Vec<u32> = model
        .writes
        .iter()
        .filter(|(at, _)| *at == CLKCR)
        .map(|(_, value)| *value)
        .collect();
    assert_eq!(clkcr.first().map(|v| v & 0x3FF), Some(300), "240 MHz / 600");
    assert_eq!(clkcr.first().map(|v| (v >> 14) & 3), Some(0), "a 1-bit bus");
    assert_eq!(clkcr.last().map(|v| v & 0x3FF), Some(5), "240 MHz / 10");
    assert_eq!(clkcr.last().map(|v| (v >> 14) & 3), Some(1), "a 4-bit bus");
    assert!(clkcr.iter().all(|v| v & CLKCR_HWFC_EN != 0), "flow control");
    assert_eq!(model.value(POWER) & 3, 3, "the card clock runs");
    assert_eq!(model.commands(), [0, 8, 55, 41, 2, 3, 9, 7, 55, 6]);
}

/// @relation(SPH-DRV-STM32H7-003, SPH-LIB-BLK-003, scope=function, role=Verifies)
#[test]
fn a_write_starts_and_ends_without_a_wait_for_the_card() {
    let mut sdmmc = driver();
    assert_eq!(size(&mut sdmmc), Ok(1024 * 512), "the card is identified");
    let mut data = block(0);
    data[0] = 0xA5;
    sdmmc.start_write(7, &data).expect("the write starts");
    sdmmc.registers_mut(Model::finish);
    assert_eq!(
        sdmmc.progress(),
        Progress::Busy,
        "the card programs the block"
    );
    assert_eq!(sdmmc.progress(), Progress::Busy);
    assert!(sdmmc.start_read(1).is_err(), "one operation at a time");
    assert_eq!(finish(&mut sdmmc), Progress::Done(Ok(())));
    assert_eq!(
        sdmmc.progress(),
        Progress::Idle,
        "the end is reported one time"
    );
    let model = sdmmc.release().0;
    assert_eq!(model.card.get(&7).map(|block| block[0]), Some(0xA5));
    let after_init: Vec<u32> = model.commands().into_iter().skip(10).collect();
    assert_eq!(
        after_init,
        [24],
        "no status poll: the end flag comes after the busy state"
    );
    assert_eq!(
        model.value(IDMACTRLR),
        0,
        "the DMA is off after the transfer"
    );
}

/// @relation(SPH-DRV-STM32H7-003, SPH-LIB-BLK-003, scope=function, role=Verifies)
#[test]
fn a_block_written_reads_back_through_the_dma_buffer() {
    let mut sdmmc = driver();
    let mut data = block(0);
    data[511] = 0x5A;
    sdmmc.start_write(8, &data).expect("start");
    assert_eq!(finish(&mut sdmmc), Progress::Done(Ok(())));
    sdmmc.start_read(8).expect("start");
    assert_eq!(sdmmc.progress(), Progress::Busy);
    assert_eq!(finish(&mut sdmmc), Progress::Done(Ok(())));
    let mut back = block(0);
    sdmmc.take_read(&mut back);
    assert_eq!(back[511], 0x5A);
}

/// @relation(SPH-DRV-STM32H7-004, SPH-LIB-BLK-003, scope=function, role=Verifies)
#[test]
fn a_failed_transfer_ends_with_its_error_and_the_next_start_identifies_the_card_again() {
    let mut sdmmc = driver();
    sdmmc.start_read(0).expect("start");
    assert_eq!(finish(&mut sdmmc), Progress::Done(Ok(())));
    sdmmc.registers_mut(|model| model.fail_next_data = true);
    sdmmc.start_read(0).expect("start");
    assert_eq!(
        finish(&mut sdmmc),
        Progress::Done(Err(Error::Link(hs_sophron_sd::LinkError::Crc)))
    );
    sdmmc.start_read(0).expect("start");
    assert_eq!(finish(&mut sdmmc), Progress::Done(Ok(())));
    let commands = sdmmc.release().0.commands();
    let identifications = commands.iter().filter(|index| **index == 2).count();
    assert_eq!(identifications, 2, "CMD2 one time for each identification");
}

/// @relation(SPH-DRV-STM32H7-003, scope=function, role=Verifies)
#[test]
fn a_block_past_the_card_ends_with_an_error_and_no_command() {
    let mut sdmmc = driver();
    sdmmc.start_read(0).expect("start");
    assert_eq!(finish(&mut sdmmc), Progress::Done(Ok(())));
    sdmmc.start_read(1024).expect("the start takes the request");
    assert_eq!(
        sdmmc.progress(),
        Progress::Done(Err(Error::Protocol(hs_sophron_sd::Error::OutOfRange)))
    );
    let model = sdmmc.release().0;
    assert_eq!(model.commands().last(), Some(&17), "only the first read");
}

/// @relation(SPH-DRV-STM32H7-003, scope=function, role=Verifies)
#[test]
fn the_interrupt_mask_enables_only_the_end_of_a_transfer() {
    let mut sdmmc = driver();
    assert_eq!(size(&mut sdmmc), Ok(1024 * 512), "the card is identified");
    sdmmc.start_write(1, &block(1)).expect("start");
    sdmmc.registers_mut(Model::finish);
    assert_eq!(
        sdmmc.progress(),
        Progress::Busy,
        "the response came; the data moves"
    );
    let model = sdmmc.release().0;
    assert_eq!(
        model.value(MASKR),
        STA_DATAEND | STA_DCRCFAIL | STA_DTIMEOUT | STA_TXUNDERR | STA_RXOVERR,
        "the interrupt comes at the end of the data or at its error"
    );
}

/// @relation(SPH-DRV-STM32H7-004, scope=function, role=Verifies)
#[test]
fn without_a_switch_an_empty_slot_is_a_card_that_does_not_answer() {
    let memory = Rc::new(RefCell::new([0; BLOCK]));
    let mut model = Model::new(memory.clone());
    model.present = false;
    let mut sdmmc = Sdmmc::new(model, Buffer(memory), NoDetect, CONFIG);
    assert_eq!(size(&mut sdmmc), Err(Error::NoCard));
    sdmmc.start_read(0).expect("the start takes the request");
    assert_eq!(finish(&mut sdmmc), Progress::Done(Err(Error::NoCard)));
    assert_eq!(sdmmc.release().0.commands(), [0, 8, 0, 8]);
}

/// @relation(SPH-DRV-STM32H7-004, scope=function, role=Verifies)
#[test]
fn with_a_switch_an_empty_slot_needs_no_command() {
    let memory = Rc::new(RefCell::new([0; BLOCK]));
    let switch = Rc::new(RefCell::new(false));
    let mut sdmmc = Sdmmc::new(
        Model::new(memory.clone()),
        Buffer(memory),
        Switch(switch.clone()),
        CONFIG,
    );
    assert_eq!(size(&mut sdmmc), Err(Error::NoCard));
    *switch.borrow_mut() = true;
    assert_eq!(size(&mut sdmmc), Ok(1024 * 512), "the card is inserted");
    *switch.borrow_mut() = false;
    assert_eq!(size(&mut sdmmc), Err(Error::NoCard), "and removed");
    let model = sdmmc.release().0;
    assert_eq!(model.commands().len(), 10, "one identification");
}

/// @relation(SPH-DRV-STM32H7-003, scope=function, role=Verifies)
#[test]
fn the_card_clock_runs_74_cycles_before_the_first_command_without_a_wait() {
    let mut sdmmc = driver();
    sdmmc.start_size().expect("start");
    let first = sdmmc.progress();
    assert_eq!(
        first,
        Progress::Wait(186),
        "74 cycles at 400 kHz, as a pause of the task"
    );
    let model = sdmmc.release().0;
    assert!(
        model.commands().is_empty(),
        "no command before the pause ends"
    );
    assert_eq!(model.value(POWER) & 3, 3, "the card clock runs");
}

/// @relation(SPH-DRV-STM32H7-003, SPH-LIB-SD-002, scope=function, role=Verifies)
#[test]
fn the_identification_is_one_command_for_each_progress_question() {
    let mut sdmmc = driver();
    sdmmc.start_size().expect("start");
    assert!(matches!(sdmmc.progress(), Progress::Wait(_)));
    let mut sent = Vec::new();
    for _ in 0..40 {
        let mut before = 0;
        sdmmc.registers_mut(|model| {
            before = model.commands().len();
            model.finish();
        });
        let progress = sdmmc.progress();
        let mut after = 0;
        sdmmc.registers_mut(|model| after = model.commands().len());
        sent.push(after - before);
        if let Progress::Done(_) = progress {
            break;
        }
    }
    assert!(
        sent.iter().all(|count| *count <= 1),
        "at most one command for each question: {sent:?}"
    );
}

/// @relation(SPH-DRV-STM32H7-003, SPH-LIB-SD-002, scope=function, role=Verifies)
#[test]
fn a_busy_card_gives_a_pause_of_1_ms_between_two_polls() {
    let memory = Rc::new(RefCell::new([0; BLOCK]));
    let mut model = Model::new(memory.clone());
    model.busy_polls = 3;
    let mut sdmmc = Sdmmc::new(model, Buffer(memory), NoDetect, CONFIG);
    sdmmc.start_size().expect("start");
    let (end, paused) = run(&mut sdmmc);
    assert_eq!(end, Progress::Done(Ok(())));
    assert_eq!(
        paused,
        186 + 3 * 1000,
        "the power-up and three ready pauses"
    );
}

/// @relation(SPH-DRV-STM32H7-003, scope=function, role=Verifies)
#[test]
fn a_command_of_the_identification_waits_for_the_interrupt_of_its_end() {
    let mut sdmmc = driver();
    sdmmc.start_size().expect("start");
    assert!(matches!(sdmmc.progress(), Progress::Wait(_)));
    assert_eq!(sdmmc.progress(), Progress::Busy, "CMD0 is sent");
    let model = sdmmc.release().0;
    assert_eq!(
        model.value(MASKR),
        STA_CMDSENT | STA_CMDREND | STA_CCRCFAIL | STA_CTIMEOUT,
        "the interrupt comes at the end of the command"
    );
}

/// A driver whose DMA buffer holds the pattern 0x55 from an earlier user, and whose card holds the
/// pattern 0x33 in block 7; and a caller block that holds the pattern 0xAA, so that a take that
/// gives no block shows.
fn written() -> (Sdmmc<Model, Buffer, NoDetect>, Aligned<A4, [u8; BLOCK]>) {
    let memory = Rc::new(RefCell::new([0x55; BLOCK]));
    let mut model = Model::new(memory.clone());
    model.card.insert(7, [0x33; BLOCK]);
    let sdmmc = Sdmmc::new(model, Buffer(memory), NoDetect, CONFIG);
    (sdmmc, block(0xAA))
}

/// Reads block `address` to its end, and gives the end.
fn read(sdmmc: &mut Sdmmc<Model, Buffer, NoDetect>, address: u32) -> Progress<Error> {
    sdmmc.start_read(address).expect("start");
    finish(sdmmc)
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_before_any_operation_gives_zeros() {
    let (mut sdmmc, mut data) = written();
    sdmmc.take_read(&mut data);
    assert_eq!(*data, [0; BLOCK], "not the bytes in the DMA buffer");
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_after_a_failed_read_gives_zeros() {
    let (mut sdmmc, mut data) = written();
    assert_eq!(read(&mut sdmmc, 7), Progress::Done(Ok(())));
    sdmmc.registers_mut(|model| model.fail_next_data = true);
    assert_eq!(
        read(&mut sdmmc, 8),
        Progress::Done(Err(Error::Link(hs_sophron_sd::LinkError::Crc)))
    );
    sdmmc.take_read(&mut data);
    assert_eq!(*data, [0; BLOCK], "not the block of the read before");
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_after_a_write_gives_zeros() {
    let (mut sdmmc, mut data) = written();
    assert_eq!(read(&mut sdmmc, 7), Progress::Done(Ok(())));
    sdmmc.start_write(9, &block(0x99)).expect("start");
    assert_eq!(finish(&mut sdmmc), Progress::Done(Ok(())));
    sdmmc.take_read(&mut data);
    assert_eq!(
        *data, [0; BLOCK],
        "neither the block read nor the block written"
    );
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_after_a_size_question_gives_zeros() {
    let (mut sdmmc, mut data) = written();
    assert_eq!(read(&mut sdmmc, 7), Progress::Done(Ok(())));
    assert_eq!(size(&mut sdmmc), Ok(1024 * 512));
    sdmmc.take_read(&mut data);
    assert_eq!(*data, [0; BLOCK]);
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_after_a_read_that_succeeded_gives_the_block() {
    let (mut sdmmc, mut data) = written();
    assert_eq!(read(&mut sdmmc, 7), Progress::Done(Ok(())));
    sdmmc.take_read(&mut data);
    assert_eq!(*data, [0x33; BLOCK]);
}
