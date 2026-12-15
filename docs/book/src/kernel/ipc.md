<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Requests and replies

A request is a synchronous message from one task to a task of higher priority. The sender blocks
until the receiver replies. The kernel copies the request payload and the reply payload between the
buffers of the two tasks. No task gets access to the memory of another task through a request
(SPH-STK-031).

Requests give a service interface between tasks. A driver task serves the operations of its
peripheral to its clients as requests (SPH-PORT-031). A QM task reaches a safety task only through a
request, which the safety task checks.

## Send

A send names a receiver, an operation code, a payload and the capacity of the buffer for the reply
(SPH-KRN-040). The kernel blocks the sender until the receiver replies or the receiver faults. The
payload and the reply hold at most 128 bytes each (SPH-KRN-005). This size holds a CAN FD frame
with its identifier.

The `client` task of the demonstration system for the host port asks the `sensor` task for a value
(`demos/basic/tasks/src/tasks.rs`):

```rust
let mut reply = [0u8; 8];
let outcome = sys.send(ids::SENSOR, OP_READ, &[], &mut reply);
if let SendOutcome::Replied { .. } = outcome {
    sys.log("client_reply", i64::try_from(u64::from_le_bytes(reply)).unwrap_or(-1));
}
```

A send has two results:

- `SendOutcome::Replied` gives the result code of the receiver and the number of reply bytes.
- `SendOutcome::ReceiverFailed` tells the sender that the receiver faulted or restarted before it
  replied, or was already stopped (SPH-KRN-040, SPH-KRN-042).

## Only to a task of higher priority

The manifest gives the receivers of each task, with `sends_to`. A task may send only to a task of
higher priority (SPH-KRN-004). The build tool and the kernel each refuse another permission
(SPH-BLD-002, SPH-KRN-004). A send that the image table does not permit faults the sender
(SPH-KRN-070).

The rule has two effects:

- **A safety task never waits for a QM task.** Each safety task is above each QM task, so a safety
  task can send only to a safety task (SPH-STK-013).
- **No chain of sends can form a cycle.** Each send goes up in priority, so no group of tasks can
  wait for each other without end.

## Receive and reply

A receiver takes a request with a receive that accepts requests (SPH-KRN-024). When several tasks
wait to send, the receive returns the request of the sender with the highest priority. A safety
client is then served before a QM client. The receive gives an inbox of 128 bytes, so a request is
never cut.

The receiver replies with the identity of the sender, a result code and a payload (SPH-KRN-041). The
kernel copies the reply, cut to the reply capacity of the sender, and makes the sender runnable.

The `sensor` task serves requests between the deadlines of its 1 ms loop:

```rust
loop {
    let received = sys.recv(timer.bit(), true);
    if let Received::Request(request) = received {
        sys.reply(request.sender, 0, &count.to_le_bytes());
        continue;
    }
    break;
}
```

## A deferred reply

The receiver does not need to reply before its next receive. It can hold the identity of the sender,
serve other events, and reply later. The sender stays blocked in its send for this time.

A block driver task uses this pattern. It starts the operation of a request, waits for the interrupt
or the timer of its device, and replies when the operation ends (SPH-PORT-051). It holds at most one
request of each client, and starts the operation of the waiting client of the highest priority first
(SPH-PORT-052).

The task `disk` of the QEMU demonstration system serves a block device to its clients
(`demos/qemu/src/disk.rs`). Its device completes each operation in the call that starts it, so the
task replies at once.
The receive loop is the same:

```rust
loop {
    if let Received::Request(request) = sys.recv(0, true) {
        server.handle(sys, &request);
    }
}
```

## The identity holds the generation

The identity of the sender holds its task index and its restart generation (SPH-KRN-041). When the
sender restarts after it sent a request, its generation changes. A reply to the old identity then
does not reach the new instance of the task. The kernel discards the reply, and `sys.reply` returns
`ReplyOutcome::Discarded`.

## A receiver fault releases its senders

When a task faults or restarts, each task that waits to send to it, or waits for its reply, becomes
runnable. Its send returns `SendOutcome::ReceiverFailed` (SPH-KRN-042). A client of a failed server
thus does not wait without end. This is the only way in which a fault changes the execution of
another task (SPH-STK-021).

## A server bounds the wait of its clients

A send has no timeout of its own. Instead, the server bounds the wait. A driver task whose device
operation can stall shall end the operation after a bounded time and reply with an error.
Otherwise, the integrator shall give the driver task a watch window in the manifest (SPH-PORT-057).

Each case gives the client an end to its wait:

- A server that bounds its operation replies in bounded time.
- The watchdog task faults a server that misses its watch window (SPH-SUP-022). The fault
  releases each sender with `ReceiverFailed`.

A safety task never sends to a QM task, so a slow QM server cannot hold the safety band. The
[faults chapter](faults.md) explains the watch windows.

## A safety task checks each request from a lower band

The kernel copies each request complete, and names its sender. It does not interpret the content.
A safety task that serves a QM task or an unclaimed task therefore checks each value before
it acts on it. It detects a corrupt value, a value out of range, a value that is too old, a value
that repeats and a value out of sequence (SPH-AC-081).

Such a server runs each request at the priority of the safety band, so the requests of a lower band
use its budget. The server serves at most a stated number of these requests in each period, and its
budgets include that number (SPH-AC-085). Otherwise, a QM client can use the period budget of the
server, and a safety client then waits for the next period.

## How the kernel copies

The kernel core decides each transfer and its length. The shim core copies the bytes, so the kernel
core never reads task memory (SPH-KRN-002). Before a system call, the shim core checks each
buffer of the caller (SPH-SHIM-010). The outbox must lie in a region that the caller may read. The
inbox must lie in a region that the caller may write.

A buffer in a region that a bus master can write is outside the task for this check
(SPH-SHIM-026). A failed check is a memory access fault of the caller. The copy writes no memory
other than the checked bytes (SPH-SHIM-021).

## What Sophron does not provide

- **No send timeout.** A timeout on the client side would hide a defect of the server. The server
  bounds its own operation, or the watchdog task faults it (SPH-PORT-057).
- **No send to a task of lower or equal priority.** Such a send could make a safety task wait for a
  QM task, or let two tasks wait for each other.
- **No message queue with storage in the kernel.** The kernel holds no payload bytes (SPH-KRN-005).
  A sender waits in its send, and the payload stays in its own memory until the transfer. A stream
  of data between tasks goes through a ring.
- **No lease of memory.** Each payload is a bounded copy. A copy is simpler to verify than a lease,
  and the payloads that a pipeline needs are usually small (SPH-STK-031).
- **No asynchronous send.** A post is the asynchronous signal, and carries no payload. To give data
  to a task with no wait, the writer pushes the data into a ring and posts a bit to the reader. The
  reader drains the ring when it receives the bit. In a task that runs an async executor, a future
  can wait for the bit, so the executor does not stop in a send.
