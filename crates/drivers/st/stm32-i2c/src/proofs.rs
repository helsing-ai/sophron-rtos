// @relation(SPH-DRV-STM32H7-020, SPH-DRV-STM32H7-019, SPH-DRV-STM32H7-025, SPH-DRV-STM32H7-026, SPH-DRV-STM32H7-027, SPH-DRV-STM32H7-028, SPH-DRV-STM32H7-031, SPH-DRV-STM32H7-032, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the I2C driver (HA-PANIC-EVIDENCE). The register model gives a symbolic value
//! to each read of I2C_ISR and I2C_CR1, and records each write. A wait has a small poll bound, so
//! the loops unwind. The host tests show the production bound.

use crate::{
    CR1, CR1_PE, CR2, CR2_AUTOEND, CR2_READ, CR2_START, I2cBus, ISR, MAX_ADDRESS, MAX_FOUR_BITS,
    MAX_SEGMENT, RXDR, Registers, TXDR, Timing, segment_start, status_read_bound,
};
use embedded_hal::i2c::{I2c, Operation};

/// The status reads of one wait in the harnesses.
const POLLS: u32 = 2;
/// The most writes that the model records. A transaction of the harnesses makes fewer.
const LOG: usize = 24;

/// A peripheral whose status and control registers give any value.
struct Symbolic {
    writes: [(u32, u32); LOG],
    count: usize,
    status_reads: u64,
    /// The index in `writes` of the last write of PE = 0, and whether a read of CR1 after it gave
    /// PE = 0.
    reset_at: Option<usize>,
    pe_low_seen: bool,
}

impl Symbolic {
    fn new() -> Symbolic {
        Symbolic {
            writes: [(0, 0); LOG],
            count: 0,
            status_reads: 0,
            reset_at: None,
            pe_low_seen: false,
        }
    }

    fn writes(&self) -> &[(u32, u32)] {
        &self.writes[..self.count]
    }
}

impl Registers for Symbolic {
    fn read(&mut self, offset: u32) -> u32 {
        let value: u32 = kani::any();
        if offset == ISR {
            self.status_reads += 1;
        }
        if offset == CR1 && self.reset_at.is_some() && value & CR1_PE == 0 {
            self.pe_low_seen = true;
        }
        if offset == RXDR {
            kani::assume(value <= 0xFF);
        }
        value
    }

    fn write(&mut self, offset: u32, value: u32) {
        assert!(self.count < LOG, "the log holds each write");
        if offset == CR1 && value == 0 {
            self.reset_at = Some(self.count);
            self.pe_low_seen = false;
        }
        if offset == CR1 && value == CR1_PE && self.reset_at.is_some() {
            assert!(
                self.pe_low_seen,
                "PE goes high only after PE reads back low"
            );
        }
        self.writes[self.count] = (offset, value);
        self.count += 1;
    }
}

fn bus() -> I2cBus<Symbolic> {
    I2cBus {
        registers: Symbolic::new(),
        timingr: 0,
        polls: POLLS,
    }
}

/// For each address up to 0x7F, direction, length up to 255 and last flag: no panic, NBYTES is the
/// length, the address is at its place, START is set, and AUTOEND is set exactly for the last
/// segment (SPH-DRV-STM32H7-020).
/// @relation(SPH-DRV-STM32H7-020, scope=function, role=Verifies)
#[kani::proof]
fn segment_start_is_total() {
    let address: u8 = kani::any();
    kani::assume(address <= MAX_ADDRESS);
    let read: bool = kani::any();
    let length: usize = kani::any();
    kani::assume(length <= MAX_SEGMENT);
    let last: bool = kani::any();
    let value = segment_start(address, read, length, last);
    assert_eq!((value >> 1) & 0x7F, u32::from(address));
    assert_eq!(value & 1, 0);
    assert_eq!((value >> 16) & 0xFF, u32::try_from(length).unwrap());
    assert_eq!(value & CR2_START, CR2_START);
    assert_eq!(value & CR2_READ != 0, read);
    assert_eq!(value & CR2_AUTOEND != 0, last);
}

/// For each timing: the register value exists exactly when each four-bit field fits, and then each
/// field is at its place (SPH-DRV-STM32H7-019).
/// @relation(SPH-DRV-STM32H7-019, scope=function, role=Verifies)
#[kani::proof]
fn timing_register_is_total() {
    let timing = Timing {
        prescaler: kani::any(),
        scl_delay: kani::any(),
        sda_delay: kani::any(),
        scl_high: kani::any(),
        scl_low: kani::any(),
    };
    let fits = timing.prescaler <= MAX_FOUR_BITS
        && timing.scl_delay <= MAX_FOUR_BITS
        && timing.sda_delay <= MAX_FOUR_BITS;
    let Some(value) = timing.register() else {
        assert!(!fits);
        return;
    };
    assert!(fits);
    assert_eq!(value >> 28, u32::from(timing.prescaler));
    assert_eq!((value >> 24) & 0xF, 0, "the reserved bits stay 0");
    assert_eq!((value >> 20) & 0xF, u32::from(timing.scl_delay));
    assert_eq!((value >> 16) & 0xF, u32::from(timing.sda_delay));
    assert_eq!((value >> 8) & 0xFF, u32::from(timing.scl_high));
    assert_eq!(value & 0xFF, u32::from(timing.scl_low));
}

/// Runs `operations` to `address` with any status of the peripheral, and checks each property of
/// the transaction. The shape of the transaction is fixed by the harness; each status read, each
/// control read and each received byte is symbolic.
fn check_transaction(address: u8, operations: &mut [Operation<'_>], bytes: usize, segments: usize) {
    let mut bus = bus();
    let result = bus.transaction(address, operations);
    let model = &bus.registers;
    let writes = model.writes();

    // SPH-DRV-STM32H7-025: the status reads stay within the bound.
    assert!(model.status_reads <= status_read_bound(POLLS, bytes, segments));

    // SPH-DRV-STM32H7-020: a refused address gives no bus activity.
    if address > MAX_ADDRESS {
        assert!(result.is_err());
        assert_eq!(model.status_reads, 0);
    }

    // Each start holds the address, and only the last segment has AUTOEND. The first byte of a
    // write segment is in TXDR before its start (SPH-DRV-STM32H7-032).
    let mut starts: usize = 0;
    for (index, (offset, value)) in writes.iter().enumerate() {
        if *offset != CR2 {
            continue;
        }
        starts += 1;
        assert!(address <= MAX_ADDRESS);
        assert_eq!((value >> 1) & 0x7F, u32::from(address));
        if value & CR2_AUTOEND != 0 {
            assert_eq!(starts, segments);
        }
        let length = (value >> 16) & 0xFF;
        if value & CR2_READ == 0 && length > 0 {
            assert!(index > 0);
            assert_eq!(writes[index - 1].0, TXDR);
        }
    }
    assert!(starts <= segments);

    let Err(_) = result else {
        return;
    };
    // SPH-DRV-STM32H7-031: each read buffer holds zero after an error.
    for operation in operations.iter() {
        if let Operation::Read(buffer) = operation {
            for byte in buffer.iter() {
                assert_eq!(*byte, 0);
            }
        }
    }
    // SPH-DRV-STM32H7-027, SPH-DRV-STM32H7-028: the last writes are the reset. PE goes high again
    // when it read back low within the bound; the model asserts the order.
    let Some(at) = model.reset_at else {
        panic!("an error resets the peripheral");
    };
    let tail = &writes[at..];
    assert_eq!(tail[0], (CR1, 0));
    if model.pe_low_seen {
        assert_eq!(tail.len(), 2);
        assert_eq!(tail[1], (CR1, CR1_PE));
    } else {
        assert_eq!(tail.len(), 1);
    }
}

/// A register write and a read of two bytes: two segments with a repeated start, for any address,
/// byte values and status sequence. The properties are those of `check_transaction`: no panic; the
/// status reads stay within the bound; a refused address gives no bus activity; each start holds the
/// address and AUTOEND is on the last segment only; the first byte of a write segment is in TXDR
/// before its start; after an error each read byte is zero and the last writes are the reset, with
/// PE high only after PE read back low.
/// @relation(SPH-DRV-STM32H7-020, SPH-DRV-STM32H7-025, SPH-DRV-STM32H7-027, SPH-DRV-STM32H7-028, SPH-DRV-STM32H7-031, SPH-DRV-STM32H7-032, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(26)]
fn write_read_obeys_the_transaction_contract() {
    let register = [kani::any()];
    let mut read: [u8; 2] = [kani::any(), kani::any()];
    let mut operations = [Operation::Write(&register), Operation::Read(&mut read)];
    check_transaction(kani::any(), &mut operations, 3, 2);
}

/// A write of two bytes in two operations, which join into one segment, for any address, byte
/// values and status sequence. The properties are those of `check_transaction`.
/// @relation(SPH-DRV-STM32H7-020, SPH-DRV-STM32H7-025, SPH-DRV-STM32H7-027, SPH-DRV-STM32H7-028, SPH-DRV-STM32H7-032, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(26)]
fn joined_write_obeys_the_transaction_contract() {
    let first = [kani::any()];
    let second = [kani::any()];
    let mut operations = [Operation::Write(&first), Operation::Write(&second)];
    check_transaction(kani::any(), &mut operations, 2, 1);
}

/// An empty write, which probes the address, for any address and status sequence. The properties
/// are those of `check_transaction`.
/// @relation(SPH-DRV-STM32H7-020, SPH-DRV-STM32H7-025, SPH-DRV-STM32H7-027, SPH-DRV-STM32H7-028, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(26)]
fn address_probe_obeys_the_transaction_contract() {
    let mut operations = [Operation::Write(&[])];
    check_transaction(kani::any(), &mut operations, 0, 1);
}
