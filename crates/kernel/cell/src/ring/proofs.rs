// @relation(SPH-CELL-020, SPH-CELL-021, SPH-CELL-022, SPH-CELL-023, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the ring (HA-PANIC-EVIDENCE).
//!
//! Each harness puts a ring of 2 slots into a symbolic state: any push count, any slot sequence
//! and any word. A reader has any cursor and any lost count. The harnesses then prove the push and
//! the read of the ring code, not only the pure decisions of `seq.rs`.
//!
//! Kani models one thread. A harness does not interleave a writer and a reader, so the sequence
//! that a read loads before the words and after them is the same. A push in progress, or a push
//! that a stopped writer did not complete, is a state: an odd slot sequence and any words. The
//! evidence for the orderings of the atomic accesses is the review of the code and the tests.

use super::{Ring, RingRead, RingReader};
use crate::cell::MAX_READ_ATTEMPTS;
use crate::seq::{Position, begin_push_sequence, complete_sequence, position};
use core::sync::atomic::Ordering;

/// The slot count of each harness: the smallest that SPH-CELL-020 permits.
const SLOTS: usize = 2;

/// A ring of two-word values. Two words let a stopped push leave one new word and one old word.
type ProofRing = Ring<u64, 2, SLOTS>;

/// Gives the value that `words` encode, low word first.
fn value_of(words: [u32; 2]) -> u64 {
    let [low, high] = words;
    u64::from(low) | (u64::from(high) << 32)
}

/// Gives a ring with any push count, any slot sequence and any word.
fn any_ring() -> ProofRing {
    let ring = ProofRing::new();
    ring.pushed.store(kani::any(), Ordering::Relaxed);
    for slot in &ring.slots {
        slot.sequence.store(kani::any(), Ordering::Relaxed);
        for word in &slot.words {
            word.store(kani::any(), Ordering::Relaxed);
        }
    }
    ring
}

/// Gives a reader of `ring` with any cursor and any lost count.
fn any_reader(ring: &ProofRing) -> RingReader<'_, u64, 2, SLOTS> {
    RingReader {
        ring,
        cursor: kani::any(),
        lost: kani::any(),
    }
}

/// Gives the sequence and the words of the slot of push number `number`.
fn slot_state(ring: &ProofRing, number: usize) -> (usize, [u32; 2]) {
    let slot = ring.slot(number);
    let words = [
        slot.words[0].load(Ordering::Relaxed),
        slot.words[1].load(Ordering::Relaxed),
    ];
    (slot.sequence.load(Ordering::Relaxed), words)
}

/// For every push count, every slot sequence, every word, every cursor and every lost count, a
/// read does not panic and gives the result that SPH-CELL-021 and SPH-CELL-022 state:
///
/// - `Empty` exactly when the cursor is the push count, with the cursor and the count unchanged;
/// - else the reader skips the pushes beyond the capacity and counts each one lost, one time,
///   also over the retries of one read;
/// - `Value` exactly when the slot of the next push number holds the complete sequence of that
///   number, and the value is the words of the slot;
/// - `Retry` for any other slot sequence, also the odd sequence of a push in progress.
///
/// The model of the read is written from the requirements, not from `seq.rs`.
/// @relation(SPH-CELL-021, SPH-CELL-022, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(5)]
fn read_gives_the_result_of_each_ring_state() {
    let ring = any_ring();
    let mut reader = any_reader(&ring);
    let pushed = ring.pushed.load(Ordering::Relaxed);
    let (cursor, lost) = (reader.cursor, reader.lost);
    let behind = pushed.wrapping_sub(cursor);
    let skipped = if behind > SLOTS { behind - SLOTS } else { 0 };
    let next = cursor.wrapping_add(skipped);
    let (sequence, words) = slot_state(&ring, next);
    let result = reader.read();
    let complete = sequence == complete_sequence(next);
    kani::cover!(pushed < cursor, "the push count wrapped after the cursor");
    kani::cover!(skipped > 0 && complete, "a value after lost values");
    kani::cover!(
        behind != 0 && sequence % 2 == 1,
        "a read of a push in progress"
    );
    if behind == 0 {
        assert_eq!(result, RingRead::Empty);
        assert_eq!((reader.cursor, reader.lost), (cursor, lost));
        return;
    }
    assert_eq!(reader.lost, lost.saturating_add(skipped));
    if complete {
        assert_eq!(result, RingRead::Value(value_of(words)));
        assert_eq!(reader.cursor, next.wrapping_add(1));
        return;
    }
    assert_eq!(result, RingRead::Retry);
    assert_eq!(reader.cursor, next);
}

/// For every ring state and every reader, the bounded retry loop of `read` ends after at most
/// [`MAX_READ_ATTEMPTS`] attempts (SPH-CELL-022). The unwind bound is one more than the attempt
/// count, and Kani checks that no path needs more. Each result is reachable.
/// @relation(SPH-CELL-022, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(5)]
fn read_ends_within_the_attempt_bound() {
    assert_eq!(MAX_READ_ATTEMPTS, 4);
    let ring = any_ring();
    let mut reader = any_reader(&ring);
    let result = reader.read();
    kani::cover!(result == RingRead::Empty, "empty");
    kani::cover!(result == RingRead::Retry, "retry");
    kani::cover!(matches!(result, RingRead::Value(_)), "a value");
}

/// For every ring state and every value, a push writes the value into the slot of the push number
/// with the complete sequence of that number, increments the push count with a wrap, and does not
/// change the other slot (SPH-CELL-020).
/// @relation(SPH-CELL-020, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(17)]
fn push_completes_the_slot_of_the_push_number() {
    let ring = any_ring();
    let number = ring.pushed.load(Ordering::Relaxed);
    let other = slot_state(&ring, number.wrapping_add(1));
    let value: u64 = kani::any();
    ring.writer().push(&value);
    assert_eq!(ring.pushed.load(Ordering::Relaxed), number.wrapping_add(1));
    let (sequence, words) = slot_state(&ring, number);
    assert_eq!(sequence, complete_sequence(number));
    assert_eq!(value_of(words), value);
    assert_eq!(slot_state(&ring, number.wrapping_add(1)), other);
    kani::cover!(number == usize::MAX, "the push count wraps");
}

/// A writer stops in push number `number` after the first sequence store and any subset of the
/// word stores, from every ring state. The same state holds during the first push of the
/// restarted writer, before its last sequence store. For every reader (SPH-CELL-023):
///
/// - a read never gives the words of the slot of the stopped push, and counts no lost value for
///   the stopped push;
/// - the push of the restarted writer has the push number of the stopped push, and a reader at that
///   number then reads its value with no loss.
/// @relation(SPH-CELL-022, SPH-CELL-023, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(5)]
fn stopped_push_is_never_read_and_the_restart_completes_it() {
    let ring = any_ring();
    let number = ring.pushed.load(Ordering::Relaxed);
    let slot = ring.slot(number);
    slot.sequence
        .store(begin_push_sequence(number), Ordering::Relaxed);
    for word in &slot.words {
        if kani::any() {
            word.store(kani::any(), Ordering::Relaxed);
        }
    }
    let mut reader = any_reader(&ring);
    let behind = number.wrapping_sub(reader.cursor);
    let lost = reader.lost;
    let result = reader.read();
    kani::cover!(result == RingRead::Retry, "a read of the stopped push");
    kani::cover!(
        matches!(result, RingRead::Value(_)),
        "a value from the other slot"
    );
    if let RingRead::Value(_) = result {
        let read = reader.cursor.wrapping_sub(1);
        assert_ne!(read & (SLOTS - 1), number & (SLOTS - 1));
    }
    if behind <= SLOTS {
        assert_eq!(reader.lost, lost, "no false loss");
    }
    let value: u64 = kani::any();
    ring.writer().push(&value);
    assert_eq!(ring.pushed.load(Ordering::Relaxed), number.wrapping_add(1));
    let mut restarted = RingReader {
        ring: &ring,
        cursor: number,
        lost: 0,
    };
    assert_eq!(restarted.read(), RingRead::Value(value));
    assert_eq!(restarted.lost, 0);
    assert_eq!(restarted.read(), RingRead::Empty);
}

/// For every push count, cursor, lost count and capacity of 2 or more, the next read of a reader
/// obeys SPH-CELL-021, also when the push count wrapped after the cursor:
///
/// - no position exactly when the reader has read each push;
/// - else the next push number is behind the push count by at least 1 and at most the capacity;
/// - a reader at most the capacity behind skips no push, so no loss is reported falsely;
/// - the lost count grows by the number of pushes skipped, and saturates.
/// @relation(SPH-CELL-021, scope=function, role=Verifies)
#[kani::proof]
fn next_read_counts_only_the_overwritten_pushes() {
    let pushed: usize = kani::any();
    let cursor: usize = kani::any();
    let lost: usize = kani::any();
    let capacity: usize = kani::any();
    kani::assume(capacity >= 2);
    let behind = pushed.wrapping_sub(cursor);
    let Position::Slot {
        cursor: next,
        lost: counted,
    } = position(pushed, cursor, lost, capacity)
    else {
        assert_eq!(behind, 0);
        return;
    };
    assert_ne!(behind, 0);
    let ahead = pushed.wrapping_sub(next);
    let skipped = next.wrapping_sub(cursor);
    assert!(ahead >= 1 && ahead <= capacity);
    if behind <= capacity {
        assert_eq!(skipped, 0);
    } else {
        assert_eq!(ahead, capacity);
        assert_eq!(skipped, behind - capacity);
    }
    assert_eq!(counted, lost.saturating_add(skipped));
    kani::cover!(pushed < cursor && skipped > 0, "a loss across the wrap");
    kani::cover!(
        counted == usize::MAX && lost < usize::MAX,
        "the lost count saturates"
    );
}
