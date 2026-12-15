// @relation(SPH-PORT-016, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the `embedded-hal` delay over the timer handle, on the host port with the real kernel.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use embedded_hal::delay::DelayNs;
use hs_sophron_host::{HostSys, RunEnd, System};
use hs_sophron_safe_io::delay::TimerDelay;
use hs_sophron_table::{Band, TableHeader, TaskEntry, encode};
use hs_sophron_task::{Start, Sys, Timer};
use std::sync::Mutex;
use std::time::Duration;

static WAITED_US: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// The budget, the period budget and the period of each task, in microseconds: the limit of a run.
/// The port charges a stall of the host to the task that runs (SPH-HOST-004), so a short budget lets
/// a loaded host fault a task before it has its result. These tests do not test a budget.
const TASK_BUDGET_US: u32 = 10_000_000;

fn entry(band: Band, priority: u8) -> TaskEntry {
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
        send_mask: 0,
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
    let mut buffer = vec![0u8; 4096];
    let len = encode(
        &header,
        &[entry(Band::Safety, 0), entry(Band::Qm, 1)],
        &[],
        &[],
        &mut buffer,
    )
    .expect("table encodes");
    buffer.truncate(len);
    buffer
}

fn idle(sys: &HostSys, _start: Start) {
    loop {
        sys.recv(0, false);
    }
}

/// Waits through the `embedded-hal` trait with each unit, and records the elapsed times.
fn delaying(sys: &HostSys, _start: Start) {
    let mut timer = Timer::from_start_code(sys.clone(), 1);
    let mut waited = Vec::new();
    {
        let mut delay = TimerDelay::new(&mut timer);
        for step in 0..3 {
            let start = sys.now_us();
            if step == 0 {
                delay.delay_ns(2_000_001);
            }
            if step == 1 {
                delay.delay_us(3_000);
            }
            if step == 2 {
                delay.delay_ms(4);
            }
            waited.push(sys.now_us() - start);
        }
    }
    *WAITED_US.lock().unwrap() = waited;
    timer.delay_us(1);
    idle(sys, Start::Boot);
}

/// @relation(SPH-PORT-016, scope=function, role=Verifies)
#[test]
fn the_embedded_hal_delay_is_never_shorter_than_the_request() {
    let system = System::new(&table(), vec![idle, delaying]);
    // The run ends when the task has recorded each delay (SPH-HOST-013); the limit bounds only a run
    // that hangs.
    let report = system.run_until(Duration::from_secs(10), || {
        WAITED_US.try_lock().is_ok_and(|waited| !waited.is_empty())
    });
    assert_eq!(report.end, RunEnd::Stopped, "each delay returned");
    let waited = WAITED_US.lock().unwrap().clone();
    assert_eq!(waited.len(), 3, "each delay returned");
    assert!(waited[0] >= 2_001, "2 000 001 ns rounds up: {waited:?}");
    assert!(waited[1] >= 3_000, "{waited:?}");
    assert!(waited[2] >= 4_000, "{waited:?}");
}
