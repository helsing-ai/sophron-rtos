// @relation(SPH-STK-012, SPH-STK-021, SPH-STK-022, SPH-STK-031, SPH-STK-032, SPH-STK-033, SPH-TGT-011, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The tasks of the demonstration system. They use only the task interface and their handles, so
//! they build for the host port and for a target (SPH-STK-040).

use crate::declarations::{
    ClientHandles, HogHandles, MonitorHandles, SensorHandles, SupervisorHandles, ids,
};
use core::sync::atomic::{AtomicBool, Ordering};
use hs_sophron_cell::RingRead;
use hs_sophron_supervisor::Policy;
use hs_sophron_task::{Received, SendOutcome, Start, Sys, Task, Timer};

const OP_READ: u16 = 1;

static SAFETY_FAULT: AtomicBool = AtomicBool::new(false);

/// Sets whether the monitor faults on purpose.
pub fn configure(safety_fault: bool) {
    SAFETY_FAULT.store(safety_fault, Ordering::SeqCst);
}

/// The supervisor: the restart policy of the manifest.
pub struct Supervisor;

impl Task for Supervisor {
    type Handles = SupervisorHandles;

    fn run<S: Sys>(sys: &S, _start: Start, timer: Timer<S>, _handles: SupervisorHandles) {
        let policy = Policy::from_declarations(
            ids::FAULT_BITS,
            ids::TASK_COUNT,
            &ids::RESTART_TIMES,
            &ids::RESTART_WINDOWS_S,
        );
        hs_sophron_supervisor::run(sys, timer, &policy);
    }
}

/// The sensor: a 1 ms loop that publishes a reading and a sample, and serves read requests.
pub struct Sensor;

impl Task for Sensor {
    type Handles = SensorHandles;

    fn run<S: Sys>(sys: &S, start: Start, timer: Timer<S>, handles: SensorHandles) {
        run_sensor(sys, start, timer, handles)
    }
}

/// The body of [`Sensor`].
fn run_sensor<S: Sys>(sys: &S, _start: Start, mut timer: Timer<S>, mut handles: SensorHandles) {
    let mut deadline = sys.now_us();
    let mut count: u64 = 0;
    loop {
        deadline += 1_000;
        timer.arm(deadline);
        loop {
            let received = sys.recv(timer.bit(), true);
            if let Received::Request(request) = received {
                sys.reply(request.sender, 0, &count.to_le_bytes());
                continue;
            }
            break;
        }
        let now = sys.now_us();
        sys.log(
            "sensor_late_us",
            i64::try_from(now.saturating_sub(deadline)).unwrap_or(i64::MAX),
        );
        count += 1;
        handles.reading_writer.publish(&count);
        handles
            .samples_writer
            .push(&u32::try_from(count % 1_000).unwrap_or(0));
    }
}

/// The monitor: a 5 ms safety loop that checks the sensor reading is fresh.
pub struct Monitor;

impl Task for Monitor {
    type Handles = MonitorHandles;

    fn run<S: Sys>(sys: &S, _start: Start, mut timer: Timer<S>, handles: MonitorHandles) {
        let start = sys.now_us();
        let mut deadline = start;
        let mut last_count = 0u32;
        loop {
            deadline += 5_000;
            timer.arm(deadline);
            sys.recv(timer.bit(), false);
            let Some((_, count)) = handles.reading_reader.read() else {
                sys.log("monitor_no_reading", 0);
                continue;
            };
            let advanced = count.wrapping_sub(last_count);
            sys.log("monitor_advance", i64::from(advanced));
            last_count = count;
            let fault_now = SAFETY_FAULT.load(Ordering::SeqCst) && sys.now_us() - start > 500_000;
            if fault_now {
                panic!("monitor: deliberate safety fault");
            }
        }
    }
}

/// The client: a QM task that reads the ring, asks the sensor for a value, and handles an
/// interrupt from the injector.
pub struct Client;

impl Task for Client {
    type Handles = ClientHandles;

    fn run<S: Sys>(sys: &S, _start: Start, mut timer: Timer<S>, mut handles: ClientHandles) {
        let mut deadline = sys.now_us();
        sys.unmask_irq(ids::IRQ_5);
        loop {
            deadline += 10_000;
            timer.arm(deadline);
            let received = sys.recv(timer.bit() | ids::IRQ_5_BIT, false);
            if received == Received::Notified(ids::IRQ_5_BIT) {
                sys.log("client_irq", 5);
                sys.unmask_irq(ids::IRQ_5);
                continue;
            }
            let mut drained = 0i64;
            while let RingRead::Value(_) = handles.samples_reader.read() {
                drained += 1;
            }
            sys.log("client_samples", drained);
            sys.log(
                "client_lost",
                i64::try_from(handles.samples_reader.lost()).unwrap_or(i64::MAX),
            );
            let mut reply = [0u8; 8];
            let outcome = sys.send(ids::SENSOR, OP_READ, &[], &mut reply);
            if let SendOutcome::Replied { .. } = outcome {
                sys.log(
                    "client_reply",
                    i64::try_from(u64::from_le_bytes(reply)).unwrap_or(-1),
                );
            }
            let _ = handles.reading_reader.read();
        }
    }
}

/// The hog: a QM task that computes past its 10 ms budget on every fourth activation.
pub struct Hog;

impl Task for Hog {
    type Handles = HogHandles;

    fn run<S: Sys>(sys: &S, _start: Start, mut timer: Timer<S>, _handles: HogHandles) {
        let mut activation: u32 = 0;
        let mut deadline = sys.now_us();
        loop {
            deadline += 20_000;
            timer.arm(deadline);
            sys.recv(timer.bit(), false);
            activation += 1;
            let work_us: u64 = if activation.is_multiple_of(4) {
                50_000
            } else {
                2_000
            };
            sys.log("hog_work_us", i64::try_from(work_us).unwrap_or(0));
            spin_for(sys, work_us);
        }
    }
}

/// Computes for `work_us` microseconds. The task reads the time between steps, so the kernel
/// can stop it at a system call or by an alarm when it passes its budget.
fn spin_for<S: Sys>(sys: &S, work_us: u64) {
    let start = sys.now_us();
    while sys.now_us().saturating_sub(start) < work_us {
        core::hint::spin_loop();
    }
}
