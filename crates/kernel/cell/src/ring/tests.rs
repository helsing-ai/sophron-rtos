// @relation(SPH-CELL-021, SPH-CELL-022, SPH-CELL-023, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the ring paths that a concurrent push reaches.

use super::{Ring, RingRead, RingReader};
use crate::seq::complete_sequence;
use core::sync::atomic::Ordering;
use hs_sophron_port::Plain;
use std::sync::Mutex;

/// @relation(SPH-CELL-022, scope=function, role=Verifies)
#[test]
fn read_of_a_slot_under_push_gives_retry() {
    let ring: Ring<u32, 1, 4> = Ring::new();
    let mut reader = ring.reader();
    ring.writer().push(&1);
    ring.slot(0).sequence.store(1, Ordering::Relaxed);
    assert_eq!(reader.read(), RingRead::Retry);
    ring.slot(0).sequence.store(2, Ordering::Relaxed);
    assert_eq!(
        reader.read(),
        RingRead::Value(1),
        "the read completes after the push"
    );
    assert_eq!(reader.read(), RingRead::Empty);
}

/// @relation(SPH-CELL-021, scope=function, role=Verifies)
#[test]
fn push_numbers_wrap_without_loss() {
    let ring: Ring<u32, 1, 4> = Ring::new();
    ring.pushed.store(usize::MAX, Ordering::Relaxed);
    let mut reader = ring.reader();
    ring.writer().push(&10);
    ring.writer().push(&11);
    assert_eq!(reader.read(), RingRead::Value(10));
    assert_eq!(reader.read(), RingRead::Value(11));
    assert_eq!(reader.read(), RingRead::Empty);
    assert_eq!(reader.lost(), 0);
}

/// @relation(SPH-CELL-021, scope=function, role=Verifies)
#[test]
fn reader_exactly_a_ring_behind_loses_nothing() {
    let ring: Ring<u32, 1, 4> = Ring::new();
    let mut reader = ring.reader();
    for value in 0..4u32 {
        ring.writer().push(&value);
    }
    for value in 0..4u32 {
        assert_eq!(reader.read(), RingRead::Value(value));
    }
    assert_eq!(reader.read(), RingRead::Empty);
    assert_eq!(reader.lost(), 0, "no push was overwritten");
}

/// @relation(SPH-CELL-021, scope=function, role=Verifies)
#[test]
fn one_push_over_the_capacity_is_one_lost_value() {
    let ring: Ring<u32, 1, 4> = Ring::new();
    let mut reader = ring.reader();
    for value in 0..5u32 {
        ring.writer().push(&value);
    }
    assert_eq!(reader.read(), RingRead::Value(1), "push 0 was overwritten");
    assert_eq!(reader.lost(), 1);
}

/// @relation(SPH-CELL-021, scope=function, role=Verifies)
#[test]
fn reader_many_rings_behind_counts_each_overwritten_value() {
    let ring: Ring<u32, 1, 2> = Ring::new();
    let mut reader = ring.reader();
    for value in 0..1001u32 {
        ring.writer().push(&value);
    }
    assert_eq!(reader.read(), RingRead::Value(999));
    assert_eq!(reader.read(), RingRead::Value(1000));
    assert_eq!(reader.read(), RingRead::Empty);
    assert_eq!(reader.lost(), 999);
}

/// @relation(SPH-CELL-021, scope=function, role=Verifies)
#[test]
fn overrun_across_the_wrap_counts_the_lost_values() {
    let ring: Ring<u32, 1, 4> = Ring::new();
    ring.pushed.store(usize::MAX - 2, Ordering::Relaxed);
    let mut reader = ring.reader();
    for value in 0..7u32 {
        ring.writer().push(&value);
    }
    assert_eq!(
        ring.pushed.load(Ordering::Relaxed),
        4,
        "the push number wrapped"
    );
    assert_eq!(reader.read(), RingRead::Value(3));
    assert_eq!(reader.lost(), 3);
    assert_eq!(reader.read(), RingRead::Value(4));
    assert_eq!(reader.read(), RingRead::Value(5));
    assert_eq!(reader.read(), RingRead::Value(6));
    assert_eq!(reader.read(), RingRead::Empty);
}

/// @relation(SPH-CELL-021, SPH-CELL-022, scope=function, role=Verifies)
#[test]
fn reader_overtaken_during_a_push_retries_then_counts_the_loss() {
    let ring: Ring<u32, 1, 4> = Ring::new();
    let mut reader = ring.reader();
    for value in 0..4u32 {
        ring.writer().push(&value);
    }
    // Push 4 into the slot of push 0 is in progress: its sequence is odd, and the push count is
    // still 4, so the reader is one ring behind and has lost nothing yet.
    ring.slot(4)
        .sequence
        .store(complete_sequence(4).wrapping_sub(1), Ordering::Relaxed);
    assert_eq!(reader.read(), RingRead::Retry);
    assert_eq!(reader.lost(), 0, "push 0 is not yet overwritten");
    ring.slot(4)
        .sequence
        .store(complete_sequence(4), Ordering::Relaxed);
    ring.pushed.store(5, Ordering::Relaxed);
    assert_eq!(reader.read(), RingRead::Value(1));
    assert_eq!(reader.lost(), 1, "push 0 is overwritten");
}

/// @relation(SPH-CELL-021, scope=function, role=Verifies)
#[test]
fn lost_count_saturates() {
    let ring: Ring<u32, 1, 2> = Ring::new();
    let mut reader = ring.reader();
    reader.lost = usize::MAX - 1;
    for value in 0..5u32 {
        ring.writer().push(&value);
    }
    assert_eq!(reader.read(), RingRead::Value(3));
    assert_eq!(
        reader.lost(),
        usize::MAX,
        "three lost values saturate the count"
    );
}

/// A value of eight words. Its conversion to words reads [`PROBED`], so the reads fall between the
/// first sequence store and the first word store of a push.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Probe([u32; 8]);

/// The ring that a push of a [`Probe`] reads.
static PROBED: Ring<Probe, 8, 4> = Ring::new();

/// The reads that a push of a [`Probe`] made: a reader at the oldest push that the ring holds, and
/// a reader at the next push.
static SEEN: Mutex<Vec<(RingRead<Probe>, RingRead<Probe>)>> = Mutex::new(Vec::new());

impl Plain<8> for Probe {
    fn to_words(&self) -> [u32; 8] {
        let pushed = PROBED.pushed.load(Ordering::Relaxed);
        let mut oldest = RingReader {
            ring: &PROBED,
            cursor: pushed.wrapping_sub(4),
            lost: 0,
        };
        let mut next = PROBED.reader();
        SEEN.lock()
            .expect("no other test holds the lock")
            .push((oldest.read(), next.read()));
        self.0
    }

    fn from_words(words: &[u32; 8]) -> Self {
        Probe(*words)
    }
}

/// Gives each read of `reader` up to the first that gives no value.
fn read_to_empty(reader: &mut RingReader<'_, Probe, 8, 4>) -> Vec<RingRead<Probe>> {
    let mut reads = Vec::new();
    loop {
        let read = reader.read();
        reads.push(read);
        if !matches!(read, RingRead::Value(_)) {
            return reads;
        }
    }
}

/// Pushes 0 to 3 into [`PROBED`], then stops push 4 after its first sequence store and three word
/// stores into slot 0, which holds push 0.
fn stop_a_push() {
    for value in 0..4 {
        PROBED.writer().push(&Probe([value; 8]));
    }
    let slot = PROBED.slot(4);
    slot.sequence
        .store(complete_sequence(4).wrapping_sub(1), Ordering::Relaxed);
    for word in slot.words.iter().take(3) {
        word.store(0xEE, Ordering::Relaxed);
    }
}

/// @relation(SPH-CELL-022, SPH-CELL-023, scope=function, role=Verifies)
#[test]
fn restarted_writer_never_exposes_the_words_of_a_stopped_push() {
    stop_a_push();
    let mut oldest = PROBED.reader();
    oldest.cursor = 0;
    let mut next = PROBED.reader();
    assert_eq!(
        oldest.read(),
        RingRead::Retry,
        "the stopped push is not complete"
    );
    assert_eq!(
        next.read(),
        RingRead::Empty,
        "the stopped push is not pushed"
    );
    SEEN.lock().expect("no other test holds the lock").clear();
    // The restarted writer gets its handle from the start code again (SPH-CELL-004).
    PROBED.writer().push(&Probe([5; 8]));
    let during = SEEN.lock().expect("no other test holds the lock").clone();
    assert_eq!(
        during,
        vec![(RingRead::Retry, RingRead::Empty)],
        "a read during the first push of the restarted writer gives no value"
    );
    assert_eq!(
        read_to_empty(&mut next),
        vec![RingRead::Value(Probe([5; 8])), RingRead::Empty],
        "the first push of the restarted writer takes the push number of the stopped push"
    );
    assert_eq!(next.lost(), 0);
    assert_eq!(
        read_to_empty(&mut oldest),
        vec![
            RingRead::Value(Probe([1; 8])),
            RingRead::Value(Probe([2; 8])),
            RingRead::Value(Probe([3; 8])),
            RingRead::Value(Probe([5; 8])),
            RingRead::Empty,
        ],
        "the stopped push overwrote push 0, and the restarted push completes it"
    );
    assert_eq!(oldest.lost(), 1, "push 0 is lost, and no other push");
}
