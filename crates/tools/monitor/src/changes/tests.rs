// @relation(SPH-DBG-063, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the changes between two reads of the status block.
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use super::*;
use crate::status::fault_index;
use hs_sophron_task::FaultKind;

/// @relation(SPH-DBG-063, scope=function, role=Verifies)
#[test]
fn a_change_between_ready_and_waiting_is_not_a_change() {
    let mut before = Status::EMPTY;
    let mut after = Status::EMPTY;
    before.tasks[1].state = State::Ready as u32;
    after.tasks[1].state = State::Receiving as u32;
    before.tasks[2].state = State::Sending as u32;
    after.tasks[2].state = State::Ready as u32;
    let found = changes(&before, &after, 4);
    assert!(found.iter().all(Option::is_none), "{found:?}");
}

/// @relation(SPH-DBG-063, scope=function, role=Verifies)
#[test]
fn a_fault_a_restart_and_a_throttle_are_changes() {
    let before = Status::EMPTY;
    let mut after = Status::EMPTY;
    after.tasks[1].faults[fault_index(FaultKind::BudgetOverrun)] = 1;
    after.tasks[1].state = State::Stopped as u32;
    after.tasks[2].restarts = 2;
    after.tasks[3].throttles = 1;
    after.tasks[3].state = State::Throttled as u32;
    after.tasks[5].restarts = 1;
    let found = changes(&before, &after, 4);
    let overrun = found[1].expect("task 1 changed");
    assert!(overrun.faulted());
    assert_eq!(overrun.new_faults[fault_index(FaultKind::BudgetOverrun)], 1);
    match overrun.state {
        State::Stopped => {}
        other @ (State::Unknown
        | State::Ready
        | State::Receiving
        | State::Sending
        | State::Throttled) => panic!("a faulted task is {other:?}"),
    }
    assert_eq!(found[2].expect("task 2 changed").new_restarts, 2);
    assert_eq!(found[3].expect("task 3 changed").new_throttles, 1);
    assert!(found[0].is_none());
    assert!(found[5].is_none(), "only the first four tasks count");
}

/// @relation(SPH-DBG-063, scope=function, role=Verifies)
#[test]
fn a_task_that_leaves_the_throttled_state_is_a_change() {
    let mut before = Status::EMPTY;
    let mut after = Status::EMPTY;
    before.tasks[1].state = State::Throttled as u32;
    before.tasks[1].throttles = 1;
    after.tasks[1].state = State::Ready as u32;
    after.tasks[1].throttles = 1;
    let found = changes(&before, &after, 2);
    let change = found[1].expect("task 1 left the throttle");
    assert!(change.released);
    assert_eq!(change.new_throttles, 0);
}

/// @relation(SPH-DBG-063, scope=function, role=Verifies)
#[test]
fn a_throttle_that_starts_and_ends_between_two_reads_is_a_change() {
    let mut before = Status::EMPTY;
    let mut after = Status::EMPTY;
    before.tasks[1].state = State::Ready as u32;
    after.tasks[1].state = State::Ready as u32;
    after.tasks[1].throttles = 1;
    let found = changes(&before, &after, 2);
    assert_eq!(found[1].expect("task 1 was throttled").new_throttles, 1);
}
