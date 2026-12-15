// @relation(SPH-CHIP-MPS2-001, SPH-CHIP-MPS2-003, SPH-PORT-078, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the time arithmetic of the dual timer.
#![allow(missing_docs, reason = "test code")]

use hs_sophron_chip_qemu_mps2::{Clock, alarm_ticks};

/// @relation(SPH-CHIP-MPS2-001, scope=function, role=Verifies)
#[test]
fn time_follows_the_down_counter_in_microseconds() {
    let mut clock = Clock::START;
    assert_eq!(clock.update(u32::MAX), 0);
    assert_eq!(clock.update(u32::MAX - 25), 1);
    assert_eq!(clock.update(u32::MAX - 25_000), 1_000);
}

/// @relation(SPH-CHIP-MPS2-001, scope=function, role=Verifies)
#[test]
fn time_stays_monotonic_across_the_wrap_of_the_counter() {
    let mut clock = Clock::START;
    let before = clock.update(10);
    let after = clock.update(u32::MAX - 15);
    assert_eq!(after - before, 1, "26 ticks across the wrap is 1 us");
}

/// @relation(SPH-CHIP-MPS2-001, scope=function, role=Verifies)
#[test]
fn alarm_load_is_the_distance_in_ticks_and_never_zero() {
    assert_eq!(alarm_ticks(1_000, 1_002), 50);
    assert_eq!(alarm_ticks(1_000, 1_000), 1, "an alarm now fires at once");
    assert_eq!(
        alarm_ticks(1_000, 900),
        1,
        "an alarm in the past fires at once"
    );
    assert_eq!(alarm_ticks(0, u64::MAX), u32::MAX, "a far alarm is clamped");
}

/// The emulated machines hold no unique ID, so the chip layer gives none.
/// @relation(SPH-CHIP-MPS2-003, SPH-PORT-078, scope=function, role=Verifies)
#[test]
fn the_mps2_machines_give_no_device_id() {
    assert_eq!(hs_sophron_chip_qemu_mps2::DEVICE_ID, None);
}
