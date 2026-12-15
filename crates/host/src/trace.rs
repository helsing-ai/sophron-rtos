// @relation(SPH-DBG-001, SPH-DBG-011, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The scheduler trace of the host port (SPH-DBG-011).
//!
//! The trace is made from the event and the outcome of each step of the kernel core, outside the
//! kernel core. A budget overrun and a system call violation are decisions of the kernel core that
//! no outcome names, so the trace takes each fault from the fault record that a system call gives
//! and from the halt reason.

use hs_sophron_kernel::{EventKind, HaltReason, Outcome};
use hs_sophron_task::{
    FAULT_PART_TASKS, FaultKind, FaultPart, MAX_TASKS, Syscall, SyscallReturn, TaskIndex, TaskMask,
};

/// What a trace record reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceKind {
    /// One step of the kernel core, and the task that it selected, or `None` for the idle context.
    Step {
        /// The event of the step.
        event: EventKind,
        /// The task that runs after the step.
        run: Option<TaskIndex>,
    },
    /// The outcome of a step reset a task to its entry point.
    Reset {
        /// The task.
        task: TaskIndex,
    },
    /// A task faulted.
    Fault {
        /// The task.
        task: TaskIndex,
        /// The kind of fault.
        kind: FaultKind,
    },
}

/// One trace record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TraceRecord {
    /// The time of the step in microseconds.
    pub time_us: u64,
    /// What the record reports.
    pub kind: TraceKind,
}

/// The records of a run, and the faults that a record already reports.
#[derive(Debug, Default)]
pub struct Tracer {
    pub records: Vec<TraceRecord>,
    reported: TaskMask,
}

impl Tracer {
    /// Records one step: its event and outcome, the resets of the outcome, and each new fault.
    pub fn record(
        &mut self,
        time_us: u64,
        event: EventKind,
        outcome: &Outcome,
        halt: Option<HaltReason>,
    ) {
        self.push(
            time_us,
            TraceKind::Step {
                event,
                run: outcome.run,
            },
        );
        // A fault query names its part in the call, and its result holds the faults of that part.
        let query = match event {
            EventKind::Syscall {
                call: Syscall::Faults { part },
                ..
            } => Some(part),
            _ => None,
        };
        if let (Some(index), Some(SyscallReturn::Faults(part))) = (query, outcome.result) {
            self.faults(time_us, index, &part);
        }
        if let Some(HaltReason::SafetyFault { task, kind }) = halt {
            self.fault(time_us, task, kind);
        }
        for index in 0..u8::try_from(MAX_TASKS).unwrap_or(u8::MAX) {
            let task = TaskIndex(index);
            if outcome.reset & task.bit() != 0 {
                self.reported &= !task.bit();
                self.push(time_us, TraceKind::Reset { task });
            }
        }
    }

    /// Records each fault of a part of the fault record that no record reports yet.
    fn faults(&mut self, time_us: u64, index: u8, part: &FaultPart) {
        let first = usize::from(index) * FAULT_PART_TASKS;
        for (offset, fault) in part.kinds.iter().enumerate() {
            let (Some(kind), Ok(index)) = (fault, u8::try_from(first + offset)) else {
                continue;
            };
            self.fault(time_us, TaskIndex(index), *kind);
        }
    }

    fn fault(&mut self, time_us: u64, task: TaskIndex, kind: FaultKind) {
        if self.reported & task.bit() != 0 {
            return;
        }
        self.reported |= task.bit();
        self.push(time_us, TraceKind::Fault { task, kind });
    }

    fn push(&mut self, time_us: u64, kind: TraceKind) {
        self.records.push(TraceRecord { time_us, kind });
    }
}
