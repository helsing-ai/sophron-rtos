<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Beginner's guide

In this tutorial, you add two tasks to the basic demonstration system, and run them on the host
port. The first task, `ticker`, reads a cell, sends a request and posts a notification. The second
task, `listener`, waits for the notification.

Do the [quick start](quick-start.md) first. This tutorial uses the same repository and the same
tools.

## How a task is made

A Sophron task has two parts:

- An entry in the manifest. The entry gives the band, the budgets, the stack, and the peers of the
  task. The position of the entry gives the priority of the task.
- An entry type in Rust. The type implements the trait `Task`. Its function `run` uses only the
  task interface and the handles that the build tool generates for the task.

The build tool reads the manifest, and generates the declarations of the system. The declarations
give a constant for each task index, and a handle type for each task. The handle type holds the
cells and rings that the manifest grants to the task, and nothing else.

The basic demonstration system has these files:

| File | Contents |
| --- | --- |
| `demos/basic/manifest.toml` | The manifest of the system. |
| `demos/basic/tasks/src/tasks.rs` | The entry type of each task. |
| `demos/basic/tasks/src/lib.rs` | The task library. It includes the generated declarations. |
| `demos/basic/src/main.rs` | The host program. It includes the generated start code, and runs the system. |

You change the first two files only.

## Add the tasks to the manifest

1. Open `demos/basic/manifest.toml`.
2. Find the `[[task]]` entry of the task `hog`.
3. After that entry, and before the first `[[cell]]` entry, add these entries:

   ```toml
   [[task]]
   name = "ticker"
   entry = "tasks::Ticker"
   band = "qm"
   priority = 5
   budget_us = 5000
   period_us = 100000
   period_budget_us = 100000
   stack_bytes = 8192
   restart_times = 3
   restart_within = "forever"
   sends_to = ["sensor"]
   posts_to = ["listener"]

   [[task]]
   name = "listener"
   entry = "tasks::Listener"
   band = "qm"
   priority = 6
   budget_us = 5000
   period_us = 100000
   period_budget_us = 100000
   stack_bytes = 8192
   restart_times = 3
   restart_within = "forever"
   ```

4. Find the `[[cell]]` entry with `name = "reading"`.
5. Add `ticker` to its readers:

   ```toml
   readers = ["monitor", "client", "ticker"]
   ```

These keys have this meaning:

- `entry` is the path of the entry type, from the task library.
- `band = "qm"` puts the task in the QM band. The kernel contains a fault of a QM task, and the
  supervisor can restart it.
- The order of the `[[task]]` entries sets the priority of each task. The first entry has priority
  0, the highest priority. The `priority` key states the same number, so that a reader of the
  manifest sees the priority without counting the entries. The build tool refuses a manifest in
  which the key and the position differ. `hog` has priority 4, so `ticker` has priority 5 and
  `listener` has priority 6. Each safety task has a higher priority than each QM task.
- `budget_us` is the processor time of one activation. `period_budget_us` is the processor time in
  one period of `period_us`.
- `restart_times` and `restart_within` give the restart policy. The supervisor restarts the task 3
  times at most, in an unbounded window.
- `sends_to` names the tasks that the task can send a request to. A task can send only to a task of
  higher priority.
- `posts_to` names the tasks that the task can post a notification to.
- The `readers` of a cell name the tasks that can read it. The cell has one writer, `sensor`.

The kernel faults a task that sends or posts to a task that the manifest does not name.

## Write the entry types

1. Open `demos/basic/tasks/src/tasks.rs`.
2. Add `ListenerHandles` and `TickerHandles` to the import of the declarations:

   ```rust
   use crate::declarations::{
       ClientHandles, HogHandles, ListenerHandles, MonitorHandles, SensorHandles, SupervisorHandles,
       TickerHandles, ids,
   };
   ```

3. At the end of the file, add the notification bit and the entry types:

   ```rust
   /// The notification bit that the ticker posts to the listener.
   const TICK_BIT: u32 = 1 << 4;

   /// The ticker: reads the sensor cell, asks the sensor for its count, and tells the listener.
   pub struct Ticker;

   impl Task for Ticker {
       type Handles = TickerHandles;

       fn run<S: Sys>(sys: &S, _start: Start, mut timer: Timer<S>, handles: TickerHandles) {
           let mut deadline = sys.now_us();
           loop {
               deadline += 50_000;
               timer.arm(deadline);
               sys.recv(timer.bit(), false);
               if let Some((reading, _)) = handles.reading_reader.read() {
                   sys.log("ticker_reading", i64::try_from(reading).unwrap_or(i64::MAX));
               }
               let mut reply = [0u8; 8];
               let outcome = sys.send(ids::SENSOR, OP_READ, &[], &mut reply);
               if let SendOutcome::Replied { .. } = outcome {
                   sys.log("ticker_reply", i64::try_from(u64::from_le_bytes(reply)).unwrap_or(-1));
               }
               sys.post(ids::LISTENER, TICK_BIT);
           }
       }
   }

   /// The listener: waits for the notification of the ticker.
   pub struct Listener;

   impl Task for Listener {
       type Handles = ListenerHandles;

       fn run<S: Sys>(sys: &S, _start: Start, _timer: Timer<S>, _handles: ListenerHandles) {
           loop {
               if sys.recv(TICK_BIT, false) == Received::Notified(TICK_BIT) {
                   sys.log("listener_tick", 1);
               }
           }
       }
   }
   ```

## Understand the entry types

Each entry type implements the trait `Task` of the crate `hs-sophron-task`. The trait states the
signature of `run`, so your editor completes it, and the compiler gives an error at your `impl` when
an argument is wrong. `Handles` names the handle type that the build tool generated for the task.

The function `run` is generic over `S: Sys`. `Sys` is the task interface. The host port gives one
implementation, and the task runtime of a target gives another. The same function builds for each.

The start code calls `run` with these arguments:

- `sys`: the task interface.
- `Start`: the kind of start, the first start or a restart.
- `Timer<S>`: the timer of the task. Only this handle arms the timer.
- The handles of the task. `TickerHandles` holds `reading_reader`, because the manifest names
  `ticker` as a reader of the cell `reading`. `ListenerHandles` is empty.

The ticker uses these operations:

- `timer.arm(deadline)` arms the timer. At the deadline, the kernel posts the timer bit to the task.
- `sys.recv(timer.bit(), false)` waits for the timer bit. The value `false` tells the kernel not to
  give a request to the task.
- `handles.reading_reader.read()` gives the latest value of the cell and its publish count. It gives
  `None` before the first publish. A read never blocks.
- `sys.send(ids::SENSOR, OP_READ, &[], &mut reply)` sends a request with an empty payload. The task
  waits until `sensor` replies. The kernel copies the reply into `reply`.
- `sys.post(ids::LISTENER, TICK_BIT)` sets a notification bit of `listener`, and does not wait.
- `sys.log(label, value)` writes a diagnostic event. The host program prints a table of the events.

The listener waits in `sys.recv(TICK_BIT, false)` until the ticker posts the bit. The kernel clears
the bit when the receive returns it.

The task `sensor` already serves the request. It receives with `accept_requests` set to `true`, and
replies with its count. The constant `OP_READ` is the operation code that `client` also uses.

The notification bits of a task are its own. The build tool gives bit 31 to the fault report, and
the lowest free bit to the timer. Bit 4 is free in `listener`.

## Run the system

1. Run the basic demonstration:

   ```sh
   just demo-basic
   ```

The table holds these new rows. Your numbers may be different:

```text
listener_tick                59          1          1          1          1
ticker_reading               59       1500       1500       2900       2950
ticker_reply                 59       1500       1500       2900       2950
```

The ticker ran about 20 times each second for 3 seconds. In each activation, the ticker read the
cell, received a reply from `sensor`, and woke `listener` one time.

## See the build tool refuse a manifest

The build tool refuses a manifest that breaks a rule. The build stops, and gives the cause.

1. In `demos/basic/manifest.toml`, change the line `sends_to = ["sensor"]` of `ticker` to this line:

   ```toml
   sends_to = ["listener"]
   ```

2. Run the basic demonstration:

   ```sh
   just demo-basic
   ```

The build stops. The output holds this line:

```text
manifest.toml: [Rule("task `ticker` sends to `listener`, which does not have a higher priority")]
```

A task waits for the reply to a request. The rule lets a task wait only for a task of higher
priority. Each safety task has a higher priority than each QM task, so a safety task never waits for
a QM task.

## See the kernel fault a task

The kernel checks each request against the permissions of the manifest.

1. In `demos/basic/manifest.toml`, remove the line `sends_to = ["listener"]` from the entry of
   `ticker`.
2. Run the basic demonstration:

   ```sh
   just demo-basic
   ```

The system builds and runs, because the manifest obeys each rule. The ticker sends to `sensor`, but
the manifest does not permit it. The kernel faults the ticker on its first send. The supervisor
restarts it 3 times, then abandons it.

The table holds these rows. Your values of `ticker_reading` may be different:

```text
abandon                       2          4          5          5          5
restart                       6          4          5          5          5
ticker_reading                4        126        151        202        202
QM restarts by the supervisor: 6
```

- The count of `abandon` is 2. Each value is the index of an abandoned task: 4 for `hog`, and 5 for
  `ticker`.
- The count of `restart` and of `QM restarts by the supervisor` is 6: 3 for `hog` and 3 for
  `ticker`.
- The count of `ticker_reading` is 4. The ticker reads the cell before its send, in its first start
  and in each restart.
- The table holds no `ticker_reply` row and no `listener_tick` row. The kernel faults the ticker
  before the reply and before the post.

3. Put the line `sends_to = ["sensor"]` back in the entry of `ticker`.

## What you did

You added two QM tasks to a system. You gave each task its permissions in the manifest. You wrote
entry types that use the timer, a cell, a request and a notification. The same entry types build
for a target without a change.

## Next steps

- Read [Tasks and the manifest](../kernel/tasks.md) for the full rules of a task.
- Read [Requests and replies](../kernel/ipc.md) and [Notifications](../kernel/notifications.md).
- Read [Cells and rings](../kernel/cells-and-rings.md).
- Read [The manifest](../reference/manifest.md) for each key of the manifest.
- Read [Start a system in its own repository](../guides/start-a-system-in-its-own-repository.md)
  to build a system outside the Sophron repository.
