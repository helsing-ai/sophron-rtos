// @relation(SPH-SUP-035, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the sender check of a destructive test.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_task::{DestructiveTestSenders, MAX_TASKS, TaskIndex, TaskMask};

/// @relation(SPH-SUP-035, scope=function, role=Verifies)
#[test]
fn only_a_listed_sender_may_ask_for_a_destructive_test() {
    let senders = DestructiveTestSenders::from_mask((1 << 0) | (1 << 4) | (1 << 31));
    for index in 0..=u8::MAX {
        let listed = [0, 4, 31].contains(&index);
        assert_eq!(senders.permits(TaskIndex(index)), listed, "task {index}");
    }
}

/// @relation(SPH-SUP-035, scope=function, role=Verifies)
#[test]
fn an_empty_list_permits_no_sender() {
    let senders = DestructiveTestSenders::from_mask(0);
    for index in 0..MAX_TASKS {
        assert!(!senders.permits(TaskIndex(u8::try_from(index).unwrap())));
    }
    let all = DestructiveTestSenders::from_mask(TaskMask::MAX);
    let last = u8::try_from(MAX_TASKS - 1).unwrap();
    assert!(all.permits(TaskIndex(last)), "the last index");
    assert!(
        !all.permits(TaskIndex(last + 1)),
        "the first index outside the task table"
    );
}
