<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Notifications

A notification is the only asynchronous signal in Sophron. Each task has a word of 32 notification
bits. Posts, interrupts, the timer of the task
and fault reports set bits in this word. A task waits for any set of its bits with one
receive.

## Post

A post sets the named notification bits of the named task (SPH-KRN-023). It does not block the
sender, so a post cannot make a task wait. The manifest gives the tasks that a task may post to,
with `posts_to`. A post that the image table does not permit is a system call violation, and faults
the sender (SPH-KRN-070).

No QM task may post to a safety task (SPH-KRN-004). A QM task must not wake a safety task
outside its design. A QM task that must reach a safety task sends a request. The safety task then
decides when it takes the request.

The supervisor checks in with the watchdog task by a post that names the watchdog task and its
check-in bit.

## Receive

A receive names a notification mask, and states whether it accepts requests (SPH-KRN-024). The
kernel completes it in this order:

1. If pending bits are in the mask, the receive returns those bits and clears them.
2. If the receive accepts requests and a task waits to send to the caller, the receive returns a
   request. It is the request of the waiting sender with the highest priority.
3. Otherwise, the caller blocks until step 1 or step 2 applies.

Notifications come first. A queue of requests thus never delays an interrupt or a timer. A pending
bit outside the mask stays pending, and a later receive with that bit in its mask returns it.

A task that waits for its timer or for an interrupt receives with the bits of both
(`demos/basic/tasks/src/tasks.rs`):

```rust
let received = sys.recv(timer.bit() | ids::IRQ_5_BIT, false);
if received == Received::Notified(ids::IRQ_5_BIT) {
    sys.log("client_irq", 5);
    sys.unmask_irq(ids::IRQ_5);
    continue;
}
```

When a receive returns, the kernel also sets the used budget of the task to zero (SPH-KRN-050). Each
receive thus ends one activation.

## Where the bits come from

The bits of a task have these sources:

- **Posts.** Another task posts bits that the two tasks agree on.
- **Interrupts.** The manifest gives each interrupt an owner task and a bit (SPH-BLD-001). The
  kernel posts the bit when the interrupt occurs (SPH-KRN-030).
- **The timer.** The build tool gives the timer the lowest free bit of the task (SPH-BLD-017). A
  free bit is not the bit of an interrupt of the task, and is not the fault bit. The generated code names it, and task code reads
  it with `timer.bit()`.
- **Fault reports.** The kernel posts the fault bits of the manifest to the supervisor when a QM
  task faults (SPH-KRN-061).

The generated declarations give a constant for each bit, for example `ids::IRQ_5_BIT`. Task code
uses the constants, not bit numbers.

## A bit means at least one event

A post sets a bit. It does not count (SPH-KRN-023). A task takes a pending bit as one or more events
since its last receive of the bit, not as a count (SPH-PORT-056). A task that needs the number of
events reads it from the device, or from a ring.

This rule follows from the interrupt design. An interrupt stays masked until its owner unmasks it
(SPH-KRN-031). The owner reads the state of its device after each wake. A count in the kernel would
hold nothing that the device does not hold.

The guide [Wait for events and deadlines](../guides/wait-for-events-and-deadlines.md) shows how to
wait for any event of a set, and for all events of a set. It also shows how to count events.

## What Sophron does not provide

- **No counting semaphore.** A bit does not count, for the reason above. A ring gives each event to
  the reader in order, with a count of lost events (SPH-CELL-021).
- **No binary semaphore or event group as a separate object.** The notification word of the task is
  the event group. The task that receives a bit owns it, so no object exists that two
  tasks can contend for.
- **No wait for all bits in the kernel.** The receive wakes on any bit of its mask. The guide above
  shows the loop that waits for all of a set.
- **No timeout on a receive.** The task arms its timer, and adds the timer bit to the mask. One
  mechanism then serves each wait.
- **No payload in a notification.** Data goes through a cell, a ring or a request.
