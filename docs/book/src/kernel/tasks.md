<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Tasks and the manifest

A task is the unit of execution, isolation and fault containment in Sophron. Each task has its own
code, its own data and stack, its own budget and its own priority. One manifest declares each task
at build time. Sophron gives no operation that creates a task at run time (SPH-STK-001).

This chapter explains what a task is, how the manifest declares it, and how task code starts. The
other chapters of this part explain the services that a task uses.

## The manifest declares each task

The manifest is one TOML file. It is the complete configuration of the system (SPH-BLD-001). For
each task it gives these facts:

- the name and the entry type;
- the band, `safety`, `qm` or `unclaimed`;
- the budget, the period and the period budget, in microseconds;
- the stack size, and optionally the size of the static data and of the code;
- the restart policy of a QM task or an unclaimed task;
- the tasks that the task may send to and post to.

The order of the `[[task]]` entries sets the priority of each task. The priority is the position of
the entry among the `[[task]]` entries of its core, from 0. Priority 0 is the highest priority. The
`priority` key states the same number, so that a reader of the manifest sees the priority without
counting the entries. The build tool refuses a manifest in which the key and the position differ
(SPH-KRN-004, SPH-BLD-002).

This entry is the `client` task of the demonstration system for the host port
(`demos/basic/manifest.toml`):

```toml
[[task]]
name = "client"
entry = "tasks::Client"
band = "qm"
priority = 3
budget_us = 20000
period_us = 20000
period_budget_us = 20000
stack_bytes = 8192
restart_times = 3
restart_within = "forever"
sends_to = ["sensor"]
```

The build tool refuses a manifest that breaks a rule, with a message that names the defect
(SPH-BLD-002). The build tool writes the configuration into the image table of the kernel
executable (SPH-BLD-007). The kernel core takes its configuration only from the image table
(SPH-KRN-003), and refuses to boot from a table that breaks a rule (SPH-KRN-004).

The manifest keys are in the [manifest reference](../reference/manifest.md).

## Why the configuration is static

A configuration that cannot change at run time can be analysed completely before the system runs.
The schedulability, isolation and resource arguments then apply to the system that runs, not to
one of its possible states (SPH-STK-001). The kernel holds all of its state in memory whose size is
fixed at compile time (SPH-KRN-005). The kernel, the cell library and the system tasks use no heap
(SPH-STK-002).

## The entry of a task

Task code receives the task interface, the kind of start, the timer handle and its handles as
parameters of its entry function (SPH-PORT-004). Task code does not get them from a global object.
A unit test can then call the entry function with a substitute interface, with no kernel.

The entry is a type that implements the trait `Task` of `hs-sophron-task` (SPH-PORT-093). The
trait states the signature of `run`, so an editor completes it, and the compiler reports a wrong
argument at the `impl` of the task. This is the `monitor` task of the same system
(`demos/basic/tasks/src/tasks.rs`):

```rust
pub struct Monitor;

impl Task for Monitor {
    type Handles = MonitorHandles;

    fn run<S: Sys>(sys: &S, _start: Start, mut timer: Timer<S>, handles: MonitorHandles) {
        let mut deadline = sys.now_us();
        loop {
            deadline += 5_000;
            timer.arm(deadline);
            sys.recv(timer.bit(), false);
            let Some((_, count)) = handles.reading_reader.read() else {
                sys.log("monitor_no_reading", 0);
                continue;
            };
            // Check that the sensor reading advanced.
        }
    }
}
```

A task executable in another language obeys the binary entry contract of the
[task interface reference](../reference/task-interface.md) (SPH-PORT-094).

The parameters have these functions:

- `sys` is the task interface. Task code reaches the kernel, cells and rings only through the task
  interface crate (SPH-PORT-003). The interface is the same on each platform.
- `start` tells whether this start is the first start after boot or a restart by the supervisor
  (SPH-PORT-017).
- `timer` is the one timer handle of the task (SPH-PORT-013). The
  [timers chapter](timers.md) explains it.
- `handles` holds the cell and ring handles, the peripheral handles and the identities of the
  peers. The start code that the build tool generates makes each handle. Task code does not copy or
  create a handle (SPH-PORT-041).

The functions and types of the interface are in the
[task interface reference](../reference/task-interface.md).

## The life of a task

At boot, each task is runnable from its entry point. It has no pending notification, no armed
timer and a used budget of zero (SPH-KRN-011). Each writable region of each task is zero before the
first task runs (SPH-SHIM-004).

Each task is in exactly one of these wait states:

- **Runnable.** The kernel selects the runnable task with the highest priority (SPH-KRN-010).
- **Receiving.** The task waits for notification bits, or also for a request (SPH-KRN-024).
- **Queued.** The task sent a request, and waits for the receiver to take it (SPH-KRN-040).
- **Served.** The receiver took the request, and the task waits for the reply (SPH-KRN-041).
- **Stopped.** The task faulted. A stopped QM task stays stopped until the supervisor restarts it
  (SPH-KRN-061, SPH-KRN-063).

A task that used its period budget is also throttled until its next period starts (SPH-KRN-053).
The throttle is separate from the wait state: the task keeps its wait state, and the kernel does
not select it while it is throttled.

A task normally runs a loop that never ends. When the entry function returns, the task runtime makes
the panic system call, so the return is a fault of the task (SPH-TGT-010).

A restart returns a QM task to its boot state, and increments its generation (SPH-KRN-063). The
task starts again from its entry function, with no register value of its earlier execution
(SPH-SHIM-024). The chip layer also resets the peripherals of the task (SPH-SUP-011). The
[faults chapter](faults.md) explains the restart policy.

## Separate task executables

The build tool builds each task as its own executable (SPH-BLD-010). A task executable reaches the
kernel only through the system call (SPH-BLD-011). The task executables of a board family run on
each board of that family (SPH-STK-046).

## What Sophron does not provide

These omissions are deliberate.

- **No task creation or deletion at run time.** Each task is in the manifest (SPH-STK-001). A
  dynamic task would make the schedulability and isolation analysis apply to one possible state
  only.
- **No heap.** Heap exhaustion and fragmentation have no bound that a static analysis can give
  (SPH-STK-002).
- **No change of priority at run time.** The priority of a task is its position in the table
  (SPH-KRN-004).
- **No suspend or resume of another task.** Only the kernel stops a task, on a fault. Only the
  supervisor restarts a QM task (SPH-KRN-063).
- **No restart of a safety task.** At a fault of a safety task, the kernel commands the safe state
  (SPH-STK-022, SPH-KRN-062). The [safe state chapter](safe-state.md) explains why.
