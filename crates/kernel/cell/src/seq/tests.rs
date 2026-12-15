// @relation(SPH-CELL-010, SPH-CELL-011, SPH-CELL-012, SPH-CELL-021, SPH-CELL-022, SPH-CELL-023, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the sequence-lock decisions.

use super::{
    Attempt, Position, begin_push_sequence, begin_sequence, classify, complete_sequence,
    next_sequence, overwritten, position, slot_read_complete,
};

/// @relation(SPH-CELL-011, scope=function, role=Verifies)
#[test]
fn next_sequence_adds_two_and_skips_zero_on_wrap() {
    assert_eq!(next_sequence(0), 2);
    assert_eq!(next_sequence(40), 42);
    assert_eq!(
        next_sequence(u32::MAX - 1),
        2,
        "a wrap to zero skips to two"
    );
    assert_eq!(next_sequence(u32::MAX - 3), u32::MAX - 1);
}

/// @relation(SPH-CELL-012, scope=function, role=Verifies)
#[test]
fn publish_after_a_stopped_publish_keeps_the_sequence_odd_until_it_completes() {
    assert_eq!(begin_sequence(4), 5);
    assert_eq!(
        begin_sequence(5),
        5,
        "a stopped publish left 5; the words are not complete"
    );
    assert_eq!(
        next_sequence(5),
        6,
        "the count is one more than the last complete count"
    );
    assert_eq!(begin_sequence(u32::MAX), u32::MAX);
    assert_eq!(next_sequence(u32::MAX), 2, "a wrap to zero skips to two");
}

/// @relation(SPH-CELL-010, scope=function, role=Verifies)
#[test]
fn classify_covers_each_outcome() {
    assert_eq!(classify(0, 0), Attempt::Never);
    assert_eq!(classify(0, 2), Attempt::Never);
    assert_eq!(
        classify(3, 3),
        Attempt::Overlap,
        "odd: a publish is in progress"
    );
    assert_eq!(
        classify(4, 6),
        Attempt::Overlap,
        "a publish completed during the read"
    );
    assert_eq!(classify(3, 4), Attempt::Overlap);
    assert_eq!(classify(6, 6), Attempt::Value(3));
}

/// @relation(SPH-CELL-022, scope=function, role=Verifies)
#[test]
fn slot_read_is_complete_only_when_both_sequences_match() {
    let expected = complete_sequence(5);
    assert_eq!(expected, 12);
    assert!(slot_read_complete(12, 12, expected));
    assert!(
        !slot_read_complete(11, 12, expected),
        "a push was in progress"
    );
    assert!(
        !slot_read_complete(12, 13, expected),
        "a push started during the read"
    );
    assert!(
        !slot_read_complete(28, 28, expected),
        "the slot holds a later push"
    );
}

/// @relation(SPH-CELL-021, scope=function, role=Verifies)
#[test]
fn overwritten_counts_only_beyond_capacity() {
    assert_eq!(overwritten(3, 4), 0);
    assert_eq!(overwritten(4, 4), 0);
    assert_eq!(overwritten(5, 4), 1);
    assert_eq!(overwritten(usize::MAX, 4), usize::MAX - 4);
}

/// @relation(SPH-CELL-023, scope=function, role=Verifies)
#[test]
fn push_sequence_is_odd_and_never_complete() {
    assert_eq!(begin_push_sequence(0), 1);
    assert_eq!(begin_push_sequence(5), 11);
    assert_eq!(
        begin_push_sequence(usize::MAX),
        usize::MAX,
        "the last push number before the wrap"
    );
    for cursor in [0, 4, 5, 6, usize::MAX] {
        assert!(!slot_read_complete(
            begin_push_sequence(5),
            begin_push_sequence(5),
            complete_sequence(cursor)
        ));
    }
}

/// @relation(SPH-CELL-021, scope=function, role=Verifies)
#[test]
fn position_skips_only_beyond_capacity() {
    assert_eq!(position(7, 7, 2, 4), Position::Empty);
    assert_eq!(
        position(7, 3, 2, 4),
        Position::Slot { cursor: 3, lost: 2 },
        "four behind: no loss"
    );
    assert_eq!(position(7, 2, 2, 4), Position::Slot { cursor: 3, lost: 3 });
    assert_eq!(
        position(1, usize::MAX - 4, 0, 4),
        Position::Slot {
            cursor: usize::MAX - 2,
            lost: 2
        },
        "six behind across the wrap"
    );
    assert_eq!(
        position(9, 0, usize::MAX, 4),
        Position::Slot {
            cursor: 5,
            lost: usize::MAX
        },
        "the lost count saturates"
    );
}
