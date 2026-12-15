// @relation(SPH-HOST-004, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the time base: it counts the time of the host, but not a pause of the port.

use super::Clock;
use std::time::Duration;

#[test]
fn time_base_counts_the_time_of_the_host() {
    let clock = Clock::start();
    let before = clock.now_us();
    std::thread::sleep(Duration::from_millis(20));
    let after = clock.now_us();
    assert!(
        after.saturating_sub(before) >= 20_000,
        "20 ms of sleep advance the time base: {before} us, then {after} us"
    );
}

#[test]
fn time_base_stops_while_the_port_starts_a_thread() {
    let clock = Clock::start();
    let before = clock.now_us();
    let inside = clock.run_paused(|| {
        std::thread::sleep(Duration::from_millis(50));
        clock.now_us()
    });
    let after = clock.now_us();
    assert!(inside >= before, "the time base never goes back");
    assert!(
        after.saturating_sub(before) < 50_000,
        "the 50 ms pause is not counted: {before} us, then {after} us"
    );
}

#[test]
fn time_base_reads_one_value_during_a_pause() {
    let clock = Clock::start();
    let (first, second) = clock.run_paused(|| {
        let first = clock.now_us();
        std::thread::sleep(Duration::from_millis(10));
        (first, clock.now_us())
    });
    assert_eq!(first, second, "a pause shows one time to each reader");
}

#[test]
fn time_base_continues_after_a_pause() {
    let clock = Clock::start();
    clock.run_paused(|| std::thread::sleep(Duration::from_millis(10)));
    let before = clock.now_us();
    std::thread::sleep(Duration::from_millis(20));
    let after = clock.now_us();
    assert!(
        after.saturating_sub(before) >= 20_000,
        "the time base counts again after the pause: {before} us, then {after} us"
    );
}
