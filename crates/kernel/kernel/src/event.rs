// @relation(SPH-KRN-002, SPH-KRN-006, SPH-KRN-085, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The events that the shim gives and the outcomes that it applies (SPH-KRN-002).

use crate::config::ConfigError;
use hs_sophron_task::{DeviceId, FaultKind, IrqMask, Syscall, SyscallReturn, TaskIndex, TaskMask};

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    /// The processor started.
    Boot {
        /// The unique ID of the device that the chip layer read, or `None` (SPH-KRN-085).
        device_id: Option<DeviceId>,
    },
    /// The running task made a system call.
    Syscall {
        /// The task that made the call.
        task: TaskIndex,
        /// The call.
        call: Syscall,
    },
    /// The alarm of the previous outcome expired.
    Alarm,
    /// An interrupt occurred.
    Interrupt {
        /// The interrupt number.
        irq: u8,
    },
    /// The running task faulted.
    Fault {
        /// The task that faulted.
        task: TaskIndex,
        /// The kind of fault.
        kind: FaultKind,
    },
}

/// One event with the monotonic time at which it occurred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// The time in microseconds.
    pub time_us: u64,
    /// What happened.
    pub kind: EventKind,
}

/// A copy of bytes from the outbox of one task to the inbox of another task (SPH-KRN-002). The
/// kernel core decides it; the shim copies the bytes.
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer {
    /// The task whose outbox holds the bytes.
    pub from: TaskIndex,
    /// The task whose inbox receives the bytes.
    pub to: TaskIndex,
    /// The number of bytes, at most [`hs_sophron_task::MAX_PAYLOAD`].
    pub len: u16,
}

/// What the shim shall do before it gives the next event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The task to run, or `None` to idle.
    pub run: Option<TaskIndex>,
    /// The result of the completed system call of `run`. `None` means: resume `run` where it
    /// stopped, or from its entry point after a boot or a reset.
    pub result: Option<SyscallReturn>,
    /// The bytes to copy before any task runs, or `None`.
    pub transfer: Option<Transfer>,
    /// The time of the next alarm, or `None`.
    pub alarm_us: Option<u64>,
    /// Bit `n` set: interrupt record `n` of the image table is masked.
    pub masked_irqs: IrqMask,
    /// Bit `n` set: reset task `n` to its entry point before it next runs.
    pub reset: TaskMask,
    /// True: command the safe state and stop.
    pub safe_state: bool,
}

impl Outcome {
    /// The outcome of the halted state (SPH-KRN-062).
    pub const SAFE: Outcome = Outcome {
        run: None,
        result: None,
        transfer: None,
        alarm_us: None,
        masked_irqs: IrqMask::MAX,
        reset: 0,
        safe_state: true,
    };
}

/// A violation of the shim contract (SPH-KRN-006).
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContractViolation {
    /// An event came before the boot event.
    EventBeforeBoot,
    /// A second boot event came.
    SecondBoot,
    /// An event time is earlier than the time of the previous event.
    TimeWentBack,
    /// A system call or a fault named a task other than the running task.
    WrongTask,
    /// An interrupt number is not in the image table.
    UnknownIrq,
    /// An interrupt was given while it was masked.
    MaskedIrq,
}

/// Why the kernel halted.
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HaltReason {
    /// The kernel was not loaded: it holds [`Kernel::INITIAL`](crate::Kernel::INITIAL)
    /// (SPH-KRN-089).
    NotLoaded,
    /// The image table is invalid (SPH-KRN-004).
    Config(ConfigError),
    /// The shim broke its contract (SPH-KRN-006).
    Contract(ContractViolation),
    /// A safety task faulted (SPH-KRN-062).
    SafetyFault {
        /// The task.
        task: TaskIndex,
        /// The kind of fault.
        kind: FaultKind,
    },
}
