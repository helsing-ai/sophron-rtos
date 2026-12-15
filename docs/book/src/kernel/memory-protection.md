<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Memory protection

On a target with a memory protection unit, each task can read only the memory and peripherals that
the manifest grants to it for reading. It can write only the memory and peripherals that the
manifest grants to it for writing. An access outside these grants faults the task, and does not
change memory that the task has no grant to write (SPH-STK-010).

Spatial isolation is the condition for a QM task to share the processor with a safety task. If a QM
task could write the memory of a safety task, each QM defect would be a potential safety defect.

## Unprivileged tasks

Each task executes unprivileged, on the process stack. The kernel and the shim execute privileged,
on the main stack (SPH-ARCH-V7M-001). The memory protection unit restricts unprivileged code only, so
task code never runs privileged.

The architecture layer enables the memory protection unit with the default memory map disabled for
unprivileged code (SPH-ARCH-V7M-005, SPH-ARCH-V8M-006). A task can then reach no address outside its regions.
No task can change the kernel or interfere with it, and an attempt is a fault of that task
(SPH-STK-066).
While a task runs, the memory protection unit grants access only to the regions of that task
(SPH-SHIM-022).

The context switch saves the complete register state of the task that stops, and restores the
complete state of the task that resumes. This includes the floating-point registers when the task
used them. A task cannot read a register value that another task wrote (SPH-ARCH-V7M-003).

The memory protection unit does not filter a coprocessor instruction, and a coprocessor can reach
hardware that no region describes. On the RP2350, for example, the GPIO coprocessor drives each pin.
Before the first trap, the architecture layer closes each coprocessor to unprivileged code, except
the floating-point unit of a hard-float variant (SPH-SHIM-044). It writes the access value, and does
not keep the value that a boot ROM or an earlier image left.

## The region plan

The build tool gives each task a region plan (SPH-BLD-005). The plan holds one region for each of
these:

- the task code;
- the task data and stack;
- each cell or ring that the task writes, with read and write access;
- each cell or ring that the task reads, with read-only access;
- each peripheral that the task owns, as device memory with no execute access.

Each region obeys the rules of the memory protection unit of the family:

- `pmsav7` (ARMv7-M): a size that is a power of two, at least 32 bytes, and a base aligned to its
  size;
- `pmsav8` (ARMv8-M): a size that is a multiple of 32 bytes, at least 32 bytes, and a base that is
  a multiple of 32.

The family declaration gives the number of regions that a task may use (SPH-PORT-020). The build
tool refuses a plan in which a task needs more regions. It does not merge regions, because a merged
region would widen a grant. Region pressure is a property of the system design, so the build tool
reports it as a defect of the manifest.

The plan depends on the family, not on the board (SPH-PORT-023). A task executable built for a
family thus runs on each board of the family.

Before the first task runs, the shim core checks each region of the image table again
(SPH-SHIM-072). A region that is not a device region must lie in the task code area, the task data
area of the core, or the shared area. The build tool gives the kernel these areas from the family
declaration (SPH-BLD-057). A device region must lie in a register block that the chip layer permits a
task to own. A chip layer permits no block unless it lists one. At a region outside these areas, the
shim core enters the safe state, so a defect of the build tool or of a board declaration cannot give
a task the kernel memory or a control block of the chip.

## Boot validation of the plan

The kernel takes the region plan from the image table (SPH-KRN-003). The architecture layer refuses
a region record that its memory protection unit cannot describe (SPH-ARCH-V7M-005,
SPH-ARCH-V8M-006). The shim core refuses a plan that it cannot apply (SPH-SHIM-003).

## Stack overflow

A stack overflow is a fault of the task, not a corruption of another task. Two hardware measures
give this result:

- **A protection fault on ARMv7-M.** The build tool places the stack so that the address below it
  is outside each region of the task (SPH-ARCH-V7M-008).
- **A stack limit on ARMv8-M.** The process stack limit register holds the stack base of the running
  task (SPH-ARCH-V8M-009). A push below the base faults before the write.

## System calls cannot breach isolation

A request copies bytes between two tasks. The shim core checks each buffer of a system call before
the kernel core sees the call (SPH-SHIM-010). The outbox must lie in a region that the caller may
read. The inbox must lie in a region that the caller may write. A failed check is a memory access
fault of the caller. The [requests chapter](ipc.md) explains the copy.

## Peripherals

A peripheral region belongs to one task. Task code reaches the registers only through the handle
that its start code gives it, with no `unsafe` code in the task (SPH-PORT-042). Other tasks reach the
peripheral through requests to its owner (SPH-PORT-031).

Some register blocks serve the peripherals of more than one task, for example the clock and reset
control. Only the chip layer writes such a block (SPH-SUP-010). Some chip layers isolate only whole GPIO ports.
On such a chip layer, a task must not own a port that holds a pin of a task of a higher band
(SPH-BLD-027).

## DMA

The memory protection unit stops only the processor. A DMA engine can write each address on its bus.
A DMA task owns an engine and starts a transfer only between buffers of its client (SPH-PORT-044).
A driver task can also own an engine whole, for a transfer that starts once and does not stop, such
as a circular receive stream; the engine then serves no other task. The build stops when the buffers
of an engine belong to its owner and to another task (SPH-BLD-061). A peripheral with its own bus
master belongs whole to one driver task (SPH-PORT-045). Each chip layer states its DMA isolation claim in the constant `DMA_ISOLATION`, and the kernel
build compares it with the board declaration (SPH-PORT-062, SPH-BLD-046).

No task can make a bus master write a DMA buffer or a block buffer of a task of a higher band
(SPH-STK-057). A bus-level access controller confines a domain of bus masters, not a task. The
family therefore names each group of bus masters that share one domain, and the build tool gives
each group to one task (SPH-BLD-056). On the S32K358, the Ethernet MAC and the SD host controller
are one such group. The integrator gives the buffers of each bus domain to tasks of one band
(SPH-AC-080). The page [Board declarations](../reference/boards.md) gives the `[[dma_domain]]` key.

## The host port

The host port runs all tasks in one address space. It gives no spatial isolation between tasks
(SPH-HOST-008). The host port is for experiments and tests, not for evidence of isolation.

## What Sophron does not provide

- **No memory shared between tasks except cells, rings and declared buffers.** Each other memory
  belongs to one task.
- **No region granted or changed at run time.** The manifest fixes each grant (SPH-STK-001).
- **No privileged task.** Each task runs unprivileged. The privileged calls of the
  [faults chapter](faults.md) are system calls with a grant in the manifest, not privileged
  execution.
- **No merged regions.** A merged region would grant more than the manifest states.
