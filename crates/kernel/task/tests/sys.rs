// @relation(SPH-PORT-003, SPH-PORT-004, SPH-PORT-005, SPH-PORT-013, SPH-PORT-014, SPH-PORT-015, SPH-PORT-017, SPH-KRN-080, SPH-KRN-081, SPH-PORT-055, SPH-PORT-079, SPH-SHIM-060, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the provided task-interface methods against a scripted port.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_task::{
    Deadlines, DeviceId, FAULT_PARTS, FaultKind, FaultRecord, Incoming, MAX_PAYLOAD, MAX_TASKS,
    Payload, Received, ReplyOutcome, Request, SendOutcome, Start, StepResult, Sys, Syscall,
    SyscallReturn, Task, TaskId, TaskIndex, TaskStatus, Timer, microseconds_of,
};
use std::cell::RefCell;

/// What the scripted port saw.
#[derive(Default)]
struct Record {
    calls: Vec<Syscall>,
    outboxes: Vec<Vec<u8>>,
    inbox_lens: Vec<usize>,
    results: Vec<(SyscallReturn, Vec<u8>)>,
    logs: Vec<(&'static str, i64)>,
}

/// A port that records each call and its outbox, writes scripted bytes into the inbox as a shim
/// transfer does, and returns scripted results. A port needs no exclusive access (SPH-PORT-015), so
/// the record is behind a `RefCell` of the test.
#[derive(Default)]
struct Scripted {
    record: RefCell<Record>,
}

impl Scripted {
    fn new(results: &[SyscallReturn]) -> Self {
        Scripted::with_bytes(&results.iter().map(|r| (*r, &[][..])).collect::<Vec<_>>())
    }

    fn with_bytes(results: &[(SyscallReturn, &[u8])]) -> Self {
        let mut results: Vec<_> = results.iter().map(|(r, b)| (*r, b.to_vec())).collect();
        results.reverse();
        Scripted {
            record: RefCell::new(Record {
                results,
                ..Record::default()
            }),
        }
    }

    fn calls(&self) -> Vec<Syscall> {
        self.record.borrow().calls.clone()
    }
}

impl Sys for Scripted {
    fn syscall(&self, call: Syscall, outbox: &[u8], inbox: &mut [u8]) -> SyscallReturn {
        let mut record = self.record.borrow_mut();
        record.calls.push(call);
        record.outboxes.push(outbox.to_vec());
        record.inbox_lens.push(inbox.len());
        if call == Syscall::Panic {
            panic!("task faulted");
        }
        let (result, bytes) = record
            .results
            .pop()
            .expect("a scripted result for each call");
        inbox[..bytes.len()].copy_from_slice(&bytes);
        result
    }

    fn log(&self, label: &'static str, value: i64) {
        self.record.borrow_mut().logs.push((label, value));
    }
}

impl Sys for &Scripted {
    fn syscall(&self, call: Syscall, outbox: &[u8], inbox: &mut [u8]) -> SyscallReturn {
        (**self).syscall(call, outbox, inbox)
    }

    fn log(&self, label: &'static str, value: i64) {
        (**self).log(label, value);
    }
}

const PEER: TaskIndex = TaskIndex(3);
const STATUS: TaskStatus = TaskStatus {
    stopped: true,
    generation: 7,
};

/// @relation(SPH-PORT-003, scope=function, role=Verifies)
#[test]
fn recv_returns_notifications_and_requests() {
    let request = Request {
        sender: TaskId {
            index: PEER,
            generation: 2,
        },
        op: 9,
        len: 2,
    };
    let sys = Scripted::with_bytes(&[
        (SyscallReturn::Notified(0b100), &[]),
        (SyscallReturn::Request(request), &[1, 2]),
    ]);
    assert_eq!(sys.recv(0b111, false), Received::Notified(0b100));
    assert_eq!(
        sys.recv(0b111, true),
        Received::Request(Incoming {
            sender: request.sender,
            op: 9,
            payload: Payload::from_slice(&[1, 2]),
        })
    );
    assert_eq!(
        sys.record.borrow().inbox_lens[1],
        MAX_PAYLOAD,
        "a request inbox holds the largest payload"
    );
    assert_eq!(
        sys.calls(),
        [
            Syscall::Recv {
                mask: 0b111,
                accept_requests: false
            },
            Syscall::Recv {
                mask: 0b111,
                accept_requests: true
            }
        ]
    );
}

/// @relation(SPH-PORT-003, SPH-KRN-040, scope=function, role=Verifies)
#[test]
fn send_gives_the_payload_and_the_reply_capacity() {
    let sys = Scripted::with_bytes(&[(SyscallReturn::Reply { code: 4, len: 2 }, &[7, 8])]);
    let mut buffer = [0u8; 2];
    let outcome = sys.send(PEER, 1, &[5, 6], &mut buffer);
    assert_eq!(outcome, SendOutcome::Replied { code: 4, len: 2 });
    assert_eq!(buffer, [7, 8]);
    assert_eq!(
        sys.calls(),
        [Syscall::Send {
            to: PEER,
            op: 1,
            len: 2,
            reply_capacity: 2
        }]
    );
    assert_eq!(sys.record.borrow().outboxes, [vec![5, 6]]);
}

/// @relation(SPH-KRN-040, scope=function, role=Verifies)
#[test]
fn send_limits_the_reply_capacity_to_the_largest_payload() {
    let sys = Scripted::new(&[SyscallReturn::Reply { code: 0, len: 0 }]);
    let mut buffer = [0u8; MAX_PAYLOAD + 10];
    let _ = sys.send(PEER, 1, &[], &mut buffer);
    let Syscall::Send { reply_capacity, .. } = sys.calls()[0] else {
        panic!("a send");
    };
    assert_eq!(usize::from(reply_capacity), MAX_PAYLOAD);
}

/// @relation(SPH-PORT-003, scope=function, role=Verifies)
#[test]
fn send_reports_a_failed_receiver() {
    let sys = Scripted::new(&[SyscallReturn::ReceiverFailed]);
    assert_eq!(sys.send(PEER, 1, &[], &mut []), SendOutcome::ReceiverFailed);
}

/// @relation(SPH-PORT-003, scope=function, role=Verifies)
#[test]
fn reply_reports_delivery_and_discard() {
    let to = TaskId {
        index: PEER,
        generation: 0,
    };
    let sys = Scripted::new(&[SyscallReturn::Done, SyscallReturn::ReplyDiscarded]);
    assert_eq!(sys.reply(to, 3, &[1, 2, 3]), ReplyOutcome::Delivered);
    assert_eq!(sys.reply(to, 0, &[]), ReplyOutcome::Discarded);
    assert_eq!(
        sys.calls()[0],
        Syscall::Reply {
            to,
            code: 3,
            len: 3
        }
    );
    assert_eq!(sys.record.borrow().outboxes[0], [1, 2, 3]);
}

/// @relation(SPH-PORT-003, scope=function, role=Verifies)
#[test]
fn simple_calls_pass_their_arguments() {
    let sys = Scripted::new(&[
        SyscallReturn::Done,
        SyscallReturn::Done,
        SyscallReturn::Done,
        SyscallReturn::Now(42),
        SyscallReturn::Done,
        SyscallReturn::TaskState(STATUS),
    ]);
    sys.post(PEER, 1);
    sys.unmask_irq(5);
    sys.restart(PEER);
    assert_eq!(sys.now_us(), 42);
    sys.report_fault(PEER);
    assert_eq!(sys.task_state(PEER), STATUS);
    assert_eq!(
        sys.calls(),
        [
            Syscall::Post { to: PEER, bits: 1 },
            Syscall::UnmaskIrq { irq: 5 },
            Syscall::Restart { task: PEER },
            Syscall::Now,
            Syscall::ReportFault { task: PEER },
            Syscall::TaskState { task: PEER },
        ]
    );
}

/// @relation(SPH-PORT-079, scope=function, role=Verifies)
#[test]
fn device_id_returns_the_id_or_none() {
    let id = DeviceId::new([0x1234_5678, 0x9ABC_DEF0, 0, 0], 64).expect("a 64-bit ID");
    let sys = Scripted::new(&[
        SyscallReturn::DeviceId(Some(id)),
        SyscallReturn::DeviceId(None),
    ]);
    assert_eq!(sys.device_id(), Some(id));
    assert_eq!(sys.device_id(), None);
    assert_eq!(sys.calls(), [Syscall::DeviceId, Syscall::DeviceId]);
}

/// @relation(SPH-PORT-079, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "task faulted")]
fn device_id_with_another_result_faults_the_task() {
    let sys = Scripted::new(&[SyscallReturn::Done]);
    let _ = sys.device_id();
}

/// @relation(SPH-PORT-003, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "task faulted")]
fn mismatched_result_faults_the_task() {
    let sys = Scripted::new(&[SyscallReturn::Done]);
    let _ = sys.now_us();
}

/// @relation(SPH-PORT-005, scope=function, role=Verifies)
#[test]
fn log_passes_label_and_value() {
    let sys = Scripted::new(&[]);
    sys.log("late_us", -3);
    assert_eq!(sys.record.borrow().logs, [("late_us", -3)]);
    assert!(sys.calls().is_empty());
}

/// @relation(SPH-KRN-005, scope=function, role=Verifies)
#[test]
fn payload_keeps_the_length_of_an_oversized_slice() {
    let at_limit = Payload::from_slice(&[1; MAX_PAYLOAD]);
    assert_eq!(at_limit.as_slice().map(<[u8]>::len), Some(MAX_PAYLOAD));
    let oversized = Payload::from_slice(&[1; MAX_PAYLOAD + 1]);
    assert_eq!(usize::from(oversized.len), MAX_PAYLOAD + 1);
    assert_eq!(oversized.as_slice(), None);
}

/// @relation(SPH-KRN-041, scope=function, role=Verifies)
#[test]
fn task_bit_is_zero_outside_the_mask() {
    let last = u8::try_from(MAX_TASKS - 1).unwrap();
    assert_eq!(TaskIndex(0).bit(), 1);
    assert_eq!(TaskIndex(last).bit(), 1 << last);
    assert_eq!(TaskIndex(last + 1).bit(), 0);
}

/// @relation(SPH-PORT-013, scope=function, role=Verifies)
#[test]
fn delay_arms_the_timer_waits_and_disarms_it() {
    let sys = Scripted::new(&[
        SyscallReturn::Now(1_000),
        SyscallReturn::Done,
        SyscallReturn::Notified(0b1000),
        SyscallReturn::Now(1_250),
        SyscallReturn::Done,
    ]);
    let mut timer = Timer::from_start_code(&sys, 0b1000);
    timer.delay_us(250);
    assert_eq!(
        sys.calls(),
        [
            Syscall::Now,
            Syscall::SetTimer {
                deadline_us: 1_250,
                bits: 0b1000
            },
            Syscall::Recv {
                mask: 0b1000,
                accept_requests: false
            },
            Syscall::Now,
            Syscall::ClearTimer,
        ]
    );
}

/// @relation(SPH-PORT-013, scope=function, role=Verifies)
#[test]
fn delay_does_not_end_on_an_early_notification() {
    let sys = Scripted::new(&[
        SyscallReturn::Now(0),
        SyscallReturn::Done,
        SyscallReturn::Notified(0b1),
        SyscallReturn::Now(10),
        SyscallReturn::Notified(0b1),
        SyscallReturn::Now(100),
        SyscallReturn::Done,
    ]);
    let mut timer = Timer::from_start_code(&sys, 0b1);
    timer.delay_us(100);
    let receives = sys
        .calls()
        .iter()
        .filter(|call| matches!(call, Syscall::Recv { .. }))
        .count();
    assert_eq!(
        receives, 2,
        "the first notification came before the deadline"
    );
    assert_eq!(sys.calls().last(), Some(&Syscall::ClearTimer));
}

/// @relation(SPH-PORT-014, scope=function, role=Verifies)
#[test]
fn the_timer_handle_arms_and_disarms_with_its_own_bit() {
    let sys = Scripted::new(&[SyscallReturn::Done, SyscallReturn::Done]);
    let mut timer = Timer::from_start_code(&sys, 0b100);
    assert_eq!(timer.bit(), 0b100);
    timer.arm(1000);
    timer.disarm();
    assert_eq!(
        sys.calls(),
        [
            Syscall::SetTimer {
                deadline_us: 1000,
                bits: 0b100
            },
            Syscall::ClearTimer
        ]
    );
}

/// @relation(SPH-PORT-013, scope=function, role=Verifies)
#[test]
fn a_part_of_a_microsecond_rounds_up() {
    assert_eq!(microseconds_of(0), 0);
    assert_eq!(microseconds_of(1), 1);
    assert_eq!(microseconds_of(1000), 1);
    assert_eq!(microseconds_of(1001), 2);
    assert_eq!(microseconds_of(u32::MAX), 4_294_968);
}

/// @relation(SPH-PORT-015, scope=function, role=Verifies)
#[test]
fn two_users_share_the_task_interface() {
    let sys = Scripted::new(&[SyscallReturn::Done, SyscallReturn::Now(5)]);
    let first = &sys;
    let second = &sys;
    first.post(PEER, 1);
    assert_eq!(second.now_us(), 5);
    assert_eq!(
        sys.calls(),
        [Syscall::Post { to: PEER, bits: 1 }, Syscall::Now]
    );
}

/// @relation(SPH-PORT-017, scope=function, role=Verifies)
#[test]
fn the_start_kind_survives_its_word() {
    for start in [Start::Boot, Start::Restart] {
        match start {
            Start::Boot => assert_eq!(start.word(), 0),
            Start::Restart => assert_eq!(start.word(), 1),
        }
        assert_eq!(Start::of_word(start.word()), start);
    }
    assert_eq!(
        Start::of_word(7),
        Start::Boot,
        "a corrupt word is the first start"
    );
}

/// Gives the timer calls of a run: the deadline of each arm, and `None` for each disarm.
fn timer_calls(sys: &Scripted) -> Vec<Option<u64>> {
    let mut found = Vec::new();
    for call in sys.calls() {
        match call {
            Syscall::SetTimer { deadline_us, .. } => found.push(Some(deadline_us)),
            Syscall::ClearTimer => found.push(None),
            _ => {}
        }
    }
    found
}

/// @relation(SPH-PORT-055, scope=function, role=Verifies)
#[test]
fn the_deadline_set_arms_the_timer_for_the_earliest_deadline() {
    let sys = Scripted::new(&[SyscallReturn::Done; 4]);
    let mut timer = Timer::from_start_code(&sys, 0b10);
    let mut deadlines: Deadlines<3> = Deadlines::new();
    deadlines.set(&mut timer, 0, 5_000);
    deadlines.set(&mut timer, 1, 2_000);
    deadlines.set(&mut timer, 2, 9_000);
    deadlines.clear(&mut timer, 1);
    assert_eq!(
        timer_calls(&sys),
        [Some(5_000), Some(2_000), Some(2_000), Some(5_000)],
        "each change arms the earliest deadline that is left"
    );
    assert!(deadlines.is_set(0) && !deadlines.is_set(1) && deadlines.is_set(2));
}

/// @relation(SPH-PORT-055, scope=function, role=Verifies)
#[test]
fn the_deadline_set_gives_each_reached_deadline_and_arms_the_next() {
    let sys = Scripted::new(&[SyscallReturn::Done; 5]);
    let mut timer = Timer::from_start_code(&sys, 0b10);
    let mut deadlines: Deadlines<3> = Deadlines::new();
    deadlines.set(&mut timer, 0, 1_000);
    deadlines.set(&mut timer, 1, 1_000);
    deadlines.set(&mut timer, 2, 3_000);
    assert_eq!(
        deadlines.expired(&mut timer, 1_200),
        0b011,
        "two deadlines at one time"
    );
    assert_eq!(deadlines.earliest(), Some(3_000));
    assert_eq!(
        deadlines.expired(&mut timer, 3_000),
        0b100,
        "a deadline equal to now is reached"
    );
    assert_eq!(
        timer_calls(&sys),
        [Some(1_000), Some(1_000), Some(1_000), Some(3_000), None],
        "the last expiry leaves no deadline, so the timer is disarmed"
    );
}

/// @relation(SPH-PORT-055, scope=function, role=Verifies)
#[test]
fn an_index_outside_the_set_changes_no_deadline() {
    let sys = Scripted::new(&[SyscallReturn::Done; 2]);
    let mut timer = Timer::from_start_code(&sys, 0b10);
    let mut deadlines: Deadlines<2> = Deadlines::new();
    deadlines.set(&mut timer, 7, 1_000);
    assert_eq!(deadlines.earliest(), None);
    assert!(!deadlines.is_set(7));
    deadlines.clear(&mut timer, 9);
    assert_eq!(timer_calls(&sys), [None, None]);
}

/// The handles of the test task: the value that it logs.
struct EchoHandles {
    value: i64,
}

/// A task that logs its start kind, its timer bit and its handle once, then returns.
struct Echo;

impl Task for Echo {
    type Handles = EchoHandles;

    fn run<S: Sys>(sys: &S, start: Start, timer: Timer<S>, handles: EchoHandles) {
        sys.log("start", i64::from(start.word()));
        sys.log("timer_bit", i64::from(timer.bit()));
        sys.log("handle", handles.value);
    }
}

/// Calls the entry of a task through the task trait, as the start code does.
fn start_task<T: Task, S: Sys + Clone>(sys: &S, start: Start, handles: T::Handles) {
    T::run(
        sys,
        start,
        Timer::from_start_code(sys.clone(), 1 << 2),
        handles,
    );
}

/// @relation(SPH-PORT-093, scope=function, role=Verifies)
#[test]
fn the_task_trait_gives_the_entry_its_arguments() {
    let port = Scripted::new(&[]);
    start_task::<Echo, _>(&&port, Start::Restart, EchoHandles { value: 42 });
    assert_eq!(
        port.record.borrow().logs,
        [("start", 1), ("timer_bit", 4), ("handle", 42)]
    );
}

/// @relation(SPH-SHIM-060, scope=function, role=Verifies)
#[test]
fn self_test_gives_the_step_result() {
    let step = StepResult {
        step: 2,
        passed: false,
    };
    let sys = Scripted::new(&[SyscallReturn::SelfTest(step)]);
    assert_eq!(sys.self_test(), step);
    assert_eq!(sys.calls(), [Syscall::SelfTest]);
}

/// The fault query reads one part for each 32 tasks of the task capacity, and joins them into the
/// record (SPH-KRN-064, SPH-KRN-087).
/// @relation(SPH-KRN-064, SPH-KRN-087, scope=function, role=Verifies)
#[test]
fn faults_reads_each_part_of_the_record() {
    let mut record = FaultRecord::CLEAR;
    record.faults[MAX_TASKS - 1] = Some(FaultKind::Panic);
    record.faults[1] = Some(FaultKind::MemoryAccess);
    let parts: Vec<_> = (0..FAULT_PARTS)
        .map(|part| SyscallReturn::Faults(record.part(part)))
        .collect();
    let sys = Scripted::new(&parts);
    assert_eq!(sys.faults(), record);
    let expected: Vec<_> = (0..FAULT_PARTS)
        .map(|part| Syscall::Faults { part })
        .collect();
    assert_eq!(sys.calls(), expected);
}
