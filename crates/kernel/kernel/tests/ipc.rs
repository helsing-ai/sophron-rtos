// @relation(SPH-KRN-040, SPH-KRN-041, SPH-KRN-042, SPH-STK-031, SPH-STK-013, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of request and reply.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

mod support;

use hs_sophron_kernel::Transfer;
use hs_sophron_task::{MAX_PAYLOAD, Request, Syscall, SyscallReturn, TaskId};
use support::{FAULT_BIT, Harness, notified, qm, safety, send, task};

const MAX: u16 = MAX_PAYLOAD as u16;

/// Server (safety, priority 1), client (QM, priority 2), with the supervisor at priority 0.
fn server_and_client() -> Harness {
    Harness::boot(&[safety(0), safety(1), qm(2).sends(0b10)], &[])
}

fn request_of(outcome_result: Option<SyscallReturn>) -> Request {
    let Some(SyscallReturn::Request(request)) = outcome_result else {
        panic!("request expected, got {outcome_result:?}");
    };
    request
}

/// Runs the client until it sends a request of 3 bytes with a reply capacity of 8 bytes to the
/// waiting server, and gives the request.
fn send_three_bytes(harness: &mut Harness) -> (Request, Option<Transfer>) {
    harness.run_until(2);
    let outcome = harness.call(send(1, 7, 3, 8));
    assert_eq!(
        outcome.run,
        Some(task(1)),
        "the waiting server takes the request"
    );
    (request_of(outcome.result), outcome.transfer)
}

/// @relation(SPH-KRN-002, SPH-KRN-024, SPH-KRN-040, scope=function, role=Verifies)
#[test]
fn request_transfers_the_payload_to_the_server() {
    let mut harness = server_and_client();
    let (request, transfer) = send_three_bytes(&mut harness);
    assert_eq!(request.op, 7);
    assert_eq!(request.len, 3);
    assert_eq!(
        request.sender,
        TaskId {
            index: task(2),
            generation: 0
        }
    );
    assert_eq!(
        transfer,
        Some(Transfer {
            from: task(2),
            to: task(1),
            len: 3
        }),
        "the request payload goes from the client outbox to the server inbox"
    );
}

/// @relation(SPH-KRN-002, SPH-KRN-041, scope=function, role=Verifies)
#[test]
fn reply_transfers_the_payload_to_the_client() {
    let mut harness = server_and_client();
    let (request, _) = send_three_bytes(&mut harness);
    let outcome = harness.call(Syscall::Reply {
        to: request.sender,
        code: 5,
        len: 1,
    });
    assert_eq!(outcome.run, Some(task(1)), "the server keeps the processor");
    assert_eq!(outcome.result, Some(SyscallReturn::Done));
    assert_eq!(
        outcome.transfer,
        Some(Transfer {
            from: task(1),
            to: task(2),
            len: 1
        }),
        "the reply goes from the server outbox to the client inbox"
    );
    let outcome = harness.block();
    assert_eq!(outcome.run, Some(task(2)));
    assert_eq!(
        outcome.transfer, None,
        "an event without a copy gives no transfer"
    );
    assert_eq!(
        outcome.result,
        Some(SyscallReturn::Reply { code: 5, len: 1 })
    );
}

/// @relation(SPH-KRN-041, scope=function, role=Verifies)
#[test]
fn reply_is_cut_to_the_reply_capacity_of_the_sender() {
    let mut harness = server_and_client();
    harness.run_until(2);
    let request = request_of(harness.call(send(1, 0, 0, 2)).result);
    let outcome = harness.call(Syscall::Reply {
        to: request.sender,
        code: 1,
        len: 10,
    });
    assert_eq!(outcome.transfer.map(|transfer| transfer.len), Some(2));
    harness.block();
    assert_eq!(
        harness.last.result,
        Some(SyscallReturn::Reply { code: 1, len: 2 })
    );
}

/// @relation(SPH-KRN-024, SPH-KRN-040, scope=function, role=Verifies)
#[test]
fn request_waits_until_the_server_receives() {
    let mut harness = Harness::boot(&[safety(0), safety(1), qm(2).sends(0b10)], &[]);
    harness.block();
    harness.call(Syscall::Recv {
        mask: 1,
        accept_requests: false,
    });
    assert_eq!(harness.running(), Some(2));
    let outcome = harness.call(send(1, 1, 0, 0));
    assert_eq!(outcome.run, None, "the server does not accept requests yet");
}

/// @relation(SPH-KRN-024, scope=function, role=Verifies)
#[test]
fn highest_priority_sender_is_served_first() {
    let mut harness = Harness::boot(
        &[
            safety(0).posts(0b10),
            safety(1),
            qm(2).sends(0b10),
            qm(3).sends(0b10),
        ],
        &[],
    );
    harness.call(Syscall::SetTimer {
        deadline_us: 100,
        bits: 1,
    });
    harness.call(Syscall::Recv {
        mask: 1,
        accept_requests: false,
    });
    harness.call(Syscall::Recv {
        mask: 1,
        accept_requests: false,
    });
    assert_eq!(harness.running(), Some(2));
    harness.call(send(1, 3, 0, 0));
    assert_eq!(harness.running(), Some(3));
    harness.call(send(1, 4, 0, 0));
    assert_eq!(harness.running(), None);
    harness.event(100, hs_sophron_kernel::EventKind::Alarm);
    harness.call(Syscall::Post {
        to: task(1),
        bits: 1,
    });
    harness.call(Syscall::Recv {
        mask: 1,
        accept_requests: false,
    });
    assert_eq!(harness.running(), Some(1));
    assert_eq!(harness.last.result, notified(1));
    let outcome = harness.call(Syscall::Recv {
        mask: 0,
        accept_requests: true,
    });
    assert_eq!(
        request_of(outcome.result).op,
        3,
        "priority 2 before priority 3"
    );
    let _ = FAULT_BIT;
}

/// @relation(SPH-KRN-041, scope=function, role=Verifies)
#[test]
fn reply_to_a_task_that_does_not_wait_is_discarded() {
    let mut harness = server_and_client();
    harness.block();
    let outcome = harness.call(Syscall::Reply {
        to: TaskId {
            index: task(2),
            generation: 0,
        },
        code: 0,
        len: 0,
    });
    assert_eq!(outcome.result, Some(SyscallReturn::ReplyDiscarded));
    assert_eq!(outcome.transfer, None, "a discarded reply copies nothing");
}

/// @relation(SPH-KRN-040, SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn oversized_payload_faults_the_sender() {
    let mut harness = server_and_client();
    harness.run_until(2);
    harness.call(send(1, 0, MAX + 1, 0));
    assert_eq!(harness.running(), Some(0));
    assert_eq!(harness.last.result, notified(FAULT_BIT));
}

/// @relation(SPH-KRN-040, SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn oversized_reply_capacity_faults_the_sender() {
    let mut harness = server_and_client();
    harness.run_until(2);
    harness.call(send(1, 0, 0, MAX + 1));
    assert_eq!(harness.running(), Some(0));
    assert_eq!(harness.last.result, notified(FAULT_BIT));
}

/// @relation(SPH-KRN-041, SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn oversized_reply_faults_the_replier() {
    let mut harness = Harness::boot(&[safety(0), qm(1), qm(2).sends(0b10)], &[]);
    harness.run_until(2);
    let request = request_of(harness.call(send(1, 0, 0, MAX)).result);
    harness.call(Syscall::Reply {
        to: request.sender,
        code: 0,
        len: MAX + 1,
    });
    assert_eq!(harness.running(), Some(0));
    assert_eq!(harness.last.result, notified(FAULT_BIT));
}

/// @relation(SPH-KRN-040, scope=function, role=Verifies)
#[test]
fn payload_at_the_limit_is_accepted() {
    let mut harness = server_and_client();
    harness.run_until(2);
    let outcome = harness.call(send(1, 0, MAX, MAX));
    assert_eq!(request_of(outcome.result).len, MAX);
    assert_eq!(outcome.transfer.map(|transfer| transfer.len), Some(MAX));
}

/// @relation(SPH-KRN-042, scope=function, role=Verifies)
#[test]
fn server_fault_releases_its_client() {
    let mut harness = Harness::boot(&[safety(0), qm(1), qm(2).sends(0b10)], &[]);
    harness.block();
    harness.call(Syscall::Recv {
        mask: 0,
        accept_requests: true,
    });
    harness.call(send(1, 0, 0, 0));
    assert_eq!(harness.running(), Some(1));
    harness.fault(hs_sophron_task::FaultKind::Panic);
    assert_eq!(
        harness.running(),
        Some(0),
        "the supervisor gets the report first"
    );
    harness.block();
    assert_eq!(harness.running(), Some(2));
    assert_eq!(harness.last.result, Some(SyscallReturn::ReceiverFailed));
}

/// @relation(SPH-KRN-040, scope=function, role=Verifies)
#[test]
fn send_to_a_stopped_server_returns_at_once() {
    let mut harness = Harness::boot(&[safety(0), qm(1), qm(2).sends(0b10)], &[]);
    harness.block();
    harness.fault(hs_sophron_task::FaultKind::Panic);
    harness.block();
    assert_eq!(harness.running(), Some(2));
    let outcome = harness.call(send(1, 0, 0, 0));
    assert_eq!(outcome.result, Some(SyscallReturn::ReceiverFailed));
}

/// @relation(SPH-KRN-040, SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn send_without_permission_faults_the_sender() {
    let mut harness = Harness::boot(&[safety(0), qm(1), qm(2)], &[]);
    harness.run_until(2);
    harness.call(send(1, 0, 0, 0));
    assert_eq!(harness.running(), Some(0));
    assert_eq!(harness.last.result, notified(FAULT_BIT));
}
