// @relation(SPH-HOST-002, SPH-HOST-005, SPH-PORT-003, SPH-PORT-005, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The task interface on the host.

use crate::log::LogRecord;
use crate::preempt::{self, SignalGuard};
use crate::shared::{Inner, Retired, Shared, step};
use hs_sophron_kernel::EventKind;
use hs_sophron_task::{FaultKind, Sys, Syscall, SyscallReturn, TaskIndex};
use std::sync::{Arc, MutexGuard};

/// The task interface of one task instance on the host. A copy reaches the same instance, so the start
/// code gives one to the timer handle (SPH-PORT-015).
#[derive(Clone)]
pub struct HostSys {
    shared: Arc<Shared>,
    task: TaskIndex,
    epoch: u32,
    slot: usize,
}

impl HostSys {
    pub(crate) fn new(shared: Arc<Shared>, task: TaskIndex, epoch: u32, slot: usize) -> HostSys {
        HostSys {
            shared,
            task,
            epoch,
            slot,
        }
    }

    /// Gives the index of the task.
    pub fn task(&self) -> TaskIndex {
        self.task
    }

    /// Waits until the kernel selects the task. Gives false when the instance is retired before it
    /// starts. The spawner records the park slot of the thread (SPH-HOST-004).
    pub(crate) fn enter_task_code(&self) -> bool {
        let inner = self.shared.lock();
        if inner.retired(self.task, self.epoch) {
            return false;
        }
        let task = self.task;
        let epoch = self.epoch;
        let inner = self.shared.wait_until(inner, |inner| {
            inner.retired(task, epoch) || inner.running == Some(task)
        });
        if inner.retired(task, epoch) {
            return false;
        }
        preempt::set_in_port(self.slot, false);
        true
    }

    /// Reports a panic, or a return from the entry function, as a task fault (SPH-HOST-005).
    pub(crate) fn report_fault(&self) {
        let _guard = SignalGuard::block();
        preempt::set_in_port(self.slot, true);
        let inner = self.wait_selected();
        let Some(mut inner) = inner else {
            return;
        };
        step(
            &self.shared,
            &mut inner,
            EventKind::Fault {
                task: self.task,
                kind: FaultKind::Panic,
            },
        );
    }

    /// Waits until the kernel selects this task. Gives `None` when the instance is retired.
    fn wait_selected(&self) -> Option<MutexGuard<'_, Inner>> {
        let task = self.task;
        let epoch = self.epoch;
        let inner = self.shared.lock();
        let inner = self.shared.wait_until(inner, |inner| {
            inner.retired(task, epoch) || inner.running == Some(task)
        });
        if inner.retired(task, epoch) {
            return None;
        }
        Some(inner)
    }

    fn retire(inner: MutexGuard<'_, Inner>) -> ! {
        drop(inner);
        std::panic::resume_unwind(Box::new(Retired))
    }
}

impl Sys for HostSys {
    fn syscall(&self, call: Syscall, outbox: &[u8], inbox: &mut [u8]) -> SyscallReturn {
        let guard = SignalGuard::block();
        preempt::set_in_port(self.slot, true);
        let Some(mut inner) = self.wait_selected() else {
            drop(guard);
            Self::retire(self.shared.lock());
        };
        // The buffers stay registered until the next call, so that a later transfer to a task
        // that waits for a reply finds them (SPH-KRN-002). Each buffer keeps its capacity, which
        // starts at the largest payload, so a call with a payload of that size or less allocates
        // nothing while it holds the kernel lock.
        let index = self.task.as_usize();
        let registered_outbox = &mut inner.outboxes[index];
        registered_outbox.clear();
        registered_outbox.extend_from_slice(outbox);
        let registered_inbox = &mut inner.inboxes[index];
        registered_inbox.clear();
        registered_inbox.resize(inbox.len(), 0);
        step(
            &self.shared,
            &mut inner,
            EventKind::Syscall {
                task: self.task,
                call,
            },
        );
        let task = self.task;
        let epoch = self.epoch;
        let mut inner = self.shared.wait_until(inner, |inner| {
            let selected = inner.running == Some(task) && inner.results[task.as_usize()].is_some();
            inner.retired(task, epoch) || selected
        });
        if inner.retired(task, epoch) {
            drop(guard);
            Self::retire(inner);
        }
        let result = inner.results[task.as_usize()]
            .take()
            .expect("the wait ends with a result");
        inbox.copy_from_slice(&inner.inboxes[task.as_usize()]);
        preempt::set_in_port(self.slot, false);
        drop(inner);
        drop(guard);
        result
    }

    fn log(&self, label: &'static str, value: i64) {
        let _guard = SignalGuard::block();
        self.shared.log.send(LogRecord {
            time_us: self.shared.clock.now_us(),
            task: self.task.0,
            label,
            value,
        });
    }
}
