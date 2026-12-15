// @relation(SPH-CELL-001, SPH-CELL-020, SPH-CELL-021, SPH-CELL-022, SPH-CELL-023, SPH-STK-033, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The single-writer ring: `SLOTS` slots of `N` words, each slot with its own sequence.
//!
//! Push numbers and sequences are `usize`, which is 32 bits on the target. They wrap after
//! 2^(w-1) pushes for a word size of w bits.

use crate::cell::MAX_READ_ATTEMPTS;
use crate::seq::{Position, begin_push_sequence, complete_sequence, position, slot_read_complete};
use core::marker::PhantomData;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering, fence};
use hs_sophron_port::Plain;

/// One slot of a ring. The sequence of a slot that holds push number `p` is `2p + 2`, and it is
/// odd during a push into the slot.
#[repr(C)]
struct Slot<const N: usize> {
    sequence: AtomicUsize,
    words: [AtomicU32; N],
}

/// A ring of `SLOTS` values of a plain type of `N` words.
///
/// `SLOTS` shall be a power of two from 2 to 65536 (SPH-CELL-020); another value fails the build.
///
/// The layout is C, because separately compiled task images share one ring (SPH-BLD-010).
#[repr(C)]
pub struct Ring<T: Plain<N>, const N: usize, const SLOTS: usize> {
    pushed: AtomicUsize,
    slots: [Slot<N>; SLOTS],
    value_type: PhantomData<T>,
}

impl<T: Plain<N>, const N: usize, const SLOTS: usize> Ring<T, N, SLOTS> {
    /// Fails the build when `SLOTS` is not a power of two from 2 to 65536.
    #[allow(
        clippy::panic,
        reason = "evaluated at compile time; a failure stops the build and cannot occur at run time"
    )]
    const VALID_SLOTS: () = {
        let power_of_two = SLOTS.is_power_of_two();
        let in_range = SLOTS >= 2 && SLOTS <= 65536;
        if !(power_of_two && in_range) {
            panic!("ring SLOTS shall be a power of two from 2 to 65536");
        }
    };

    /// The slot mask. `SLOTS` is a power of two, so a masked number is a slot index.
    const MASK: usize = {
        let () = Self::VALID_SLOTS;
        SLOTS.wrapping_sub(1)
    };

    /// Creates a ring with zero storage and no push.
    pub const fn new() -> Self {
        let () = Self::VALID_SLOTS;
        Ring {
            pushed: AtomicUsize::new(0),
            slots: [const {
                Slot {
                    sequence: AtomicUsize::new(0),
                    words: [const { AtomicU32::new(0) }; N],
                }
            }; SLOTS],
            value_type: PhantomData,
        }
    }

    /// Gives a writer handle. Only the start code of the writer task calls this (SPH-CELL-004).
    pub fn writer(&self) -> RingWriter<'_, T, N, SLOTS> {
        RingWriter { ring: self }
    }

    /// Gives a reader that starts at the next push.
    pub fn reader(&self) -> RingReader<'_, T, N, SLOTS> {
        RingReader {
            ring: self,
            cursor: self.pushed.load(Ordering::Acquire),
            lost: 0,
        }
    }

    /// Gives the slot of a push number.
    #[allow(
        clippy::indexing_slicing,
        reason = "HA-NO-PANIC site allowance: the index is masked by SLOTS - 1, and VALID_SLOTS makes \
                  SLOTS a power of two, so the index is below SLOTS"
    )]
    fn slot(&self, push_number: usize) -> &Slot<N> {
        &self.slots[push_number & Self::MASK]
    }
}

/// The one writer of a ring.
pub struct RingWriter<'ring, T: Plain<N>, const N: usize, const SLOTS: usize> {
    ring: &'ring Ring<T, N, SLOTS>,
}

impl<T: Plain<N>, const N: usize, const SLOTS: usize> RingWriter<'_, T, N, SLOTS> {
    /// Pushes a value, and overwrites the oldest value when the ring is full (SPH-CELL-020).
    ///
    /// The push count changes only after the last sequence store. A writer that the kernel stopped
    /// during a push thus leaves the push count, and its restarted run completes the same push
    /// number in the same slot (SPH-CELL-023).
    pub fn push(&mut self, value: &T) {
        let number = self.ring.pushed.load(Ordering::Relaxed);
        let slot = self.ring.slot(number);
        slot.sequence
            .store(begin_push_sequence(number), Ordering::Relaxed);
        fence(Ordering::Release);
        let words = value.to_words();
        for (target, word) in slot.words.iter().zip(words.iter()) {
            target.store(*word, Ordering::Relaxed);
        }
        slot.sequence
            .store(complete_sequence(number), Ordering::Release);
        self.ring
            .pushed
            .store(number.wrapping_add(1), Ordering::Release);
    }
}

/// The result of a ring read (SPH-CELL-022).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingRead<T> {
    /// The next value in push order.
    Value(T),
    /// No new value exists.
    Empty,
    /// Each attempt overlapped a push into the slot.
    Retry,
}

/// A reader of a ring. The cursor and the lost count are in the reader (SPH-CELL-021).
pub struct RingReader<'ring, T: Plain<N>, const N: usize, const SLOTS: usize> {
    ring: &'ring Ring<T, N, SLOTS>,
    cursor: usize,
    lost: usize,
}

impl<T: Plain<N>, const N: usize, const SLOTS: usize> RingReader<'_, T, N, SLOTS> {
    /// Gives the number of values that the writer overwrote before this reader read them.
    pub fn lost(&self) -> usize {
        self.lost
    }

    /// Reads the next value.
    pub fn read(&mut self) -> RingRead<T> {
        for _ in 0..MAX_READ_ATTEMPTS {
            let pushed = self.ring.pushed.load(Ordering::Acquire);
            let Position::Slot { cursor, lost } = position(pushed, self.cursor, self.lost, SLOTS)
            else {
                return RingRead::Empty;
            };
            self.cursor = cursor;
            self.lost = lost;
            let (complete, words) = self.attempt();
            if complete {
                self.cursor = self.cursor.wrapping_add(1);
                return RingRead::Value(T::from_words(&words));
            }
        }
        RingRead::Retry
    }

    /// Reads the slot sequence, the words and the sequence again, in straight-line code.
    fn attempt(&self) -> (bool, [u32; N]) {
        let slot = self.ring.slot(self.cursor);
        let expected = complete_sequence(self.cursor);
        let before = slot.sequence.load(Ordering::Acquire);
        let mut words = [0u32; N];
        for (word, source) in words.iter_mut().zip(slot.words.iter()) {
            *word = source.load(Ordering::Relaxed);
        }
        fence(Ordering::Acquire);
        let after = slot.sequence.load(Ordering::Relaxed);
        (slot_read_complete(before, after, expected), words)
    }
}

#[cfg(test)]
mod tests;

#[cfg(kani)]
mod proofs;
