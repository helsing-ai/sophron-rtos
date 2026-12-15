// @relation(SPH-CELL-001, SPH-CELL-003, SPH-CELL-010, SPH-CELL-011, SPH-CELL-002, SPH-STK-032, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the latest-value cell.

use hs_sophron_cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

hs_sophron_port::plain_struct! {
    /// A value whose words are all equal, so that a torn read shows as unequal words.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Uniform {
        /// The words.
        words: [u32; 8],
    }
}

/// @relation(SPH-CELL-003, scope=function, role=Verifies)
#[test]
fn new_cell_has_no_value() {
    static CELL: Cell<u32, 1> = Cell::new();
    assert_eq!(CELL.reader().read(), None);
}

/// @relation(SPH-CELL-010, scope=function, role=Verifies)
#[test]
fn read_gives_the_latest_value_and_the_publish_count() {
    let cell: Cell<u64, 2> = Cell::new();
    let mut writer = cell.writer();
    let reader = cell.reader();
    writer.publish(&10);
    assert_eq!(reader.read(), Some((10, 1)));
    writer.publish(&u64::MAX);
    writer.publish(&3);
    assert_eq!(reader.read(), Some((3, 3)));
}

/// @relation(SPH-CELL-010, SPH-CELL-011, scope=function, role=Verifies)
#[test]
fn concurrent_reader_never_sees_a_torn_value() {
    let cell: Cell<Uniform, 8> = Cell::new();
    let stop = AtomicBool::new(false);
    thread::scope(|scope| {
        let mut writer = cell.writer();
        let stop_ref = &stop;
        scope.spawn(move || {
            let mut value: u32 = 0;
            while !stop_ref.load(Ordering::Relaxed) {
                value = value.wrapping_add(1);
                writer.publish(&Uniform { words: [value; 8] });
                // On a multi-core host a writer that never pauses can overlap every attempt of
                // every read, and the bounded read then gives `None` each time (SPH-CELL-010).
                thread::yield_now();
            }
        });
        let reader = cell.reader();
        let mut complete_reads = 0u32;
        for _ in 0..200_000 {
            if let Some((Uniform { words }, _)) = reader.read() {
                assert!(
                    words.iter().all(|word| *word == words[0]),
                    "torn read {words:?}"
                );
                complete_reads += 1;
            }
        }
        stop.store(true, Ordering::Relaxed);
        assert!(complete_reads > 0);
    });
}
