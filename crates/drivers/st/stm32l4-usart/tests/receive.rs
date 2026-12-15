// @relation(SPH-DRV-STM32L4-030, SPH-DRV-STM32L4-031, SPH-DRV-STM32L4-035, SPH-DRV-STM32L4-036, SPH-DRV-STM32L4-040, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the reception of the USART driver through the DMA channel, and of its counts.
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

use hs_sophron_stm32l4_usart::Counts;
use hs_sophron_stm32l4_usart::regs::ICR;
use model::{LineError, bench, start};

/// The nine bytes of one frame of a range finder that sends 1000 frames per second.
const FRAME: [u8; 9] = [0xAA, 0x55, 0x60, 0x04, 0x92, 0x06, 0xAB, 0x0D, 0xB3];

/// A stream of bytes arrives between two drains and comes out in order.
///
/// @relation(SPH-DRV-STM32L4-030, SPH-DRV-STM32L4-031, scope=function, role=Verifies)
#[test]
fn gives_the_received_bytes_in_order() {
    let bench = bench(256);
    let mut usart = start(&bench);
    bench.borrow_mut().receive_all(&FRAME);
    let mut out = [0u8; 32];
    let count = usart.drain(1_000, &mut out);
    assert_eq!(&out[..count], &FRAME);
    assert_eq!(usart.drain(2_000, &mut out), 0, "each byte is given once");
    assert_eq!(usart.counts(), Counts::default());
}

/// The range finder at 1000 Hz sends 9 bytes per millisecond. Ten seconds of frames, drained each 1
/// ms, come out whole across many wraps of the buffer.
///
/// @relation(SPH-DRV-STM32L4-030, SPH-DRV-STM32L4-031, scope=function, role=Verifies)
#[test]
fn keeps_each_byte_of_ten_seconds_at_1000_frames_per_second() {
    let bench = bench(256);
    let mut usart = start(&bench);
    let mut received = Vec::new();
    let mut sent = Vec::new();
    let mut out = [0u8; 64];
    for millisecond in 1..=10_000u64 {
        let mut frame = FRAME;
        frame[4] = millisecond as u8;
        bench.borrow_mut().receive_all(&frame);
        sent.extend_from_slice(&frame);
        let count = usart.drain(millisecond * 1_000, &mut out);
        received.extend_from_slice(&out[..count]);
    }
    assert_eq!(received, sent);
    assert_eq!(usart.counts(), Counts::default());
}

/// The line at its full rate, 46 bytes per millisecond, with a poll each 5 ms: 230 bytes between
/// two drains still fit the 256 bytes of the buffer, and none is late.
///
/// @relation(SPH-DRV-STM32L4-031, SPH-DRV-STM32L4-036, scope=function, role=Verifies)
#[test]
fn keeps_the_full_line_rate_with_a_poll_each_5_ms() {
    let bench = bench(256);
    let mut usart = start(&bench);
    let mut received = Vec::new();
    let mut sent = Vec::new();
    let mut out = [0u8; 256];
    for poll in 1..=200u64 {
        let burst: Vec<u8> = (0..230)
            .map(|index| (poll as u8).wrapping_mul(31) ^ index)
            .collect();
        bench.borrow_mut().receive_all(&burst);
        sent.extend_from_slice(&burst);
        let count = usart.drain(poll * 5_000, &mut out);
        received.extend_from_slice(&out[..count]);
    }
    assert_eq!(received, sent);
    assert_eq!(usart.counts().late, 0);
}

/// A drain into a short slice gives what fits, and the rest at the next drain.
///
/// @relation(SPH-DRV-STM32L4-031, scope=function, role=Verifies)
#[test]
fn keeps_the_bytes_that_the_slice_cannot_hold() {
    let bench = bench(256);
    let mut usart = start(&bench);
    bench.borrow_mut().receive_all(&FRAME);
    let mut out = [0u8; 4];
    assert_eq!(usart.drain(100, &mut out), 4);
    assert_eq!(out, [0xAA, 0x55, 0x60, 0x04]);
    assert_eq!(usart.drain(200, &mut out), 4);
    assert_eq!(out, [0x92, 0x06, 0xAB, 0x0D]);
    assert_eq!(usart.drain(300, &mut out), 1);
    assert_eq!(out[0], 0xB3);
    assert_eq!(usart.drain(400, &mut []), 0, "an empty slice takes nothing");
}

/// Each error flag is counted and cleared through USART_ICR at the next drain. The byte with the
/// error does not reach the buffer (DDRE = 0), and each later byte does.
///
/// @relation(SPH-DRV-STM32L4-030, SPH-DRV-STM32L4-035, scope=function, role=Verifies)
#[test]
fn counts_and_clears_a_framing_error_and_keeps_the_next_bytes() {
    let bench = bench(256);
    let mut usart = start(&bench);
    bench.borrow_mut().receive_all(&FRAME[..3]);
    bench.borrow_mut().receive(0x77, Some(LineError::Framing));
    bench.borrow_mut().receive_all(&FRAME[3..]);
    let mut out = [0u8; 32];
    let count = usart.drain(1_000, &mut out);
    assert_eq!(
        &out[..count],
        &FRAME,
        "the byte with the error is missing, no later byte is"
    );
    assert_eq!(usart.counts().framing, 1);
    let cleared = bench
        .borrow()
        .writes
        .iter()
        .any(|write| write.1 == ICR && write.2 == 1 << 1);
    assert!(cleared, "FECF written");
    bench.borrow_mut().receive_all(&FRAME);
    let count = usart.drain(2_000, &mut out);
    assert_eq!(&out[..count], &FRAME);
    assert_eq!(
        usart.counts().framing,
        1,
        "the flag was cleared, so it counts once"
    );
}

/// The same for a noise error.
///
/// @relation(SPH-DRV-STM32L4-030, SPH-DRV-STM32L4-035, scope=function, role=Verifies)
#[test]
fn counts_and_clears_a_noise_error_and_keeps_the_next_bytes() {
    let bench = bench(256);
    let mut usart = start(&bench);
    bench.borrow_mut().receive(0x11, Some(LineError::Noise));
    bench.borrow_mut().receive_all(&FRAME);
    let mut out = [0u8; 32];
    let count = usart.drain(1_000, &mut out);
    assert_eq!(&out[..count], &FRAME);
    assert_eq!(
        usart.counts(),
        Counts {
            noise: 1,
            ..Counts::default()
        }
    );
    let cleared = bench
        .borrow()
        .writes
        .iter()
        .any(|write| write.1 == ICR && write.2 == 1 << 2);
    assert!(cleared, "NCF written");
    bench.borrow_mut().receive_all(&[1, 2]);
    assert_eq!(usart.drain(2_000, &mut out), 2);
    assert_eq!(usart.counts().noise, 1);
}

/// If the byte with the error reaches the buffer after all (the other reading of DDRE), it comes
/// out as a byte, the error is still counted, and the bytes after it are kept. The frame
/// checksum then refuses the frame.
///
/// @relation(SPH-DRV-STM32L4-035, scope=function, role=Verifies)
#[test]
fn keeps_the_later_bytes_when_the_errored_byte_moves() {
    let bench = bench(256);
    bench.borrow_mut().errored_byte_moves = true;
    let mut usart = start(&bench);
    bench.borrow_mut().receive(0x77, Some(LineError::Framing));
    bench.borrow_mut().receive_all(&FRAME);
    let mut out = [0u8; 32];
    let count = usart.drain(1_000, &mut out);
    assert_eq!(out[0], 0x77);
    assert_eq!(&out[1..count], &FRAME);
    assert_eq!(usart.counts().framing, 1);
}

/// When the DMA does not serve RXNE in time, a byte is lost and ORE sets. The drain counts and
/// clears ORE, and each byte after the loss arrives.
///
/// @relation(SPH-DRV-STM32L4-030, SPH-DRV-STM32L4-035, scope=function, role=Verifies)
#[test]
fn counts_and_clears_an_overrun_and_keeps_the_next_bytes() {
    let bench = bench(256);
    let mut usart = start(&bench);
    bench.borrow_mut().dma_held = true;
    bench.borrow_mut().receive(0xA1, None);
    bench.borrow_mut().receive(0xA2, None);
    bench.borrow_mut().release_dma();
    bench.borrow_mut().receive_all(&FRAME);
    let mut out = [0u8; 32];
    let count = usart.drain(1_000, &mut out);
    assert_eq!(out[0], 0xA1, "USART_RDR keeps the earlier byte");
    assert_eq!(
        &out[1..count],
        &FRAME,
        "0xA2 is lost, each later byte is kept"
    );
    assert_eq!(usart.counts().overrun, 1);
    let cleared = bench
        .borrow()
        .writes
        .iter()
        .any(|write| write.1 == ICR && write.2 == 1 << 3);
    assert!(cleared, "ORECF written");
    bench.borrow_mut().receive_all(&FRAME);
    let count = usart.drain(2_000, &mut out);
    assert_eq!(&out[..count], &FRAME);
    assert_eq!(usart.counts().overrun, 1);
}

/// Three flags at one drain are cleared in one write and counted once each.
///
/// @relation(SPH-DRV-STM32L4-035, scope=function, role=Verifies)
#[test]
fn clears_each_flag_of_one_drain_in_one_write() {
    let bench = bench(256);
    let mut usart = start(&bench);
    bench.borrow_mut().receive(0x01, Some(LineError::Framing));
    bench.borrow_mut().receive(0x02, Some(LineError::Noise));
    bench.borrow_mut().dma_held = true;
    bench.borrow_mut().receive_all(&[3, 4]);
    bench.borrow_mut().release_dma();
    let mut out = [0u8; 8];
    let count = usart.drain(500, &mut out);
    assert_eq!(&out[..count], &[3]);
    assert_eq!(
        usart.counts(),
        Counts {
            framing: 1,
            noise: 1,
            overrun: 1,
            ..Counts::default()
        }
    );
    let clears: Vec<u32> = bench
        .borrow()
        .writes
        .iter()
        .filter(|write| write.1 == ICR)
        .map(|write| write.2)
        .collect();
    assert_eq!(clears, [0b1110]);
}

/// The buffer full case: more than N - 1 bytes between two drains overwrite bytes that the owner
/// did not take. The drain is counted as late, and it gives the bytes that the position shows.
///
/// @relation(SPH-DRV-STM32L4-036, scope=function, role=Verifies)
#[test]
fn counts_a_late_drain_when_the_buffer_overflows() {
    let bench = bench(16);
    let mut usart = start(&bench);
    let bytes: Vec<u8> = (0..20).collect();
    bench.borrow_mut().receive_all(&bytes);
    let mut out = [0u8; 16];
    // 20 characters take 434 µs at 460 800 Bd; the window of N = 16 is 14 characters, 304 µs.
    let count = usart.drain(434, &mut out);
    assert_eq!(usart.counts().late, 1);
    assert_eq!(count, 4, "the position moved 20 mod 16 bytes");
    assert_eq!(&out[..count], &[16, 17, 18, 19]);
}

/// N - 1 bytes fill the buffer with no loss, and a drain within the window is in time.
///
/// @relation(SPH-DRV-STM32L4-031, SPH-DRV-STM32L4-036, scope=function, role=Verifies)
#[test]
fn keeps_n_minus_1_bytes_in_a_full_buffer() {
    let bench = bench(16);
    let mut usart = start(&bench);
    let bytes: Vec<u8> = (100..115).collect();
    bench.borrow_mut().receive_all(&bytes);
    let mut out = [0u8; 16];
    let count = usart.drain(300, &mut out);
    assert_eq!(&out[..count], &bytes[..]);
    assert_eq!(usart.counts().late, 0);
}

/// The late clock starts at the last drain that left no byte, not at a drain that left bytes
/// behind for lack of room in the slice.
///
/// @relation(SPH-DRV-STM32L4-036, scope=function, role=Verifies)
#[test]
fn times_the_window_from_the_last_drain_that_took_each_byte() {
    let bench = bench(16);
    let mut usart = start(&bench);
    bench.borrow_mut().receive_all(&[1, 2, 3, 4]);
    let mut one = [0u8; 1];
    assert_eq!(usart.drain(200, &mut one), 1);
    assert_eq!(usart.counts().late, 0);
    let mut out = [0u8; 16];
    assert_eq!(usart.drain(400, &mut out), 3);
    assert_eq!(
        usart.counts().late,
        1,
        "400 µs from the start is more than 304 µs"
    );
    assert_eq!(usart.drain(600, &mut out), 0);
    assert_eq!(
        usart.counts().late,
        1,
        "200 µs from the drain that took each byte"
    );
}

/// A drain with a time before the clock of the last drain is not late.
///
/// @relation(SPH-DRV-STM32L4-036, scope=function, role=Verifies)
#[test]
fn takes_a_time_before_the_last_drain_as_in_time() {
    let bench = bench(16);
    let mut usart = start(&bench);
    let mut out = [0u8; 16];
    usart.drain(1_000_000, &mut out);
    assert_eq!(usart.counts().late, 1);
    usart.drain(5, &mut out);
    assert_eq!(usart.counts().late, 1);
}

/// A count of DMA_CNDTRx above N gives no byte, keeps the read position, and is counted.
///
/// @relation(SPH-DRV-STM32L4-040, scope=function, role=Verifies)
#[test]
fn gives_no_byte_for_a_position_outside_the_buffer() {
    let bench = bench(16);
    let mut usart = start(&bench);
    bench.borrow_mut().receive_all(&[9, 8, 7]);
    bench.borrow_mut().cndtr_read = Some(17);
    let mut out = [0u8; 16];
    assert_eq!(usart.drain(10, &mut out), 0);
    assert_eq!(usart.counts().position, 1);
    bench.borrow_mut().cndtr_read = None;
    let count = usart.drain(20, &mut out);
    assert_eq!(&out[..count], &[9, 8, 7], "the read position was kept");
}

/// A fault of the receive path that the error flags report still counts at a drain whose
/// position is outside the buffer.
///
/// @relation(SPH-DRV-STM32L4-035, SPH-DRV-STM32L4-040, scope=function, role=Verifies)
#[test]
fn counts_the_error_flags_at_a_drain_with_a_bad_position() {
    let bench = bench(16);
    let mut usart = start(&bench);
    bench.borrow_mut().receive(0, Some(LineError::Noise));
    bench.borrow_mut().cndtr_read = Some(u32::MAX);
    let mut out = [0u8; 4];
    assert_eq!(usart.drain(10, &mut out), 0);
    assert_eq!(usart.counts().noise, 1);
    assert_eq!(usart.counts().position, 1);
}
