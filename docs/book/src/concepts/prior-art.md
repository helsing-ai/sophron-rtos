<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Inspiration and prior art

Sophron takes ideas from several operating systems. It contains the kernel code of none of them.
This page states, for each system, what Sophron took and what Sophron does differently. The last
section lists the third-party code that the repository does hold.

## Hubris

Hubris is the microcontroller operating system of Oxide Computer Company. It is written in Rust,
and runs on Arm Cortex-M.

Sophron took these ideas from Hubris:

- **The static task table.** A Hubris application declares each task in one file at build time. No
  task is created at run time. The Sophron manifest has the same role.
- **One executable for each task.** Hubris compiles each task on its own, and links the tasks into
  one image. Sophron also builds each task as its own executable.
- **The supervisor.** A Hubris supervisor task receives the faults of the other tasks, and restarts
  them. The Sophron supervisor has the same role for the QM tasks.
- **Send, receive and reply.** A Hubris task sends a message, and waits for the reply. The receiver
  replies when it is ready. Sophron requests and replies follow this model.
- **Debug tooling that shows the tasks.** Humility, the Hubris debugger, reads the tasks of an
  image. The Sophron debug proxy shows each task of a target as a gdb thread.

Sophron does these things differently:

- **No leases.** A Hubris lease lets a server read or write the memory of a client during a
  request. Leases are the most complex part of the Hubris kernel. A Sophron request copies a bounded
  payload of 128 bytes at most. A block buffer that the manifest shares between a client and its
  driver task carries larger data.
- **Budgets.** Sophron enforces a processor budget for each activation and for each period. The
  Hubris kernel enforces no budget.
- **Two bands.** Sophron puts each task in the safety band or the QM band, with different fault
  rules. At a fault of a safety task, the kernel commands the safe state, and no operation restarts
  the task.
- **A pure kernel core.** Each Sophron kernel decision is one call of a pure function, which runs
  on a host. This gives unit tests, fuzzing and bounded proofs of each decision.
- **The same task executable on each board of a family.** A Sophron task holds no address of a
  board.

Sophron is a new implementation, not a fork, because its design removes the leases. It holds no
Hubris code.

## The L4 family and seL4

L4 is a family of microkernels. seL4 is the member of the family with a formal proof of functional
correctness.

Sophron took these ideas from the L4 family:

- **A minimal kernel.** An L4 kernel holds only the mechanisms that must be privileged. Drivers,
  file systems and protocols are user-level servers. The Sophron kernel holds no driver, and a
  driver task serves each peripheral.
- **IPC at the centre.** In L4, tasks cooperate through messages that the kernel passes. Sophron
  tasks also cooperate through requests, replies and notifications.
- **Formal proof.** seL4 shows that a kernel can carry a proof. Sophron uses proof where it costs
  the least: bounded proofs with Kani on the kernel step, and an F\* proof of the restart policy.

Sophron does these things differently:

- **No capabilities.** seL4 controls access with capabilities, which a task can pass and revoke at
  run time. A Sophron permission is a line of the manifest, and does not change at run time.
- **No full functional proof.** The Sophron proofs are bounded, and cover named properties. They do
  not prove that the code refines a specification.
- **No dynamic memory in the kernel.** All Sophron kernel state has a size fixed at compile time.

## FreeRTOS

FreeRTOS is a small real-time kernel for microcontrollers, with a wide range of ports.

Sophron took these ideas from FreeRTOS:

- **Task notifications.** A FreeRTOS direct-to-task notification sets bits in a value that each task
  holds. A Sophron task holds 32 notification bits. A post sets bits, and a receive clears the bits
  that it returns.
- **The structure of the documentation.** The FreeRTOS documentation leads from getting started to
  the kernel features, the supported devices and the libraries. This book follows the same order.
- **A port with memory protection.** The FreeRTOS MPU port runs restricted tasks in unprivileged
  mode, each with its own regions.

Sophron does these things differently:

- **Each task is restricted.** On a target with a memory protection unit, each Sophron task runs
  unprivileged with its own regions. No task runs privileged.
- **Static only.** FreeRTOS can create a task, a queue or a semaphore at run time. Sophron creates
  nothing at run time.
- **No shared kernel objects.** Sophron has no queue, semaphore or mutex. Cells and rings carry data
  between tasks without a lock, and requests carry commands.

## Zephyr

Zephyr is a real-time operating system of the Linux Foundation, with support for many boards.

Sophron took these ideas from Zephyr:

- **Board declarations.** Zephyr describes the hardware of a board in devicetree, outside the code.
  A Sophron board declaration in `boards/` gives the memory, the peripherals, the bus devices and
  the controlled pins of a board, outside the code.
- **User mode and memory domains.** A Zephyr user thread runs unprivileged. A memory domain
  groups the memory partitions that a set of threads share. A Sophron cell is a region that the
  writer and its readers share.
- **A wait for several events.** `k_poll` lets a Zephyr thread wait for any of several events. A
  Sophron receive waits for any bit of a mask: a notification, an interrupt or the timer.

Sophron does these things differently:

- **TOML, not devicetree.** A Sophron declaration is a TOML file. A declaration does not include or
  extend another declaration, so each value is stated in one place.
- **A board family.** A Sophron family fixes the task areas and the region count. Each board of the
  family then runs the same task executables.
- **Static only.** Zephyr can create threads and change memory domains at run time.

## RIOT

RIOT is an operating system for small connected devices.

Sophron took these ideas from RIOT:

- **A native host port.** RIOT runs as a process of the host operating system. The Sophron host port
  runs a system as threads of one process on macOS or Linux, with the same kernel decisions.
- **Uniform driver interfaces.** RIOT gives one peripheral interface on each board. A Sophron driver
  task serves its peripheral through common traits, such as `embedded-io`, `embedded-nal` and the
  block device interface.
- **The structure of the README.** The Sophron `README.md` takes its order of sections from
  the RIOT README. The order is the purpose, the start, the features, the targets, the
  documentation, the contribution and the licence.

Sophron does these things differently:

- **No memory protection on the host.** The Sophron host port gives no spatial isolation. Its
  budgets include the jitter of the host operating system. It is not evidence for a target.
- **Isolation on the target.** Sophron isolates each task with the memory protection unit.

## Tock

Tock is an operating system in Rust for microcontrollers. The Sophron `README.md` does not name Tock
as a source. This section compares the two, because the designs are similar in one area.

A Tock capsule is a driver in safe Rust. It runs in the kernel, and the type system isolates it. A
Tock grant is memory of a process that the kernel lends to a capsule for the state of that process.

A Sophron driver task is also safe Rust: it holds no `unsafe` code for its peripheral, because the
start code gives it a handle. The isolation is different. A Sophron driver task runs outside the
kernel, and the memory protection unit isolates it. Each client of a block driver task gets its own
range of blocks and its own block buffer in the manifest. This has a role like a grant, but the
build tool allocates it, not the kernel at run time.

## Third-party code in the repository

The repository holds third-party code in these crates. None of them is kernel code. Each one is a
QM or Baseline crate, and goes only into a QM task.

| Crate | Origin | Licence |
| --- | --- | --- |
| `crates/lib/usb-device` | `usb-device` 0.3.2 | MIT |
| `crates/lib/usbd-serial` | `usbd-serial` 0.2.2 | MIT |
| `crates/lib/exfat` | `exfat-slim`, substantially rewritten | Apache-2.0 |

[Licensing](licensing.md) gives the changes to each crate and the terms of each licence.
