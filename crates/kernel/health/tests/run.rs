// @relation(SPH-SUP-030, SPH-SUP-032, SPH-SUP-033, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the health task loop against a scripted task interface and a real record cell.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_cell::Cell;
use hs_sophron_health::{
    CODE_BAD_REQUEST, CODE_DONE, CODE_NO_POLICY, Entry, HealthRecord, Policies, RECORD_WORDS, run,
};
use hs_sophron_task::{Request, Sys, Syscall, SyscallReturn, TaskId, TaskIndex};
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};

const FAULTING: TaskIndex = TaskIndex(1);
const RECORDING: TaskIndex = TaskIndex(2);
const UNLISTED: TaskIndex = TaskIndex(3);

/// One report: the time, the sender, the health word and the payload length.
#[derive(Clone, Copy)]
struct Report {
    at_us: u64,
    sender: TaskId,
    word: u16,
    len: u16,
}

/// A system call that the health task made, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Reply(TaskId, u16),
    ReportFault(TaskIndex),
}

#[derive(Default)]
struct Record {
    reports: Vec<Report>,
    now_us: u64,
    calls: Vec<Call>,
}

struct Script {
    record: RefCell<Record>,
}

impl Sys for Script {
    fn syscall(&self, call: Syscall, _outbox: &[u8], _inbox: &mut [u8]) -> SyscallReturn {
        let mut record = self.record.borrow_mut();
        match call {
            Syscall::Recv {
                mask,
                accept_requests,
            } => {
                assert_eq!(mask, 0, "the health task waits for no notification");
                assert!(accept_requests);
                assert!(!record.reports.is_empty(), "script complete");
                let report = record.reports.remove(0);
                record.now_us = report.at_us;
                SyscallReturn::Request(Request {
                    sender: report.sender,
                    op: report.word,
                    len: report.len,
                })
            }
            Syscall::Now => SyscallReturn::Now(record.now_us),
            Syscall::Reply { to, code, len } => {
                assert_eq!(len, 0, "a reply holds no payload");
                record.calls.push(Call::Reply(to, code));
                SyscallReturn::Done
            }
            Syscall::ReportFault { task } => {
                record.calls.push(Call::ReportFault(task));
                SyscallReturn::Done
            }
            other => panic!("unexpected call {other:?}"),
        }
    }

    fn log(&self, _label: &'static str, _value: i64) {}
}

fn report(at_us: u64, index: TaskIndex, generation: u16, word: u16) -> Report {
    Report {
        at_us,
        sender: TaskId { index, generation },
        word,
        len: 0,
    }
}

/// Runs the loop on the script, and gives the calls and the last record in the cell.
fn run_script(reports: Vec<Report>) -> (Vec<Call>, HealthRecord) {
    let script = Script {
        record: RefCell::new(Record {
            reports,
            ..Record::default()
        }),
    };
    let cell: Cell<HealthRecord, RECORD_WORDS> = Cell::new();
    let policies = Policies::from_declarations(1 << 1, 1 << 2);
    let ended = catch_unwind(AssertUnwindSafe(|| {
        run(&script, &policies, &mut cell.writer())
    }));
    assert!(ended.is_err(), "the loop ends only when the script panics");
    let (published, _) = cell.reader().read().expect("the record is published");
    (script.record.take().calls, published)
}

/// @relation(SPH-SUP-030, SPH-SUP-033, scope=function, role=Verifies)
#[test]
fn the_health_task_publishes_the_empty_record_before_the_first_report() {
    let (calls, record) = run_script(Vec::new());
    assert!(calls.is_empty());
    assert_eq!(record, HealthRecord::EMPTY);
}

/// @relation(SPH-SUP-030, SPH-SUP-032, SPH-SUP-033, scope=function, role=Verifies)
#[test]
fn each_report_has_a_reply_and_a_failure_of_policy_fault_is_reported_after_it() {
    let (calls, record) = run_script(vec![
        report(100, FAULTING, 0, 0),
        report(200, RECORDING, 4, 5),
        report(300, FAULTING, 0, 0x21),
    ]);
    let faulting = TaskId {
        index: FAULTING,
        generation: 0,
    };
    let recording = TaskId {
        index: RECORDING,
        generation: 4,
    };
    assert_eq!(
        calls,
        [
            Call::Reply(faulting, CODE_DONE),
            Call::Reply(recording, CODE_DONE),
            Call::Reply(faulting, CODE_DONE),
            Call::ReportFault(FAULTING),
        ],
        "the reply comes first, so the reporter is not stopped in a send"
    );
    assert_eq!(
        record.entry(FAULTING),
        Entry {
            word: 0x21,
            generation: 0,
            time_us: 300,
            failures: 1,
            reported: true,
        }
    );
    assert_eq!(
        record.entry(RECORDING),
        Entry {
            word: 5,
            generation: 4,
            time_us: 200,
            failures: 1,
            reported: true,
        }
    );
}

/// @relation(SPH-SUP-030, scope=function, role=Verifies)
#[test]
fn a_task_with_no_policy_and_a_request_with_a_payload_change_nothing() {
    let mut with_payload = report(200, RECORDING, 0, 3);
    with_payload.len = 4;
    let (calls, record) = run_script(vec![report(100, UNLISTED, 0, 3), with_payload]);
    assert_eq!(
        calls,
        [
            Call::Reply(
                TaskId {
                    index: UNLISTED,
                    generation: 0
                },
                CODE_NO_POLICY
            ),
            Call::Reply(
                TaskId {
                    index: RECORDING,
                    generation: 0
                },
                CODE_BAD_REQUEST
            ),
        ]
    );
    assert_eq!(record, HealthRecord::EMPTY);
}
