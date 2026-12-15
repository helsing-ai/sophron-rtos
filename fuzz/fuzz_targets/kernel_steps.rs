// @relation(SPH-KRN-001, SPH-KRN-006, SPH-KRN-010, SPH-KRN-062, SPH-KRN-083, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Fuzzes the kernel step function with a valid image table and an arbitrary event sequence.
//!
//! The target keeps a shadow of what it can know from the outcomes alone, and checks these
//! invariants after each step:
//!
//! - `Kernel::step` does not panic.
//! - After an outcome that commands the safe state, each later outcome is `Outcome::SAFE`.
//! - When the running safety task faults, the outcome is `Outcome::SAFE`.
//! - An outcome commands the safe state exactly when `halt_reason` is `Some`.
//! - A task that runs is in the table. No task that is known to be runnable has a higher priority
//!   than the selected task, and the kernel idles only when no task is known to be runnable.
//!
//! Only the running task can block or stop itself: a system call, a fault and a budget overrun
//! act on the running task, and a restart makes its target runnable. So each task is runnable at
//! boot, a task that was selected or reset is runnable, and a runnable task that does not run
//! stays runnable. The shadow removes only the running task from the known set at each event.
#![no_main]

use arbitrary::{Arbitrary, Unstructured};
use hs_sophron_kernel::{Event, EventKind, Kernel, Outcome};
use hs_sophron_table::{
    Band, GRANT_FAULT_REPORT, GRANT_SELF_TEST, IrqEntry, TableHeader, TaskEntry, encode,
};
use hs_sophron_task::{DeviceId, FaultKind, Syscall, SyscallReturn, TaskId, TaskIndex};
use libfuzzer_sys::fuzz_target;

/// One task of the generated table.
#[derive(Arbitrary, Debug, Clone, Copy)]
struct TaskSpec {
    safety: bool,
    budget_us: u16,
    /// The period budget above the budget, and the period above the period budget, so that each
    /// generated task obeys SPH-KRN-054 and a small period budget throttles it (SPH-KRN-053).
    period_budget_extra_us: u16,
    period_extra_us: u16,
    send_mask: u8,
    post_mask: u8,
    /// The privileged calls (SPH-KRN-080, SPH-KRN-081).
    grants: u8,
}

/// One interrupt of the generated table.
#[derive(Arbitrary, Debug, Clone, Copy)]
struct IrqSpec {
    irq: u8,
    owner: u8,
    bits: u32,
}

/// The generated system. The table builder repairs the specification into a table that obeys
/// SPH-KRN-004, so that the run reaches the scheduler.
#[derive(Arbitrary, Debug)]
struct System {
    tasks: Vec<TaskSpec>,
    irqs: Vec<IrqSpec>,
    fault_bit: u8,
    /// The words and the length of the device ID of the boot event; a pair that is no ID gives none
    /// (SPH-KRN-085).
    device_id: ([u32; 4], u8),
}

/// A system call with the task index reduced into a small range.
#[derive(Arbitrary, Debug, Clone, Copy)]
enum Call {
    Recv { mask: u32, accept_requests: bool },
    Post { to: u8, bits: u32 },
    Send { to: u8, op: u16, len: u8, reply_capacity: u8 },
    Reply { to: u8, generation: u16, code: u16, len: u8 },
    SetTimer { delta_us: u16, bits: u32 },
    ClearTimer,
    Now,
    UnmaskIrq { irq: u8 },
    Panic,
    Restart { task: u8 },
    Faults { part: u8 },
    ReportFault { task: u8 },
    TaskState { task: u8 },
    DeviceId,
    SelfTest,
}

#[derive(Arbitrary, Debug, Clone, Copy)]
enum Fault {
    MemoryAccess,
    IllegalInstruction,
    Panic,
    BudgetOverrun,
    SyscallViolation,
    Reported,
}

/// One input event. `Wrong` variants name a task other than the running task, or an interrupt that
/// is not in the table, to drive the contract checks.
#[derive(Arbitrary, Debug, Clone, Copy)]
enum Input {
    Syscall { advance_us: u16, call: Call },
    Fault { advance_us: u16, kind: Fault },
    Alarm,
    Interrupt { advance_us: u16, index: u8 },
    WrongTask { advance_us: u16, task: u8 },
    UnknownIrq { advance_us: u16, irq: u8 },
    TimeBack { back_us: u16 },
    SecondBoot,
}

const MAX_SYSTEM_TASKS: usize = 8;

fn task_entry(index: usize, spec: &TaskSpec, count: usize) -> TaskEntry {
    let below = (1u32 << index) - 1;
    let all = (1u32 << count) - 1;
    let budget_us = u32::from(spec.budget_us) + 1;
    let period_budget_us = budget_us + u32::from(spec.period_budget_extra_us);
    TaskEntry {
        name: [0; 16],
        band: if spec.safety { Band::Safety } else { Band::Qm },
        priority: index as u8,
        first_region: 0,
        region_count: 0,
        restart_times: 3,
        restart_window_s: 0,
        budget_us,
        stack_bytes: 4096,
        // A task may send only to a task of higher priority: a lower index.
        send_mask: u32::from(spec.send_mask) & below,
        post_mask: u32::from(spec.post_mask) & all,
        period_us: period_budget_us + u32::from(spec.period_extra_us),
        period_budget_us,
        grants: spec.grants & 0b111,
    }
}

/// Builds a valid table. Task 0 is the supervisor and a safety task. Safety tasks come first, so
/// that no QM task has a higher priority than a safety task. A QM task does not post to a safety
/// task, and does not hold the fault report (SPH-KRN-082).
fn build_table(system: &System) -> Option<(Vec<u8>, Vec<TaskEntry>, Vec<IrqEntry>)> {
    let mut specs: Vec<TaskSpec> = system.tasks.iter().take(MAX_SYSTEM_TASKS).copied().collect();
    if specs.is_empty() {
        return None;
    }
    specs[0].safety = true;
    specs.sort_by_key(|spec| !spec.safety);
    let count = specs.len();
    let safety_mask = specs
        .iter()
        .enumerate()
        .filter(|(_, spec)| spec.safety)
        .fold(0u32, |mask, (index, _)| mask | (1 << index));
    let tasks: Vec<TaskEntry> = specs
        .iter()
        .enumerate()
        .map(|(index, spec)| {
            let mut entry = task_entry(index, spec, count);
            if !spec.safety {
                entry.post_mask &= !safety_mask;
                entry.grants &= !(GRANT_FAULT_REPORT | GRANT_SELF_TEST);
            }
            entry
        })
        .collect();
    let mut irqs: Vec<IrqEntry> = Vec::new();
    for spec in system.irqs.iter().take(4) {
        if irqs.iter().any(|irq| irq.irq == spec.irq) {
            continue;
        }
        irqs.push(IrqEntry {
            irq: spec.irq,
            owner: spec.owner % count as u8,
            bits: spec.bits,
        });
    }
    let header = TableHeader {
        task_count: 0,
        irq_count: 0,
        region_count: 0,
        region_limit: 0,
        mpu_flags: 0,
        supervisor: 0,
        fault_bits: 1 << (system.fault_bit % 32),
        debug_image: false,
        core: 0,
        task_capacity: hs_sophron_task::TASK_CAPACITY,
        interrupt_capacity: hs_sophron_task::INTERRUPT_CAPACITY,
    };
    let mut buffer = vec![0u8; 1024];
    let len = encode(&header, &tasks, &irqs, &[], &mut buffer).ok()?;
    buffer.truncate(len);
    Some((buffer, tasks, irqs))
}

fn syscall(call: Call, now_us: u64, count: u8) -> Syscall {
    let index = |value: u8| TaskIndex(value % (count + 2));
    match call {
        Call::Recv {
            mask,
            accept_requests,
        } => Syscall::Recv {
            mask,
            accept_requests,
        },
        Call::Post { to, bits } => Syscall::Post {
            to: index(to),
            bits,
        },
        // Lengths above 128 test the payload check of SPH-KRN-070.
        Call::Send {
            to,
            op,
            len,
            reply_capacity,
        } => Syscall::Send {
            to: index(to),
            op,
            len: u16::from(len),
            reply_capacity: u16::from(reply_capacity),
        },
        Call::Reply {
            to,
            generation,
            code,
            len,
        } => Syscall::Reply {
            to: TaskId {
                index: index(to),
                generation: generation % 4,
            },
            code,
            len: u16::from(len),
        },
        Call::SetTimer { delta_us, bits } => Syscall::SetTimer {
            deadline_us: now_us + u64::from(delta_us),
            bits,
        },
        Call::ClearTimer => Syscall::ClearTimer,
        Call::Now => Syscall::Now,
        Call::UnmaskIrq { irq } => Syscall::UnmaskIrq { irq },
        Call::Panic => Syscall::Panic,
        Call::Restart { task } => Syscall::Restart { task: index(task) },
        Call::Faults { part } => Syscall::Faults { part },
        Call::ReportFault { task } => Syscall::ReportFault { task: index(task) },
        Call::TaskState { task } => Syscall::TaskState { task: index(task) },
        Call::DeviceId => Syscall::DeviceId,
        Call::SelfTest => Syscall::SelfTest,
    }
}

fn fault_kind(fault: Fault) -> FaultKind {
    match fault {
        Fault::MemoryAccess => FaultKind::MemoryAccess,
        Fault::IllegalInstruction => FaultKind::IllegalInstruction,
        Fault::Panic => FaultKind::Panic,
        Fault::BudgetOverrun => FaultKind::BudgetOverrun,
        Fault::SyscallViolation => FaultKind::SyscallViolation,
        Fault::Reported => FaultKind::Reported,
    }
}

/// What the target knows about the system from the outcomes.
struct Shadow {
    tasks: Vec<TaskEntry>,
    irqs: Vec<IrqEntry>,
    /// Bit `n` set: task `n` is known to be runnable now.
    known_runnable: u32,
    time_us: u64,
    last: Outcome,
    halted: bool,
    /// The device ID of the boot event.
    device_id: Option<DeviceId>,
}

impl Shadow {
    /// Checks the invariants on one outcome. `safety_fault` is true when the event was a fault of
    /// the running safety task.
    fn check(&mut self, kernel: &Kernel, outcome: Outcome, safety_fault: bool) {
        assert_eq!(
            outcome.safe_state,
            kernel.halt_reason().is_some(),
            "safe state exactly when halted"
        );
        if self.halted {
            assert_eq!(outcome, Outcome::SAFE, "the safe state is final");
        }
        if safety_fault {
            assert_eq!(outcome, Outcome::SAFE, "a safety fault commands the safe state");
        }
        if outcome.safe_state {
            assert_eq!(outcome, Outcome::SAFE, "the safe outcome is exact");
            self.halted = true;
            self.last = outcome;
            return;
        }
        // A transfer copies at most one payload between two tasks of the table (SPH-KRN-002).
        if let Some(transfer) = outcome.transfer {
            assert!(usize::from(transfer.from.0) < self.tasks.len());
            assert!(usize::from(transfer.to.0) < self.tasks.len());
            assert!(usize::from(transfer.len) <= hs_sophron_task::MAX_PAYLOAD);
        }
        // A reset task starts again from its entry point: it is runnable.
        self.known_runnable |= outcome.reset;
        // A task that reached its period budget is not selected until its next period, and a
        // restart does not end the period (SPH-KRN-053).
        let throttled = kernel.snapshot().throttled;
        if let Some(run) = outcome.run {
            let index = usize::from(run.0);
            assert!(index < self.tasks.len(), "the selected task is in the table");
            let priority = self.tasks[index].priority;
            for (other, entry) in self.tasks.iter().enumerate() {
                let known = self.known_runnable & !throttled & (1 << other) != 0;
                if known {
                    assert!(
                        entry.priority >= priority,
                        "task {other} is runnable with priority {} above the selected task {index} \
                         with priority {priority}",
                        entry.priority
                    );
                }
            }
            self.known_runnable |= 1 << index;
        } else {
            assert_eq!(
                self.known_runnable & !throttled,
                0,
                "a known runnable task is not selected"
            );
        }
        self.last = outcome;
    }
}

fn run(data: &[u8]) -> arbitrary::Result<()> {
    let mut input = Unstructured::new(data);
    let system = System::arbitrary(&mut input)?;
    let Some((table, tasks, irqs)) = build_table(&system) else {
        return Ok(());
    };
    let mut kernel: Kernel = Kernel::INITIAL;
    kernel.load(&table);
    assert_eq!(kernel.halt_reason(), None, "the generated table is valid: {tasks:?}");
    let (words, bits) = system.device_id;
    let device_id = DeviceId::new(words, bits);
    let boot = kernel.step(Event {
        time_us: 0,
        kind: EventKind::Boot { device_id },
    });
    let count = tasks.len() as u8;
    let mut shadow = Shadow {
        tasks,
        irqs,
        known_runnable: 0,
        time_us: 0,
        last: boot,
        halted: false,
        device_id,
    };
    // At boot every task is runnable (SPH-KRN-011).
    shadow.known_runnable = (1u32 << count) - 1;
    shadow.check(&kernel, boot, false);
    for _ in 0..512 {
        if input.is_empty() {
            break;
        }
        let event = Input::arbitrary(&mut input)?;
        step(&mut kernel, &mut shadow, event, count);
    }
    Ok(())
}

fn step(kernel: &mut Kernel, shadow: &mut Shadow, input: Input, count: u8) {
    let running = shadow.last.run;
    let advance = |shadow: &mut Shadow, advance_us: u16| {
        shadow.time_us += u64::from(advance_us);
        shadow.time_us
    };
    let mut safety_fault = false;
    let event = match input {
        Input::Syscall { advance_us, call } => {
            let Some(task) = running else { return };
            let time_us = advance(shadow, advance_us);
            Event {
                time_us,
                kind: EventKind::Syscall {
                    task,
                    call: syscall(call, time_us, count),
                },
            }
        }
        Input::Fault { advance_us, kind } => {
            let Some(task) = running else { return };
            safety_fault = shadow.tasks[usize::from(task.0)].band == Band::Safety;
            Event {
                time_us: advance(shadow, advance_us),
                kind: EventKind::Fault {
                    task,
                    kind: fault_kind(kind),
                },
            }
        }
        Input::Alarm => {
            let Some(alarm_us) = shadow.last.alarm_us else {
                return;
            };
            if alarm_us < shadow.time_us {
                return;
            }
            shadow.time_us = alarm_us;
            Event {
                time_us: alarm_us,
                kind: EventKind::Alarm,
            }
        }
        Input::Interrupt { advance_us, index } => {
            if shadow.irqs.is_empty() {
                return;
            }
            let index = usize::from(index) % shadow.irqs.len();
            if shadow.last.masked_irqs & (1 << index) != 0 {
                return;
            }
            Event {
                time_us: advance(shadow, advance_us),
                kind: EventKind::Interrupt {
                    irq: shadow.irqs[index].irq,
                },
            }
        }
        Input::WrongTask { advance_us, task } => {
            let task = TaskIndex(task % (count + 2));
            if Some(task) == running {
                return;
            }
            Event {
                time_us: advance(shadow, advance_us),
                kind: EventKind::Syscall {
                    task,
                    call: Syscall::Now,
                },
            }
        }
        Input::UnknownIrq { advance_us, irq } => {
            if shadow.irqs.iter().any(|entry| entry.irq == irq) {
                return;
            }
            Event {
                time_us: advance(shadow, advance_us),
                kind: EventKind::Interrupt { irq },
            }
        }
        Input::TimeBack { back_us } => {
            if back_us == 0 || shadow.time_us < u64::from(back_us) {
                return;
            }
            Event {
                time_us: shadow.time_us - u64::from(back_us),
                kind: EventKind::Alarm,
            }
        }
        Input::SecondBoot => Event {
            time_us: shadow.time_us,
            kind: EventKind::Boot { device_id: None },
        },
    };
    // The event can block or stop the running task, so it is no longer known to be runnable.
    if let Some(task) = running {
        shadow.known_runnable &= !(1 << task.0);
    }
    // A fault report stops the task that it names (SPH-KRN-080), so that task is no longer known to
    // be runnable either.
    if let EventKind::Syscall {
        call: Syscall::ReportFault { task },
        ..
    } = event.kind
    {
        shadow.known_runnable &= !1u32.checked_shl(u32::from(task.0)).unwrap_or(0);
    }
    let outcome = kernel.step(event);
    shadow.check(kernel, outcome, safety_fault);
    // A device ID call of a task that runs on gives the ID of the boot event (SPH-KRN-083).
    let device_id_call = matches!(
        event.kind,
        EventKind::Syscall {
            call: Syscall::DeviceId,
            ..
        }
    );
    if device_id_call && outcome.run == running && running.is_some() {
        assert_eq!(
            outcome.result,
            Some(SyscallReturn::DeviceId(shadow.device_id)),
            "the device ID call gives the ID of the boot event"
        );
    }
}

fuzz_target!(|data: &[u8]| {
    let _ = run(data);
});
