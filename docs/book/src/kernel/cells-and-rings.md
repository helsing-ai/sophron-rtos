<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Cells and rings

Cells and rings move data between tasks with no kernel call and no lock. A cell holds the latest
value of a type. A ring holds a stream of values in order. Each cell and each ring has one writer
task, and any number of reader tasks. The manifest declares each of them.

The cell library is in `crates/kernel/cell`.

## Why no kernel call and no lock

A publish and a read make no system call, take no lock and disable no interrupt. Each access to
the shared memory is an atomic access (SPH-CELL-002). A reader that cannot block cannot cause
priority inversion. The atomic accesses keep the concurrent access defined in the Rust memory
model. The model checker and the compiler then agree on what the code does.

The memory protection unit enforces the direction of the data. Only the writer task has a writable
region over a cell or ring. Each reader has a read-only region over it (SPH-BLD-005). No task reads
a cell or ring that a task of a lower band writes. The build tool refuses such a manifest
(SPH-BLD-002). QM data thus reaches a safety task only through a request, which the safety task
checks.

## Declare a cell or a ring

The manifest gives the name, the value type, the size of the value in 32-bit words, the writer and
the readers. A ring also gives its number of slots (SPH-BLD-001). These entries are from the
demonstration system for the host port (`demos/basic/manifest.toml`):

```toml
[[cell]]
name = "reading"
value_type = "u64"
words = 2
writer = "sensor"
readers = ["monitor", "client"]

[[cell]]
name = "samples"
value_type = "u32"
words = 1
slots = 64
writer = "sensor"
readers = ["client"]
```

The entry with `slots` is a ring.

## Plain types only

A cell or ring holds only a plain type. A plain type declares its number of words and two total
conversions, to words and from words (SPH-CELL-001). The cell library refuses at compile time a type
that does not declare that it is plain. It also refuses a type whose number of words is different
from the number of words of the cell.

A reader can see the words of a value while the writer changes them. A total conversion from words
means that a torn read gives a wrong value, which the sequence check detects. A torn read never
gives undefined behaviour. The cell library thus needs no `unsafe` code.

The guide [Declare a plain type](../guides/declare-a-plain-type.md) shows how to declare a structure
plain.

## The cell: the latest value

A publish writes the value and increments the publish count. It completes in a number of steps that
depends only on the size of the type (SPH-CELL-011). The writer is often the higher-priority stage,
so its execution time must not depend on its readers.

A read returns a value that one publish wrote completely, with the count of publishes up to that
value. It returns no value when no publish has completed, or when four attempts in sequence each
overlapped a publish (SPH-CELL-010). The bound on the attempts gives the read a bounded execution
time. A reader that gets no value treats the data as not fresh.

The `sensor` task publishes, and the `monitor` task reads (`demos/basic/tasks/src/tasks.rs`):

```rust
// In the sensor task, the writer.
handles.reading_writer.publish(&count);

// In the monitor task, a reader.
let Some((_, count)) = handles.reading_reader.read() else {
    sys.log("monitor_no_reading", 0);
    continue;
};
```

The publish count lets a reader detect a value that did not change since its last read. When the
writer has a lower priority than the reader, the integrator states the longest time for which the
reader accepts one publish count. The reader treats an older value as not fresh (SPH-AC-086).

## The ring: a stream in order

A ring holds a fixed number of slots, a power of two from 2 to 65536 (SPH-CELL-020). A push writes
the value into the slot after the last pushed value. When the ring is full, the push overwrites the
oldest value. The writer never waits for its readers, so its timing stays independent of them.

Each reader holds its own cursor and its own count of lost values, in its own memory
(SPH-CELL-021). A read returns the next value in push order that the writer has not overwritten.
When the writer overwrote values that the reader did not read, the read adds their number to the
count of lost values. The ring memory is then read-only for each reader, so a reader cannot change
what another reader sees.

A read returns one of these results (SPH-CELL-022):

- `RingRead::Value` holds the next value;
- `RingRead::Empty` means that no new value exists;
- `RingRead::Retry` means that four attempts each overlapped a push into the slot.

The `client` task drains the ring after each wake:

```rust
let mut drained = 0i64;
while let RingRead::Value(_) = handles.samples_reader.read() {
    drained += 1;
}
sys.log("client_lost", i64::try_from(handles.samples_reader.lost()).unwrap_or(i64::MAX));
```

## Initial value and the writer handle

A cell or ring is constructible at compile time, with each byte of its storage set to zero
(SPH-CELL-003). The shim core sets each writable region to zero at boot (SPH-SHIM-004).

Only the start code that the build tool generates for the writer task makes a writer handle
(SPH-CELL-004). A restarted writer gets its writer handle from the same start code. The manifest,
the generated handles and the memory protection unit thus enforce the single writer, not a flag at
run time. A restart does not set the cell to zero again, so the readers keep the last value.

The kernel can stop a writer during a publish. The cell then holds the words of an incomplete
publish, and the restart does not change them. A read returns no value until the restarted writer
completes a publish. The count of that publish is one more than the count of the last complete
publish (SPH-CELL-012).

The kernel can also stop a writer during a push. The slot then holds the words of an incomplete
push, with an odd sequence, and the push count does not change. A read of that slot returns
`RingRead::Retry` until the restarted writer completes a push. The restarted writer pushes into the
same slot with the same push number, so a reader sees no gap and counts no false loss
(SPH-CELL-023).

## What Sophron does not provide

- **No mutex and no shared memory with a lock.** A lock that two tasks share makes one task wait for
  the other. A safety task could then wait for a QM task, and priority inversion becomes possible.
  A cell gives the latest value with no lock.
- **No cell with more than one writer.** One writer per object gives a sequence lock with no
  contention, and the memory protection unit enforces it.
- **No blocking read.** A reader waits for a notification from the writer, or for its own timer,
  then reads.
- **No back pressure on a ring.** The writer overwrites the oldest value, and each reader counts its
  losses.
