// @relation(SPH-DBG-010, SPH-DBG-011, SPH-DBG-012, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the debug aids of the host port: the thread names and the scheduler trace.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_host::{HostSys, RunEnd, System, TraceKind};
use hs_sophron_kernel::EventKind;
use hs_sophron_table::{Band, TableHeader, TaskEntry, encode};
use hs_sophron_task::{FaultKind, Start, Sys, TaskIndex, Timer};
use std::sync::Mutex;
use std::time::Duration;

/// The tests share process-wide statics, so they run one at a time.
static SERIAL: Mutex<()> = Mutex::new(());
/// The thread name that each task saw.
static NAMES: Mutex<Vec<Option<String>>> = Mutex::new(Vec::new());

const FAULT_BIT: u32 = 1 << 31;

fn named(name: &str, band: Band, priority: u8, budget_us: u32) -> TaskEntry {
    let mut field = [0u8; 16];
    field[..name.len()].copy_from_slice(name.as_bytes());
    TaskEntry {
        name: field,
        band,
        priority,
        first_region: 0,
        region_count: 0,
        restart_times: 1,
        restart_window_s: 0,
        budget_us,
        stack_bytes: 64 * 1024,
        send_mask: 0,
        post_mask: 0,
        period_us: u32::max(1_000_000, budget_us),
        period_budget_us: u32::max(1_000_000, budget_us),
        grants: 0,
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

fn record_name() {
    let name = std::thread::current().name().map(str::to_owned);
    NAMES.lock().unwrap().push(name);
}

/// Reads the fault record on each fault, and restarts the worker after its first fault only.
fn supervisor(sys: &HostSys, _start: Start) {
    record_name();
    let mut restarted = false;
    loop {
        sys.recv(FAULT_BIT, false);
        let record = sys.faults();
        if record.faults[1].is_some() && !restarted {
            restarted = true;
            sys.restart(TaskIndex(1));
        }
    }
}

/// Logs, waits on a timer once, and then overruns its budget.
fn worker(sys: &HostSys, _start: Start) {
    // The timer handle, as the start code creates it, on bit 0 (SPH-PORT-013).
    let mut timer = Timer::from_start_code(sys.clone(), 1);
    record_name();
    sys.log("worker_started", 7);
    let deadline = sys.now_us() + 1_000;
    timer.arm(deadline);
    sys.recv(timer.bit(), false);
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_millis(80) {
        std::hint::spin_loop();
    }
    loop {
        sys.recv(0, false);
    }
}

fn system() -> System {
    System::new(
        &table(&[
            named("supervisor", Band::Safety, 0, 50_000),
            named("worker", Band::Qm, 1, 20_000),
        ]),
        vec![supervisor, worker],
    )
}

/// @relation(SPH-DBG-010, scope=function, role=Verifies)
#[test]
fn each_task_thread_has_the_name_of_its_task() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    NAMES.lock().unwrap().clear();
    let report = system().run_for(Duration::from_millis(150));
    assert_eq!(report.end, RunEnd::TimeLimit);
    let names = NAMES.lock().unwrap().clone();
    assert!(
        names.contains(&Some(String::from("supervisor"))),
        "{names:?}"
    );
    assert!(names.contains(&Some(String::from("worker"))), "{names:?}");
}

/// @relation(SPH-DBG-011, SPH-DBG-012, scope=function, role=Verifies)
#[test]
fn trace_records_each_step_the_fault_and_the_restart() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let report = system().with_trace().run_for(Duration::from_millis(300));
    assert_eq!(report.end, RunEnd::TimeLimit);
    let trace = &report.trace;
    assert!(
        matches!(
            trace.first().map(|record| record.kind),
            Some(TraceKind::Step {
                event: EventKind::Boot { device_id: None },
                ..
            })
        ),
        "the first record is the boot step: {:?}",
        trace.first()
    );
    let times: Vec<u64> = trace.iter().map(|record| record.time_us).collect();
    assert!(times.is_sorted(), "the records are in time order");
    let alarm_runs_worker = trace.iter().any(|record| {
        matches!(
            record.kind,
            TraceKind::Step {
                event: EventKind::Alarm,
                run: Some(TaskIndex(1))
            }
        )
    });
    assert!(alarm_runs_worker, "the timer of the worker makes it run");
    let overrun = trace.iter().position(|record| {
        record.kind
            == TraceKind::Fault {
                task: TaskIndex(1),
                kind: FaultKind::BudgetOverrun,
            }
    });
    let restart = trace
        .iter()
        .position(|record| record.kind == TraceKind::Reset { task: TaskIndex(1) });
    let (Some(overrun), Some(restart)) = (overrun, restart) else {
        panic!("the trace holds the overrun and the restart: {trace:?}");
    };
    assert!(overrun < restart, "the fault comes before the restart");
    let overruns = trace
        .iter()
        .filter(|record| matches!(record.kind, TraceKind::Fault { .. }))
        .count();
    assert_eq!(
        overruns, 2,
        "each instance of the worker overruns once: {trace:?}"
    );
    let logs = report
        .logs
        .iter()
        .filter(|record| record.label == "worker_started")
        .count();
    assert_eq!(logs, 2, "the report holds the log of each instance");
}

/// @relation(SPH-DBG-011, scope=function, role=Verifies)
#[test]
fn no_trace_is_recorded_unless_requested() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let report = system().run_for(Duration::from_millis(50));
    assert!(report.trace.is_empty());
}
