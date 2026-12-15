// @relation(SPH-SUP-020, SPH-SUP-022, SPH-SUP-023, SPH-SUP-024, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the window rules of the watchdog task.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_task::{MAX_TASKS, TaskIndex, TaskStatus};
use hs_sophron_watchdog::{Verdict, Watch, Watching, check_in, tick};

const SUPERVISOR: TaskIndex = TaskIndex(0);
const SAFETY: TaskIndex = TaskIndex(1);
const QM: TaskIndex = TaskIndex(2);
const UNWATCHED: TaskIndex = TaskIndex(3);

/// Task 1, a safety task, has a window of 0.2 s to 0.5 s; task 2, a QM task, of 0 s to 1 s.
fn watch() -> Watch {
    let mut min_ds = [0u16; MAX_TASKS];
    let mut max_ds = [0u16; MAX_TASKS];
    (min_ds[1], max_ds[1]) = (2, 5);
    (min_ds[2], max_ds[2]) = (0, 10);
    Watch::from_declarations(&min_ds, &max_ds, 0b011, SUPERVISOR, 1 << 1)
}

fn running(generation: u16) -> TaskStatus {
    TaskStatus {
        stopped: false,
        generation,
    }
}

fn all_running() -> [TaskStatus; MAX_TASKS] {
    [running(0); MAX_TASKS]
}

/// The state after task 1 and task 2 check in at `at_us`.
fn checked_in(at_us: u64) -> Watching {
    let (state, _) = check_in(&watch(), &Watching::START, SAFETY, 0, at_us);
    let (state, _) = check_in(&watch(), &state, QM, 0, at_us);
    state
}

/// @relation(SPH-SUP-020, scope=function, role=Verifies)
#[test]
fn a_window_is_tenths_of_a_second_from_the_declarations() {
    let watch = watch();
    let window = watch.windows[1].expect("task 1 is watched");
    assert_eq!((window.min_us, window.max_us), (200_000, 500_000));
    assert_eq!(watch.windows[UNWATCHED.as_usize()], None, "a maximum of 0");
}

/// @relation(SPH-SUP-020, scope=function, role=Verifies)
#[test]
fn a_check_in_inside_the_window_starts_a_new_window() {
    let state = checked_in(1_000_000);
    for at_us in [1_200_000, 1_500_000 - 1] {
        let (next, verdict) = check_in(&watch(), &state, SAFETY, 0, at_us);
        assert_eq!(verdict, Verdict::Accepted, "{at_us}");
        assert_eq!(next.anchors[1].since_us, Some(at_us));
        assert!(!next.failed);
    }
}

/// @relation(SPH-SUP-020, SPH-SUP-022, scope=function, role=Verifies)
#[test]
fn an_early_check_in_is_a_fault() {
    let state = checked_in(1_000_000);
    let (next, verdict) = check_in(&watch(), &state, QM, 0, 1_000_001);
    assert_eq!(verdict, Verdict::Accepted, "a minimum of 0 opens at once");
    assert!(!next.failed);
    let (next, verdict) = check_in(&watch(), &state, SAFETY, 0, 1_199_999);
    assert_eq!(verdict, Verdict::Early);
    assert!(next.failed, "a safety task stops the service");
}

/// @relation(SPH-SUP-020, scope=function, role=Verifies)
#[test]
fn the_first_check_in_and_an_unwatched_task_are_accepted() {
    let (state, verdict) = check_in(&watch(), &Watching::START, SAFETY, 0, 10);
    assert_eq!(
        verdict,
        Verdict::Accepted,
        "the first check-in starts the window"
    );
    assert_eq!(state.anchors[1].since_us, Some(10));
    let (same, verdict) = check_in(&watch(), &state, UNWATCHED, 0, 11);
    assert_eq!(verdict, Verdict::Unwatched);
    assert_eq!(same, state);
}

/// @relation(SPH-SUP-022, SPH-SUP-024, scope=function, role=Verifies)
#[test]
fn a_task_that_misses_its_window_is_late() {
    let state = checked_in(1_000_000);
    let inside = tick(&watch(), &state, &all_running(), 1_499_999);
    assert_eq!(inside.late, 0);
    assert_eq!(
        inside.next_us,
        Some(1_500_000),
        "the safety window closes first"
    );
    let closed = tick(&watch(), &state, &all_running(), 1_500_000);
    assert_eq!(closed.late, SAFETY.bit());
    assert!(closed.state.failed, "a late safety task stops the service");
    assert_eq!(
        closed.next_us,
        Some(2_000_000),
        "the QM window is still open"
    );
    let qm = tick(&watch(), &inside.state, &all_running(), 2_000_000);
    assert_eq!(qm.late & QM.bit(), QM.bit());
}

/// @relation(SPH-SUP-024, scope=function, role=Verifies)
#[test]
fn a_late_qm_task_does_not_stop_the_service() {
    let (state, _) = check_in(&watch(), &Watching::START, QM, 0, 0);
    let late = tick(&watch(), &state, &all_running(), 1_000_000);
    assert_eq!(late.late, QM.bit());
    assert!(!late.state.failed, "the supervisor restarts it");
    assert_eq!(late.state.anchors[2].since_us, None, "reported one time");
    let again = tick(&watch(), &late.state, &all_running(), 1_000_001);
    assert_eq!(again.late, 0, "no second report");
}

/// @relation(SPH-SUP-023, scope=function, role=Verifies)
#[test]
fn a_stopped_task_has_no_window_until_it_restarts() {
    let state = checked_in(0);
    let mut statuses = all_running();
    statuses[2] = TaskStatus {
        stopped: true,
        generation: 0,
    };
    let stopped = tick(&watch(), &state, &statuses, 5_000_000);
    assert_eq!(stopped.late & QM.bit(), 0, "a stopped task is not late");
    statuses[2] = running(1);
    let restarted = tick(&watch(), &stopped.state, &statuses, 6_000_000);
    assert_eq!(restarted.late & QM.bit(), 0);
    assert_eq!(
        restarted.state.anchors[2].since_us,
        Some(6_000_000),
        "the first window of the new generation starts"
    );
    let late = tick(&watch(), &restarted.state, &statuses, 7_000_000);
    assert_eq!(
        late.late & QM.bit(),
        QM.bit(),
        "and closes after its maximum"
    );
}

/// @relation(SPH-SUP-020, SPH-SUP-023, scope=function, role=Verifies)
#[test]
fn a_check_in_of_a_new_generation_starts_the_first_window() {
    let state = checked_in(1_000_000);
    let (next, verdict) = check_in(&watch(), &state, SAFETY, 1, 1_000_001);
    assert_eq!(verdict, Verdict::Accepted, "not early: the task restarted");
    assert_eq!(next.anchors[1].generation, 1);
}

/// @relation(SPH-SUP-024, scope=function, role=Verifies)
#[test]
fn a_failed_state_stays_failed() {
    let state = checked_in(0);
    let failed = tick(&watch(), &state, &all_running(), 500_000).state;
    assert!(failed.failed);
    let (after, _) = check_in(&watch(), &failed, SAFETY, 0, 600_000);
    assert!(after.failed, "a later check-in does not clear it");
    assert!(tick(&watch(), &after, &all_running(), 700_000).state.failed);
}
