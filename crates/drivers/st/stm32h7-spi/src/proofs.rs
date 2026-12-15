// @relation(SPH-DRV-STM32H7-006, SPH-DRV-STM32H7-008, SPH-DRV-STM32H7-011, SPH-DRV-STM32H7-012, SPH-DRV-STM32H7-013, SPH-DRV-STM32H7-014, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the SPI driver (HA-PANIC-EVIDENCE). The register model gives a symbolic value
//! to each read of SPI_SR and SPI_RXDR, and records each write. A wait has a small poll bound, so
//! the loops unwind. The host tests show the production bound.

use crate::{
    CFG1, CFG1_CRCSIZE_RESET, CFG2, CFG2_MASTER, CFG2_SSM, CR1, CR1_CSTART, CR1_SPE, CR1_SSI, CR2,
    DIVIDERS, IFCR, IFCR_ALL, Registers, Spi, TXDR, cfg1, cfg2, status_read_bound,
};
use embedded_hal::spi::{MODE_0, MODE_1, MODE_2, MODE_3, SpiBus};

/// The status reads of one wait in the harnesses.
const POLLS: u32 = 2;
/// The most writes that the model records after `start`.
const LOG: usize = 24;

/// A peripheral whose status register and receive register give any value.
struct Symbolic {
    writes: [(u32, u32); LOG],
    count: usize,
    status_reads: u64,
    /// A TXDR write happened since the last read of the receive FIFO.
    sent_since_read: bool,
}

impl Registers for Symbolic {
    fn read(&mut self, _offset: u32) -> u32 {
        self.status_reads += 1;
        kani::any()
    }

    fn write(&mut self, offset: u32, value: u32) {
        assert!(self.count < LOG, "the log holds each write");
        self.writes[self.count] = (offset, value);
        self.count += 1;
    }

    fn read_byte(&mut self, _offset: u32) -> u8 {
        // SPH-DRV-STM32H7-012: the driver reads a byte only after it sent a byte of the same
        // exchange.
        assert!(
            self.sent_since_read,
            "each byte read follows its own TXDR write"
        );
        self.sent_since_read = false;
        kani::any()
    }

    fn write_byte(&mut self, offset: u32, value: u8) {
        self.sent_since_read = true;
        self.write(offset, u32::from(value));
    }
}

fn spi() -> Spi<Symbolic> {
    let mut spi = Spi {
        registers: Symbolic {
            writes: [(0, 0); LOG],
            count: 0,
            status_reads: 0,
            sent_since_read: false,
        },
        cfg1: cfg1(DIVIDERS[0]),
        cfg2: cfg2(MODE_0),
        polls: POLLS,
    };
    let divider: usize = kani::any();
    kani::assume(divider < DIVIDERS.len());
    spi.cfg1 = cfg1(DIVIDERS[divider]);
    let modes = [MODE_0, MODE_1, MODE_2, MODE_3];
    let mode: usize = kani::any();
    kani::assume(mode < modes.len());
    spi.cfg2 = cfg2(modes[mode]);
    spi
}

/// For each mode and divider: no panic, CRCSIZE is 00111, CRCEN is 0, the word size is 8 bits, and
/// MASTER and SSM are set (SPH-DRV-STM32H7-006, SPH-DRV-STM32H7-014).
/// @relation(SPH-DRV-STM32H7-006, SPH-DRV-STM32H7-014, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(9)]
fn cfg_values_are_total() {
    let spi = spi();
    assert_eq!(spi.cfg1 & (0x1F << 16), CFG1_CRCSIZE_RESET);
    assert_eq!(spi.cfg1 & (1 << 22), 0);
    assert_eq!(spi.cfg1 & 0x1F, 7);
    assert_eq!(spi.cfg2 & (CFG2_MASTER | CFG2_SSM), CFG2_MASTER | CFG2_SSM);
}

/// The configuration writes of `start`, in order, for the configuration of `spi`.
fn configuration(spi: &Spi<Symbolic>) -> [(u32, u32); 6] {
    [
        (CR1, CR1_SSI),
        (IFCR, IFCR_ALL),
        (CFG2, spi.cfg2),
        (CFG1, spi.cfg1),
        (CR2, 0),
        (CR1, CR1_SSI | CR1_SPE),
    ]
}

/// Checks the properties of an operation that moved `bytes` bytes and ended with `result`: the
/// status reads stay within the bound; each CSTART follows a TXDR write; after an error each byte of
/// `read` is zero and the last writes are the configuration of `start`. The model checks that each
/// byte read follows its own TXDR write.
fn check_operation(
    spi: &Spi<Symbolic>,
    result: Result<(), crate::Error>,
    bytes: usize,
    read: &[u8],
) {
    let model = &spi.registers;
    assert!(model.status_reads <= status_read_bound(POLLS, bytes));
    let writes = &model.writes[..model.count];
    for (index, (offset, value)) in writes.iter().enumerate() {
        if *offset == CR1 && value & CR1_CSTART != 0 {
            assert!(index > 0);
            assert_eq!(writes[index - 1].0, TXDR);
        }
    }
    let Err(_) = result else {
        return;
    };
    for byte in read.iter() {
        assert_eq!(*byte, 0);
    }
    let expected = configuration(spi);
    assert!(writes.len() >= expected.len());
    assert_eq!(&writes[writes.len() - expected.len()..], &expected);
}

/// A transfer of two bytes, for each configuration, written byte and status sequence: no panic,
/// and the properties of `check_operation`.
/// @relation(SPH-DRV-STM32H7-008, SPH-DRV-STM32H7-011, SPH-DRV-STM32H7-012, SPH-DRV-STM32H7-013, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(26)]
fn transfer_obeys_the_operation_contract() {
    let mut spi = spi();
    let mut read: [u8; 2] = [kani::any(), kani::any()];
    let write: [u8; 2] = [kani::any(), kani::any()];
    let result = spi.transfer(&mut read, &write);
    check_operation(&spi, result, 2, &read);
}

/// A transfer in place of two bytes: the properties of `check_operation`.
/// @relation(SPH-DRV-STM32H7-008, SPH-DRV-STM32H7-011, SPH-DRV-STM32H7-012, SPH-DRV-STM32H7-013, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(26)]
fn transfer_in_place_obeys_the_operation_contract() {
    let mut spi = spi();
    let mut words: [u8; 2] = [kani::any(), kani::any()];
    let result = spi.transfer_in_place(&mut words);
    check_operation(&spi, result, 2, &words);
}

/// A flush: the properties of `check_operation` with no byte.
/// @relation(SPH-DRV-STM32H7-008, SPH-DRV-STM32H7-011, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(26)]
fn flush_obeys_the_operation_contract() {
    let mut spi = spi();
    let result = spi.flush();
    check_operation(&spi, result, 0, &[]);
}
