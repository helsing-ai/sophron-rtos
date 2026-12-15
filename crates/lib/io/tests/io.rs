// @relation(SPH-PORT-031, SPH-PORT-032, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of a client that writes through a driver task, on the host port with the real kernel.
#![allow(
    clippy::unwrap_used,
    clippy::unwrap_in_result,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use embedded_io::{ErrorType, Write};
use hs_sophron_host::{HostSys, RunEnd, System};
use hs_sophron_io::{RemoteWriter, serve_writes};
use hs_sophron_table::{Band, TableHeader, TaskEntry, encode};
use hs_sophron_task::{Start, Sys, TaskIndex};
use std::sync::Mutex;
use std::time::Duration;

/// The bytes that the device of the driver task received.
static DEVICE: Mutex<Vec<u8>> = Mutex::new(Vec::new());
/// The results of the client writes.
static RESULTS: Mutex<Vec<Result<usize, ()>>> = Mutex::new(Vec::new());

const DRIVER: TaskIndex = TaskIndex(1);

/// The budget, the period budget and the period of each task, in microseconds: the limit of a run.
/// The port charges a stall of the host to the task that runs (SPH-HOST-004), so a short budget lets
/// a loaded host fault a task before it has its result. These tests do not test a budget.
const TASK_BUDGET_US: u32 = 10_000_000;

fn entry(band: Band, priority: u8, send_mask: hs_sophron_task::TaskMask) -> TaskEntry {
    TaskEntry {
        name: [0; 16],
        band,
        priority,
        first_region: 0,
        region_count: 0,
        restart_times: 0,
        restart_window_s: 0,
        budget_us: TASK_BUDGET_US,
        stack_bytes: 64 * 1024,
        send_mask,
        post_mask: 0,
        period_us: TASK_BUDGET_US,
        period_budget_us: TASK_BUDGET_US,
        grants: 0,
    }
}

fn table() -> Vec<u8> {
    let header = TableHeader {
        task_count: 0,
        irq_count: 0,
        region_count: 0,
        region_limit: 0,
        mpu_flags: 0,
        supervisor: 0,
        fault_bits: 1 << 31,
        debug_image: false,
        core: 0,
        task_capacity: hs_sophron_task::TASK_CAPACITY,
        interrupt_capacity: hs_sophron_task::INTERRUPT_CAPACITY,
    };
    let tasks = [
        entry(Band::Safety, 0, 0),
        entry(Band::Qm, 1, 0),
        entry(Band::Qm, 2, 1 << 1),
    ];
    let mut buffer = vec![0u8; 4096];
    let len = encode(&header, &tasks, &[], &[], &mut buffer).expect("table encodes");
    buffer.truncate(len);
    buffer
}

/// A device that keeps each byte.
struct Recorder;

impl ErrorType for Recorder {
    type Error = core::convert::Infallible;
}

impl Write for Recorder {
    fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
        DEVICE.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

fn supervisor(sys: &HostSys, _start: Start) {
    loop {
        sys.recv(0, false);
    }
}

fn driver(sys: &HostSys, _start: Start) {
    serve_writes(sys, &mut Recorder)
}

fn client(sys: &HostSys, _start: Start) {
    let long = [b'x'; 200];
    let results = {
        let mut writer = RemoteWriter::new(sys, DRIVER);
        let first = writer.write(b"hello, ").map_err(|_| ());
        let all = writer.write_all(b"driver\n").map(|()| 7).map_err(|_| ());
        let cut = writer.write(&long).map_err(|_| ());
        vec![first, all, cut]
    };
    *RESULTS.lock().unwrap() = results;
    loop {
        sys.recv(0, false);
    }
}

/// @relation(SPH-PORT-031, SPH-PORT-032, scope=function, role=Verifies)
#[test]
fn client_writes_reach_the_device_of_the_driver_task() {
    let system = System::new(&table(), vec![supervisor, driver, client]);
    // The run ends when the client has its results (SPH-HOST-013); the limit bounds only a run that
    // hangs.
    let report = system.run_until(Duration::from_secs(10), || {
        RESULTS.try_lock().is_ok_and(|results| !results.is_empty())
    });
    assert_eq!(report.end, RunEnd::Stopped, "the client finished");
    let results = RESULTS.lock().unwrap().clone();
    assert_eq!(
        results,
        [Ok(7), Ok(7), Ok(128)],
        "one request carries at most 128 bytes"
    );
    let device = DEVICE.lock().unwrap().clone();
    assert!(device.starts_with(b"hello, driver\n"));
    assert_eq!(device.len(), 14 + 128);
}
