// @relation(SPH-DRV-PL022-001, SPH-DRV-PL022-002, SPH-DRV-PL022-003, SPH-PORT-039, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the PL022 driver against a model of its registers, with the layouts of the Arm PrimeCell
//! PL022 Technical Reference Manual: SSPCR0 holds SCR in bits 8 to 15, SPH in 7, SPO in 6, FRF in 4
//! and 5 and DSS in 0 to 3; SSPCR1 holds SSE in 1 and MS in 2.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use embedded_hal::spi::{ErrorType, MODE_0, MODE_3, SpiBus};
use hs_sophron_pl022_spi::{
    CPSR, CR0, CR1, CR1_SSE, Clock, DR, Error, FIFO_DEPTH, MAX_POLLS, RIS, RIS_ROR, Registers, SR,
    SR_BSY, SR_RNE, SR_TFE, SR_TNF, Spi,
};
use std::collections::VecDeque;

/// A model of one instance: a wire that answers each byte with the byte of `answers`, or echoes it.
#[derive(Default)]
struct Model {
    writes: Vec<(u32, u32)>,
    received: VecDeque<u32>,
    answers: VecDeque<u8>,
    busy: bool,
    stuck: bool,
    overrun: bool,
    polls: u32,
    /// The most bytes in flight at one time: written and not yet read back.
    deepest: usize,
    /// The bytes in flight now.
    in_flight: usize,
    /// When set, the wire is slower than the processor: a written byte reaches the receive FIFO
    /// only after this many status reads.
    shift_reads: Option<u32>,
    shifting: VecDeque<u32>,
    reads_since_shift: u32,
}

impl Model {
    /// Moves one byte from the wire to the receive FIFO after `shift_reads` status reads.
    fn shift(&mut self) {
        let Some(reads) = self.shift_reads else {
            return;
        };
        self.reads_since_shift += 1;
        if self.reads_since_shift < reads {
            return;
        }
        self.reads_since_shift = 0;
        if let Some(byte) = self.shifting.pop_front() {
            self.received.push_back(byte);
        }
    }
}

impl Registers for Model {
    fn read(&mut self, offset: u32) -> u32 {
        if offset == SR {
            self.polls += 1;
            self.shift();
            if self.stuck {
                return 0;
            }
            let mut status = SR_TNF;
            if !self.received.is_empty() {
                status |= SR_RNE;
            }
            if self.busy {
                status |= SR_BSY;
            } else {
                status |= SR_TFE;
            }
            return status;
        }
        if offset == RIS {
            return if self.overrun { RIS_ROR } else { 0 };
        }
        if offset == DR {
            self.in_flight = self.in_flight.saturating_sub(1);
            return self.received.pop_front().unwrap_or(0);
        }
        0
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.writes.push((offset, value));
        if offset == DR {
            let answer = self.answers.pop_front().map_or(value, u32::from);
            if self.shift_reads.is_some() {
                self.shifting.push_back(answer);
            } else {
                self.received.push_back(answer);
            }
            self.in_flight += 1;
            self.deepest = self.deepest.max(self.in_flight);
        }
    }
}

fn written(model: &Model, offset: u32) -> Vec<u32> {
    model
        .writes
        .iter()
        .filter(|(at, _)| *at == offset)
        .map(|(_, value)| *value)
        .collect()
}

/// @relation(SPH-DRV-PL022-001, scope=function, role=Verifies)
#[test]
fn start_makes_the_port_an_enabled_controller_of_8_bit_words() {
    let spi = Spi::start(Model::default(), MODE_3, Clock::new(4, 9).unwrap());
    let model = spi.release();
    assert_eq!(written(&model, CPSR), vec![4]);
    let cr0 = written(&model, CR0)[0];
    assert_eq!(cr0 & 0xf, 0b0111, "8-bit words");
    assert_eq!((cr0 >> 4) & 0b11, 0, "Motorola SPI frame format");
    assert_eq!((cr0 >> 8) & 0xff, 9, "the clock rate");
    assert_ne!(cr0 & (1 << 6), 0, "mode 3: the clock idles high");
    assert_ne!(
        cr0 & (1 << 7),
        0,
        "mode 3: capture on the second transition"
    );
    let cr1 = written(&model, CR1);
    assert_eq!(cr1.first(), Some(&0), "disabled while it is configured");
    assert_eq!(
        cr1.last(),
        Some(&CR1_SSE),
        "enabled as the controller: MS clear"
    );
}

/// @relation(SPH-DRV-PL022-001, scope=function, role=Verifies)
#[test]
fn mode_0_has_neither_polarity_nor_phase() {
    let model = Spi::start(Model::default(), MODE_0, Clock::new(2, 0).unwrap()).release();
    assert_eq!(written(&model, CR0)[0] & 0xc0, 0);
}

/// @relation(SPH-DRV-PL022-001, scope=function, role=Verifies)
#[test]
fn a_transfer_gives_the_byte_that_arrives_with_each_byte_sent() {
    let model = Model {
        answers: VecDeque::from([0xa0, 0xa1, 0xa2]),
        ..Model::default()
    };
    let mut spi = Spi::start(model, MODE_0, Clock::new(2, 0).unwrap());
    let mut received = [0u8; 3];
    spi.transfer(&mut received, &[1, 2, 3]).unwrap();
    assert_eq!(received, [0xa0, 0xa1, 0xa2]);
    let model = spi.release();
    assert_eq!(written(&model, DR), vec![1, 2, 3]);
}

/// A read sends 0xff, which a card sees as an idle line.
/// @relation(SPH-DRV-PL022-001, scope=function, role=Verifies)
#[test]
fn a_read_sends_an_idle_line() {
    let mut spi = Spi::start(Model::default(), MODE_0, Clock::new(2, 0).unwrap());
    let mut received = [0u8; 2];
    spi.read(&mut received).unwrap();
    assert_eq!(received, [0xff, 0xff]);
}

/// @relation(SPH-DRV-PL022-002, SPH-PORT-039, scope=function, role=Verifies)
#[test]
fn a_port_that_does_not_answer_gives_a_timeout_after_the_bound() {
    let model = Model {
        stuck: true,
        ..Model::default()
    };
    let mut spi = Spi::start(model, MODE_0, Clock::new(2, 0).unwrap());
    assert_eq!(spi.write(&[1]), Err(Error::Timeout));
    let model = spi.release();
    assert!(
        model.polls <= MAX_POLLS + 8,
        "the wait is bounded: {}",
        model.polls
    );
}

/// @relation(SPH-DRV-PL022-001, scope=function, role=Verifies)
#[test]
fn an_overrun_is_reported() {
    let model = Model {
        overrun: true,
        ..Model::default()
    };
    let mut spi = Spi::start(model, MODE_0, Clock::new(2, 0).unwrap());
    assert_eq!(spi.write(&[1]), Err(Error::Overrun));
    assert_eq!(
        embedded_hal::spi::Error::kind(&Error::Overrun),
        embedded_hal::spi::ErrorKind::Overrun
    );
}

/// @relation(SPH-DRV-PL022-002, scope=function, role=Verifies)
#[test]
fn flush_waits_until_the_port_is_idle() {
    let model = Model {
        busy: true,
        ..Model::default()
    };
    let mut spi = Spi::start(model, MODE_0, Clock::new(2, 0).unwrap());
    assert_eq!(spi.flush(), Err(Error::Timeout), "busy for ever");
    let mut spi = Spi::start(Model::default(), MODE_0, Clock::new(2, 0).unwrap());
    assert_eq!(spi.flush(), Ok(()));
}

/// @relation(SPH-DRV-PL022-001, scope=function, role=Verifies)
#[test]
fn the_divider_has_an_even_prescale_and_gives_at_most_the_bit_rate() {
    assert!(Clock::new(3, 0).is_none(), "odd prescale");
    assert!(Clock::new(0, 0).is_none());
    let identification = Clock::at_most(12_000_000, 400_000).unwrap();
    assert!(identification.bit_rate(12_000_000) <= 400_000);
    assert!(
        identification.bit_rate(12_000_000) >= 300_000,
        "not much slower than asked"
    );
    let data = Clock::at_most(12_000_000, 25_000_000).unwrap();
    assert_eq!(
        data.bit_rate(12_000_000),
        6_000_000,
        "the fastest rate is half the clock"
    );
    assert!(
        Clock::at_most(150_000_000, 1).is_none(),
        "slower than the port can go"
    );
}

fn _error_type<T: ErrorType<Error = Error>>() {}

/// @relation(SPH-DRV-PL022-001, scope=function, role=Verifies)
#[test]
fn the_clock_changes_with_the_port_disabled_and_keeps_the_mode() {
    let mut spi = Spi::start(Model::default(), MODE_3, Clock::new(30, 0).unwrap());
    spi.set_clock(Clock::new(4, 0).unwrap());
    let model = spi.release();
    assert_eq!(written(&model, CPSR), vec![30, 4]);
    let cr0 = written(&model, CR0);
    assert_eq!(cr0.last().unwrap() & 0xc0, 0xc0, "mode 3 kept");
    let cr1 = written(&model, CR1);
    assert_eq!(
        &cr1[cr1.len() - 2..],
        &[0, CR1_SSE],
        "disabled, then enabled again"
    );
}

/// @relation(SPH-DRV-PL022-003, scope=function, role=Verifies)
#[test]
fn a_block_transfer_keeps_up_to_eight_bytes_in_flight_in_order() {
    let mut model = Model {
        shift_reads: Some(4),
        ..Model::default()
    };
    model.answers = (0..64u8).collect();
    let mut spi = Spi::start(model, MODE_0, Clock::new(2, 0).unwrap());
    let mut block = [0xffu8; 64];
    spi.transfer_in_place(&mut block).unwrap();
    let expected: Vec<u8> = (0..64).collect();
    assert_eq!(
        block.to_vec(),
        expected,
        "the bytes arrive in the order of the bus"
    );
    let mut read = [0u8; 40];
    spi.read(&mut read).unwrap();
    let model = spi.release();
    assert_eq!(
        model.deepest, FIFO_DEPTH,
        "the FIFO fills to its depth and no further"
    );
}
