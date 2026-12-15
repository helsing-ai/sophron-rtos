<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# What Sophron is

Sophron is a static task executor for one microcontroller core. It lets safety-related tasks and
quality-managed (QM) tasks share the core with freedom from interference. This page explains the
problem that Sophron solves, the parts that it holds, and the limits of what it does.

## The problem

An embedded controller runs functions of different integrity on one processor. A control loop or an
actuator output can be part of a safety function. A recorder, a file system or a network stack is
often quality-managed code. QM code may be larger, and may change more often.

On a cooperative executor, all functions share one address space and one thread of control. A
function that blocks delays each other function. A wild write in a QM function can change the data
of a safety function. The integrity of the safety function then depends on each line of the QM
code.

Sophron removes that dependency. A defect in a QM task stops that task only. It cannot change the
memory of a safety task, and it cannot delay a safety task by more than a bounded latency.

## The parts of Sophron

Sophron holds these elements:

- **The kernel.** A pure state machine, `Kernel::step`, makes each decision. It takes one event and
  gives one outcome. It does no input or output, and holds no code for an architecture.
- **The shim.** The shim core, an architecture layer and a chip layer turn processor traps into
  kernel events. They apply the outcomes to the hardware.
- **The cell library.** Single-writer cells and rings carry data between tasks without a lock.
- **The supervisor.** One safety task receives the fault reports, and restarts QM tasks by a policy.
- **The build tool.** `sophron-build` turns the manifest into the image table, the region plan, the
  linker scripts and the start code of each task.
- **The host port.** The same tasks run as threads of one process on macOS or Linux, for
  development and experiment.

Each element outside this list is application code or library code. Drivers, file systems and
protocols are tasks, outside the kernel. The size of the kernel does not change with the number of
tasks.

## What the kernel gives a task

A task gets these services from the kernel:

- Fixed-priority preemptive scheduling. Each safety task has a higher priority than each QM task.
- A processor budget for each activation, and a budget for each period.
- Notification bits, which a task posts to another task.
- A request with a bounded payload, and its reply. The kernel copies each payload.
- A timer for each task, and a monotonic time.
- Interrupts, each with one owner task.

Cells and rings are memory that the region plan shares between a writer and its readers. A publish
and a read do not enter the kernel.

## What the manifest fixes

One manifest declares the system. It declares the tasks, their bands, priorities, budgets and
stacks. It declares the cells and rings, the interrupts, the peripherals, and the peers that each
task can send or post to. Sophron gives no operation that creates a task, allocates memory or grants
a permission at run time.

The board declarations in `boards/` give the memory and the peripherals of each board. The build
tool reads both, and refuses a manifest that breaks a rule.

## What happens at a fault

These events are task faults:

- A memory access outside the grants of the task.
- A budget overrun.
- An undefined instruction.
- A stack overflow.
- A system call that the manifest does not permit.

The kernel answers a task fault by band:

- At a fault of a QM task, the kernel stops that task and reports the fault to the supervisor. The
  supervisor can restart the task, up to N times in T seconds.
- At a fault of a safety task, the kernel commands the safe state and stops each task. The board
  declaration names the controlled pins that the safe state makes inactive.

Sophron gives no operation that restarts a safety task.

## Security

The isolation that protects a safety task from a QM defect also protects a task from a hostile task.
The manifest is the complete information flow policy of the system: data moves from one task to
another task only through a channel that the manifest declares (SPH-STK-050).

Sophron holds no key, no random bit generator and no authentication of a peer. The application
conditions in `docs/requirements/93-application-conditions.sdoc` state what the integrator supplies.
Examples are the authenticity check of the boot path, the protection of the signing key, the locked
debug port, and a decision on the timing channels between security domains.
[Security](security.md) explains the claim, the attacker model and the conditions.

## Where Sophron runs

Sophron runs on Arm Cortex-M cores with the ARMv7-M or the ARMv8-M memory protection unit, on
emulated boards in QEMU and on development boards. One kernel runs on each core, and multicore
support is experimental. The host port runs the same task code on macOS and Linux, but gives no
memory protection. [Targets and board families](../targets/targets.md) lists each board, and the
[support matrix](../support-matrix.md) gives the support level of each one.

## What Sophron is not

Sophron is not a general-purpose operating system. These limits are part of the design:

- It has no heap, no dynamic task creation, and no file system in the kernel.
- Its multicore support is experimental, and Helsing excludes it from the claim of a release.
- It does not isolate DMA on each target. The memory protection unit does not stop a bus master.
  On an STM32H7 board, a task that owns a bus master can write each memory area that the bus master
  reaches.
