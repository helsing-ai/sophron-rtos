// @relation(SPH-KRN-004, SPH-KRN-007, SPH-KRN-062, SPH-PROC-014, SPH-KRN-083, SPH-KRN-084, SPH-KRN-085, SPH-KRN-063, SPH-SHIM-055, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the kernel core (HA-PANIC-EVIDENCE, SPH-PROC-014).
//!
//! The harnesses build a configuration value directly (SPH-KRN-007), so that the task count is
//! concrete for the model checker. Each field of each task is symbolic. The kernel has a capacity
//! of [`TASKS`] tasks, so that the state is small.
//!
//! The model checker does not expand a whole step at once. Each step phase and each handler has a
//! contract in terms of the kernel invariant (`invariant.rs`), and `contracts.rs` proves each
//! contract with its callees replaced by their contracts. The step harnesses here then replace
//! `Kernel::step` by its proved contract.

mod contracts;
pub(crate) mod invariant;

use crate::config::{Config, IrqConfig, TaskConfig};
use crate::event::{Event, EventKind, Outcome};
use crate::kernel::Kernel;
use crate::state::TaskState;
use hs_sophron_table::Band;
use hs_sophron_task::{FaultKind, Syscall, SyscallReturn, TaskId, TaskIndex};

/// The largest task count that the harnesses use, and the capacity of their kernel.
const TASKS: u8 = 3;
/// [`TASKS`] as an array length. The contract harnesses name `Kernel::<3>` directly, because the
/// Kani path resolution does not follow a type alias.
const CAPACITY: usize = TASKS as usize;

pub(crate) type ProofKernel = Kernel<CAPACITY>;
type ProofConfig = Config<CAPACITY>;

fn any_band() -> Band {
    let byte: u8 = kani::any();
    kani::assume(byte <= 2);
    Band::from_byte(byte).unwrap_or(Band::Safety)
}

pub(crate) fn any_task_index() -> TaskIndex {
    let index: u8 = kani::any();
    kani::assume(index < TASKS);
    TaskIndex(index)
}

/// A configuration of one to three tasks and up to one interrupt, with every field symbolic.
pub(crate) fn any_config() -> ProofConfig {
    let mut config = ProofConfig::EMPTY;
    let task_count: u8 = kani::any();
    kani::assume(task_count >= 1 && task_count <= TASKS);
    config.task_count = task_count;
    for (index, slot) in config.tasks.iter_mut().enumerate() {
        // Half of the priorities break the position rule of SPH-KRN-004, so that the validation
        // is explored on both sides.
        let in_order: bool = kani::any();
        let position = u8::try_from(index).unwrap_or(u8::MAX);
        *slot = TaskConfig {
            band: any_band(),
            priority: if in_order { position } else { kani::any() },
            budget_us: u64::from(kani::any::<u16>()),
            period_us: u64::from(kani::any::<u16>()),
            period_budget_us: u64::from(kani::any::<u16>()),
            send_mask: kani::any::<u32>() & 0b111,
            post_mask: kani::any::<u32>() & 0b111,
            grants: kani::any::<u8>() & 0b111,
        };
    }
    let has_irq: bool = kani::any();
    if has_irq {
        config.irq_count = 1;
        config.irqs[0] = IrqConfig {
            irq: kani::any(),
            owner: any_task_index(),
            bits: kani::any(),
        };
    }
    config.supervisor = any_task_index();
    config.fault_bits = kani::any();
    config.debug_image = kani::any();
    config
}

/// Any system call result, or `None`. The kernel stores a result and gives it back in an outcome,
/// but never reads its contents, so one kind of result covers each decision of the kernel. A fault
/// record of 32 entries would make each havoc of the task array large.
fn any_result() -> Option<SyscallReturn> {
    let has_result: bool = kani::any();
    if has_result {
        return Some(SyscallReturn::Notified(kani::any()));
    }
    None
}

impl kani::Arbitrary for Outcome {
    fn any() -> Self {
        Outcome {
            run: kani::any(),
            result: any_result(),
            transfer: kani::any(),
            alarm_us: kani::any(),
            masked_irqs: kani::any(),
            reset: kani::any(),
            safe_state: kani::any(),
        }
    }
}

impl kani::Arbitrary for crate::period::PeriodState {
    fn any() -> Self {
        crate::period::PeriodState {
            start_us: kani::any(),
            used_us: kani::any(),
        }
    }
}

impl kani::Arbitrary for TaskState {
    fn any() -> Self {
        let result = any_result();
        TaskState {
            pending: kani::any(),
            recv_mask: kani::any(),
            timer: kani::any(),
            used_us: kani::any(),
            generation: kani::any(),
            result,
            fault: kani::any(),
            outgoing: kani::any(),
        }
    }
}

/// A system call from a small set that covers each kind, with symbolic arguments.
pub(crate) fn any_syscall() -> Syscall {
    let choice: u8 = kani::any();
    let to = any_task_index();
    let bits: u32 = kani::any();
    if choice == 0 {
        return Syscall::Recv {
            mask: bits,
            accept_requests: kani::any(),
        };
    }
    if choice == 1 {
        return Syscall::Post { to, bits };
    }
    if choice == 2 {
        return Syscall::Send {
            to,
            op: kani::any(),
            len: kani::any(),
            reply_capacity: kani::any(),
        };
    }
    if choice == 3 {
        return Syscall::Reply {
            to: TaskId {
                index: to,
                generation: kani::any(),
            },
            code: kani::any(),
            len: kani::any(),
        };
    }
    if choice == 4 {
        return Syscall::SetTimer {
            deadline_us: u64::from(kani::any::<u16>()),
            bits,
        };
    }
    if choice == 5 {
        return Syscall::ClearTimer;
    }
    if choice == 6 {
        return Syscall::Now;
    }
    if choice == 7 {
        return Syscall::UnmaskIrq { irq: kani::any() };
    }
    if choice == 8 {
        return Syscall::Restart { task: to };
    }
    if choice == 10 {
        return Syscall::ReportFault { task: to };
    }
    if choice == 11 {
        return Syscall::TaskState { task: to };
    }
    if choice == 9 {
        return Syscall::Faults { part: kani::any() };
    }
    if choice == 12 {
        return Syscall::DeviceId;
    }
    if choice == 13 {
        return Syscall::SelfTest;
    }
    Syscall::Panic
}

pub(crate) fn any_fault_kind() -> FaultKind {
    let choice: u8 = kani::any();
    if choice == 0 {
        return FaultKind::MemoryAccess;
    }
    if choice == 1 {
        return FaultKind::IllegalInstruction;
    }
    if choice == 2 {
        return FaultKind::BudgetOverrun;
    }
    if choice == 3 {
        return FaultKind::SyscallViolation;
    }
    if choice == 4 {
        return FaultKind::Reported;
    }
    FaultKind::Panic
}

/// Any event, including events that break the shim contract.
pub(crate) fn any_event(after_us: u64) -> Event {
    let choice: u8 = kani::any();
    let time_us = after_us.saturating_add(u64::from(kani::any::<u16>()));
    let kind = if choice == 0 {
        EventKind::Syscall {
            task: any_task_index(),
            call: any_syscall(),
        }
    } else if choice == 1 {
        EventKind::Alarm
    } else if choice == 2 {
        EventKind::Interrupt { irq: kani::any() }
    } else if choice == 3 {
        EventKind::Fault {
            task: any_task_index(),
            kind: any_fault_kind(),
        }
    } else {
        EventKind::Boot {
            device_id: kani::any(),
        }
    };
    Event { time_us, kind }
}

/// Checks the properties of SPH-PROC-014 for one outcome.
fn check_outcome(kernel: &ProofKernel, outcome: &Outcome) {
    let halted = kernel.halt_reason().is_some();
    assert_eq!(outcome.safe_state, halted);
    if halted {
        assert_eq!(*outcome, Outcome::SAFE);
        return;
    }
    let Some(run) = outcome.run else {
        return;
    };
    assert!(run.0 < kernel.task_count());
    assert!(kernel.waits.runnable & run.bit() != 0);
    assert!(kernel.waits.stopped & run.bit() == 0);
    let Some(transfer) = outcome.transfer else {
        return;
    };
    assert!(transfer.from.0 < kernel.task_count());
    assert!(transfer.to.0 < kernel.task_count());
    assert!(usize::from(transfer.len) <= hs_sophron_task::MAX_PAYLOAD);
}

/// For each configuration of up to three tasks that the validation accepts, the boot step and one
/// further event of any kind do not panic, and each outcome obeys SPH-PROC-014. After the safe
/// state, a further event gives the safe state again.
/// @relation(SPH-KRN-007, SPH-KRN-062, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::step)]
fn step_obeys_the_outcome_contract() {
    let config = any_config();
    kani::assume(config.validate().is_ok());
    let mut kernel = ProofKernel::INITIAL;
    kernel.load_config(&config);
    let boot = kernel.step(Event {
        time_us: 0,
        kind: EventKind::Boot {
            device_id: kani::any(),
        },
    });
    check_outcome(&kernel, &boot);
    let first = any_event(0);
    let outcome = kernel.step(first);
    check_outcome(&kernel, &outcome);
    kani::cover!(outcome.safe_state, "an event commands the safe state");
    kani::cover!(outcome.run.is_some(), "an event selects a task");
    if outcome.safe_state {
        let after = kernel.step(any_event(first.time_us));
        assert_eq!(after, Outcome::SAFE);
    }
}

/// For each configuration of up to three tasks, the validation gives a result and does not panic.
/// @relation(SPH-KRN-004, SPH-KRN-007, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(5)]
fn validation_terminates_on_any_configuration() {
    let validated = any_config().validate();
    kani::cover!(validated.is_ok(), "a symbolic configuration is valid");
    kani::cover!(validated.is_err(), "a symbolic configuration is invalid");
}

/// For each configuration of up to three tasks, the validation either accepts it, and the boot
/// outcome runs a task, or refuses it, and the boot outcome commands the safe state.
/// @relation(SPH-KRN-004, SPH-KRN-007, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::charge_running)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::check_budget)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::dispatch)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::expire_timers)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::decide)]
fn boot_is_safe_exactly_when_validation_refuses() {
    let config = any_config();
    let accepted = config.validate().is_ok();
    kani::cover!(accepted, "a symbolic configuration is valid");
    kani::cover!(!accepted, "a symbolic configuration is invalid");
    let mut kernel = ProofKernel::INITIAL;
    kernel.load_config(&config);
    let outcome = kernel.step(Event {
        time_us: 0,
        kind: EventKind::Boot {
            device_id: kani::any(),
        },
    });
    assert_eq!(outcome.safe_state, !accepted);
    if accepted {
        assert!(outcome.run.is_some());
        assert_eq!(outcome.masked_irqs, u32::MAX);
    }
}

/// For any kernel state that obeys the invariant and any task of the configuration, a device ID
/// call completes with the device ID that the kernel holds: the task becomes runnable with the ID as
/// its result, with no grant. No task faults, and the kernel does not halt (SPH-KRN-083,
/// SPH-KRN-084).
/// @relation(SPH-KRN-083, SPH-KRN-084, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(5)]
fn device_id_call_gives_the_id_of_the_kernel() {
    let mut kernel = contracts::any_kernel();
    kani::assume(invariant::holds(&kernel));
    kani::assume(kernel.halted.is_none());
    let task = any_task_index();
    kani::assume(task.0 < kernel.config.task_count);
    let device_id = kernel.device_id;
    let stopped = kernel.waits.stopped;
    kani::cover!(device_id.is_some(), "the device has an ID");
    kani::cover!(device_id.is_none(), "the device has no ID");
    kernel.syscall(task, Syscall::DeviceId);
    assert!(kernel.halted.is_none());
    assert_eq!(kernel.waits.stopped, stopped & !task.bit());
    assert!(kernel.waits.runnable & task.bit() != 0);
    let result = kernel.tasks[task.as_usize()].result;
    let Some(SyscallReturn::DeviceId(given)) = result else {
        panic!("the call completes with a device ID result");
    };
    assert!(invariant::same_device_id(given, device_id));
}

/// For each configuration that the validation accepts, the boot event keeps the device ID that it
/// carries (SPH-KRN-085).
/// @relation(SPH-KRN-085, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(5)]
fn boot_keeps_the_device_id() {
    let config = any_config();
    kani::assume(config.validate().is_ok());
    let mut kernel = ProofKernel::INITIAL;
    kernel.load_config(&config);
    let device_id = kani::any();
    kernel.dispatch(EventKind::Boot { device_id }, false);
    assert!(invariant::same_device_id(kernel.device_id, device_id));
}

/// For any kernel state that obeys the invariant, a restart of a QM task by the supervisor leaves
/// the task with no pending notification bit and with each interrupt that it owns masked. No
/// notification of the earlier run reaches the new run through the kernel core (SPH-KRN-063,
/// SPH-SHIM-055).
/// @relation(SPH-KRN-063, SPH-SHIM-055, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(5)]
fn restart_leaves_no_pending_notification_or_unmasked_interrupt() {
    let mut kernel = contracts::any_kernel();
    kani::assume(invariant::holds(&kernel));
    kani::assume(kernel.halted.is_none());
    let target = any_task_index();
    kani::assume(target.0 < kernel.config.task_count);
    kani::assume(kernel.config.tasks[target.as_usize()].band != Band::Safety);
    let supervisor = kernel.config.supervisor;
    kani::cover!(
        kernel.tasks[target.as_usize()].pending != 0,
        "the earlier run has a pending bit"
    );
    kani::cover!(
        kernel.config.irq_count == 1 && kernel.config.irqs[0].owner == target,
        "the task owns an interrupt"
    );
    kernel.restart(supervisor, target);
    assert!(kernel.halted.is_none());
    assert_eq!(kernel.tasks[target.as_usize()].pending, 0);
    let owns = kernel.config.irq_count == 1 && kernel.config.irqs[0].owner == target;
    if owns {
        assert_ne!(
            kernel.masked_irqs & 1,
            0,
            "the interrupt of the task is masked"
        );
    }
    assert_ne!(
        kernel.reset & target.bit(),
        0,
        "the outcome resets the task"
    );
}
