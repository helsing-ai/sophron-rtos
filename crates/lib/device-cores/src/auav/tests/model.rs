// @relation(SPH-LIB-DEV-070, SPH-LIB-DEV-073, SPH-LIB-DEV-074, SPH-LIB-DEV-075, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A model of the AUAV on an I2C bus for the host tests (DS-0432 Rev E).
//!
//! The model holds the two channels of one part, each at its own address with its own coefficient
//! EEPROM and its own measurement result. It records each access with the time of a shared clock,
//! and fails the test at once when the driver:
//!
//! - writes a byte that tables 1 and 3 do not give for the channel, or writes more than one byte
//!   (page 9: an undocumented command corrupts the calibration);
//! - puts more than one operation in one transaction;
//! - reads a length that is not 1, 3 or 7 bytes;
//! - reads memory data with no memory read request before it, or less than 2 ms after it
//!   (SPH-LIB-DEV-073);
//! - requests memory before the first reading after power-on, or reads that first reading less
//!   than 10 ms after its Start-Single command (page 12, SPH-LIB-DEV-073).
//!
//! A test injects a busy part for a number of replies, a fault status, and a bus error.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::{self, ErrorKind, I2c, NoAcknowledgeSource, Operation};

use crate::auav::{
    Channel, Command, DifferentialRange, ABSOLUTE_ADDRESS, COEFFICIENT_WORDS, DIFFERENTIAL_ADDRESS,
    STATUS_BUSY,
};

/// The shortest time from a memory read request to its memory data read that the model accepts,
/// in nanoseconds (SPH-LIB-DEV-073).
const MEMORY_ACCESS_MIN_NS: u64 = 2_000_000;
/// The shortest time from the first Start-Single command to the first data read that the model
/// accepts, in nanoseconds (page 12: more than 10 ms).
const FIRST_READING_MIN_NS: u64 = 10_000_000;
/// The word that a busy memory reply holds. The driver must not take it.
pub const BUSY_WORD: [u8; 2] = [0xDE, 0xAD];
/// The data bytes of a busy data reply. The driver must not take them.
const BUSY_DATA: [u8; 6] = [0xFF; 6];

/// A clock in nanoseconds that the model and [`ModelDelay`] share.
#[derive(Clone, Default)]
pub struct Clock(Rc<Cell<u64>>);

impl Clock {
    /// The time in nanoseconds.
    pub fn now_ns(&self) -> u64 {
        self.0.get()
    }
}

/// A delay that moves the shared clock forward by each wait of the driver.
pub struct ModelDelay(Clock);

impl DelayNs for ModelDelay {
    fn delay_ns(&mut self, ns: u32) {
        self.0 .0.set(self.0 .0.get() + u64::from(ns));
    }
}

/// One access of the bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// A write of one byte.
    Write(u8),
    /// A read of this number of bytes.
    Read(usize),
}

/// One access, with its time and address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// The time of the access in nanoseconds.
    pub at_ns: u64,
    /// The 7-bit address of the access.
    pub address: u8,
    /// The access.
    pub op: Op,
}

/// The model of one channel. A test sets the public fields.
pub struct ChannelModel {
    /// The channel.
    pub channel: Channel,
    /// The ten coefficient words, in the order of table 2.
    pub words: [u16; COEFFICIENT_WORDS],
    /// The 24-bit pressure count of each result.
    pub pressure: u32,
    /// The 24-bit temperature count of each result.
    pub temperature: u32,
    /// When set, the status byte of each reply.
    pub status_override: Option<u8>,
    /// The number of replies after each measurement command that report busy.
    pub busy_replies_per_command: u32,
    /// The number of memory data replies, from now, that report busy.
    pub busy_memory_replies: u32,
    /// The number of accesses, from now, that get no acknowledge.
    pub failed_accesses: u32,
    busy_left: u32,
    request: Option<(u8, u64)>,
    first_command_ns: Option<u64>,
    first_reading_done: bool,
}

impl ChannelModel {
    fn new(channel: Channel) -> Self {
        Self {
            channel,
            words: [0; COEFFICIENT_WORDS],
            pressure: 0x80_0000,
            temperature: 7_576_807,
            status_override: None,
            busy_replies_per_command: 0,
            busy_memory_replies: 0,
            failed_accesses: 0,
            busy_left: 0,
            request: None,
            first_command_ns: None,
            first_reading_done: false,
        }
    }

    fn status(&self, busy: bool) -> u8 {
        let good = self.channel.good_status();
        let normal = if busy { good | STATUS_BUSY } else { good };
        self.status_override.unwrap_or(normal)
    }

    fn write(&mut self, byte: u8, now_ns: u64) {
        let addresses = self.channel.coefficient_addresses();
        let command = Command::ALL.iter().any(|c| c.byte() == byte);
        let eeprom = addresses.contains(&byte);
        assert!(
            command || eeprom,
            "undocumented command 0x{byte:02X} to the {:?} channel",
            self.channel
        );
        if command {
            self.busy_left = self.busy_replies_per_command;
            self.first_command_ns.get_or_insert(now_ns);
            return;
        }
        assert!(
            self.first_reading_done,
            "memory read request 0x{byte:02X} before the first reading (page 12)"
        );
        self.request = Some((byte, now_ns));
    }

    fn read(&mut self, buffer: &mut [u8], now_ns: u64) {
        let length = buffer.len();
        if length == 1 {
            buffer.copy_from_slice(&[self.reply_status()]);
        } else if length == 3 {
            buffer.copy_from_slice(&self.memory_reply(now_ns));
        } else if length == 7 {
            buffer.copy_from_slice(&self.data_reply(now_ns));
        } else {
            panic!("read of {length} bytes from the {:?} channel", self.channel);
        }
    }

    fn reply_status(&mut self) -> u8 {
        let busy = self.busy_left > 0;
        self.busy_left = self.busy_left.saturating_sub(1);
        self.status(busy)
    }

    fn memory_reply(&mut self, now_ns: u64) -> [u8; 3] {
        let (address, at_ns) = self
            .request
            .take()
            .expect("a memory data read with no memory read request before it");
        let waited = now_ns - at_ns;
        assert!(
            waited >= MEMORY_ACCESS_MIN_NS,
            "memory data read of 0x{address:02X} {waited} ns after its request"
        );
        if self.busy_memory_replies > 0 {
            self.busy_memory_replies -= 1;
            let [high, low] = BUSY_WORD;
            return [self.status(true), high, low];
        }
        let base = self.channel.coefficient_addresses()[0];
        let [high, low] = self.words[usize::from(address - base)].to_be_bytes();
        [self.status(false), high, low]
    }

    fn data_reply(&mut self, now_ns: u64) -> [u8; 7] {
        if !self.first_reading_done {
            let first = self
                .first_command_ns
                .expect("a data read before the first Start-Single command");
            let waited = now_ns - first;
            assert!(
                waited > FIRST_READING_MIN_NS,
                "first data read {waited} ns after the first Start-Single command"
            );
            self.first_reading_done = true;
        }
        let status = self.reply_status();
        if status & STATUS_BUSY != 0 {
            let mut reply = [status; 7];
            reply[1..].copy_from_slice(&BUSY_DATA);
            return reply;
        }
        let [_, p2, p1, p0] = self.pressure.to_be_bytes();
        let [_, t2, t1, t0] = self.temperature.to_be_bytes();
        [status, p2, p1, p0, t2, t1, t0]
    }
}

struct State {
    clock: Clock,
    differential: ChannelModel,
    absolute: ChannelModel,
    events: Vec<Event>,
}

impl State {
    fn channel(&mut self, address: u8) -> Option<&mut ChannelModel> {
        if address == DIFFERENTIAL_ADDRESS {
            return Some(&mut self.differential);
        }
        if address == ABSOLUTE_ADDRESS {
            return Some(&mut self.absolute);
        }
        None
    }
}

/// One part. A clone is a second handle on the same part, so two drivers share it as they share a
/// bus.
#[derive(Clone)]
pub struct Part(Rc<RefCell<State>>);

impl Part {
    /// A part with the given differential range, the given coefficient words on both channels, and
    /// a result at the middle of the pressure output at 25 °C.
    pub fn new(range: DifferentialRange, words: [u16; COEFFICIENT_WORDS]) -> Self {
        let mut differential = ChannelModel::new(Channel::Differential(range));
        let mut absolute = ChannelModel::new(Channel::Absolute);
        differential.words = words;
        absolute.words = words;
        Self(Rc::new(RefCell::new(State {
            clock: Clock::default(),
            differential,
            absolute,
            events: Vec::new(),
        })))
    }

    /// A delay that moves the clock of the part.
    pub fn delay(&self) -> ModelDelay {
        ModelDelay(self.0.borrow().clock.clone())
    }

    /// Change the model of the channel at `address`.
    pub fn set(&self, address: u8, change: impl FnOnce(&mut ChannelModel)) {
        let mut state = self.0.borrow_mut();
        change(state.channel(address).expect("an address of the part"));
    }

    /// Each access, in bus order.
    pub fn events(&self) -> Vec<Event> {
        self.0.borrow().events.clone()
    }

    /// Each byte written to `address`, in bus order.
    pub fn writes(&self, address: u8) -> Vec<u8> {
        let mut bytes = Vec::new();
        for event in self.events() {
            if let (true, Op::Write(byte)) = (event.address == address, event.op) {
                bytes.push(byte);
            }
        }
        bytes
    }

    /// Forget the accesses so far.
    pub fn clear_events(&self) {
        self.0.borrow_mut().events.clear();
    }
}

impl i2c::ErrorType for Part {
    type Error = ErrorKind;
}

impl I2c for Part {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Self::Error> {
        let [operation] = operations else {
            panic!("a transaction of {} operations", operations.len());
        };
        let mut state = self.0.borrow_mut();
        let now_ns = state.clock.now_ns();
        let nack = ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address);
        let Some(channel) = state.channel(address) else {
            return Err(nack);
        };
        if channel.failed_accesses > 0 {
            channel.failed_accesses -= 1;
            return Err(nack);
        }
        let op = match operation {
            Operation::Write(bytes) => {
                let [byte] = bytes else {
                    panic!("a write of {} bytes: {bytes:02X?}", bytes.len());
                };
                channel.write(*byte, now_ns);
                Op::Write(*byte)
            }
            Operation::Read(buffer) => {
                channel.read(buffer, now_ns);
                Op::Read(buffer.len())
            }
        };
        state.events.push(Event {
            at_ns: now_ns,
            address,
            op,
        });
        Ok(())
    }
}
