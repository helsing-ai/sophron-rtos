// @relation(SPH-CELL-010, SPH-CELL-011, SPH-CELL-012, SPH-CELL-022, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the sequence-lock decisions (HA-PANIC-EVIDENCE).
//!
//! The harnesses prove the pure functions for every sequence value. They do not prove the
//! concurrent behaviour of a cell or a ring: Kani models one thread, and it does not model an
//! interleaving of a writer and a reader or the ordering of the atomic accesses. The evidence for
//! the orderings is the review of the code and the tests.

use super::{
    Attempt, begin_sequence, classify, complete_sequence, next_sequence, slot_read_complete,
};

/// For every start sequence, `next_sequence` does not panic and gives an even sequence that is not
/// 0. The publish count (half the sequence) is one more, modulo 2^31, than half the even sequence
/// at or below the start, and a count of 0 skips to 1 (SPH-CELL-011, SPH-CELL-012).
/// @relation(SPH-CELL-011, SPH-CELL-012, scope=function, role=Verifies)
#[kani::proof]
fn next_sequence_is_even_and_never_zero() {
    let start: u32 = kani::any();
    let end = next_sequence(start);
    assert_ne!(end, 0);
    assert_eq!(end & 1, 0);
    let count = (start >> 1).wrapping_add(1) & (u32::MAX >> 1);
    let mut expected = count;
    if count == 0 {
        expected = 1;
    }
    assert_eq!(end >> 1, expected);
}

/// For every sequence that a publish finds, also the odd sequence of a publish that a stopped
/// writer did not complete, the sequence during the publish is odd, so `classify` gives no value
/// for a read that starts during it. The sequence after the publish gives its value to a read
/// that does not overlap a publish (SPH-CELL-012).
/// @relation(SPH-CELL-012, scope=function, role=Verifies)
#[kani::proof]
fn publish_from_any_sequence_is_odd_during_and_readable_after() {
    let start: u32 = kani::any();
    let during = begin_sequence(start);
    assert_eq!(during & 1, 1);
    let after: u32 = kani::any();
    let attempt = classify(during, after);
    assert!(attempt == Attempt::Overlap || attempt == Attempt::Never);
    let end = next_sequence(start);
    assert_eq!(classify(end, end), Attempt::Value(end >> 1));
}

/// For every sequence before and after a read, `classify` does not panic. It gives `Never` exactly
/// when the sequence before is 0. It gives `Value` exactly when the sequence before is even, not 0
/// and equal to the sequence after, and the value is half the sequence. Else it gives `Overlap`
/// (SPH-CELL-010).
/// @relation(SPH-CELL-010, scope=function, role=Verifies)
#[kani::proof]
fn classify_gives_a_value_only_for_an_even_unchanged_non_zero_sequence() {
    let before: u32 = kani::any();
    let after: u32 = kani::any();
    let attempt = classify(before, after);
    let never = before == 0;
    let stable = before & 1 == 0 && before == after && !never;
    assert_eq!(attempt == Attempt::Never, never);
    if let Attempt::Value(count) = attempt {
        assert!(stable);
        assert_eq!(count, before >> 1);
        return;
    }
    assert!(!stable);
}

/// For every push number, the complete sequence of a ring slot is even. For every slot sequence
/// before and after a read, a slot read is complete exactly when both sequences are the expected
/// complete sequence, so an odd sequence of a push in progress is never complete (SPH-CELL-022).
/// @relation(SPH-CELL-022, scope=function, role=Verifies)
#[kani::proof]
fn slot_read_is_complete_only_for_the_expected_even_sequence() {
    let push_number: usize = kani::any();
    let expected = complete_sequence(push_number);
    assert_eq!(expected & 1, 0);
    let before: usize = kani::any();
    let after: usize = kani::any();
    let complete = slot_read_complete(before, after, expected);
    assert_eq!(complete, before == expected && after == expected);
    if complete {
        assert_eq!(before & 1, 0);
        assert_eq!(after & 1, 0);
    }
}
