// @relation(SPH-DBG-060, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the record of the status block.
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use super::*;

const IDLE_OUTCOME: Outcome = Outcome {
    run: None,
    result: None,
    transfer: None,
    alarm_us: None,
    masked_irqs: 0,
    reset: 0,
    safe_state: false,
};

/// A snapshot in which each task of `mask` can run and no task waits or faulted.
const fn runnable(mask: hs_sophron_task::TaskMask) -> Snapshot {
    Snapshot {
        runnable: mask,
        receiving: 0,
        sending: 0,
        throttled: 0,
        faults: FaultRecord::CLEAR,
    }
}

const NONE: Snapshot = runnable(0);

fn runs(task: u8) -> Outcome {
    Outcome {
        run: Some(TaskIndex(task)),
        ..IDLE_OUTCOME
    }
}

fn event(time_us: u64, kind: EventKind) -> Event {
    Event { time_us, kind }
}

fn state_of_task(status: &Status, task: usize) -> State {
    State::from_word(status.tasks[task].state).expect("a state word")
}

/// @relation(SPH-DBG-060, scope=function, role=Verifies)
#[test]
fn the_first_record_marks_the_block_and_counts_the_activation() {
    let mut status = Status::EMPTY;
    status.record(
        &event(100, EventKind::Boot { device_id: None }),
        &runs(2),
        &runnable(0b100),
    );
    assert_eq!(status.magic, MAGIC);
    assert_eq!(status.sequence, 1);
    assert_eq!(status.running, 2);
    assert_eq!(status.tasks[2].activations, 1);
    assert_eq!(status.time_us(), 100);
    match state_of_task(&status, 2) {
        State::Ready => {}
        other @ (State::Unknown
        | State::Receiving
        | State::Sending
        | State::Stopped
        | State::Throttled) => panic!("the task that runs is {other:?}"),
    }
}

/// @relation(SPH-DBG-060, scope=function, role=Verifies)
#[test]
fn the_time_between_two_events_goes_to_the_task_that_ran() {
    let mut status = Status::EMPTY;
    status.record(
        &event(100, EventKind::Boot { device_id: None }),
        &runs(1),
        &NONE,
    );
    status.record(&event(350, EventKind::Alarm), &runs(3), &NONE);
    status.record(&event(400, EventKind::Alarm), &IDLE_OUTCOME, &NONE);
    assert_eq!(status.tasks[1].run_us(), 250);
    assert_eq!(status.tasks[3].run_us(), 50);
    assert_eq!(status.running, u32::MAX, "the idle context runs");
}

/// @relation(SPH-DBG-060, scope=function, role=Verifies)
#[test]
fn the_state_of_each_task_is_the_wait_state_of_the_kernel() {
    let mut status = Status::EMPTY;
    let mut snapshot = runnable(0b0001);
    snapshot.receiving = 0b0010;
    snapshot.sending = 0b0100;
    snapshot.faults.faults[3] = Some(FaultKind::Panic);
    status.record(
        &event(0, EventKind::Boot { device_id: None }),
        &runs(0),
        &snapshot,
    );
    let expected = [
        State::Ready,
        State::Receiving,
        State::Sending,
        State::Stopped,
        State::Unknown,
    ];
    for (task, wanted) in expected.iter().enumerate() {
        let found = state_of_task(&status, task);
        let same = match found {
            State::Unknown
            | State::Ready
            | State::Receiving
            | State::Sending
            | State::Stopped
            | State::Throttled => found == *wanted,
        };
        assert!(same, "task {task} is {found:?}, not {wanted:?}");
    }
}

/// @relation(SPH-DBG-060, scope=function, role=Verifies)
#[test]
fn a_throttle_counts_one_time_until_the_task_leaves_it() {
    let mut status = Status::EMPTY;
    let mut throttled = runnable(0b10);
    throttled.throttled = 0b10;
    status.record(
        &event(0, EventKind::Boot { device_id: None }),
        &runs(0),
        &runnable(0b10),
    );
    status.record(&event(10, EventKind::Alarm), &runs(0), &throttled);
    status.record(&event(20, EventKind::Alarm), &runs(0), &throttled);
    assert_eq!(status.tasks[1].throttles, 1);
    match state_of_task(&status, 1) {
        State::Throttled => {}
        other @ (State::Unknown
        | State::Ready
        | State::Receiving
        | State::Sending
        | State::Stopped) => panic!("a throttled task is {other:?}"),
    }
    status.record(&event(30, EventKind::Alarm), &runs(0), &runnable(0b10));
    status.record(&event(40, EventKind::Alarm), &runs(0), &throttled);
    assert_eq!(
        status.tasks[1].throttles, 2,
        "a new period budget counts again"
    );
}

/// @relation(SPH-DBG-060, scope=function, role=Verifies)
#[test]
fn a_task_that_stays_selected_is_not_activated_again() {
    let mut status = Status::EMPTY;
    status.record(
        &event(0, EventKind::Boot { device_id: None }),
        &runs(4),
        &NONE,
    );
    status.record(&event(10, EventKind::Alarm), &runs(4), &NONE);
    assert_eq!(status.tasks[4].activations, 1);
}

/// @relation(SPH-DBG-060, scope=function, role=Verifies)
#[test]
fn a_fault_counts_one_time_until_the_task_restarts() {
    let mut status = Status::EMPTY;
    status.record(
        &event(0, EventKind::Boot { device_id: None }),
        &runs(5),
        &NONE,
    );
    let mut faulted = NONE;
    faulted.faults.faults[5] = Some(FaultKind::BudgetOverrun);
    status.record(&event(20_100, EventKind::Alarm), &runs(0), &faulted);
    status.record(&event(20_200, EventKind::Alarm), &runs(0), &faulted);
    let overruns = status.tasks[5].faults[fault_index(FaultKind::BudgetOverrun)];
    assert_eq!(overruns, 1, "a stopped task counts its fault one time");
    assert_eq!(
        status.tasks[5].last_fault,
        u32::try_from(fault_index(FaultKind::BudgetOverrun) + 1).expect("small")
    );
    let restart = Outcome {
        reset: TaskIndex(5).bit(),
        ..runs(0)
    };
    status.record(
        &event(20_300, EventKind::Alarm),
        &restart,
        &runnable(0b10_0000),
    );
    assert_eq!(status.tasks[5].restarts, 1);
    match state_of_task(&status, 5) {
        State::Ready => {}
        other @ (State::Unknown
        | State::Receiving
        | State::Sending
        | State::Stopped
        | State::Throttled) => panic!("a restarted task is {other:?}"),
    }
    status.record(&event(30_000, EventKind::Alarm), &runs(0), &faulted);
    assert_eq!(
        status.tasks[5].faults[fault_index(FaultKind::BudgetOverrun)],
        2,
        "a fault after the restart counts again"
    );
}

/// @relation(SPH-DBG-060, scope=function, role=Verifies)
#[test]
fn each_interrupt_has_its_own_count() {
    let mut status = Status::EMPTY;
    for irq in [10, 11, 10, 10] {
        status.record(
            &event(0, EventKind::Interrupt { irq }),
            &IDLE_OUTCOME,
            &NONE,
        );
    }
    assert_eq!(status.irqs[0], [10, 3]);
    assert_eq!(status.irqs[1], [11, 1]);
    assert_eq!(status.irqs[2], [0, 0]);
}

/// @relation(SPH-DBG-060, scope=function, role=Verifies)
#[test]
fn each_fault_kind_has_its_own_index() {
    let kinds = [
        FaultKind::MemoryAccess,
        FaultKind::IllegalInstruction,
        FaultKind::Panic,
        FaultKind::BudgetOverrun,
        FaultKind::SyscallViolation,
        FaultKind::Reported,
    ];
    let mut seen = [false; FAULT_KINDS];
    for kind in kinds {
        let index = match kind {
            FaultKind::MemoryAccess
            | FaultKind::IllegalInstruction
            | FaultKind::Panic
            | FaultKind::BudgetOverrun
            | FaultKind::SyscallViolation
            | FaultKind::Reported => fault_index(kind),
        };
        assert!(index < FAULT_KINDS, "{kind:?}");
        assert!(!seen[index], "{kind:?} shares an index");
        seen[index] = true;
    }
}

/// @relation(SPH-DBG-060, scope=function, role=Verifies)
#[test]
fn the_words_of_a_block_give_the_same_block() {
    let mut status = Status::EMPTY;
    status.record(
        &event(7, EventKind::Boot { device_id: None }),
        &runs(3),
        &runnable(0b1000),
    );
    // The last task of the task capacity fills the last field of the block.
    let last = MAX_TASKS - 1;
    let last_index = u8::try_from(last).expect("a task index of the capacity is a byte");
    let mut faulted = NONE;
    faulted.faults.faults[last] = Some(FaultKind::SyscallViolation);
    faulted.throttled = 1 << (last - 1);
    status.record(
        &event(9, EventKind::Interrupt { irq: 40 }),
        &runs(last_index),
        &faulted,
    );
    status.tasks[last].run_us_high = 0xA5A5_0001;
    let words = status.to_words();
    assert_eq!(Status::from_words(&words), status);
    assert_eq!(words[0], MAGIC);
    assert_eq!(
        words[words.len() - 1],
        status.stopped[last],
        "the last word is the last field"
    );
}

/// @relation(SPH-DBG-061, scope=function, role=Verifies)
#[test]
fn the_block_is_a_whole_number_of_words() {
    assert_eq!(size_of::<Status>(), crate::STATUS_WORDS * 4);
}
