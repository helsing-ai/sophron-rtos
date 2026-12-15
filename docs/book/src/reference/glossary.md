<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Glossary

One word has one meaning in Sophron. The terms of the first table come from the specification
(SPH-OV-020). The terms of the second table are the other terms that the book uses.

## Terms of the specification

| Term | Meaning |
| --- | --- |
| Activation | The interval from the moment a task becomes runnable after a receive, to the moment it next blocks in a receive. |
| Band | The set of tasks with one scope. The safety band holds the safety tasks. The QM band holds the QM tasks. The unclaimed band holds the unclaimed tasks. The order of the bands from the highest is safety, QM, unclaimed. |
| Unclaimed task | A task about whose code Sophron and the integrator claim nothing, for example a third-party operating system. |
| Budget | The maximum processor time that a task can use in one activation. |
| Cell | A statically allocated memory object with one writer task and one or more reader tasks. It holds the latest value. |
| Manifest | The one build input that declares the tasks, memory, cells, interrupts, peripherals and IPC permissions. |
| Notification | One bit in a 32-bit set that each task holds. A post sets bits. A receive clears the bits that it returns. |
| Parts crate | A crate under `demos/` with the suffix `-parts`. It holds the reusable policy of a demonstration system, with no task and no manifest. |
| Period | The fixed interval at which the kernel refills the period budget of a task. Periods start at boot. |
| Period budget | The maximum processor time that a task can use in one period. |
| Plain type | A type that gives a total conversion to a fixed number of 32-bit words, and a total conversion back. Each word pattern gives a valid value. |
| Region plan | The list of memory protection regions for each task, as the build tool allocates them. |
| Ring | A statically allocated memory object with one writer task and one or more reader tasks. It holds a stream of values. |
| Safe state | The state that the integrator declares. The kernel commands it through the architecture shim. |
| Supervisor | The one task that the manifest names to receive fault reports and to restart QM tasks. |
| Task | A unit of execution with its own stack, memory regions and priority. The manifest declares every task. |
| Tick | The period of the kernel time base. |

## Other terms

| Term | Meaning |
| --- | --- |
| Application condition | An item that the integrator supplies for the safety argument. The requirements have the prefix `SPH-AC`. |
| Architecture layer | The part of the architecture shim for one processor architecture: memory protection, fault classification and the context switch. |
| Architecture shim | The code between the processor and the kernel core. It gives the kernel events, and applies each kernel outcome. It holds the shim core, an architecture layer and a chip layer. |
| Block buffer | A memory area that a block client and its block driver task share. A request names the buffer and holds no block data (SPH-PORT-053). |
| Block client | A task that uses a block device through requests to a block driver task, on its own range of blocks. |
| Block driver task | A driver task that owns a block device and serves it to its block clients (SPH-PORT-036). |
| Board | One piece of hardware that runs a Sophron system. A board declaration states its family, its layers, its memory, its peripherals and its controlled pins. |
| Board family | The unit of binary compatibility. A task executable built for a family runs on each board of the family. |
| Bus domain | A group of bus masters to which a bus-level access controller gives one set of permissions. The family names each group of more than one bus master with `[[dma_domain]]`. |
| Chip layer | The part of the architecture shim for one chip: the time base, the alarm, the peripheral preparation and the safe state. |
| Controlled pin | A pin whose level can cause an effect outside the processor. The board declaration states its inactive level and pull. |
| Deadline | A time at which the timer of a task expires. A task can hold more than one deadline on its timer. |
| Demonstration | One complete system on one host or board that shows a property of Sophron. It has requirements with the prefix `DEMO-`. |
| Driver task | A task that owns a peripheral, and serves the operations of the peripheral to other tasks as requests (SPH-PORT-031). |
| Fault bit | The notification bit that the kernel posts to the supervisor for a fault report. The manifest key `fault_bit` gives it. |
| Host port | The architecture shim for POSIX hosts. Each task is a thread of one host process. |
| Image metadata record | The record of the image name, version, source revision, board and manifest hash in a kernel image (SPH-BLD-009). |
| Image table | The configuration of the kernel, which the build tool writes from the manifest. The kernel takes its configuration from no other source. |
| Kernel core | The deterministic state machine that decides which task runs. It takes events from the architecture shim and returns outcomes. |
| Library | A generic crate that a system can use. It holds no code or value that is specific to one application. It has requirements with the prefix `SPH-LIB-`. |
| Monitor task | The task that the manifest names to read the status block. |
| Profile | A property of a crate: `safety`, `qm`, `tool` or `baseline`. The rules of the coding standard that apply to the crate depend on it. |
| QM | Quality managed. Code that is not part of a safety function. |
| Reply | The answer of a receiver task to a request. |
| Request | A message that a task sends to a receiver task that the manifest permits. The kernel blocks the sender until the reply. |
| Restart | The return of a QM task to its boot state, on a system call of the supervisor (SPH-KRN-063). |
| Security domain | A set of tasks that the system trusts with the same information. The integrator decides whether the system accepts each timing channel between two security domains on one processor (SPH-AC-070). |
| Shim core | The part of each architecture shim that is the same on every target. |
| Status block | The memory area in which the shim of a debug build records the state and the counts of each task. |
| Throttled | The state of a task that reached its period budget. The kernel core does not select it until its next period starts. |
| Health task | The optional safety task that takes the health report of each task, records it, and makes a failure of a task with the policy `fault` a fault of that task. |
| Health word | The result of the built-in tests of a task: 0 is a pass, and each other value is a failure code of the task. |
| Watch window | The interval in which a watched task checks in with the watchdog task. |
| Watchdog task | The optional task that watches each task with a watch window, and services the hardware watchdogs. |
