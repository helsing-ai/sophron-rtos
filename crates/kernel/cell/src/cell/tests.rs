// @relation(SPH-CELL-010, SPH-CELL-011, SPH-CELL-012, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the cell paths that a concurrent publish reaches. The test module is a child of the
//! cell module, so it can put the sequence into each state that a racing writer leaves.

use super::{Cell, MAX_READ_ATTEMPTS};
use core::sync::atomic::Ordering;
use hs_sophron_port::Plain;
use std::sync::Mutex;

/// @relation(SPH-CELL-010, scope=function, role=Verifies)
#[test]
fn read_during_a_publish_gives_no_value_after_the_bounded_attempts() {
    let cell: Cell<u32, 1> = Cell::new();
    cell.writer().publish(&7);
    cell.sequence.store(3, Ordering::Relaxed);
    assert_eq!(
        cell.reader().read(),
        None,
        "{MAX_READ_ATTEMPTS} attempts all overlapped"
    );
}

/// @relation(SPH-CELL-011, scope=function, role=Verifies)
#[test]
fn publish_at_the_wrap_keeps_zero_for_never_published() {
    let cell: Cell<u32, 1> = Cell::new();
    cell.sequence.store(u32::MAX - 1, Ordering::Relaxed);
    cell.writer().publish(&9);
    assert_eq!(cell.sequence.load(Ordering::Relaxed), 2);
    assert_eq!(cell.reader().read(), Some((9, 1)));
}

/// A value of eight words. Its conversion to words reads [`PROBED`], so the read falls between the
/// first sequence store and the first word store of a publish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Probe([u32; 8]);

/// The cell that a publish of a [`Probe`] reads.
static PROBED: Cell<Probe, 8> = Cell::new();

/// The result of each read that a publish of a [`Probe`] made.
static SEEN: Mutex<Vec<Option<(Probe, u32)>>> = Mutex::new(Vec::new());

impl Plain<8> for Probe {
    fn to_words(&self) -> [u32; 8] {
        SEEN.lock()
            .expect("no other test holds the lock")
            .push(PROBED.reader().read());
        self.0
    }

    fn from_words(words: &[u32; 8]) -> Self {
        Probe(*words)
    }
}

/// @relation(SPH-CELL-012, scope=function, role=Verifies)
#[test]
fn restarted_writer_never_exposes_the_words_of_a_stopped_publish() {
    PROBED.writer().publish(&Probe([1; 8]));
    // The earlier run of the writer stops after the first sequence store and three word stores.
    PROBED.sequence.store(3, Ordering::Relaxed);
    for slot in PROBED.words.iter().take(3) {
        slot.store(2, Ordering::Relaxed);
    }
    assert_eq!(
        PROBED.reader().read(),
        None,
        "the stopped publish is not complete"
    );
    SEEN.lock().expect("no other test holds the lock").clear();
    // The restarted writer gets its handle from the start code again (SPH-CELL-004).
    PROBED.writer().publish(&Probe([3; 8]));
    let during = SEEN.lock().expect("no other test holds the lock").clone();
    assert_eq!(
        during,
        vec![None],
        "a read during the first publish of the restarted writer gives no value"
    );
    assert_eq!(
        PROBED.reader().read(),
        Some((Probe([3; 8]), 2)),
        "the first publish of the restarted writer is the second complete publish"
    );
}
