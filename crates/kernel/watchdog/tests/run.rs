// @relation(SPH-STK-047, SPH-SUP-021, SPH-SUP-022, SPH-SUP-024, SPH-SUP-025, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the watchdog task loop against a scripted task interface and a model of a hardware
//! watchdog.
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
    MAX_TASKS, Request, Sys, Syscall, SyscallReturn, TaskId, TaskIndex, TaskStatus, Timer,
};
use hs_sophron_watchdog::{Service, Watch, Watchdog, run};
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

const TIMER_BIT: u32 = 1 << 0;
const CHECK_IN_BIT: u32 = 1 << 1;
const SAFETY: TaskIndex = TaskIndex(1);
const QM: TaskIndex = TaskIndex(2);

const SERVICE: Service = Service {
    period_us: 100_000,
    timeout_us: 500_000,
    earliest_us: 20_000,
};

/// What one receive of the watchdog task gives, and at which time.
#[derive(Clone, Copy)]
enum Wake {
    /// The timer, at this time.
    Timer(u64),
    /// A check-in request of a task, at this time.
    CheckIn(u64, TaskIndex),
}

impl Wake {
    fn at_us(self) -> u64 {
        match self {
            Wake::Timer(at_us) | Wake::CheckIn(at_us, _) => at_us,
        }
    }
}

#[derive(Default)]
struct Record {
    wakes: Vec<Wake>,
    now_us: u64,
    replies: Vec<TaskIndex>,
    reports: Vec<(u64, TaskIndex)>,
    deadlines: Vec<u64>,
}

#[derive(Clone)]
struct Script {
    record: Rc<RefCell<Record>>,
}

impl Sys for Script {
    fn syscall(&self, call: Syscall, _outbox: &[u8], _inbox: &mut [u8]) -> SyscallReturn {
        let mut record = self.record.borrow_mut();
        match call {
            Syscall::Recv { mask, .. } => {
                assert!(!record.wakes.is_empty(), "script complete");
                let wake = record.wakes.remove(0);
                record.now_us = wake.at_us();
                match wake {
                    Wake::Timer(_) => SyscallReturn::Notified(TIMER_BIT & mask),
                    Wake::CheckIn(_, task) => SyscallReturn::Request(Request {
                        sender: TaskId {
                            index: task,
                            generation: 0,
                        },
                        op: 0,
                        len: 0,
                    }),
                }
            }
            Syscall::Now => SyscallReturn::Now(record.now_us),
            Syscall::Reply { to, .. } => {
                record.replies.push(to.index);
                SyscallReturn::Done
            }
            Syscall::ReportFault { task } => {
                let now_us = record.now_us;
                record.reports.push((now_us, task));
                SyscallReturn::Done
            }
            Syscall::TaskState { .. } => SyscallReturn::TaskState(TaskStatus {
                stopped: false,
                generation: 0,
            }),
            Syscall::SetTimer { deadline_us, bits } => {
                assert_eq!(bits, TIMER_BIT);
                record.deadlines.push(deadline_us);
                SyscallReturn::Done
            }
            other => panic!("unexpected call {other:?}"),
        }
    }

    fn log(&self, _label: &'static str, _value: i64) {}
}

/// A hardware watchdog that records each arm and the time of each service.
struct Model {
    record: Rc<RefCell<Record>>,
    armed: Vec<(u32, u32)>,
    services: Rc<RefCell<Vec<u64>>>,
}

impl Watchdog for Model {
    fn arm(&mut self, timeout_us: u32, earliest_us: u32) {
        self.armed.push((timeout_us, earliest_us));
    }

    fn service(&mut self) {
        let now_us = self.record.borrow().now_us;
        self.services.borrow_mut().push(now_us);
    }
}

/// Task 1, a safety task, and task 2, a QM task, each have a window of 0.1 s to 0.3 s.
fn watch() -> Watch {
    let mut min_ds = [0u16; MAX_TASKS];
    let mut max_ds = [0u16; MAX_TASKS];
    (min_ds[1], max_ds[1]) = (1, 3);
    (min_ds[2], max_ds[2]) = (1, 3);
    Watch::from_declarations(&min_ds, &max_ds, 0b011, TaskIndex(0), CHECK_IN_BIT)
}

/// Runs the loop on the script, and gives the record and the services of the hardware watchdog.
fn run_script(wakes: Vec<Wake>) -> (Record, Vec<(u32, u32)>, Vec<u64>) {
    let record = Rc::new(RefCell::new(Record {
        wakes,
        ..Record::default()
    }));
    let script = Script {
        record: record.clone(),
    };
    let services = Rc::new(RefCell::new(Vec::new()));
    let mut model = Model {
        record: record.clone(),
        armed: Vec::new(),
        services: services.clone(),
    };
    let timer = Timer::from_start_code(script.clone(), TIMER_BIT);
    let ended = catch_unwind(AssertUnwindSafe(|| {
        run(&script, timer, &watch(), &mut model, SERVICE)
    }));
    assert!(ended.is_err(), "the loop ends only when the script panics");
    let armed = model.armed.clone();
    drop(model);
    let services = services.take();
    (record.take(), armed, services)
}

/// Both tasks check in every 0.2 s, and the timer comes at each service period.
fn healthy_until(end_us: u64) -> Vec<Wake> {
    let mut wakes = Vec::new();
    let mut at_us = 100_000;
    while at_us <= end_us {
        if at_us % 200_000 == 0 {
            wakes.push(Wake::CheckIn(at_us, SAFETY));
            wakes.push(Wake::CheckIn(at_us, QM));
        }
        wakes.push(Wake::Timer(at_us));
        at_us += 100_000;
    }
    wakes
}

/// @relation(SPH-SUP-021, SPH-SUP-024, SPH-SUP-025, scope=function, role=Verifies)
#[test]
fn healthy_tasks_keep_the_hardware_watchdog_serviced() {
    let (record, armed, services) = run_script(healthy_until(1_000_000));
    assert_eq!(armed, [(500_000, 20_000)], "armed one time, first");
    assert!(record.reports.is_empty(), "{:?}", record.reports);
    assert_eq!(record.replies.len(), 10, "each check-in has a reply");
    assert_eq!(services.len(), 10);
    for pair in services.windows(2) {
        let gap = pair[1] - pair[0];
        assert!(
            gap >= u64::from(SERVICE.earliest_us) && gap < u64::from(SERVICE.timeout_us),
            "{gap} µs between two services"
        );
    }
}

/// @relation(SPH-SUP-022, SPH-SUP-024, scope=function, role=Verifies)
#[test]
fn a_late_safety_task_is_reported_and_stops_the_service() {
    let mut wakes = healthy_until(400_000);
    for at_us in [500_000, 600_000, 700_000, 800_000] {
        wakes.push(Wake::CheckIn(at_us, QM));
        wakes.push(Wake::Timer(at_us));
    }
    let (record, _, services) = run_script(wakes);
    assert_eq!(record.reports, [(700_000, SAFETY)], "late at 0.4 s + 0.3 s");
    assert!(
        services.iter().all(|at_us| *at_us < 700_000),
        "no service after the report: {services:?}"
    );
}

/// @relation(SPH-SUP-022, SPH-SUP-024, scope=function, role=Verifies)
#[test]
fn a_late_qm_task_is_reported_and_the_service_goes_on() {
    let mut wakes = healthy_until(400_000);
    for at_us in [500_000, 600_000, 700_000, 800_000, 900_000] {
        if at_us % 200_000 == 0 {
            wakes.push(Wake::CheckIn(at_us, SAFETY));
        }
        wakes.push(Wake::Timer(at_us));
    }
    let (record, _, services) = run_script(wakes);
    assert_eq!(record.reports, [(700_000, QM)]);
    assert!(services.contains(&900_000), "{services:?}");
}

/// @relation(SPH-SUP-022, scope=function, role=Verifies)
#[test]
fn an_early_check_in_is_reported() {
    let wakes = vec![
        Wake::CheckIn(100_000, QM),
        Wake::CheckIn(150_000, QM),
        Wake::Timer(200_000),
    ];
    let (record, _, _) = run_script(wakes);
    assert_eq!(record.reports, [(150_000, QM)], "0.05 s is before 0.1 s");
    assert_eq!(
        record.replies,
        [QM, QM],
        "an early check-in has a reply too"
    );
}

/// @relation(SPH-SUP-024, scope=function, role=Verifies)
#[test]
fn the_timer_wakes_the_task_when_a_window_closes() {
    let wakes = vec![Wake::CheckIn(50_000, SAFETY), Wake::Timer(100_000)];
    let (record, _, _) = run_script(wakes);
    assert_eq!(record.deadlines[0], 100_000, "the first service");
    assert_eq!(
        record.deadlines[1], 100_000,
        "the service comes before the window closes at 0.35 s"
    );
    assert_eq!(record.deadlines[2], 200_000);
}
