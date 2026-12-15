// @relation(SPH-CELL-020, SPH-CELL-021, SPH-CELL-022, SPH-CELL-002, SPH-STK-033, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the single-writer ring.

use hs_sophron_cell::{Ring, RingRead};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

/// @relation(SPH-CELL-021, scope=function, role=Verifies)
#[test]
fn reader_gets_values_in_push_order() {
    let ring: Ring<u32, 1, 4> = Ring::new();
    let mut writer = ring.writer();
    let mut reader = ring.reader();
    assert_eq!(reader.read(), RingRead::Empty);
    writer.push(&1);
    writer.push(&2);
    assert_eq!(reader.read(), RingRead::Value(1));
    assert_eq!(reader.read(), RingRead::Value(2));
    assert_eq!(reader.read(), RingRead::Empty);
    assert_eq!(reader.lost(), 0);
}

/// @relation(SPH-CELL-020, SPH-CELL-021, scope=function, role=Verifies)
#[test]
fn slow_reader_counts_overwritten_values_and_continues_from_the_oldest() {
    let ring: Ring<u32, 1, 4> = Ring::new();
    let mut writer = ring.writer();
    let mut reader = ring.reader();
    for value in 0..10u32 {
        writer.push(&value);
    }
    assert_eq!(reader.read(), RingRead::Value(6));
    assert_eq!(reader.lost(), 6);
    assert_eq!(reader.read(), RingRead::Value(7));
    assert_eq!(reader.read(), RingRead::Value(8));
    assert_eq!(reader.read(), RingRead::Value(9));
    assert_eq!(reader.read(), RingRead::Empty);
}

/// @relation(SPH-CELL-021, scope=function, role=Verifies)
#[test]
fn readers_are_independent() {
    let ring: Ring<u32, 1, 2> = Ring::new();
    let mut writer = ring.writer();
    let mut fast = ring.reader();
    let mut slow = ring.reader();
    writer.push(&1);
    assert_eq!(fast.read(), RingRead::Value(1));
    writer.push(&2);
    writer.push(&3);
    assert_eq!(fast.read(), RingRead::Value(2));
    assert_eq!(slow.read(), RingRead::Value(2));
    assert_eq!(slow.lost(), 1);
    assert_eq!(fast.lost(), 0);
}

/// @relation(SPH-CELL-021, scope=function, role=Verifies)
#[test]
fn new_reader_starts_at_the_next_push() {
    let ring: Ring<u32, 1, 4> = Ring::new();
    let mut writer = ring.writer();
    writer.push(&1);
    let mut reader = ring.reader();
    assert_eq!(reader.read(), RingRead::Empty);
    writer.push(&2);
    assert_eq!(reader.read(), RingRead::Value(2));
}

/// @relation(SPH-CELL-020, scope=function, role=Verifies)
#[test]
fn smallest_and_largest_slot_counts_build() {
    // The largest ring is 1 MiB. A static holds it, as a system holds each ring, so that the test
    // does not depend on the stack size of the test thread.
    static LARGE: Ring<u32, 1, 65536> = Ring::new();
    let small: Ring<u32, 1, 2> = Ring::new();
    let large = &LARGE;
    let mut small_reader = small.reader();
    let mut large_reader = large.reader();
    small.writer().push(&1);
    large.writer().push(&2);
    assert_eq!(small_reader.read(), RingRead::Value(1));
    assert_eq!(large_reader.read(), RingRead::Value(2));
    assert_eq!(small_reader.read(), RingRead::Empty);
    assert_eq!(large_reader.read(), RingRead::Empty);
}

/// @relation(SPH-CELL-022, scope=function, role=Verifies)
#[test]
fn concurrent_reader_sees_increasing_values_only() {
    let ring: Ring<u64, 2, 8> = Ring::new();
    let stop = AtomicBool::new(false);
    thread::scope(|scope| {
        let mut writer = ring.writer();
        let stop_ref = &stop;
        scope.spawn(move || {
            let mut value: u64 = 0;
            while !stop_ref.load(Ordering::Relaxed) {
                value += 1;
                writer.push(&value);
                thread::yield_now();
            }
        });
        let mut reader = ring.reader();
        let mut last = 0u64;
        let mut values = 0u32;
        // The reader reads until it has seen enough values, not for a fixed number of reads: the
        // host can give the writer thread no processor time for a long time.
        // A value out of order ends the loop and is asserted after the writer stops, so that a
        // failure reports itself and does not leave the writer running.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut out_of_order = None;
        while values < 1_000 && out_of_order.is_none() && std::time::Instant::now() < deadline {
            let RingRead::Value(value) = reader.read() else {
                continue;
            };
            if value <= last {
                out_of_order = Some((value, last));
            }
            last = value;
            values += 1;
        }
        stop.store(true, Ordering::Relaxed);
        assert_eq!(
            out_of_order, None,
            "each value is larger than the value before it"
        );
        assert_eq!(
            values, 1_000,
            "the reader saw the writer's values within 10 s"
        );
    });
}
