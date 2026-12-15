// @relation(SPH-DRV-STM32H7-002, SPH-DRV-STM32H7-057, SPH-PORT-039, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the STM32 I2C driver against a model of the peripheral and one target.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code"
)]

use std::collections::VecDeque;

use embedded_hal::i2c::{Error as _, ErrorKind, I2c, NoAcknowledgeSource, Operation};
use hs_sophron_stm32_i2c::{
    CR1, CR1_PE, CR2, CR2_AUTOEND, CR2_READ, CR2_START, Error, Health, I2cBus, ICR, ICR_BERRCF,
    ICR_STOPCF, ISR, ISR_ARLO, ISR_BERR, ISR_BUSY, ISR_NACKF, ISR_RXNE, ISR_STOPF, ISR_TC, ISR_TXE,
    ISR_TXIS, MAX_POLLS, MAX_SEGMENT, OAR1, OAR2, RXDR, Registers, TIMINGR, TXDR, Timing,
    max_status_reads, segment_start,
};

const ADDRESS: u8 = 0x14;
const TIMING: Timing = Timing {
    prescaler: 15,
    scl_delay: 4,
    sda_delay: 2,
    scl_high: 15,
    scl_low: 19,
};

/// A peripheral with one target of registers at `ADDRESS`. A write segment sets the register
/// pointer with its first byte and writes the next bytes; a read segment reads from the pointer.
///
/// The model follows RM0433 section 47.4: the first byte of a write goes from I2C_TXDR to the shift
/// register after the address is acknowledged, TXIS asks for each later byte, and a NACK makes the
/// peripheral send a stop. Each flag stays set until the driver clears it or resets the peripheral.
struct Model {
    registers: [u8; 256],
    pointer: u8,
    cr1: u32,
    cr2: Option<u32>,
    /// The bytes that the segment still moves.
    left: u32,
    /// The next written byte sets the register pointer.
    first: bool,
    /// I2C_TXDR holds a byte that has not gone out.
    txdr: Option<u8>,
    /// I2C_RXDR holds a byte that the driver did not read.
    stale: Option<u8>,
    /// The flags that stay set until ICR or a reset clears them.
    sticky: u32,
    /// The status that each read of ISR gives, in order, in place of the model.
    script: VecDeque<u32>,
    /// The status of each read after the script, in place of the model, when it is not zero.
    forced: u32,
    /// The target acknowledges this number of bytes of a write, the register pointer included, and
    /// refuses the next one.
    nack_after: Option<u32>,
    shifted: u32,
    /// Reads of CR1 that still give PE = 1 after a write of PE = 0.
    pe_lag: u32,
    pe_reads_left: u32,
    /// The value of I2C_TIMINGR, and the bits that a read flips as a fault of the register does.
    timingr: u32,
    flip_timingr: u32,
    /// The bits that a read of CR1 flips.
    flip_cr1: u32,
    /// The reads of CR1 and TIMINGR.
    config_reads: u32,
    writes: Vec<(u32, u32)>,
    status_reads: u64,
}

impl Model {
    fn new() -> Model {
        let mut registers = [0; 256];
        for (index, value) in registers.iter_mut().enumerate() {
            *value = u8::try_from(index).unwrap() ^ 0xA5;
        }
        Model {
            registers,
            pointer: 0,
            cr1: 0,
            cr2: None,
            left: 0,
            first: true,
            txdr: None,
            stale: None,
            sticky: 0,
            script: VecDeque::new(),
            forced: 0,
            nack_after: None,
            shifted: 0,
            pe_lag: 0,
            pe_reads_left: 0,
            timingr: 0,
            flip_timingr: 0,
            flip_cr1: 0,
            config_reads: 0,
            writes: Vec::new(),
            status_reads: 0,
        }
    }

    fn reading(&self) -> bool {
        self.cr2.is_some_and(|cr2| cr2 & CR2_READ != 0)
    }

    fn autoend(&self) -> bool {
        self.cr2.is_some_and(|cr2| cr2 & CR2_AUTOEND != 0)
    }

    fn present(&self) -> bool {
        self.cr2
            .is_some_and(|cr2| (cr2 >> 1) & 0x7F == u32::from(ADDRESS))
    }

    /// Ends the segment with a NACK: the peripheral sends a stop.
    fn nack(&mut self) -> u32 {
        self.sticky |= ISR_NACKF | ISR_STOPF;
        self.cr2 = None;
        self.sticky
    }

    /// Takes one byte from I2C_TXDR to the target.
    fn shift_out(&mut self) {
        let Some(byte) = self.txdr.take() else {
            return;
        };
        self.left -= 1;
        if self.first {
            self.pointer = byte;
            self.first = false;
            return;
        }
        self.registers[usize::from(self.pointer)] = byte;
        self.pointer = self.pointer.wrapping_add(1);
    }

    fn txe(&self) -> u32 {
        if self.txdr.is_none() {
            return ISR_TXE;
        }
        0
    }

    fn model_status(&mut self) -> u32 {
        if self.cr1 & CR1_PE == 0 || self.cr2.is_none() {
            return self.sticky | self.txe();
        }
        if !self.present() {
            return self.nack() | self.txe();
        }
        if !self.reading() && self.txdr.is_some() {
            self.shift_out();
            self.shifted += 1;
            if self.nack_after.is_some_and(|after| self.shifted > after) {
                return self.nack() | self.txe();
            }
        }
        if self.left == 0 {
            if self.autoend() {
                self.sticky |= ISR_STOPF;
                self.cr2 = None;
                return self.sticky | self.txe();
            }
            return self.sticky | ISR_TC | self.txe();
        }
        if self.reading() {
            return self.sticky | ISR_RXNE | ISR_TXE;
        }
        self.sticky | ISR_TXIS | self.txe()
    }
}

impl Registers for Model {
    fn read(&mut self, offset: u32) -> u32 {
        if offset == RXDR {
            if let Some(stale) = self.stale.take() {
                return u32::from(stale);
            }
            let value = self.registers[usize::from(self.pointer)];
            self.pointer = self.pointer.wrapping_add(1);
            self.left -= 1;
            return u32::from(value);
        }
        if offset == TIMINGR {
            self.config_reads += 1;
            return self.timingr ^ self.flip_timingr;
        }
        if offset == CR1 {
            if self.pe_reads_left > 0 {
                self.pe_reads_left -= 1;
                return CR1_PE;
            }
            self.config_reads += 1;
            return self.cr1 ^ self.flip_cr1;
        }
        assert_eq!(offset, ISR);
        self.status_reads += 1;
        if let Some(status) = self.script.pop_front() {
            return status;
        }
        if self.forced != 0 {
            return self.forced;
        }
        self.model_status()
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.writes.push((offset, value));
        if offset == TIMINGR {
            self.timingr = value;
        }
        if offset == CR1 {
            let enabled = self.cr1 & CR1_PE != 0;
            self.cr1 = value;
            if enabled && value & CR1_PE == 0 {
                // RM0433 47.4.6: the reset clears each flag and ends the transfer.
                self.sticky = 0;
                self.cr2 = None;
                self.txdr = None;
                self.stale = None;
                self.forced = 0;
                self.script.clear();
                self.pe_reads_left = self.pe_lag;
            }
        }
        if offset == CR2 {
            assert_ne!(value & CR2_START, 0, "each segment starts");
            self.cr2 = Some(value);
            self.left = (value >> 16) & 0xFF;
            self.first = value & CR2_READ == 0;
        }
        if offset == TXDR {
            assert!(self.txdr.is_none(), "TXDR is empty before each write");
            self.txdr = Some(u8::try_from(value).unwrap());
        }
        if offset == ICR {
            self.sticky &= !value;
        }
    }
}

fn bus(model: Model) -> I2cBus<Model> {
    I2cBus::start(model, TIMING).expect("the timing fits")
}

fn starts(model: &Model) -> Vec<u32> {
    model
        .writes
        .iter()
        .filter(|(offset, _)| *offset == CR2)
        .map(|(_, value)| *value)
        .collect()
}

/// The writes after the last write of CR1 = 0 are the end of a reset: PE back to 1.
fn ends_with_reset(model: &Model) -> bool {
    let Some(at) = model.writes.iter().rposition(|write| *write == (CR1, 0)) else {
        return false;
    };
    model.writes[at + 1..] == [(CR1, CR1_PE)]
}

/// @relation(SPH-DRV-STM32H7-002, scope=function, role=Verifies)
/// @relation(SPH-DRV-STM32H7-018, scope=function, role=Verifies)
/// @relation(SPH-DRV-STM32H7-033, scope=function, role=Verifies)
#[test]
fn start_clears_the_own_addresses_sets_the_timing_and_enables_the_peripheral() {
    let model = bus(Model::new()).release();
    assert_eq!(
        model.writes,
        [
            (CR1, 0),
            (OAR1, 0),
            (OAR2, 0),
            (TIMINGR, 0xF042_0F13),
            (CR1, CR1_PE)
        ]
    );
}

/// @relation(SPH-DRV-STM32H7-019, scope=function, role=Verifies)
#[test]
fn a_timing_that_a_four_bit_field_cannot_hold_is_refused_and_nothing_is_written() {
    for timing in [
        Timing {
            prescaler: 16,
            ..TIMING
        },
        Timing {
            scl_delay: 16,
            ..TIMING
        },
        Timing {
            sda_delay: 16,
            ..TIMING
        },
    ] {
        assert_eq!(timing.register(), None);
        assert!(I2cBus::start(Model::new(), timing).is_none());
    }
}

/// @relation(SPH-DRV-STM32H7-018, scope=function, role=Verifies)
#[test]
fn each_timing_field_is_at_its_place_in_the_register() {
    let one = |prescaler, scl_delay, sda_delay, scl_high, scl_low| {
        Timing {
            prescaler,
            scl_delay,
            sda_delay,
            scl_high,
            scl_low,
        }
        .register()
    };
    assert_eq!(one(0xF, 0, 0, 0, 0), Some(0xF000_0000));
    assert_eq!(one(0, 0xF, 0, 0, 0), Some(0x00F0_0000));
    assert_eq!(one(0, 0, 0xF, 0, 0), Some(0x000F_0000));
    assert_eq!(one(0, 0, 0, 0xFF, 0), Some(0x0000_FF00));
    assert_eq!(one(0, 0, 0, 0, 0xFF), Some(0x0000_00FF));
}

/// @relation(SPH-DRV-STM32H7-002, scope=function, role=Verifies)
#[test]
fn a_segment_start_holds_the_address_the_direction_and_the_length() {
    assert_eq!(
        segment_start(0x14, false, 1, false),
        (0x14 << 1) | CR2_START | (1 << 16)
    );
    assert_eq!(
        segment_start(0x14, true, 3, true),
        (0x14 << 1) | CR2_START | CR2_READ | CR2_AUTOEND | (3 << 16)
    );
}

/// @relation(SPH-DRV-STM32H7-002, scope=function, role=Verifies)
#[test]
fn write_read_reads_from_the_register_that_it_writes() {
    let mut bus = bus(Model::new());
    let mut read = [0; 3];
    bus.write_read(ADDRESS, &[0x31], &mut read).unwrap();
    assert_eq!(read, [0x31 ^ 0xA5, 0x32 ^ 0xA5, 0x33 ^ 0xA5]);
    let model = bus.release();
    assert_eq!(
        starts(&model),
        [
            segment_start(ADDRESS, false, 1, false),
            segment_start(ADDRESS, true, 3, true)
        ],
        "a repeated start, and one stop at the end"
    );
}

/// @relation(SPH-DRV-STM32H7-002, scope=function, role=Verifies)
#[test]
fn write_sends_each_byte_and_ends_with_a_stop() {
    let mut bus = bus(Model::new());
    bus.write(ADDRESS, &[0x06, 0x01, 0x02]).unwrap();
    let model = bus.release();
    assert_eq!(model.registers[6], 0x01);
    assert_eq!(model.registers[7], 0x02);
    assert_eq!(
        model.writes.last(),
        Some(&(ICR, ICR_STOPCF)),
        "the stop is cleared"
    );
}

/// @relation(SPH-DRV-STM32H7-032, scope=function, role=Verifies)
#[test]
fn the_first_byte_of_each_write_segment_is_in_txdr_before_the_start() {
    let mut bus = bus(Model::new());
    let mut read = [0; 1];
    bus.transaction(
        ADDRESS,
        &mut [
            Operation::Write(&[]),
            Operation::Write(&[0x06, 0x01]),
            Operation::Read(&mut read),
        ],
    )
    .unwrap();
    let model = bus.release();
    let transfer: Vec<(u32, u32)> = model
        .writes
        .iter()
        .copied()
        .filter(|(offset, _)| *offset == CR2 || *offset == TXDR)
        .collect();
    assert_eq!(
        transfer,
        [
            (TXDR, 0x06),
            (CR2, segment_start(ADDRESS, false, 2, false)),
            (TXDR, 0x01),
            (CR2, segment_start(ADDRESS, true, 1, true)),
        ]
    );
}

/// @relation(SPH-DRV-STM32H7-002, scope=function, role=Verifies)
#[test]
fn adjacent_operations_of_one_direction_are_one_segment() {
    let mut bus = bus(Model::new());
    let mut first = [0; 1];
    let mut second = [0; 2];
    bus.transaction(
        ADDRESS,
        &mut [
            Operation::Write(&[0x10]),
            Operation::Write(&[]),
            Operation::Read(&mut first),
            Operation::Read(&mut second),
        ],
    )
    .unwrap();
    assert_eq!(
        [first[0], second[0], second[1]],
        [0x10 ^ 0xA5, 0x11 ^ 0xA5, 0x12 ^ 0xA5]
    );
    assert_eq!(starts(&bus.release()).len(), 2);
}

/// @relation(SPH-DRV-STM32H7-002, scope=function, role=Verifies)
#[test]
fn an_empty_write_is_an_address_probe() {
    let mut bus = bus(Model::new());
    bus.write(ADDRESS, &[]).unwrap();
    assert_eq!(bus.write(0x15, &[]), Err(Error::AddressNack));
}

/// @relation(SPH-DRV-STM32H7-021, scope=function, role=Verifies)
#[test]
fn an_absent_target_is_a_not_acknowledged_address() {
    let mut bus = bus(Model::new());
    let mut read = [0; 1];
    let error = bus.write_read(0x15, &[0x00], &mut read).unwrap_err();
    assert_eq!(error, Error::AddressNack);
    assert_eq!(
        error.kind(),
        ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address)
    );
    let error = bus.read(0x15, &mut read).unwrap_err();
    assert_eq!(error, Error::AddressNack);
}

/// @relation(SPH-DRV-STM32H7-021, scope=function, role=Verifies)
#[test]
fn a_refused_data_byte_is_a_not_acknowledged_data_byte() {
    for after in [0, 1, 2] {
        let mut model = Model::new();
        model.nack_after = Some(after);
        let mut bus = bus(model);
        let error = bus.write(ADDRESS, &[0x06, 0x01, 0x02]).unwrap_err();
        assert_eq!(error, Error::DataNack, "a NACK after {after} bytes");
        assert_eq!(
            error.kind(),
            ErrorKind::NoAcknowledge(NoAcknowledgeSource::Data)
        );
    }
}

/// @relation(SPH-DRV-STM32H7-021, scope=function, role=Verifies)
#[test]
fn a_refused_first_byte_is_a_data_nack_and_a_refused_address_is_an_address_nack() {
    // The first byte left TXDR, so the target refused the byte.
    let mut model = Model::new();
    model.script = VecDeque::from([0, ISR_NACKF | ISR_STOPF | ISR_TXE]);
    let mut refused_byte = bus(model);
    assert_eq!(refused_byte.write(ADDRESS, &[0x06]), Err(Error::DataNack));
    // The first byte is still in TXDR, so the target refused the address.
    let mut model = Model::new();
    model.script = VecDeque::from([0, ISR_NACKF | ISR_STOPF]);
    let mut refused_address = bus(model);
    assert_eq!(
        refused_address.write(ADDRESS, &[0x06]),
        Err(Error::AddressNack)
    );
}

/// @relation(SPH-DRV-STM32H7-022, scope=function, role=Verifies)
#[test]
fn a_lost_arbitration_is_reported() {
    let mut model = Model::new();
    model.forced = ISR_ARLO;
    let mut bus = bus(model);
    let error = bus.write(ADDRESS, &[1]).unwrap_err();
    assert_eq!(error, Error::Arbitration);
    assert_eq!(error.kind(), ErrorKind::ArbitrationLoss);
}

/// @relation(SPH-DRV-STM32H7-023, scope=function, role=Verifies)
#[test]
fn a_bus_error_flag_is_cleared_and_the_transfer_goes_on() {
    let mut model = Model::new();
    // The bus check, then a spurious BERR on the first wait of the read.
    model.script = VecDeque::from([0, ISR_BERR]);
    let mut bus = bus(model);
    let mut read = [0; 2];
    bus.write_read(ADDRESS, &[0x20], &mut read).unwrap();
    assert_eq!(read, [0x20 ^ 0xA5, 0x21 ^ 0xA5]);
    let model = bus.release();
    assert!(model.writes.contains(&(ICR, ICR_BERRCF)));
    assert!(!model.writes[5..].contains(&(CR1, 0)), "no reset");
}

/// @relation(SPH-DRV-STM32H7-024, scope=function, role=Verifies)
/// @relation(SPH-DRV-STM32H7-027, scope=function, role=Verifies)
/// @relation(SPH-PORT-039, scope=function, role=Verifies)
#[test]
fn a_bus_that_does_not_respond_gives_a_timeout_and_a_reset() {
    let mut model = Model::new();
    model.script = VecDeque::from([0]);
    model.forced = 1 << 20;
    let mut bus = bus(model);
    let mut read = [0; 1];
    let error = bus.read(ADDRESS, &mut read).unwrap_err();
    assert_eq!(error, Error::Timeout);
    assert_eq!(error.kind(), ErrorKind::Other);
    let model = bus.release();
    assert_eq!(model.status_reads, 1 + u64::from(MAX_POLLS));
    assert!(ends_with_reset(&model));
}

/// @relation(SPH-DRV-STM32H7-025, scope=function, role=Verifies)
#[test]
fn a_transaction_reads_the_status_at_most_its_bound() {
    for forced in [1 << 20, ISR_NACKF, 0] {
        let mut model = Model::new();
        model.script = VecDeque::from([0]);
        model.forced = forced;
        let mut bus = bus(model);
        let mut read = [0; 4];
        let _ = bus.write_read(ADDRESS, &[1, 2, 3], &mut read);
        let reads = bus.release().status_reads;
        assert!(
            reads <= max_status_reads(7, 2),
            "{reads} status reads with the status {forced:#x}"
        );
    }
    assert_eq!(max_status_reads(7, 2), 11 * u64::from(MAX_POLLS) + 1);
}

/// @relation(SPH-DRV-STM32H7-026, scope=function, role=Verifies)
#[test]
fn a_segment_longer_than_the_counter_is_refused_before_the_first_start() {
    let mut bus = bus(Model::new());
    let long = [0; MAX_SEGMENT + 1];
    let mut read = [0xEE; 1];
    let result = bus.transaction(
        ADDRESS,
        &mut [Operation::Read(&mut read), Operation::Write(&long)],
    );
    assert_eq!(result, Err(Error::TooLong));
    assert_eq!(read, [0]);
    let model = bus.release();
    assert!(starts(&model).is_empty(), "nothing goes on the bus");
    assert!(!model.writes.iter().any(|(offset, _)| *offset == TXDR));
}

/// @relation(SPH-DRV-STM32H7-020, scope=function, role=Verifies)
#[test]
fn an_address_above_0x7f_is_refused_with_no_bus_activity() {
    let mut bus = bus(Model::new());
    assert_eq!(bus.write(0x94, &[1]), Err(Error::Address));
    assert_eq!(bus.write(0x80, &[]), Err(Error::Address));
    let model = bus.release();
    assert!(starts(&model).is_empty());
    assert_eq!(model.status_reads, 0, "the bus is not read");
}

/// @relation(SPH-DRV-STM32H7-030, scope=function, role=Verifies)
#[test]
fn a_busy_bus_before_the_start_is_refused_with_no_bus_activity() {
    let mut model = Model::new();
    model.script = VecDeque::from([ISR_BUSY]);
    let mut bus = bus(model);
    assert_eq!(bus.write(ADDRESS, &[1]), Err(Error::Busy));
    let model = bus.release();
    assert!(starts(&model).is_empty());
    assert!(!model.writes.iter().any(|(offset, _)| *offset == TXDR));
    assert!(ends_with_reset(&model));
}

/// @relation(SPH-DRV-STM32H7-027, scope=function, role=Verifies)
#[test]
fn each_error_leaves_the_peripheral_enabled_with_no_flag_but_txe() {
    let setups: [fn(&mut Model); 4] = [
        |model| model.forced = ISR_ARLO,
        |model| model.nack_after = Some(2),
        |model| model.forced = 1 << 20,
        |model| model.script = VecDeque::from([ISR_BUSY]),
    ];
    for setup in setups {
        let mut model = Model::new();
        setup(&mut model);
        let mut bus = bus(model);
        assert!(bus.write(ADDRESS, &[0x06, 1, 2]).is_err());
        let mut model = bus.release();
        assert!(ends_with_reset(&model));
        assert_eq!(model.cr1, CR1_PE);
        assert_eq!(model.read(ISR), ISR_TXE, "only TXE after the reset");
        assert_eq!(
            model
                .writes
                .iter()
                .filter(|(offset, _)| *offset == TIMINGR)
                .count(),
            1,
            "the configuration stays"
        );
    }
}

/// @relation(SPH-DRV-STM32H7-027, scope=function, role=Verifies)
#[test]
fn a_transaction_after_an_error_succeeds() {
    let mut model = Model::new();
    model.nack_after = Some(2);
    let mut bus = bus(model);
    assert_eq!(bus.write(ADDRESS, &[0x06, 1, 2]), Err(Error::DataNack));
    let mut model = bus.release();
    model.nack_after = None;
    model.shifted = 0;
    let mut bus = I2cBus::start(model, TIMING).unwrap();
    let mut read = [0; 1];
    bus.write_read(ADDRESS, &[0x06], &mut read).unwrap();
    assert_eq!(read, [1]);
}

/// @relation(SPH-DRV-STM32H7-028, scope=function, role=Verifies)
#[test]
fn the_reset_reads_pe_back_as_low_before_it_sets_pe() {
    let mut model = Model::new();
    model.forced = ISR_ARLO;
    model.pe_lag = 3;
    let mut bus = bus(model);
    assert_eq!(bus.write(ADDRESS, &[1]), Err(Error::Arbitration));
    let model = bus.release();
    assert!(ends_with_reset(&model));
    assert_eq!(
        model.pe_reads_left, 0,
        "each lagging read of PE came before PE = 1"
    );
}

/// @relation(SPH-DRV-STM32H7-029, scope=function, role=Verifies)
#[test]
fn a_read_gives_only_bytes_of_its_own_transaction() {
    let mut model = Model::new();
    // A transaction stops with a byte in RXDR that the driver did not read.
    model.script = VecDeque::from([0, ISR_TC]);
    model.forced = 1 << 20;
    model.stale = Some(0x5A);
    let mut bus = bus(model);
    let mut read = [0; 1];
    assert_eq!(
        bus.write_read(ADDRESS, &[0x40], &mut read),
        Err(Error::Timeout)
    );
    let mut again = [0; 2];
    bus.write_read(ADDRESS, &[0x80], &mut again).unwrap();
    assert_eq!(
        again,
        [0x80 ^ 0xA5, 0x81 ^ 0xA5],
        "no byte of the failed transaction"
    );
}

/// @relation(SPH-DRV-STM32H7-031, scope=function, role=Verifies)
#[test]
fn a_failed_read_gives_zeros_in_each_read_buffer() {
    let mut model = Model::new();
    // The bus check, the end of the write segment, one byte, then the bus stops answering.
    model.script = VecDeque::from([0, ISR_TC, ISR_RXNE]);
    model.forced = 1 << 20;
    let mut bus = bus(model);
    let mut first = [0xEE; 2];
    let mut second = [0xEE; 2];
    let result = bus.transaction(
        ADDRESS,
        &mut [
            Operation::Write(&[0x10]),
            Operation::Read(&mut first),
            Operation::Read(&mut second),
        ],
    );
    assert_eq!(result, Err(Error::Timeout));
    assert_eq!(first, [0, 0]);
    assert_eq!(second, [0, 0]);
}

/// @relation(SPH-DRV-STM32H7-057, scope=function, role=Verifies)
#[test]
fn health_states_that_each_configuration_register_equals_the_value_of_the_start() {
    let mut bus = bus(Model::new());
    assert_eq!(
        bus.health(),
        Health {
            timingr_intact: true,
            cr1_intact: true
        }
    );
}

/// @relation(SPH-DRV-STM32H7-057, scope=function, role=Verifies)
#[test]
fn health_names_the_register_that_differs_from_the_value_of_the_start() {
    let timing_fault = Model {
        flip_timingr: 1 << 28,
        ..Model::new()
    };
    assert_eq!(
        bus(timing_fault).health(),
        Health {
            timingr_intact: false,
            cr1_intact: true
        }
    );
    let cr1_fault = Model {
        flip_cr1: 1 << 1,
        ..Model::new()
    };
    assert_eq!(
        bus(cr1_fault).health(),
        Health {
            timingr_intact: true,
            cr1_intact: false
        }
    );
}

/// @relation(SPH-DRV-STM32H7-057, SPH-PORT-089, SPH-PORT-090, scope=function, role=Verifies)
#[test]
fn health_reads_only_the_two_registers_and_writes_and_waits_for_nothing() {
    let start_model = bus(Model::new()).release();
    let mut bus = bus(Model::new());
    let _ = bus.health();
    let model = bus.release();
    assert_eq!(model.config_reads, 2);
    assert_eq!(model.status_reads, 0, "health waits for no status");
    assert_eq!(
        model.writes.len(),
        start_model.writes.len(),
        "health writes no register"
    );
}

/// The offset of I2C_AUTOCR, which the STM32U5 adds to the design (RM0456, section 65.9.12).
const AUTOCR: u32 = 0x2C;

/// Over a start, a write, a read, a NACK, an arbitration loss and the health check, the driver
/// writes only registers that both families hold at the same offsets, and never I2C_AUTOCR.
/// @relation(SPH-DRV-STM32H7-059, scope=function, role=Verifies)
#[test]
fn the_driver_writes_only_registers_of_both_families_and_never_autocr() {
    let shared = [CR1, CR2, OAR1, OAR2, TIMINGR, ICR, TXDR];
    let mut working = bus(Model::new());
    working.write(ADDRESS, &[0x06, 1, 2]).unwrap();
    let mut read = [0; 2];
    working.write_read(ADDRESS, &[0x06], &mut read).unwrap();
    let _ = working.health();
    let mut writes = working.release().writes;
    let mut nack = Model::new();
    nack.nack_after = Some(1);
    let mut refused = bus(nack);
    assert_eq!(refused.write(ADDRESS, &[0x06, 1]), Err(Error::DataNack));
    writes.extend(refused.release().writes);
    let mut arbitration = Model::new();
    arbitration.forced = ISR_ARLO;
    let mut lost = bus(arbitration);
    assert_eq!(lost.write(ADDRESS, &[1]), Err(Error::Arbitration));
    writes.extend(lost.release().writes);
    for (offset, _) in &writes {
        assert!(
            shared.contains(offset),
            "a write of offset {offset:#x}, which is not a register of both families"
        );
        assert_ne!(*offset, AUTOCR, "a write of I2C_AUTOCR");
    }
}
