// @relation(SPH-HOST-002, SPH-HOST-004, SPH-HOST-006, SPH-HOST-007, SPH-HOST-009, SPH-STK-043, SPH-HOST-012, SPH-HOST-013, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A system on the host: build it from an image table and task entries, then run it.

use crate::clock::Clock;
use crate::log::{self, LogRecord};
use crate::shared::{Inner, Shared, deliver_pending_irqs, end_run, spawn_task, step};
pub use crate::shared::{RunEnd, TaskEntry};
use crate::trace::{TraceRecord, Tracer};
use hs_sophron_kernel::{EventKind, HaltReason, Kernel};
use hs_sophron_table::Table;
use hs_sophron_task::{DeviceId, IrqMask, MAX_PAYLOAD, MAX_TASKS, TaskIndex, irq_bit};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The smallest stack that the host gives a task thread. Host builds use more stack than the
/// target, so the stack size of the manifest is a lower bound here.
const MIN_HOST_STACK: usize = 1 << 20;

/// The interval at which a run that ends on a condition checks the condition (SPH-HOST-013).
const CONDITION_POLL: Duration = Duration::from_millis(1);

/// A system ready to run.
pub struct System {
    shared: Arc<Shared>,
    log: Receiver<LogRecord>,
}

/// A handle that raises interrupts from a thread that is not a task thread (SPH-HOST-007).
#[derive(Clone)]
pub struct SystemHandle {
    shared: Arc<Shared>,
}

/// The result of a run.
#[derive(Debug)]
pub struct RunReport {
    /// Why the run ended.
    pub end: RunEnd,
    /// The diagnostic records, in the order that the tasks wrote them.
    pub logs: Vec<LogRecord>,
    /// The scheduler trace in time order, or empty when the run recorded no trace (SPH-DBG-011).
    pub trace: Vec<TraceRecord>,
}

fn ignore_safe_state(_reason: HaltReason) {}

/// Gives the thread name of a task: its name in the image table, or its index when the name is
/// empty or not text.
fn task_name(name: Option<[u8; 16]>, index: u8) -> String {
    let bytes = name.unwrap_or_default();
    let len = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    match std::str::from_utf8(&bytes[..len]) {
        Ok(text) if !text.is_empty() => String::from(text),
        _ => format!("task-{index}"),
    }
}

impl System {
    /// Builds a system from the image table bytes and one entry function for each task.
    ///
    /// # Panics
    ///
    /// Panics when the table cannot be parsed or the number of entries is not the task count.
    pub fn new(table: &[u8], entries: Vec<TaskEntry>) -> System {
        let parsed = Table::parse(table).expect("the image table parses");
        let header = parsed.header();
        assert_eq!(
            entries.len(),
            usize::from(header.task_count),
            "one entry for each task"
        );
        let stack_bytes = (0..header.task_count)
            .map(|index| {
                let stack = parsed.task(index).map_or(0, |task| task.stack_bytes);
                usize::try_from(stack)
                    .unwrap_or(usize::MAX)
                    .max(MIN_HOST_STACK)
            })
            .collect();
        let names = (0..header.task_count)
            .map(|index| task_name(parsed.task(index).map(|task| task.name), index))
            .collect();
        let irq_numbers = (0..header.irq_count)
            .filter_map(|index| parsed.irq(index).map(|irq| irq.irq))
            .collect();
        let (log_sender, log) = log::channel();
        let mut kernel = Kernel::INITIAL;
        kernel.load(table);
        let inner = Inner {
            kernel,
            running: None,
            slots: [None; MAX_TASKS],
            epochs: [0; MAX_TASKS],
            results: [None; MAX_TASKS],
            outboxes: std::array::from_fn(|_| Vec::with_capacity(MAX_PAYLOAD)),
            inboxes: std::array::from_fn(|_| Vec::with_capacity(MAX_PAYLOAD)),
            alarm_us: None,
            masked_irqs: IrqMask::MAX,
            pending_irqs: 0,
            irq_numbers,
            ended: None,
            trace: None,
            device_id: None,
        };
        let shared = Arc::new(Shared {
            inner: Mutex::new(inner),
            changed: Condvar::new(),
            clock: Clock::start(),
            log: log_sender,
            entries,
            stack_bytes,
            names,
            safe_state_hook: ignore_safe_state,
        });
        System { shared, log }
    }

    /// Sets the function that the port calls when the kernel commands the safe state.
    pub fn on_safe_state(mut self, hook: fn(HaltReason)) -> System {
        Arc::get_mut(&mut self.shared)
            .expect("no handle exists before the run")
            .safe_state_hook = hook;
        self
    }

    /// States the device ID that the boot event carries, which each task reads with the device ID
    /// call. A system that states none gives none (SPH-HOST-012).
    pub fn with_device_id(self, id: DeviceId) -> System {
        self.shared.lock().device_id = Some(id);
        self
    }

    /// Records a scheduler trace in this run, and gives it in the run report (SPH-DBG-011).
    pub fn with_trace(self) -> System {
        self.shared.lock().trace = Some(Tracer::default());
        self
    }

    /// Gives a handle that raises interrupts.
    pub fn handle(&self) -> SystemHandle {
        SystemHandle {
            shared: Arc::clone(&self.shared),
        }
    }

    /// Runs the system until the kernel commands the safe state, a handle stops the run, or
    /// `limit` expires.
    pub fn run_for(self, limit: Duration) -> RunReport {
        let alarm_thread = self.start();
        let shared = &self.shared;
        let inner = shared.lock();
        let (mut inner, _) = shared
            .changed
            .wait_timeout_while(inner, limit, |inner| inner.ended.is_none())
            .expect("kernel lock is not poisoned");
        end_run(shared, &mut inner, RunEnd::TimeLimit);
        drop(inner);
        self.finish(alarm_thread)
    }

    /// Runs the system until `done` holds, the kernel commands the safe state, a handle stops the
    /// run, or `limit` expires (SPH-HOST-013). A run that ends because `done` holds ends as a stop
    /// request. The port calls `done` about each millisecond, and does not hold the kernel lock
    /// while it calls it. `done` shall not wait: the port can park a task while the task holds a
    /// lock, so `done` reads with an atomic or with `try_lock`, and a value that it cannot read
    /// now does not hold yet.
    pub fn run_until(self, limit: Duration, done: impl Fn() -> bool) -> RunReport {
        let alarm_thread = self.start();
        let shared = &self.shared;
        let started = Instant::now();
        loop {
            let end = if done() {
                Some(RunEnd::Stopped)
            } else if started.elapsed() >= limit {
                Some(RunEnd::TimeLimit)
            } else {
                None
            };
            let mut inner = shared.lock();
            if inner.ended.is_some() {
                break;
            }
            if let Some(end) = end {
                end_run(shared, &mut inner, end);
                break;
            }
            drop(inner);
            std::thread::sleep(CONDITION_POLL);
        }
        self.finish(alarm_thread)
    }

    /// Starts the thread of each task, gives the boot event, and starts the alarm thread.
    fn start(&self) -> JoinHandle<()> {
        let shared = &self.shared;
        let task_count = shared.entries.len();
        {
            let mut inner = shared.lock();
            // Each spawn returns when its thread is ready, so the boot event comes after each
            // thread is ready (SPH-HOST-004).
            for index in 0..task_count {
                let task = TaskIndex(u8::try_from(index).expect("at most 32 tasks"));
                spawn_task(shared, &mut inner, task, 0);
            }
            let device_id = inner.device_id;
            step(shared, &mut inner, EventKind::Boot { device_id });
        }
        spawn_alarm_thread(Arc::clone(shared))
    }

    /// Gives the report of a run that has ended, after the alarm thread ends.
    fn finish(self, alarm_thread: JoinHandle<()>) -> RunReport {
        let mut inner = self.shared.lock();
        let end = inner.ended.expect("the run has ended");
        let trace = inner
            .trace
            .take()
            .map(|tracer| tracer.records)
            .unwrap_or_default();
        drop(inner);
        alarm_thread.join().expect("the alarm thread ends");
        RunReport {
            end,
            logs: self.log.try_iter().collect(),
            trace,
        }
    }
}

impl SystemHandle {
    /// Raises an interrupt. A masked interrupt stays pending until its owner unmasks it. Gives
    /// false when the image table holds no interrupt with this number.
    pub fn raise_irq(&self, irq: u8) -> bool {
        let shared = &self.shared;
        let mut inner = shared.lock();
        let Some(index) = inner.irq_numbers.iter().position(|number| *number == irq) else {
            return false;
        };
        inner.pending_irqs |= irq_bit(index);
        deliver_pending_irqs(shared, &mut inner);
        true
    }

    /// Gives the time of the system in microseconds.
    pub fn now_us(&self) -> u64 {
        self.shared.clock.now_us()
    }

    /// Tells whether the run has ended.
    pub fn ended(&self) -> bool {
        self.shared.lock().ended.is_some()
    }

    /// Ends the run. No task executes task code after this call (SPH-HOST-009).
    pub fn stop(&self) {
        let shared = &self.shared;
        let mut inner = shared.lock();
        end_run(shared, &mut inner, RunEnd::Stopped);
    }
}

/// Delivers each alarm no earlier than its time (SPH-HOST-004).
fn spawn_alarm_thread(shared: Arc<Shared>) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name(String::from("sophron-alarm"))
        .spawn(move || {
            let mut inner = shared.lock();
            while inner.ended.is_none() {
                let Some(alarm_us) = inner.alarm_us else {
                    inner = shared
                        .changed
                        .wait(inner)
                        .expect("kernel lock is not poisoned");
                    continue;
                };
                let wait = shared.clock.until(alarm_us);
                if wait.is_zero() {
                    step(&shared, &mut inner, EventKind::Alarm);
                    continue;
                }
                inner = shared
                    .changed
                    .wait_timeout(inner, wait)
                    .expect("kernel lock is not poisoned")
                    .0;
            }
        })
        .expect("spawn the alarm thread")
}
