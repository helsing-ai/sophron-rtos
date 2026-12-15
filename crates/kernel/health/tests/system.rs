// @relation(SPH-STK-055, SPH-SUP-030, SPH-SUP-032, SPH-SUP-033, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the health task in a system on the host port with the real kernel: the record of the
//! built-in test of each task, and a failure of a task with the policy `fault` as a fault of that
//! task under the fault policy of its band.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_cell::Cell;
use hs_sophron_health::{Entry, HealthRecord, PASS, Policies, RECORD_WORDS, run};
use hs_sophron_host::{HostSys, RunEnd, System};
use hs_sophron_kernel::HaltReason;
use hs_sophron_table::{Band, GRANT_FAULT_REPORT, TableHeader, TaskEntry, encode};
use hs_sophron_task::{FaultKind, Start, Sys, TaskIndex};
use std::sync::Mutex;
use std::time::Duration;

const FAULT_BIT: u32 = 1 << 31;
const HEALTH: TaskIndex = TaskIndex(1);
const DRIVER: TaskIndex = TaskIndex(2);
const LOGGER: TaskIndex = TaskIndex(3);

/// The failure code that the driver reports after its first start, and the logger at each start.
const DRIVER_FAILURE: u16 = 5;
const LOGGER_FAILURE: u16 = 9;

/// The tests share the host port and the record cells, so they run one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

/// Takes the lock of the tests. A failed test leaves no state that the next test reads, so a
/// poisoned lock does not fail the next test, and each failure reports its own cause.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The record cell of each test. The health task is its only writer.
static QM_RECORD: Cell<HealthRecord, RECORD_WORDS> = Cell::new();
static SAFETY_RECORD: Cell<HealthRecord, RECORD_WORDS> = Cell::new();

/// The driver has the policy `fault`, the logger the policy `record`.
const QM_POLICIES: Policies = Policies::from_declarations(1 << 2, 1 << 3);

fn entry(band: Band, priority: u8, send_mask: hs_sophron_task::TaskMask, grants: u8) -> TaskEntry {
    TaskEntry {
        name: [0; 16],
        band,
        priority,
        first_region: 0,
        region_count: 0,
        restart_times: 3,
        restart_window_s: 0,
        budget_us: 50_000,
        stack_bytes: 64 * 1024,
        send_mask,
        post_mask: 0,
        period_us: 1_000_000,
        period_budget_us: 1_000_000,
        grants,
    }
}

fn table(tasks: &[TaskEntry]) -> Vec<u8> {
    let header = TableHeader {
        task_count: 0,
        irq_count: 0,
        region_count: 0,
        region_limit: 0,
        mpu_flags: 0,
        supervisor: 0,
        fault_bits: FAULT_BIT,
        debug_image: false,
        core: 0,
        task_capacity: hs_sophron_task::TASK_CAPACITY,
        interrupt_capacity: hs_sophron_task::INTERRUPT_CAPACITY,
    };
    let mut buffer = vec![0u8; 4096];
    let len = encode(&header, tasks, &[], &[], &mut buffer).expect("table encodes");
    buffer.truncate(len);
    buffer
}

fn idle(sys: &HostSys, _start: Start) {
    loop {
        sys.recv(0, false);
    }
}

/// A supervisor that restarts each faulted QM task.
fn supervisor(sys: &HostSys, _start: Start) {
    loop {
        sys.recv(FAULT_BIT, false);
        let record = sys.faults();
        for (index, fault) in record.faults.iter().enumerate() {
            if fault.is_some() {
                sys.restart(TaskIndex(u8::try_from(index).unwrap()));
            }
        }
    }
}

/// Reports `word` to the health task as an empty request, and idles.
fn report_and_idle(sys: &HostSys, word: u16) {
    let _ = sys.send(HEALTH, word, &[], &mut []);
    idle(sys, Start::Boot);
}

fn qm_health(sys: &HostSys, _start: Start) {
    run(sys, &QM_POLICIES, &mut QM_RECORD.writer());
}

/// A QM driver whose start-up test fails at boot and passes after the restart.
fn driver(sys: &HostSys, start: Start) {
    let mut word = PASS;
    if start == Start::Boot {
        word = DRIVER_FAILURE;
    }
    report_and_idle(sys, word);
}

/// A QM task whose test fails at each start.
fn logger(sys: &HostSys, _start: Start) {
    report_and_idle(sys, LOGGER_FAILURE);
}

/// @relation(SPH-STK-055, SPH-SUP-030, SPH-SUP-032, SPH-SUP-033, scope=function, role=Verifies)
#[test]
fn the_health_task_records_each_test_and_a_failure_of_policy_fault_restarts_a_qm_task() {
    let _serial = serial();
    let to_health = HEALTH.bit();
    let bytes = table(&[
        entry(Band::Safety, 0, 0, 0),
        entry(Band::Safety, 1, 0, GRANT_FAULT_REPORT),
        entry(Band::Qm, 2, to_health, 0),
        entry(Band::Qm, 3, to_health, 0),
    ]);
    let system = System::new(&bytes, vec![supervisor, qm_health, driver, logger]);
    let report = system.run_for(Duration::from_millis(500));
    assert_eq!(
        report.end,
        RunEnd::TimeLimit,
        "a QM fault does not stop the system"
    );

    let (record, _) = QM_RECORD.reader().read().expect("the record is published");
    assert_eq!(
        record.entry(DRIVER),
        Entry {
            word: PASS,
            generation: 1,
            time_us: record.entry(DRIVER).time_us,
            failures: 1,
            reported: true,
        },
        "the failure was a fault: the supervisor restarted the driver, whose test then passed"
    );
    let logger = record.entry(LOGGER);
    assert_eq!(
        (logger.word, logger.generation, logger.failures),
        (LOGGER_FAILURE, 0, 1),
        "the policy record keeps the task running"
    );
    assert!(record.entry(DRIVER).time_us > 0);
    assert_eq!(
        record.entry(TaskIndex(0)),
        Entry::NONE,
        "no report, no entry"
    );
}

fn safety_health(sys: &HostSys, _start: Start) {
    run(
        sys,
        &Policies::from_declarations(1 << 2, 0),
        &mut SAFETY_RECORD.writer(),
    );
}

fn failing_safety_task(sys: &HostSys, _start: Start) {
    report_and_idle(sys, 3);
}

/// @relation(SPH-STK-055, SPH-SUP-032, scope=function, role=Verifies)
#[test]
fn a_failure_of_a_safety_task_with_policy_fault_commands_the_safe_state() {
    let _serial = serial();
    let bytes = table(&[
        entry(Band::Safety, 0, 0, 0),
        entry(Band::Safety, 1, 0, GRANT_FAULT_REPORT),
        entry(Band::Safety, 2, HEALTH.bit(), 0),
    ]);
    let system = System::new(&bytes, vec![idle, safety_health, failing_safety_task]);
    let report = system.run_for(Duration::from_secs(5));
    assert_eq!(
        report.end,
        RunEnd::SafeState(HaltReason::SafetyFault {
            task: DRIVER,
            kind: FaultKind::Reported,
        })
    );
    let (record, _) = SAFETY_RECORD
        .reader()
        .read()
        .expect("the record is published");
    assert_eq!(record.entry(DRIVER).word, 3);
    assert_eq!(record.entry(DRIVER).failures, 1);
}
