// @relation(SPH-CHIP-H7-007, SPH-SHIM-013, SPH-SHIM-014, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests that the time base of TIM2 is monotonic, in microseconds, and that each alarm is ahead of
//! the counter.
#![allow(
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_chip_stm32h7x3::{Clock, MAX_ALARM_US, alarm_compare};

/// @relation(SPH-CHIP-H7-007, SPH-SHIM-013, scope=function, role=Verifies)
#[test]
fn time_never_goes_back_across_the_wrap() {
    let mut clock = Clock::start(u32::MAX - 10);
    assert_eq!(clock.update(u32::MAX), 10);
    assert_eq!(clock.update(5), 16);
    let mut count: u32 = 5;
    let mut last = 16;
    let mut seed: u32 = 0x1234_5678;
    for _ in 0..100_000 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        count = count.wrapping_add(seed >> 1);
        let now = clock.update(count);
        assert!(now >= last, "time went back from {last} to {now}");
        last = now;
    }
}

/// @relation(SPH-CHIP-H7-007, SPH-SHIM-013, scope=function, role=Verifies)
#[test]
fn time_is_in_microseconds_of_the_counter() {
    let mut clock = Clock::start(1000);
    assert_eq!(clock.update(1_001_000), 1_000_000);
}

/// @relation(SPH-CHIP-H7-007, SPH-SHIM-014, scope=function, role=Verifies)
#[test]
fn an_alarm_is_at_least_one_tick_and_at_most_half_a_wrap_ahead() {
    assert_eq!(alarm_compare(100, 50, 40), (101, 1));
    assert_eq!(alarm_compare(100, 50, 50), (101, 1));
    assert_eq!(alarm_compare(100, 50, 150), (200, 100));
    assert_eq!(alarm_compare(u32::MAX, 0, 2), (1, 2));
    let (_, delta) = alarm_compare(0, 0, u64::MAX);
    assert_eq!(u64::from(delta), MAX_ALARM_US);
}
