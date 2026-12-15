<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Bands, priorities and budgets

The Sophron scheduler is a strict fixed-priority, preemptive scheduler with three bands. Each task has
a budget for each activation and a budget for each period. The kernel enforces both budgets with
one alarm, and has no periodic tick.

## Priority is the position in the table

The priority of a task is its position in the task table. Task 0 has the highest priority
(SPH-KRN-004). The table holds from 1 task up to the task capacity of the build: 32, 64 or 128,
and 32 by default (SPH-KRN-087). Thus no two tasks have the same priority, and each priority
comparison is a bit operation on a task mask with one bit for each task of the capacity.
[Set the task capacity](../guides/set-the-task-capacity.md) tells how to choose another capacity.

The build tool refuses a manifest in which the `priority` of a task is not its position. The kernel
refuses an image table that breaks the same rule (SPH-KRN-004).

## The safety band is above the QM band, and the QM band is above the unclaimed band

Each task is in one of three bands:

- the **safety band** holds the tasks of the safety function and the supervisor;
- the **QM band** holds the tasks whose code a quality management process controls;
- the **unclaimed band** holds the tasks about whose code nothing is claimed, for example a
  third-party operating system (SPH-STK-052).

Each safety task has a higher priority than each QM task, and each QM task has a higher priority
than each unclaimed task (SPH-STK-012). The supervisor is a safety task (SPH-KRN-004). The build
tool and the kernel each refuse another order (SPH-BLD-002, SPH-KRN-004).

With strict priority and contiguous bands, a lower band is invisible to a higher band, except
through the kernel itself. No task can delay the start of a runnable task of a higher band by more
than the kernel worst-case preemption latency (SPH-STK-012). The temporal argument then needs only
the kernel latency, not an analysis of each task of the lower band.

The communication rules keep this property. A task may send only to a task of higher priority, and
no task may post to a task of a higher band (SPH-KRN-004). Thus no task waits for a task of a lower
band (SPH-STK-013). The [requests chapter](ipc.md) explains the send rule.

The unclaimed band gets the protection from the QM band that the QM band gets from the safety band.
Thus a third-party operating system in an unclaimed task does not lower the claim of the QM band.
An unclaimed task also owns no bus master, because the memory protection unit does not stop a DMA
transfer (SPH-STK-053).

## Strict preemptive selection

After each event, the kernel names the runnable task with the highest priority, or no task
(SPH-KRN-010). An event can be a system call, an interrupt, an alarm or a fault. An event that makes
a higher-priority task runnable gives that task the processor in the same outcome, so preemption is
immediate.

When no task is runnable, the architecture layer waits for an interrupt in an idle context of its
own (SPH-ARCH-V7M-011). The idle context is not a task, and uses no slot of the table. The
[low power chapter](low-power.md) explains it.

## The budget of an activation

An activation is the execution of a task between two receives. The kernel adds the time between two
events to the used budget of the task that ran between them. When a receive returns, the kernel sets
the used budget to zero (SPH-KRN-050). Thus time that a task spends preempted or blocked is not
charged to it.

When the used budget is more than the budget, the kernel faults the task with the kind
`BudgetOverrun` (SPH-KRN-051). The fault policy of the band then applies: the supervisor can restart
a QM task, and for a safety task the kernel commands the safe state (SPH-KRN-062). The budget comes
from `budget_us` in the manifest, and must be greater than zero (SPH-KRN-004).

The `hog` task of the demonstration system for the host port overruns its budget of 10 ms on each
fourth activation (`demos/basic/tasks/src/tasks.rs`):

```rust
loop {
    deadline += 20_000;
    timer.arm(deadline);
    sys.recv(timer.bit(), false);
    activation += 1;
    let work_us: u64 = if activation.is_multiple_of(4) { 50_000 } else { 2_000 };
    spin_for(sys, work_us);
}
```

The kernel stops `hog` at the end of its budget. The other tasks keep their processor time.

## The budget of a period

The budget of an activation does not bound the number of activations. A task whose activations come
faster than the design assumes could still take each processor cycle from the tasks below it. The
period budget closes this gap.

The kernel adds the time between two events to the period use of the task that ran between them. At
the start of each period of a task, its period use goes to zero. The first period starts at the boot
event (SPH-KRN-052). A restart does not change the period use or the start of the period, so a task
in a restart loop is also bounded.

When the period use reaches the period budget, the kernel does not select the task until its next
period starts. The task then continues where it stopped (SPH-KRN-053). This is not a fault. A burst
of interrupts is a property of the schedule, not a defect of the task. The wait keeps the effect
inside the task, and the tasks of lower priority keep their processor time.

The kernel refuses to boot when a task has one of these values (SPH-KRN-054):

- a period of zero, or a period budget of zero;
- a period budget greater than the period;
- a budget greater than the period budget.

The last rule keeps the overrun monitor effective. With a period budget below the budget, the task
would wait in each activation before it could overrun.

## One alarm and no tick

The kernel needs control at each timer deadline and at each budget limit, and at no other time. Each
outcome gives the earliest of these times as the next alarm (SPH-KRN-022, SPH-KRN-053). The kernel
thus has no periodic interrupt.

The shim core gives the alarm event no later than the alarm time plus the alarm latency that the
chip layer declares (SPH-SHIM-014). A late alarm lengthens the time for which a task can overrun its
budget, so the alarm latency is part of the timing argument.

## What Sophron does not provide

- **No time slicing between tasks of equal priority.** No two tasks have the same priority.
- **No priority inheritance and no priority ceiling.** A task never waits for a task of lower
  priority. A send goes only to a higher-priority task, and Sophron has no lock that two tasks share.
  Without such a wait, priority inversion cannot occur, and a protocol against it has no function.
- **No change of priority at run time.** The priority is the position in the table.
- **No idle task and no idle hook.** The idle context is part of the architecture layer
  (SPH-ARCH-V7M-011).

Budgets for a release must come from a worst-case execution time analysis on the target. Budgets
that the host port measures are not evidence. The response time of a safety task includes the time
of each kernel entry and of each restart of a lower-band task (SPH-AC-083). The budgets also hold
while each bus master of a lower band makes the most use of the bus (SPH-AC-069).
