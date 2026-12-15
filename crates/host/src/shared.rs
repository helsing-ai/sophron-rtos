// @relation(SPH-HOST-002, SPH-HOST-003, SPH-HOST-004, SPH-HOST-005, SPH-HOST-006, SPH-HOST-007, SPH-HOST-009, SPH-KRN-002, SPH-DBG-010, SPH-HOST-012, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The shim state, and the application of each kernel outcome (SPH-KRN-002).

use crate::clock::Clock;
use crate::log::LogSender;
use crate::preempt;
use crate::sys::HostSys;
use crate::trace::Tracer;
use hs_sophron_kernel::{Event, EventKind, HaltReason, Kernel, Outcome, Transfer};
use hs_sophron_task::{DeviceId, IrqMask, MAX_TASKS, SyscallReturn, TaskIndex, TaskMask, irq_bit};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// The entry function of a task on the host.
pub type TaskEntry = fn(&HostSys, hs_sophron_task::Start);

/// Why a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunEnd {
    /// The kernel commanded the safe state.
    SafeState(HaltReason),
    /// The time limit of the run expired.
    TimeLimit,
    /// A thread that is not a task thread stopped the run (SPH-HOST-009).
    Stopped,
}

/// The unwind payload that ends a task thread which may no longer execute task code.
pub struct Retired;

/// The state that the kernel lock protects.
pub struct Inner {
    pub kernel: Kernel,
    pub running: Option<TaskIndex>,
    pub slots: [Option<usize>; MAX_TASKS],
    pub epochs: [u32; MAX_TASKS],
    pub results: [Option<SyscallReturn>; MAX_TASKS],
    /// The outbox of the current system call of each task (SPH-KRN-002).
    pub outboxes: [Vec<u8>; MAX_TASKS],
    /// The inbox of the current system call of each task: the bytes that transfers wrote, cut to
    /// the inbox length that the task gave.
    pub inboxes: [Vec<u8>; MAX_TASKS],
    pub alarm_us: Option<u64>,
    pub masked_irqs: IrqMask,
    pub pending_irqs: IrqMask,
    pub irq_numbers: Vec<u8>,
    pub ended: Option<RunEnd>,
    /// The scheduler trace, when the integrator requested one (SPH-DBG-011).
    pub trace: Option<Tracer>,
    /// The device ID that the system states, which the boot event carries (SPH-HOST-012).
    pub device_id: Option<DeviceId>,
}

impl Inner {
    /// Tells whether a thread of `task` with `epoch` may no longer execute task code.
    pub fn retired(&self, task: TaskIndex, epoch: u32) -> bool {
        let ended = self.ended.is_some();
        let stale = self.epochs[task.as_usize()] != epoch;
        ended || stale
    }
}

/// The state that every thread of a system shares.
pub struct Shared {
    pub inner: Mutex<Inner>,
    pub changed: Condvar,
    pub clock: Clock,
    pub log: LogSender,
    pub entries: Vec<TaskEntry>,
    pub stack_bytes: Vec<usize>,
    /// The thread name of each task: its name in the image table (SPH-DBG-010).
    pub names: Vec<String>,
    pub safe_state_hook: fn(HaltReason),
}

impl Shared {
    /// Locks the kernel state.
    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().expect("kernel lock is not poisoned")
    }

    /// Waits until `ready` is true.
    pub fn wait_until<'guard>(
        &self,
        guard: MutexGuard<'guard, Inner>,
        ready: impl Fn(&Inner) -> bool,
    ) -> MutexGuard<'guard, Inner> {
        self.changed
            .wait_while(guard, |inner| !ready(inner))
            .expect("kernel lock is not poisoned")
    }
}

/// Gives one event to the kernel and applies the outcome, then delivers each pending interrupt
/// that the outcome unmasked.
pub fn step(shared: &Arc<Shared>, inner: &mut Inner, kind: EventKind) {
    if inner.ended.is_some() {
        return;
    }
    stop_executing(inner);
    let time_us = shared.clock.now_us();
    let outcome = inner.kernel.step(Event { time_us, kind });
    trace(inner, time_us, kind, &outcome);
    apply(shared, inner, outcome);
    deliver_pending_irqs(shared, inner);
}

/// Stops the thread that executes task code, so that the time of the next event is the time at
/// which the task stopped (SPH-HOST-004). The kernel core charges the time before the event to that
/// task, also when the host does not run its thread to take the park signal. A system call and a
/// fault report come from a thread in the port, which executes no task code, so only an alarm or an
/// interrupt stops a thread here.
fn stop_executing(inner: &Inner) {
    let Some(slot) = inner.running.and_then(|task| inner.slots[task.as_usize()]) else {
        return;
    };
    if preempt::is_executing(slot) {
        preempt::park(slot);
    }
}

/// Records a step in the trace, when the integrator requested one.
fn trace(inner: &mut Inner, time_us: u64, kind: EventKind, outcome: &Outcome) {
    let halt = inner.kernel.halt_reason();
    if let Some(tracer) = inner.trace.as_mut() {
        tracer.record(time_us, kind, outcome, halt);
    }
}

/// Gives the kernel each pending interrupt that is not masked (SPH-HOST-007).
pub fn deliver_pending_irqs(shared: &Arc<Shared>, inner: &mut Inner) {
    for index in 0..inner.irq_numbers.len() {
        let bit = irq_bit(index);
        let deliverable = inner.pending_irqs & bit != 0 && inner.masked_irqs & bit == 0;
        if !deliverable || inner.ended.is_some() {
            continue;
        }
        inner.pending_irqs &= !bit;
        let irq = inner.irq_numbers[index];
        stop_executing(inner);
        let time_us = shared.clock.now_us();
        let kind = EventKind::Interrupt { irq };
        let outcome = inner.kernel.step(Event { time_us, kind });
        trace(inner, time_us, kind, &outcome);
        apply(shared, inner, outcome);
    }
}

/// Applies one outcome completely (SPH-KRN-002).
fn apply(shared: &Arc<Shared>, inner: &mut Inner, outcome: Outcome) {
    inner.masked_irqs = outcome.masked_irqs;
    inner.alarm_us = outcome.alarm_us;
    if outcome.safe_state {
        end_run(shared, inner, RunEnd::SafeState(halt_reason(inner)));
        return;
    }
    reset_tasks(shared, inner, outcome.reset);
    if let Some(transfer) = outcome.transfer {
        apply_transfer(inner, transfer);
    }
    switch_to(inner, outcome.run);
    if let (Some(task), Some(result)) = (outcome.run, outcome.result) {
        inner.results[task.as_usize()] = Some(result);
    }
    shared.changed.notify_all();
}

/// Copies the bytes of a transfer directly from the outbox of one task into the inbox of another
/// (SPH-KRN-002). The kernel core gives a length within both buffers.
fn apply_transfer(inner: &mut Inner, transfer: Transfer) {
    let len = usize::from(transfer.len);
    let source = inner.outboxes[transfer.from.as_usize()]
        .get(..len)
        .expect("the transfer length is within the outbox");
    let target = inner.inboxes[transfer.to.as_usize()]
        .get_mut(..len)
        .expect("the transfer length is within the inbox");
    target.copy_from_slice(source);
}

fn halt_reason(inner: &Inner) -> HaltReason {
    inner
        .kernel
        .halt_reason()
        .expect("a safe-state outcome comes from a halted kernel")
}

/// Ends the run: no task executes task code again (SPH-HOST-006).
pub fn end_run(shared: &Arc<Shared>, inner: &mut Inner, end: RunEnd) {
    if inner.ended.is_some() {
        return;
    }
    switch_to(inner, None);
    inner.ended = Some(end);
    shared.changed.notify_all();
    if let RunEnd::SafeState(reason) = end {
        (shared.safe_state_hook)(reason);
    }
}

/// Parks the thread that executes task code, when it is not the next task, and resumes the next.
fn switch_to(inner: &mut Inner, next: Option<TaskIndex>) {
    let previous = inner.running;
    inner.running = next;
    if previous != next {
        if let Some(slot) = previous.and_then(|task| inner.slots[task.as_usize()]) {
            if preempt::is_executing(slot) {
                preempt::park(slot);
            }
        }
    }
    if let Some(slot) = next.and_then(|task| inner.slots[task.as_usize()]) {
        preempt::resume(slot);
    }
}

/// Starts a new thread for each task that the outcome resets (SPH-HOST-005).
///
/// An old thread that is parked in task code stays parked and never executes task code again.
/// An old thread that waits in the port sees the new epoch and ends.
fn reset_tasks(shared: &Arc<Shared>, inner: &mut Inner, reset: TaskMask) {
    for index in 0..MAX_TASKS {
        if reset & (TaskMask::from(1u8) << index) == 0 {
            continue;
        }
        inner.epochs[index] = inner.epochs[index].wrapping_add(1);
        inner.results[index] = None;
        inner.outboxes[index].clear();
        inner.inboxes[index].clear();
        inner.slots[index] = None;
        let task = TaskIndex(u8::try_from(index).expect("index is below 32"));
        let epoch = inner.epochs[index];
        spawn_task(shared, inner, task, epoch);
    }
}

/// Removes the slot of an ending thread from the shim state, so that no switch uses it again.
fn forget_slot(shared: &Arc<Shared>, task: TaskIndex, epoch: u32, slot: usize) {
    let mut inner = shared.lock();
    let current = inner.epochs[task.as_usize()] == epoch;
    let same_slot = inner.slots[task.as_usize()] == Some(slot);
    if current && same_slot {
        inner.slots[task.as_usize()] = None;
    }
}

/// Starts the thread of one task instance, and records its park slot when the thread is ready to
/// execute (SPH-HOST-004). The thread claims the slot without the kernel lock, so the caller can
/// hold the lock.
///
/// The time base stops until the thread is ready. A restart runs in a system call of the
/// supervisor, so the kernel core would otherwise charge the start of the thread to the supervisor.
pub fn spawn_task(shared: &Arc<Shared>, inner: &mut Inner, task: TaskIndex, epoch: u32) {
    let thread_shared = Arc::clone(shared);
    let (ready, claimed) = std::sync::mpsc::sync_channel(1);
    let slot = shared.clock.run_paused(|| {
        std::thread::Builder::new()
            .name(shared.names[task.as_usize()].clone())
            .stack_size(shared.stack_bytes[task.as_usize()])
            .spawn(move || run_task(&thread_shared, task, epoch, &ready))
            .expect("spawn a task thread");
        claimed.recv().expect("the task thread claims a park slot")
    });
    inner.slots[task.as_usize()] = Some(slot);
}

fn run_task(
    shared: &Arc<Shared>,
    task: TaskIndex,
    epoch: u32,
    ready: &std::sync::mpsc::SyncSender<usize>,
) {
    preempt::unblock();
    let guard = preempt::SignalGuard::block();
    let slot = preempt::claim();
    ready
        .send(slot)
        .expect("the spawner waits for the park slot");
    let sys = HostSys::new(Arc::clone(shared), task, epoch, slot);
    let started = sys.enter_task_code();
    drop(guard);
    if started {
        let entry = shared.entries[task.as_usize()];
        // The first instance of a task has epoch zero; each restart makes a new one (SPH-PORT-017).
        let start = if epoch == 0 {
            hs_sophron_task::Start::Boot
        } else {
            hs_sophron_task::Start::Restart
        };
        let finished = catch_unwind(AssertUnwindSafe(|| entry(&sys, start)));
        let retired = finished
            .as_ref()
            .is_err_and(|payload| payload.downcast_ref::<Retired>().is_some());
        if !retired {
            sys.report_fault();
        }
    }
    forget_slot(shared, task, epoch, slot);
    preempt::release(slot);
}
