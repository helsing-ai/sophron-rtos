// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A test harness: builds image tables and drives the kernel with timed events.

#![allow(dead_code, reason = "each test file uses part of the harness")]

use hs_sophron_kernel::{Event, EventKind, Kernel, Outcome};
use hs_sophron_table::{Band, IrqEntry, TableHeader, TaskEntry, encode};
use hs_sophron_task::{DeviceId, FaultKind, Syscall, SyscallReturn, TaskIndex};

/// The bit that reports a fault to the supervisor in every test table.
pub const FAULT_BIT: u32 = 1 << 31;

/// A boot event with no device ID.
pub const BOOT: EventKind = EventKind::Boot { device_id: None };

/// One task of a test system.
#[derive(Clone, Copy)]
pub struct Spec {
    pub band: Band,
    pub priority: u8,
    pub budget_us: u32,
    pub period_us: u32,
    pub period_budget_us: u32,
    pub send_mask: hs_sophron_task::TaskMask,
    pub post_mask: hs_sophron_task::TaskMask,
    pub grants: u8,
}

pub const fn safety(priority: u8) -> Spec {
    Spec {
        band: Band::Safety,
        priority,
        budget_us: 1_000,
        period_us: 1_000_000,
        period_budget_us: 1_000_000,
        grants: 0,
        send_mask: 0,
        post_mask: 0,
    }
}

pub const fn qm(priority: u8) -> Spec {
    Spec {
        band: Band::Qm,
        priority,
        budget_us: 1_000,
        period_us: 1_000_000,
        period_budget_us: 1_000_000,
        grants: 0,
        send_mask: 0,
        post_mask: 0,
    }
}

pub const fn unclaimed(priority: u8) -> Spec {
    Spec {
        band: Band::Unclaimed,
        priority,
        budget_us: 1_000,
        period_us: 1_000_000,
        period_budget_us: 1_000_000,
        grants: 0,
        send_mask: 0,
        post_mask: 0,
    }
}

impl Spec {
    pub const fn sends(mut self, mask: hs_sophron_task::TaskMask) -> Spec {
        self.send_mask = mask;
        self
    }

    pub const fn posts(mut self, mask: hs_sophron_task::TaskMask) -> Spec {
        self.post_mask = mask;
        self
    }

    /// Grants the privileged calls of SPH-KRN-080 and SPH-KRN-081.
    pub const fn grants(mut self, grants: u8) -> Spec {
        self.grants = grants;
        self
    }

    pub const fn budget(mut self, budget_us: u32) -> Spec {
        self.budget_us = budget_us;
        self
    }

    /// Sets the period and the period budget (SPH-KRN-052).
    pub const fn period(mut self, period_us: u32, period_budget_us: u32) -> Spec {
        self.period_us = period_us;
        self.period_budget_us = period_budget_us;
        self
    }
}

/// Encodes a table with task 0 as the supervisor.
pub fn table(specs: &[Spec], irqs: &[(u8, u8, u32)]) -> Vec<u8> {
    table_with_supervisor(specs, irqs, 0)
}

pub fn table_with_supervisor(specs: &[Spec], irqs: &[(u8, u8, u32)], supervisor: u8) -> Vec<u8> {
    table_with(specs, irqs, supervisor, false)
}

/// Encodes a table, marked as a debug image when `debug_image` is true.
pub fn table_with(
    specs: &[Spec],
    irqs: &[(u8, u8, u32)],
    supervisor: u8,
    debug_image: bool,
) -> Vec<u8> {
    let tasks: Vec<TaskEntry> = specs
        .iter()
        .map(|spec| TaskEntry {
            name: [0; 16],
            band: spec.band,
            priority: spec.priority,
            first_region: 0,
            region_count: 0,
            restart_times: 3,
            restart_window_s: 0,
            budget_us: spec.budget_us,
            stack_bytes: 4096,
            send_mask: spec.send_mask,
            post_mask: spec.post_mask,
            period_us: spec.period_us,
            period_budget_us: spec.period_budget_us,
            grants: spec.grants,
        })
        .collect();
    let irqs: Vec<IrqEntry> = irqs
        .iter()
        .map(|&(irq, owner, bits)| IrqEntry { irq, owner, bits })
        .collect();
    let header = TableHeader {
        task_count: 0,
        irq_count: 0,
        region_count: 0,
        region_limit: 0,
        mpu_flags: 0,
        supervisor,
        fault_bits: FAULT_BIT,
        debug_image,
        core: 0,
        task_capacity: hs_sophron_task::TASK_CAPACITY,
        interrupt_capacity: hs_sophron_task::INTERRUPT_CAPACITY,
    };
    let len = hs_sophron_table::table_len(
        u8::try_from(tasks.len()).unwrap(),
        u8::try_from(irqs.len()).unwrap(),
        0,
    );
    let mut buffer = vec![0u8; len];
    let len = encode(&header, &tasks, &irqs, &[], &mut buffer).expect("test table encodes");
    buffer.truncate(len);
    buffer
}

/// Drives a kernel and keeps the time.
pub struct Harness {
    pub kernel: Kernel,
    pub time_us: u64,
    pub last: Outcome,
}

impl Harness {
    pub fn boot(specs: &[Spec], irqs: &[(u8, u8, u32)]) -> Harness {
        Harness::boot_table(&table(specs, irqs))
    }

    pub fn boot_table(bytes: &[u8]) -> Harness {
        Harness::boot_with_id(bytes, None)
    }

    /// Boots with a boot event that carries `device_id` (SPH-KRN-085).
    pub fn boot_with_id(bytes: &[u8], device_id: Option<DeviceId>) -> Harness {
        let mut kernel = Kernel::INITIAL;
        kernel.load(bytes);
        let last = kernel.step(Event {
            time_us: 0,
            kind: EventKind::Boot { device_id },
        });
        Harness {
            kernel,
            time_us: 0,
            last,
        }
    }

    pub fn event(&mut self, advance_us: u64, kind: EventKind) -> Outcome {
        self.time_us += advance_us;
        self.last = self.kernel.step(Event {
            time_us: self.time_us,
            kind,
        });
        self.last
    }

    /// Makes a system call from the running task, 1 µs after the previous event.
    pub fn call(&mut self, call: Syscall) -> Outcome {
        let task = self.last.run.expect("a task runs");
        self.event(1, EventKind::Syscall { task, call })
    }

    /// The running task blocks in a receive on every notification bit.
    pub fn block(&mut self) -> Outcome {
        self.call(Syscall::Recv {
            mask: u32::MAX,
            accept_requests: true,
        })
    }

    pub fn fault(&mut self, kind: FaultKind) -> Outcome {
        let task = self.last.run.expect("a task runs");
        self.event(1, EventKind::Fault { task, kind })
    }

    pub fn alarm(&mut self) -> Outcome {
        let alarm = self.last.alarm_us.expect("an alarm is armed");
        let advance = alarm - self.time_us;
        self.event(advance, EventKind::Alarm)
    }

    pub fn irq(&mut self, irq: u8) -> Outcome {
        self.event(1, EventKind::Interrupt { irq })
    }

    pub fn running(&self) -> Option<u8> {
        self.last.run.map(|task| task.0)
    }

    /// Blocks tasks until `index` runs.
    pub fn run_until(&mut self, index: u8) {
        for _ in 0..40 {
            if self.running() == Some(index) {
                return;
            }
            self.block();
        }
        panic!("task {index} never ran; last outcome {:?}", self.last);
    }
}

pub fn notified(bits: u32) -> Option<SyscallReturn> {
    Some(SyscallReturn::Notified(bits))
}

/// A send of `len` payload bytes, with a reply capacity of `reply_capacity` bytes.
pub const fn send(to: u8, op: u16, len: u16, reply_capacity: u16) -> Syscall {
    Syscall::Send {
        to: TaskIndex(to),
        op,
        len,
        reply_capacity,
    }
}

pub const fn task(index: u8) -> TaskIndex {
    TaskIndex(index)
}
