<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Interrupts

In Sophron, an interrupt is a notification to one task. The kernel has no interrupt handler of a
task, and runs no task code in an exception. The kernel posts the bit of the interrupt to its owner
task and masks the interrupt. The owner handles the device in its own activation, then unmasks the
interrupt.

## The owner of an interrupt

The manifest gives each interrupt a number, an owner task and a notification bit (SPH-BLD-001):

```toml
[[irq]]
irq = 49
owner = "card"
bit = 1
```

Each interrupt has an owner that the table holds, and no two interrupts have the same number
(SPH-KRN-004). An interrupt that a safety task uses must not belong to a QM task (SPH-BLD-002).

## Delivery masks the interrupt

On an interrupt event, the kernel posts the bits of the interrupt to its owner, and the outcome
masks the interrupt (SPH-KRN-030). The owner becomes runnable if it waits for that bit. It runs when
it is the runnable task with the highest priority (SPH-KRN-010).

The interrupt stays masked until the owner handles it. An interrupt storm thus costs at most one
notification. It cannot take processor time from a task of higher priority than the owner. At boot,
each interrupt is masked (SPH-KRN-011).

## The owner unmasks the interrupt

The owner unmasks its interrupt when its device is ready for the next interrupt (SPH-KRN-031). An
unmask from a task that does not own the interrupt is a system call violation, and faults the caller
(SPH-KRN-070).

The `client` task of the demonstration system for the host port unmasks interrupt 5 at start, and
again after each delivery (`demos/basic/tasks/src/tasks.rs`):

```rust
sys.unmask_irq(ids::IRQ_5);
loop {
    deadline += 10_000;
    timer.arm(deadline);
    let received = sys.recv(timer.bit() | ids::IRQ_5_BIT, false);
    if received == Received::Notified(ids::IRQ_5_BIT) {
        sys.log("client_irq", 5);
        sys.unmask_irq(ids::IRQ_5);
        continue;
    }
    // The periodic work.
}
```

A bit means at least one event since the last receive of the bit (SPH-PORT-056). The owner reads
the state of its device after each wake, for example the fill level of a FIFO.

## Lines of a shared controller

A shared controller, such as the external interrupt controller of the STM32H7, serves many lines
from one register block. The memory protection unit cannot divide that block between tasks. A task
thus owns a line, not the controller (SPH-PORT-029). The board declaration names each line, its pin
and its edge.

The chip layer connects each line to its pin before the first task starts (SPH-CHIP-H7-011). Before the
shim core gives the interrupt to the kernel core, it asks the chip layer to clear the pending state
of the line (SPH-SHIM-027). The owner thus needs no access to the controller. The lines of one
interrupt belong to one task, because the kernel posts the bits of an interrupt to one owner
(SPH-BLD-021).

## Sources of one interrupt line

One interrupt line can also carry several events from one register, for example the eight bits of a
doorbell. A board declaration can divide such a line into sources (SPH-PORT-066). Each source has a
number above the interrupt lines, and a manifest gives it to a task as an interrupt. Each source
thus has its own owner, its own notification bits and its own mask.

On a trap of the line, the shim core asks the chip layer for the pending sources, and the chip layer
reads and clears them in the hardware. The shim core gives the kernel core one interrupt event for
each pending source that is not masked (SPH-SHIM-048). It holds the event of a masked source, and
gives it after the outcome that unmasks the source (SPH-SHIM-049). The line stays enabled while one
of its sources is not masked (SPH-SHIM-023). The kernel core sees only ordinary interrupts, so its
rules and proofs do not change.

## Interrupts at a restart

A restart masks each interrupt of the task, and the task starts with no pending notification
(SPH-KRN-063). An interrupt can still fire while it is masked. The shim core then holds the event of
a source, a shared controller holds its pending bit, and the interrupt controller of the processor
holds a pending bit for a disabled line. Before any task runs again, the shim core clears each of
these for each interrupt of the restarted task (SPH-SHIM-055, SPH-SHIM-056). A source of another
task on the same line keeps its event.

The flags in the registers of the device are the state of the device. At each start, before it
unmasks its interrupt, the owner brings the interrupt flags and the interrupt enables of its device
to a known state (SPH-PORT-092). A chip layer resets the peripheral of a restarted task only where
the chip permits it (SPH-SUP-011).

## An interrupt or a polling period

A driver task does not wait for its device in a loop. It learns the end of an operation from the
interrupt of the device, or from its timer (SPH-PORT-051). The integrator makes the choice for each
peripheral in the manifest, not in the code (SPH-BLD-028):

- With the interrupt in the manifest, the end of an operation wakes the task. This gives the lowest
  latency.
- With a polling period `poll_us`, the timer wakes the task at that period while an operation runs.
  The interrupt stays off.

The build fails when the manifest gives a peripheral both a polling period and its interrupt, or a
polling period of zero. The start code gives the owner the polling period, and the interrupt with
its bit when the manifest gives it.

A driver task serves both modes with one loop. Before each receive, the loop arms the timer when
the device is busy. The receive waits for the interrupt bit and the timer bit, and accepts requests.
After the task receives the interrupt, it unmasks the interrupt again.

With a polling period, the interrupt bit is zero. The receive then waits only for the timer and for
requests.

## How the target delivers an interrupt

The supervisor call, the alarm interrupt and each device interrupt of the image table have one
exception priority (SPH-ARCH-V7M-010). Thus one kernel entry does not preempt another. The interrupt
controller enables an interrupt of the image table exactly when the last outcome does not mask it.
It keeps each other interrupt disabled (SPH-SHIM-023). An interrupt that the table does not hold, or
an interrupt that is masked, is a violation of the shim contract. The kernel then commands the safe
state (SPH-KRN-006).

## What Sophron does not provide

- **No interrupt service routine in task code.** Task code runs unprivileged, in its own regions
  and budget (SPH-ARCH-V7M-001). An interrupt handler of a task would run outside them.
- **No nested interrupt priorities for tasks.** The owner task handles the interrupt at its own
  priority.
- **No interrupt-safe variants of the system calls.** Only tasks make system calls, so one variant
  of each call is sufficient.
- **No deferred interrupt handling as a separate mechanism.** The owner task is the deferred handler.
