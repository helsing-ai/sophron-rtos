<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Timers and deadlines

Each task has one timer. The timer posts a notification bit to its task at an absolute deadline.
The task library builds periodic work, delays and several deadlines on this one timer. The kernel
thus needs no timer queue.

## Time

The time system call returns the time of the event that carries the call, in microseconds
(SPH-KRN-020). The time never goes back, and does not wrap within 100 years of operation
(SPH-SHIM-013). The shim core gives the time with each event. A shim that gives an earlier time
breaks its contract, and the kernel commands the safe state (SPH-KRN-006).

```rust
let now = sys.now_us();
```

The chip layer gives the time from a hardware counter. On the STM32H7 it is a 32-bit timer that
counts at 1 MHz, extended to 64 bits in software (SPH-CHIP-H7-007).

## One timer for each task

A task arms its timer with an absolute deadline and a set of notification bits, and can disarm it.
When a task arms its timer, the new deadline replaces the previous deadline. At the first event at
or after the deadline, the kernel posts the bits to the task and disarms the timer (SPH-KRN-021).

One timer with notification delivery covers periodic work, timeouts and driver waits with one
mechanism. The kernel holds one deadline for each task, and its next alarm is the earliest of them
(SPH-KRN-022).

## The timer handle

The start code gives each task one `Timer` handle. It holds the timer of the task and the
notification bit of the timer (SPH-PORT-013). Task code does not create a timer handle. Only the
handle arms and disarms the timer (SPH-PORT-014).

The build tool gives the timer the lowest free bit of the task (SPH-BLD-017). A free bit is not the
bit of an interrupt of the task, and is not the fault bit. A task thus cannot use one bit for its timer and for an interrupt.

Each operation of the handle needs exclusive access to it (`&mut self`). The compiler thus proves
that a period and a delay do not use the timer at the same time.

## Periodic work

A periodic task arms its timer for the next deadline, then receives the timer bit. The deadline is
absolute, so the period does not drift when an activation is late. This is the `sensor` task of the
demonstration system for the host port (`demos/basic/tasks/src/tasks.rs`):

```rust
let mut deadline = sys.now_us();
loop {
    deadline += 1_000;
    timer.arm(deadline);
    sys.recv(timer.bit(), false);
    // The work of one period.
}
```

## A blocking delay

`Timer::delay_us` blocks the task for at least the given number of microseconds (SPH-PORT-013).
While the task waits, the kernel does not charge it processor time, and lower-priority tasks run.
The delay returns only when the time has elapsed, also when the timer bit was pending before the
call. After the delay, the timer is disarmed.

A task that blinks an LED uses two delays:

```rust,ignore
loop {
    led.set(true);
    timer.delay_us(HALF_PERIOD_US);
    led.set(false);
    timer.delay_us(HALF_PERIOD_US);
}
```

A device bring-up sequence can have waits between register writes. A blocking delay keeps the sequence
in the order of the datasheet. A device operation that recurs while the task serves other events
returns its wait as a value instead (SPH-PORT-010).

The Safety crate `hs_sophron_safe_io` gives `TimerDelay`, an implementation of the `embedded-hal` `DelayNs`
trait that borrows the timer handle (SPH-PORT-016). A sensor driver that takes `DelayNs` then runs
unchanged in a task. The delay is never shorter than the request.

## Several deadlines

A task with a period, a protocol timeout and a retry has several deadlines and one timer. The
`Deadlines` set of the task crate multiplexes them in task code (SPH-PORT-055). Each method that
changes the set arms the timer for the earliest deadline through the handle, or disarms the timer
when no deadline is set. After the timer posts its bit, `expired` gives each deadline that the
current time reached, as bit `i` for deadline `i`. It then arms the timer for the next deadline.

```rust
use hs_sophron_task::Deadlines;

const PERIOD: usize = 0;
const RETRY: usize = 1;

let mut deadlines: Deadlines<2> = Deadlines::new();
deadlines.set(&mut timer, PERIOD, sys.now_us() + 10_000);
// After the timer bit arrives:
let reached = deadlines.expired(&mut timer, sys.now_us());
if reached & (1 << RETRY) != 0 {
    // Send the request again.
}
```

The set is then the only user of the timer in the task. The guide
[Wait for events and deadlines](../guides/wait-for-events-and-deadlines.md) gives the complete
pattern.

## What Sophron does not provide

- **No software timer objects and no timer service task.** One timer for each task with a set in
  task code gives the same function, and the kernel needs no timer queue (SPH-PORT-055).
- **No timer callback.** A callback would run code outside the context, the budget and the
  regions of its task. The timer posts a bit, and the task does the work in its own activation.
- **No periodic tick.** The kernel arms one alarm for the earliest deadline or budget limit
  (SPH-KRN-022).
- **No relative deadline in the kernel.** The kernel takes an absolute deadline. `delay_us` adds the
  current time in task code.
