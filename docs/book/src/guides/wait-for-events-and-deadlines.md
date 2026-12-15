<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Wait for several events and deadlines in one task

This guide is for a task that waits for more than one thing: several interrupts or posts, all of a
set of events, or more than one deadline. The kernel gives each task 32 notification bits and one
timer. These patterns build the rest in task code, with no change to the kernel.

## Wait for any of several events

Give each event its own notification bit in the manifest, then receive with the mask of all the
bits. The receive returns when one or more of the bits is pending, and gives each pending bit.

```rust
let received = sys.recv(ids::IRQ_49_BIT | ids::CARD_READY_BIT | timer.bit(), false);
if let Received::Notified(bits) = received {
    if bits & ids::IRQ_49_BIT != 0 {
        // The device ended an operation.
    }
    if bits & timer.bit() != 0 {
        // The timer reached its deadline.
    }
}
```

## Wait for all of a set of events

The receive wakes on any bit of its mask (SPH-KRN-024). To wait for all of a set, keep the bits that
arrived, and receive again until the set is complete.

```rust
const ALL: u32 = ids::GYRO_BIT | ids::ACCEL_BIT | ids::MAG_BIT;
let mut seen = 0;
while seen & ALL != ALL {
    if let Received::Notified(bits) = sys.recv(ALL & !seen, false) {
        seen |= bits;
    }
}
```

The mask of each receive holds only the bits that are still missing, so a bit that arrives two
times does not wake the task again.

## Count events

A pending bit means one or more events since the last receive of the bit, not a count
(SPH-PORT-056). Read the count from the device, for example the fill level of its FIFO, or have the
writer put each event into a ring and drain the ring after each wake.

## Wait for several deadlines

Use a `Deadlines` set over the timer of the task (SPH-PORT-055). Give each deadline an index. Each
method that changes the set arms the timer for the earliest deadline.

```rust
use hs_sophron_task::Deadlines;

const PERIOD: usize = 0;
const RETRY: usize = 1;

let mut deadlines: Deadlines<2> = Deadlines::new();
deadlines.set(&mut timer, PERIOD, sys.now_us() + 10_000);
loop {
    let received = sys.recv(timer.bit() | ids::REPLY_BIT, false);
    let Received::Notified(bits) = received else { continue };
    if bits & ids::REPLY_BIT != 0 {
        deadlines.clear(&mut timer, RETRY);
    }
    if bits & timer.bit() != 0 {
        let reached = deadlines.expired(&mut timer, sys.now_us());
        if reached & (1 << PERIOD) != 0 {
            deadlines.set(&mut timer, PERIOD, sys.now_us() + 10_000);
        }
        if reached & (1 << RETRY) != 0 {
            // Send the request again.
        }
    }
}
```

The set is the only user of the timer in this task: do not call `timer.arm` or `timer.delay_us`
while a deadline is set.

## Bound the wait of a client

A send waits until the receiver replies, faults or restarts. A driver task whose device can stall
shall end the operation after a bounded time and reply with an error, or have a watch window in the
manifest (SPH-PORT-057). A client of such a driver then gets a reply, or a "receiver failed" result
when the watchdog task faults the driver.
