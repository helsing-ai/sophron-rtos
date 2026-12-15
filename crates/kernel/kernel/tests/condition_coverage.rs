// @relation(SPH-KRN-004, SPH-KRN-041, SPH-KRN-064, SPH-KRN-088, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests that change one condition of a kernel decision at a time: the capacities and the task
//! count of the image table, the part of a fault query, and the identity of a reply.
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

use hs_sophron_kernel::{Config, ConfigError, Event, EventKind, HaltReason, Kernel, Outcome};
use hs_sophron_table::{INTERRUPT_CAPACITY_OFFSET, TASK_CAPACITY_OFFSET};
use hs_sophron_task::{
    FAULT_PART_TASKS, FAULT_PARTS, FaultKind, FaultPart, INTERRUPT_CAPACITY, MAX_TASKS, Syscall,
    SyscallReturn, TASK_CAPACITY, TaskId,
};
use support::{Harness, qm, safety, send, table, task};

/// A table with one capacity byte changed to `value`.
fn with_byte(offset: usize, value: u8) -> Vec<u8> {
    let mut bytes = table(&[safety(0), qm(1)], &[]);
    bytes[offset] = value;
    bytes
}

/// Each capacity that the table states is compared on its own: a table that differs in only one of
/// them is refused (SPH-KRN-088).
/// @relation(SPH-KRN-004, SPH-KRN-088, scope=function, role=Verifies)
#[test]
fn a_table_that_differs_in_one_capacity_is_refused() {
    let tasks = with_byte(TASK_CAPACITY_OFFSET, TASK_CAPACITY.wrapping_mul(2));
    assert_eq!(decode(&tasks), Err(ConfigError::Capacity));
    let interrupts = with_byte(
        INTERRUPT_CAPACITY_OFFSET,
        INTERRUPT_CAPACITY.wrapping_mul(2),
    );
    assert_eq!(decode(&interrupts), Err(ConfigError::Capacity));
    let mut kernel: Kernel = Kernel::INITIAL;
    kernel.load(&tasks);
    assert_eq!(
        kernel.halt_reason(),
        Some(HaltReason::Config(ConfigError::Capacity)),
        "the kernel core refuses to boot"
    );
    assert!(decode(&with_byte(TASK_CAPACITY_OFFSET, TASK_CAPACITY)).is_ok());
}

/// The rule of the task count is checked again on a configuration value: a value with more tasks
/// than the capacity is refused, as one with no task is (SPH-KRN-004).
/// @relation(SPH-KRN-004, scope=function, role=Verifies)
#[test]
fn a_configuration_value_with_too_many_tasks_is_refused() {
    let mut config = Config::<MAX_TASKS>::EMPTY;
    config.decode(&table(&[safety(0)], &[])).expect("one task");
    let mut over = config;
    over.task_count = u8::try_from(MAX_TASKS + 1).unwrap();
    assert_eq!(over.validate(), Err(ConfigError::TaskCount));
    let mut none = config;
    none.task_count = 0;
    assert_eq!(none.validate(), Err(ConfigError::TaskCount));
    assert_eq!(config.validate(), Ok(()));
}

/// Decodes `bytes` into an empty configuration of the default capacity.
fn decode(bytes: &[u8]) -> Result<(), ConfigError> {
    let mut config = Config::<MAX_TASKS>::EMPTY;
    config.decode(bytes)
}

/// Gives the kernel core `kind` at `time_us`.
fn step<const N: usize>(kernel: &mut Kernel<N>, time_us: u64, kind: EventKind) -> Outcome {
    kernel.step(Event { time_us, kind })
}

/// Boots a kernel with room for `N` task states, lets the supervisor wait, faults task 1, and gives
/// part `part` of the fault record.
fn fault_part_after_a_panic<const N: usize>(part: u8) -> FaultPart {
    let bytes = table(&[safety(0), qm(1)], &[]);
    let mut kernel = Kernel::<N>::INITIAL;
    kernel.load(&bytes);
    step(&mut kernel, 0, EventKind::Boot { device_id: None });
    let recv = Syscall::Recv {
        mask: u32::MAX,
        accept_requests: true,
    };
    step(
        &mut kernel,
        1,
        EventKind::Syscall {
            task: task(0),
            call: recv,
        },
    );
    let panic = EventKind::Fault {
        task: task(1),
        kind: FaultKind::Panic,
    };
    step(&mut kernel, 2, panic);
    let query = Syscall::Faults { part };
    let outcome = step(
        &mut kernel,
        3,
        EventKind::Syscall {
            task: task(0),
            call: query,
        },
    );
    match outcome.result {
        Some(SyscallReturn::Faults(found)) => found,
        other => panic!("fault record expected, got {other:?}"),
    }
}

/// A part of the fault record holds the tasks from 32 times the part number, and no task past the
/// end of the part, also when the kernel holds more task states than one part (SPH-KRN-064).
/// @relation(SPH-KRN-064, scope=function, role=Verifies)
#[test]
fn a_fault_part_holds_no_task_past_its_end() {
    let part = fault_part_after_a_panic::<{ FAULT_PART_TASKS + 2 }>(0);
    assert_eq!(part.kinds[1], Some(FaultKind::Panic));
    assert!(part.kinds[2..].iter().all(Option::is_none));
}

/// The last part of the fault record holds task 1 only when it is part 0: a task below the first
/// task of a part is not in it (SPH-KRN-064). At the default task capacity the last part is part 0;
/// at a larger capacity it starts past task 1.
/// @relation(SPH-KRN-064, scope=function, role=Verifies)
#[test]
fn a_fault_part_holds_no_task_below_its_first_task() {
    let last = FAULT_PARTS - 1;
    let part = fault_part_after_a_panic::<MAX_TASKS>(last);
    let expected = match last {
        0 => Some(FaultKind::Panic),
        _ => None,
    };
    assert_eq!(part.kinds[1], expected, "part {last}");
}

/// A reply names the generation of the sender. A reply to the sender of an earlier generation is
/// discarded while the sender of the current generation waits for the caller (SPH-KRN-041).
/// @relation(SPH-KRN-041, scope=function, role=Verifies)
#[test]
fn a_reply_to_another_generation_of_a_waiting_sender_is_discarded() {
    let mut harness = Harness::boot(&[safety(0), safety(1), qm(2).sends(0b10)], &[]);
    harness.run_until(2);
    let outcome = harness.call(send(1, 7, 3, 8));
    let Some(SyscallReturn::Request(request)) = outcome.result else {
        panic!("request expected, got {outcome:?}");
    };
    let outcome = harness.call(Syscall::Reply {
        to: TaskId {
            index: request.sender.index,
            generation: request.sender.generation.wrapping_add(1),
        },
        code: 0,
        len: 1,
    });
    assert_eq!(outcome.result, Some(SyscallReturn::ReplyDiscarded));
    assert_eq!(outcome.transfer, None, "a discarded reply copies nothing");
    let outcome = harness.call(Syscall::Reply {
        to: request.sender,
        code: 0,
        len: 1,
    });
    assert_eq!(
        outcome.result,
        Some(SyscallReturn::Done),
        "the sender still waits for the reply of its own generation"
    );
}
