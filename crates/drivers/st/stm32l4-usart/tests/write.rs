// @relation(SPH-DRV-STM32L4-037, SPH-DRV-STM32L4-038, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the bounded blocking write of the USART driver.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    missing_docs,
    reason = "test code; the model follows RM0394, chapters 11 and 39"
)]

mod model;

use hs_sophron_stm32l4_usart::regs::TDR;
use hs_sophron_stm32l4_usart::{Config, MAX_WRITE, TX_POLLS_PER_DIVIDER, WriteError};
use model::{bench, config, start, start_with};

/// A command of five bytes to a serial sensor.
const START_SCAN: [u8; 5] = [0xAA, 0x55, 0x60, 0x00, 0x5F];

/// Each byte goes to USART_TDR only after TXE sets, in order.
///
/// @relation(SPH-DRV-STM32L4-037, scope=function, role=Verifies)
#[test]
fn writes_each_byte_after_txe() {
    let bench = bench(256);
    let mut usart = start(&bench);
    assert_eq!(usart.write(&START_SCAN), Ok(()));
    assert_eq!(bench.borrow().sent, START_SCAN);
    assert!(
        !bench.borrow().tdr_overwritten,
        "no write of TDR while TXE = 0"
    );
}

/// A transmitter that never sets TXE ends the write after 20 × USARTDIV = 3480 reads of
/// USART_ISR with the processor and the kernel clock at 80 MHz, and the bytes before stay written.
///
/// @relation(SPH-DRV-STM32L4-037, scope=function, role=Verifies)
#[test]
fn ends_the_wait_for_txe_after_20_times_usartdiv_reads() {
    let bench = bench(256);
    let mut usart = start(&bench);
    assert_eq!(usart.polls_per_byte(), 3_480);
    assert_eq!(usart.polls_per_byte(), 174 * TX_POLLS_PER_DIVIDER);
    bench.borrow_mut().tx_delay = 1;
    assert_eq!(usart.write(&START_SCAN[..2]), Ok(()));
    bench.borrow_mut().tx_stuck = true;
    let before = bench.borrow().isr_reads;
    assert_eq!(usart.write(&START_SCAN), Err(WriteError::Timeout));
    let reads = bench.borrow().isr_reads - before;
    assert_eq!(reads, 3_480, "one full wait, for the first byte");
    assert_eq!(
        bench.borrow().sent,
        START_SCAN[..2],
        "nothing more after the time-out"
    );
}

/// The bound grows with the ratio of the processor clock to the kernel clock, rounded up: an HSI16
/// kernel clock under an 80 MHz processor gives five times the bound, and a kernel clock of 1 MHz
/// gives 80 times it. A ratio below one gives the bound of a ratio of one.
///
/// @relation(SPH-DRV-STM32L4-037, scope=function, role=Verifies)
#[test]
fn the_wait_for_txe_scales_with_the_clock_ratio() {
    let hsi16 = Config {
        kernel_clock_hz: 16_000_000,
        baud: 115_200,
        cpu_clock_hz: 80_000_000,
        ..config()
    };
    let usart = start_with(&bench(256), hsi16);
    assert_eq!(usart.divider(), 139);
    assert_eq!(usart.polls_per_byte(), 139 * TX_POLLS_PER_DIVIDER * 5);
    let slow_kernel = Config {
        kernel_clock_hz: 1_000_000,
        baud: 9_600,
        cpu_clock_hz: 80_000_000,
        ..config()
    };
    let usart = start_with(&bench(256), slow_kernel);
    assert_eq!(usart.divider(), 104);
    assert_eq!(usart.polls_per_byte(), 104 * TX_POLLS_PER_DIVIDER * 80);
    let slow_cpu = Config {
        cpu_clock_hz: 4_000_000,
        ..config()
    };
    let usart = start_with(&bench(256), slow_cpu);
    assert_eq!(usart.polls_per_byte(), 174 * TX_POLLS_PER_DIVIDER);
}

/// A wait that ends on the last allowed read still writes the byte.
///
/// @relation(SPH-DRV-STM32L4-037, scope=function, role=Verifies)
#[test]
fn takes_txe_on_the_last_allowed_read() {
    let bench = bench(256);
    let mut usart = start(&bench);
    let polls = usart.polls_per_byte();
    bench.borrow_mut().tx_delay = polls;
    assert_eq!(usart.write(&[1, 2]), Ok(()));
    bench.borrow_mut().tx_delay = polls + 1;
    assert_eq!(usart.write(&[3, 4]), Err(WriteError::Timeout));
    assert_eq!(bench.borrow().sent, [1, 2, 3]);
}

/// The longest write of a stuck transmitter reads USART_ISR at most 16 × 3480 = 55 680 times.
///
/// @relation(SPH-DRV-STM32L4-037, SPH-DRV-STM32L4-038, scope=function, role=Verifies)
#[test]
fn bounds_each_write_by_its_length_times_the_wait() {
    let bench = bench(256);
    let mut usart = start(&bench);
    let polls = usart.polls_per_byte();
    bench.borrow_mut().tx_delay = polls;
    let before = bench.borrow().isr_reads;
    assert_eq!(usart.write(&[0x5A; MAX_WRITE]), Ok(()));
    let reads = bench.borrow().isr_reads - before;
    assert!(reads <= MAX_WRITE as u32 * polls, "{reads} reads");
    assert_eq!(MAX_WRITE as u32 * polls, 55_680);
}

/// A write of more than 16 bytes is refused before any register access.
///
/// @relation(SPH-DRV-STM32L4-038, scope=function, role=Verifies)
#[test]
fn refuses_more_than_16_bytes_before_any_register_access() {
    let bench = bench(256);
    let mut usart = start(&bench);
    let writes = bench.borrow().writes.len();
    let reads = bench.borrow().isr_reads;
    assert_eq!(usart.write(&[0; MAX_WRITE + 1]), Err(WriteError::TooLong));
    assert_eq!(bench.borrow().writes.len(), writes);
    assert_eq!(bench.borrow().isr_reads, reads);
    assert_eq!(usart.write(&[]), Ok(()), "an empty write does nothing");
    let tdr_writes = bench
        .borrow()
        .writes
        .iter()
        .filter(|write| write.1 == TDR)
        .count();
    assert_eq!(tdr_writes, 0);
    assert_eq!(
        bench.borrow().isr_reads,
        reads,
        "an empty write reads no status"
    );
}
