// @relation(SPH-CELL-010, SPH-CELL-011, SPH-CELL-012, SPH-CELL-021, SPH-CELL-022, SPH-CELL-023, SPH-PROC-016, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The decisions of the sequence locks, as pure functions.
//!
//! The cell and the ring read their atomics in straight-line code and give the loaded values to
//! these functions. Each decision is then reachable from a test without a second thread
//! (HA-PURE-DECISIONS).

/// The result of one read attempt on a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    /// A complete value was read; the publish count.
    Value(u32),
    /// The attempt overlapped a publish.
    Overlap,
    /// No publish has completed.
    Never,
}

/// Gives the odd sequence that a publish that finds `start` stores before it writes the words
/// (SPH-CELL-012).
///
/// An even `start` steps to the next odd value. An odd `start` is the sequence of a publish that
/// a stopped writer did not complete, so its words are not a complete value: the sequence stays
/// odd, and no read accepts the words until the publish of the restarted writer completes.
#[cfg_attr(hax, hax_lib::ensures(|result| result % 2 == 1 && result / 2 == start / 2))]
pub fn begin_sequence(start: u32) -> u32 {
    // A remainder, not a bit operation, so that F* proves the result with no lemma on bit masks
    // (SPH-PROC-016). An even `start` is below `u32::MAX`, so the addition does not wrap.
    if start % 2 == 1 {
        return start;
    }
    start.wrapping_add(1)
}

/// Gives the even sequence after a publish that found `start` (SPH-CELL-011, SPH-CELL-012).
///
/// The publish count, half the sequence, is one more than the count of the last complete
/// publish, also when `start` is odd. The sequence wraps after 2^31 publishes. A wrap that
/// reaches zero skips to two, so that zero keeps the meaning "no publish".
#[cfg_attr(hax, hax_lib::ensures(|result| counts_one_more(start, result)))]
pub fn next_sequence(start: u32) -> u32 {
    let end = begin_sequence(start).wrapping_add(1);
    if end == 0 {
        return 2;
    }
    end
}

/// Tells whether `end` is the sequence after a publish that found `start` (SPH-CELL-011,
/// SPH-CELL-012). The F* proof of [`next_sequence`] states this:
///
/// - the sequence is even and not 0;
/// - the publish count, half the sequence, is one more than half of `start`, modulo 2^31;
/// - a count of 0 skips to 1.
#[cfg(hax)]
fn counts_one_more(start: u32, end: u32) -> bool {
    let count = (start / 2).wrapping_add(1) % 0x8000_0000;
    let expected = if count == 0 { 1 } else { count };
    end % 2 == 0 && end != 0 && end / 2 == expected
}

/// Tells whether `result` is the classification of a cell read that loaded `before` and `after`
/// (SPH-CELL-010). The F* proof of [`classify`] states this: the read gives `Never` exactly when
/// `before` is 0, and a value exactly when `before` is even, not 0 and equal to `after`. The value
/// is half the sequence.
#[cfg(hax)]
fn classifies(before: u32, after: u32, result: Attempt) -> bool {
    let stable = before % 2 == 0 && before == after && before != 0;
    if let Attempt::Value(count) = result {
        return stable && count == before / 2;
    }
    if let Attempt::Never = result {
        return before == 0;
    }
    before != 0 && !stable
}

/// Classifies a cell read from the sequence before and after the words were read
/// (SPH-CELL-010).
#[cfg_attr(hax, hax_lib::ensures(|result| classifies(before, after, result)))]
pub fn classify(before: u32, after: u32) -> Attempt {
    if before == 0 {
        return Attempt::Never;
    }
    // A remainder, not a bit mask, so that F* proves the result with no lemma on bit masks
    // (SPH-PROC-016).
    let in_progress = before % 2 == 1;
    let changed = before != after;
    if in_progress || changed {
        return Attempt::Overlap;
    }
    Attempt::Value(before >> 1)
}

/// Gives the sequence of a ring slot that holds push number `push_number`, when the push is
/// complete. The sequence is even.
#[cfg_attr(hax, hax_lib::ensures(|result| result % 2 == 0))]
pub fn complete_sequence(push_number: usize) -> usize {
    push_number.wrapping_mul(2).wrapping_add(2)
}

/// Gives the odd sequence that push number `push_number` stores into its slot before it writes the
/// words (SPH-CELL-022, SPH-CELL-023).
///
/// The sequence depends only on the push number, not on the content of the slot. A writer that
/// stopped during a push did not change the push count, so its restarted run stores the same odd
/// sequence into the same slot. The sequence is not the complete sequence of any push number, so
/// no read accepts the slot until the push completes.
#[cfg_attr(hax, hax_lib::ensures(|result| hax_lib::Prop::from(result % 2 == 1)
    & hax_lib::forall(|cursor: usize| result != complete_sequence(cursor))))]
pub fn begin_push_sequence(push_number: usize) -> usize {
    complete_sequence(push_number).wrapping_sub(1)
}

/// Tells whether a ring slot read is complete: the slot held the expected push before and after
/// the words were read (SPH-CELL-022).
pub fn slot_read_complete(before: usize, after: usize, expected: usize) -> bool {
    let started_complete = before == expected;
    let ended_complete = after == expected;
    started_complete && ended_complete
}

/// Gives the number of pushes that a reader `behind` pushes back has lost in a ring of
/// `capacity` slots (SPH-CELL-021).
#[cfg_attr(hax, hax_lib::ensures(|result| counts_only_beyond_capacity(behind, capacity, result)))]
pub fn overwritten(behind: usize, capacity: usize) -> usize {
    behind.saturating_sub(capacity)
}

/// The next read of a ring reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    /// The reader has read each push.
    Empty,
    /// The reader reads push number `cursor` next, and has lost `lost` values.
    Slot {
        /// The push number to read.
        cursor: usize,
        /// The count of lost values, with the pushes that the reader skips.
        lost: usize,
    },
}

/// Tells whether `lost` is the number of pushes beyond `capacity` in a distance of `behind` pushes
/// (SPH-CELL-021). The F* proof of [`overwritten`] states this.
#[cfg(hax)]
fn counts_only_beyond_capacity(behind: usize, capacity: usize, lost: usize) -> bool {
    if behind > capacity {
        return lost == behind.wrapping_sub(capacity);
    }
    lost == 0
}

/// Tells whether `result` is the correct next read of a reader at push number `cursor` with `lost`
/// lost values, after `pushed` pushes into a ring of `capacity` slots (SPH-CELL-021). The F* proof
/// of [`position`] states this:
///
/// - the read is empty exactly when the reader has read each push;
/// - else the next push number is at most `capacity` pushes back, and not after the last push;
/// - a reader at most `capacity` pushes back skips no push and counts no loss;
/// - the count of lost values grows by the number of pushes skipped, and saturates.
#[cfg(hax)]
fn position_is_correct(
    pushed: usize,
    cursor: usize,
    lost: usize,
    capacity: usize,
    result: Position,
) -> bool {
    let behind = pushed.wrapping_sub(cursor);
    let Position::Slot {
        cursor: next,
        lost: counted,
    } = result
    else {
        return behind == 0;
    };
    let skipped = next.wrapping_sub(cursor);
    let ahead = pushed.wrapping_sub(next);
    let within = behind != 0 && ahead != 0 && ahead <= capacity;
    let no_false_loss = behind > capacity || skipped == 0;
    within && no_false_loss && counted == lost.saturating_add(skipped)
}

/// Gives the next read of a reader at push number `cursor` with `lost` lost values, after
/// `pushed` pushes into a ring of `capacity` slots (SPH-CELL-021).
///
/// A reader more than `capacity` pushes back skips to the oldest push that the ring holds, and
/// counts each push that it skips as lost. Push numbers wrap, so the distance is a wrapping
/// difference. The ring gives a capacity of 2 or more (SPH-CELL-020).
#[cfg_attr(hax, hax_lib::requires(capacity > 0))]
#[cfg_attr(hax, hax_lib::ensures(|result| position_is_correct(pushed, cursor, lost, capacity, result)))]
pub fn position(pushed: usize, cursor: usize, lost: usize, capacity: usize) -> Position {
    let behind = pushed.wrapping_sub(cursor);
    if behind == 0 {
        return Position::Empty;
    }
    let skipped = overwritten(behind, capacity);
    Position::Slot {
        cursor: cursor.wrapping_add(skipped),
        lost: lost.saturating_add(skipped),
    }
}

#[cfg(test)]
mod tests;

#[cfg(kani)]
mod proofs;
