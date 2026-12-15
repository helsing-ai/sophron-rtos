// @relation(SPH-CHIP-L4-016, SPH-CHIP-L4-017, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(clippy::arithmetic_side_effects, reason = "test arithmetic")]
use super::*;

/// The time does not go back across the wrap of the counter, for a pseudo-random series of readings
/// (SPH-CHIP-L4-016).
/// @relation(SPH-CHIP-L4-016, scope=function, role=Verifies)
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

/// One count of the counter is one microsecond (SPH-CHIP-L4-016).
/// @relation(SPH-CHIP-L4-016, scope=function, role=Verifies)
#[test]
fn time_is_in_microseconds_of_the_counter() {
    let mut clock = Clock::start(1000);
    assert_eq!(clock.update(1_001_000), 1_000_000);
}

/// An alarm is at least 1 µs and at most 2^31 µs ahead of the counter (SPH-CHIP-L4-017).
/// @relation(SPH-CHIP-L4-017, scope=function, role=Verifies)
#[test]
fn an_alarm_is_at_least_one_tick_and_at_most_half_a_wrap_ahead() {
    assert_eq!(alarm_compare(100, 50, 40), (101, 1), "an alarm in the past");
    assert_eq!(alarm_compare(100, 50, 50), (101, 1), "an alarm now");
    assert_eq!(alarm_compare(100, 50, 150), (200, 100));
    assert_eq!(alarm_compare(u32::MAX, 0, 2), (1, 2), "across the wrap");
    let (_, delta) = alarm_compare(0, 0, u64::MAX);
    assert_eq!(u64::from(delta), MAX_ALARM_US);
}

/// A compare value that the counter passed during the write is detected, so that the alarm is
/// forced; a compare value ahead of the counter is not (SPH-CHIP-L4-017).
/// @relation(SPH-CHIP-L4-017, scope=function, role=Verifies)
#[test]
fn a_passed_compare_value_is_detected() {
    let (compare, delta) = alarm_compare(1000, 0, 3);
    assert_eq!(compare, 1003);
    assert!(
        !passed(1000, 1002, delta),
        "the counter is behind the compare value"
    );
    assert!(
        passed(1000, 1003, delta),
        "the counter reached the compare value"
    );
    assert!(
        passed(1000, 1010, delta),
        "the counter passed the compare value"
    );
    assert!(passed(u32::MAX, 2, 2), "across the wrap");
}

/// The alarm is the interrupt of TIM2, position 28 (RM0394, table 51), not interrupt 20 of CAN1,
/// which the manifest gives to a task (SPH-CHIP-L4-017).
/// @relation(SPH-CHIP-L4-017, scope=function, role=Verifies)
#[test]
fn the_alarm_is_the_interrupt_of_tim2() {
    assert_eq!(ALARM_IRQ, 28);
}
