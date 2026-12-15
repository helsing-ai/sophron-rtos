// @relation(SPH-DRV-STM32L4-031, SPH-DRV-STM32L4-036, SPH-DRV-STM32L4-040, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the arithmetic of the circular buffer.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::{is_late, next, pending, write_index};

/// DMA_CNDTRx counts down from N: N is index 0, N - k is index k, and 0 (the instant of the
/// reload) is index 0 again.
///
/// @relation(SPH-DRV-STM32L4-031, scope=function, role=Verifies)
#[test]
fn gives_the_write_index_from_the_count_down() {
    assert_eq!(write_index(256, 256), Some(0));
    assert_eq!(write_index(256, 253), Some(3));
    assert_eq!(write_index(256, 1), Some(255));
    assert_eq!(write_index(256, 0), Some(0));
}

/// A count above N is a fault, not a position.
///
/// @relation(SPH-DRV-STM32L4-040, scope=function, role=Verifies)
#[test]
fn refuses_a_count_above_the_buffer() {
    assert_eq!(write_index(256, 257), None);
    assert_eq!(write_index(256, u32::MAX), None);
    assert_eq!(write_index(0, 0), None, "an empty buffer has no index");
}

/// The bytes from the read index to the write index, across the end of the buffer.
///
/// @relation(SPH-DRV-STM32L4-031, scope=function, role=Verifies)
#[test]
fn counts_the_pending_bytes_across_the_end() {
    assert_eq!(pending(0, 0, 256), 0);
    assert_eq!(pending(10, 13, 256), 3);
    assert_eq!(pending(250, 4, 256), 10);
    assert_eq!(pending(5, 4, 256), 255);
    assert_eq!(next(255, 256), 0);
    assert_eq!(next(7, 256), 8);
    assert_eq!(pending(3, 1, 0), 0, "an empty buffer has no byte");
    assert_eq!(next(3, 0), 0);
}

/// The late limit is the time of N - 2 characters of 10 bits. For N = 256 at 460 800 Bd that is
/// 254 × 10 / 460 800 s = 5512.15 µs: 5512 µs is in time, 5513 µs is late.
///
/// @relation(SPH-DRV-STM32L4-036, scope=function, role=Verifies)
#[test]
fn finds_a_drain_later_than_n_minus_2_characters() {
    assert!(!is_late(5_512, 460_800, 256));
    assert!(is_late(5_513, 460_800, 256));
    assert!(!is_late(0, 460_800, 256));
    assert!(
        is_late(1, 460_800, 2),
        "N = 2 has a window of zero characters"
    );
    assert!(
        is_late(u64::MAX, 460_800, 256),
        "a saturated product is late"
    );
}
