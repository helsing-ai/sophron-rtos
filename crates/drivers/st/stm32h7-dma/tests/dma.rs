// @relation(SPH-PORT-044, SPH-PORT-039, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the STM32H7 DMA driver against a model of the engines.
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code"
)]

use hs_sophron_stm32h7_dma::{
    CR, CR_EN, CR_MEMORY_TO_MEMORY, CR_MINC, CR_PINC, Dma, Error, FCR, FCR_FIFO_FULL, FLAG_TCIF,
    FLAG_TEIF, FLAGS_ALL, HIFCR, HISR, LIFCR, LISR, M0AR, MAX_BYTES, MAX_POLLS, NDTR, PAR,
    Registers, Stream,
};
use std::collections::BTreeMap;

/// Engines whose stream completes when EN is set, or reports `fault` in its flags.
#[derive(Default)]
struct Model {
    registers: BTreeMap<u32, u32>,
    writes: Vec<(u32, u32)>,
    fault: bool,
    stuck: bool,
    reads: u32,
}

impl Registers for Model {
    fn read(&mut self, offset: u32) -> u32 {
        self.reads += 1;
        if self.stuck {
            return u32::MAX;
        }
        *self.registers.get(&offset).unwrap_or(&0)
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.writes.push((offset, value));
        let is_control = (offset & 0x3FF) >= 0x10 && ((offset & 0x3FF) - 0x10) % 0x18 == CR;
        if is_control && value & CR_EN != 0 {
            let stream = Stream::new(stream_of(offset)).unwrap();
            let (status, _, shift) = stream.flags();
            let flag = if self.fault { FLAG_TEIF } else { FLAG_TCIF };
            self.registers.insert(status, flag << shift);
            return;
        }
        if offset & 0x3FF == LIFCR || offset & 0x3FF == HIFCR {
            let status = (offset & !0x3FF) + if offset & 0x3FF == LIFCR { LISR } else { HISR };
            let left = *self.registers.get(&status).unwrap_or(&0) & !value;
            self.registers.insert(status, left);
            return;
        }
        self.registers.insert(offset, value);
    }
}

fn stream_of(offset: u32) -> u8 {
    let engine = if offset >= 0x400 { 8 } else { 0 };
    engine + u8::try_from(((offset & 0x3FF) - 0x10) / 0x18).unwrap()
}

/// @relation(SPH-PORT-044, scope=function, role=Verifies)
#[test]
fn each_stream_has_its_registers_and_its_flag_field() {
    let first = Stream::new(0).unwrap();
    assert_eq!(first.register(CR), 0x10);
    assert_eq!(first.flags(), (LISR, LIFCR, 0));
    let fifth = Stream::new(5).unwrap();
    assert_eq!(fifth.register(PAR), 0x10 + 5 * 0x18 + 0x08);
    assert_eq!(fifth.flags(), (HISR, HIFCR, 6));
    let dma2_stream3 = Stream::new(11).unwrap();
    assert_eq!(dma2_stream3.register(CR), 0x400 + 0x10 + 3 * 0x18);
    assert_eq!(dma2_stream3.flags(), (0x400 + LISR, 0x400 + LIFCR, 22));
    assert_eq!(Stream::new(16), None);
}

/// @relation(SPH-PORT-044, scope=function, role=Verifies)
#[test]
fn a_copy_programs_source_destination_and_length_then_starts() {
    let mut dma = Dma::new(Model::default());
    let stream = Stream::new(0).unwrap();
    dma.copy(stream, 0x2400_8000, 0x2400_a000, 64).unwrap();
    let writes = dma.release().writes;
    let control = CR_MEMORY_TO_MEMORY | CR_PINC | CR_MINC;
    let expected = [
        (stream.register(CR), 0),
        (LIFCR, FLAGS_ALL),
        (stream.register(PAR), 0x2400_8000),
        (stream.register(M0AR), 0x2400_a000),
        (stream.register(NDTR), 64),
        (stream.register(FCR), FCR_FIFO_FULL),
        (stream.register(CR), control),
        (stream.register(CR), control | CR_EN),
        (LIFCR, FLAGS_ALL),
    ];
    assert_eq!(writes, expected);
}

/// @relation(SPH-PORT-044, scope=function, role=Verifies)
#[test]
fn a_transfer_error_is_reported() {
    let mut dma = Dma::new(Model {
        fault: true,
        ..Model::default()
    });
    let result = dma.copy(Stream::new(4).unwrap(), 0x2400_8000, 0x2400_a000, 8);
    assert_eq!(result, Err(Error::Transfer));
}

/// @relation(SPH-PORT-044, scope=function, role=Verifies)
#[test]
fn a_length_out_of_range_is_refused_before_any_write() {
    let mut dma = Dma::new(Model::default());
    let stream = Stream::new(0).unwrap();
    assert_eq!(dma.copy(stream, 0, 0, 0), Err(Error::Length));
    assert_eq!(dma.copy(stream, 0, 0, MAX_BYTES + 1), Err(Error::Length));
    assert!(dma.release().writes.is_empty());
}

/// @relation(SPH-PORT-039, scope=function, role=Verifies)
#[test]
fn a_stream_that_does_not_stop_gives_a_timeout() {
    let mut dma = Dma::new(Model {
        stuck: true,
        ..Model::default()
    });
    let result = dma.copy(Stream::new(0).unwrap(), 0x2400_8000, 0x2400_a000, 8);
    assert_eq!(result, Err(Error::Timeout));
    assert_eq!(dma.release().reads, MAX_POLLS + 1);
}
