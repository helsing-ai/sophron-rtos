// @relation(SPH-SHIM-013, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests that the time base of the SSE-200 dual timer is monotonic, in microseconds, and does not wrap
//! within 100 years.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_chip_qemu_an524::{Clock, TICKS_PER_US};

/// The microseconds in 100 years of 365.25 days.
const HUNDRED_YEARS_US: u64 = 36_525 * 86_400 * 1_000_000;

/// @relation(SPH-SHIM-013, scope=function, role=Verifies)
#[test]
fn time_never_goes_back_for_any_sequence_of_readings() {
    let mut clock = Clock::START;
    let mut count = u32::MAX;
    let mut last = 0;
    // A linear congruential sequence of steps of up to one wrap period of the counter.
    let mut seed: u32 = 0x1234_5678;
    for _ in 0..100_000 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        count = count.wrapping_sub(seed);
        let now = clock.update(count);
        assert!(now >= last, "time went back from {last} to {now}");
        last = now;
    }
}

/// @relation(SPH-SHIM-013, scope=function, role=Verifies)
#[test]
fn time_is_in_microseconds() {
    let mut clock = Clock::START;
    let one_second = u32::try_from(TICKS_PER_US * 1_000_000).expect("one second of ticks");
    assert_eq!(clock.update(u32::MAX - one_second), 1_000_000);
}

/// @relation(SPH-SHIM-013, scope=function, role=Verifies)
#[test]
fn the_tick_count_does_not_wrap_within_100_years() {
    let ticks = u128::from(HUNDRED_YEARS_US) * u128::from(TICKS_PER_US);
    assert!(
        ticks < u128::from(u64::MAX),
        "100 years of ticks fit the 64-bit tick count"
    );
}
