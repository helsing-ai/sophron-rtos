<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Faults, the supervisor and the watchdog

Sophron has one fault path for each source of a fault, and one policy for each band. At a fault of a
QM task or of an unclaimed task, the kernel stops that task, and the supervisor decides whether to
restart it. At a fault of a safety task, the kernel commands the safe state. A watchdog task detects
a task that stops serving, and the hardware watchdogs detect a processor that stops.

## Fault sources

The kernel faults a task on each of these events (SPH-KRN-060):

- a memory access violation, an illegal instruction or a panic, which the shim reports;
- a panic system call from the task;
- a budget overrun (SPH-KRN-051);
- a system call violation (SPH-KRN-070);
- a fault report from another task (SPH-KRN-080).

The fault kinds of the task interface are `MemoryAccess`, `IllegalInstruction`, `Panic`,
`BudgetOverrun`, `SyscallViolation` and `Reported`. At a panic in task code, and when the entry
function returns, the task runtime makes the panic system call (SPH-TGT-010).

A system call violation is a call that breaks the image table (SPH-KRN-070). Examples are a call
that names an unknown task, a payload of more than 128 bytes, and a permission that the caller does
not have. The kernel
faults the caller and changes the state of no other task. The task thus has no error path that it
could ignore.

## The fault of a QM task

When a QM task faults, the kernel does these steps (SPH-KRN-061):

- it stops the task and records the kind of fault;
- it disarms the timer of the task, and masks each interrupt that the task owns;
- it releases the tasks that wait for the task (SPH-KRN-042);
- it posts the fault bits of the manifest to the supervisor.

These steps remove each way in which the faulted task can still act. No other task changes state,
except the clients that waited for it (SPH-STK-021).

## The fault of a safety task

When a safety task faults, the kernel commands the safe state, names no task to run, arms no alarm
and masks all interrupts. Each later outcome is the same (SPH-KRN-062). The
[safe state chapter](safe-state.md) explains what follows.

## The supervisor and the restart policy

The supervisor is a safety task (SPH-KRN-004). On a fault notification, it reads the faulted tasks
and the kind of each fault (SPH-KRN-064, SPH-SUP-001). It then restarts each faulted QM task, defers
the restart, or leaves the task stopped, as the restart policy of the task gives.

The restart policy of a QM task is "at most N restarts in any interval of T seconds"
(SPH-SUP-003). The manifest gives N and T for each QM task:

```toml
restart_times = 3
restart_within_s = 10
```

The policy has these bounds and special values (SPH-SUP-003, SPH-SUP-004):

- N is 8 or fewer. N of 0 means that the task stays stopped after its first fault.
- A finite T is 1 to 86 400 seconds.
- `restart_within = "forever"` gives an unbounded T: N restarts in the life of the system.

A finite T is a rate. A task with an occasional hardware fault thus does not stop permanently, and
recovers when the cause goes away. The bound also limits the processor time that a QM task in a
restart loop takes from the safety band. Each QM task and each unclaimed task must state its policy,
and a safety task must not state one (SPH-BLD-002).

The restart decision is a pure function, `decide`, in the crate `hs_sophron_supervisor`. It takes
the fault record, the restart history and the time, and makes no system call (SPH-SUP-002). A unit
test and a proof thus control each input. This is the loop of the supervisor in the QEMU
demonstration system (`demos/qemu/src/supervisor.rs`):

```rust
loop {
    let _ = sys.recv(policy.fault_bits | timer.bit(), false);
    let record = sys.faults();
    let decision = decide(&record, &history, &policy, seconds_now(sys));
    history = decision.history;
    for index in 0..policy.task_count {
        let task = hs_sophron_task::TaskIndex(index);
        if decision.restart & task.bit() != 0 {
            sys.restart(task);
        }
    }
    if let Some(next) = decision.next {
        timer.arm(deadline_us(next));
    }
}
```

The timer wakes the supervisor for the earliest deferred restart. A clock reading that is earlier
than a previous reading does not change the time of the supervisor. A clock fault can thus only
delay a restart (SPH-SUP-005). The clock of the supervisor stops at the largest value of 32 bits.
When no second up to that value is T + 1 seconds after the oldest of the last N restarts, the task
stays stopped.

## Restart

A restart stops the task as for a fault, increments its generation, and returns it to its boot state
(SPH-KRN-063). The task starts again from its entry function, with no register value of its earlier
execution (SPH-SHIM-024). The chip layer resets the peripherals of the task before it runs again
(SPH-SUP-011).

The shim core also sets the data region of the task, which holds its stack, to zero before the task
runs again (SPH-SHIM-042). It sets each buffer that the task shares with another task or a bus master
to zero, so that neither peer reads data of the earlier run (SPH-SHIM-043). A cell or a ring that the
task writes keeps its value: it is the published state of the task, and its sequence rules keep a
reader from a value that is half written. The entry function receives `Start::Restart`, so a task that owns shared hardware can
take over its state (SPH-PORT-017).

Only the supervisor can restart a task, and only a QM task. A restart from another task, or of a
safety task, is a system call violation (SPH-KRN-063).

On a target, the writable static variables of a task are in the sections `.data` and `.bss`, in its
data region. The task runtime copies the initial values into `.data` and sets `.bss` to zero before
it calls the entry function (SPH-TGT-010). It does this at the first start and at each restart, so
each static variable has its initial value at each start. The host port starts the entry function
of a restarted task on a new thread of the same process (SPH-HOST-005). It does not initialise the
static variables again, so each static variable keeps the value of the earlier run.

Task code must not depend on the value of a static variable at a restart, because a target and the
host port give different values. An example is an async executor that keeps its tasks in static
variables. After a restart on the host port, the executor finds the tasks of the earlier run. The
`start` argument of the entry function is `Start::Restart` at a restart and `Start::Boot` at the
first start (SPH-PORT-017). A task can use it to initialise its static variables again at a restart.
A cell that the task writes keeps its value on each port, so it can hold state that must survive a
restart.

## Privileged calls

Two system calls give one task an effect on, or knowledge of, another task. The manifest grants each
call to a task with `grants` (SPH-BLD-023):

- **The fault report** faults another task with the kind `Reported` (SPH-KRN-080). The kernel
  then applies the policy of the band of that task. A report that names a stopped task changes no
  state.
- **The task state query** reads whether another task is stopped, and its generation (SPH-KRN-081).

A call from a task without the grant is a system call violation. The kernel refuses to boot when
the image table grants the fault report to a QM task (SPH-KRN-082). A debug image with a debug
kernel is the only exception. A QM task with the fault report could stop each other QM task, and a QM fault
would no longer be contained. A debug build can grant it to a QM task with `debug_grants`, for fault
injection from the console.

## The watchdog task and watch windows

A task that hangs in a loop, or waits for an event that never comes, makes no fault that the
processor detects. Its budget limits how long it runs, not whether it runs (SPH-STK-047). The
optional watchdog task detects it.

The manifest gives a watched task a window in tenths of a second, with `watch_min_ds` and
`watch_max_ds` (SPH-BLD-024). The watched task checks in at least once in each window. The window
opens the minimum time after the previous check-in, and closes the maximum time after it
(SPH-SUP-020). With a minimum of zero, the watchdog task detects only a late task. With a non-zero
minimum, it also detects a task whose loop is shorter than its design.

A watched task checks in with an empty request to the watchdog task, which replies at once. The
supervisor checks in with a post (SPH-SUP-021). A periodic task checks in once in
each period of its loop, with `sys.send` to the watchdog task, an operation of zero and no payload.

A request is the one path from a QM task to a safety task. A task has at most one request open, so a
faulty task cannot flood the watchdog task. The watchdog task has a higher priority than each
watched task except the supervisor.

When a task checks in before its window opens, or not before it closes, the watchdog task reports a
fault of that task (SPH-SUP-022). The policy of the band then applies. The watchdog task does not
watch a stopped task, and starts a new window when the generation of the task changes
(SPH-SUP-023). It needs the fault report and the task state query for this.

A watch window also bounds the wait of a client of a driver task (SPH-PORT-057). The
[requests chapter](ipc.md) explains this.

## Hardware watchdogs

The watchdog task owns each hardware watchdog of the system, internal or external, and arms it
(SPH-SUP-024). It services each watchdog inside the window of that watchdog. After it finds a
watched safety task outside its window, it services no hardware watchdog again. A watched QM task
outside its window does not stop the service. A reset of the system would break the containment
of the QM fault.

A hardware watchdog thus shows that the kernel, the scheduler, the watchdog task and each watched
safety task run. Each watchdog presents one interface, with `arm` and `service` (SPH-SUP-025). On
the STM32H7, a driver presents IWDG1 with this interface (SPH-CHIP-H7-016).

The integrator supplies an external watchdog that the processor cannot disable after it starts
(SPH-AC-011). A fault that stops the processor before the safe-state operation runs has no software
path to the safe state. A clock failure is one such fault.

## Faults in privileged code

A fault while the kernel or the shim executes means that the kernel state can be wrong. The shim
core then enters the safe state with no further kernel decision (SPH-SHIM-012). On ARMv7-M, each
HardFault and each fault from privileged code is such a fault (SPH-ARCH-V7M-004, SPH-ARCH-V7M-009).

## Faults from a breakpoint and from an imprecise bus error

A breakpoint instruction in a task, with no debugger attached, would escalate to a HardFault on an
Arm core, and a HardFault is a fault in privileged code. The Arm layers therefore enable the
DebugMonitor at the priority of the fault handlers, and route its vector to the fault entry
(SPH-SHIM-070). A breakpoint alone gives an `IllegalInstruction` fault of the task. Each other debug
event gives a fault in privileged code.

On ARMv8-M, the layer does this only when DEMCR.SDME reads 1, which means that Secure self-hosted
debug is permitted. The integrator shall not configure the part to forbid it (SPH-AC-073). On the
RP2350, the OTP flag CRIT1.SECURE_DEBUG_DISABLE and a valid debug key 5 each give that
configuration. On RISC-V, a breakpoint and a failing store in user mode are task faults.

A store of a task can fail with an imprecise bus error, which becomes pending after the task has
changed to handler mode. The trap entry masks interrupts, waits for the store to complete, and
reads the fault status. It clears the imprecise error, pends again an interrupt that the error
replaced, and reports a `MemoryAccess` fault of the task.

One window remains. A bus error that becomes pending after the processor stacks an exception and
before the trap entry masks interrupts is taken in handler mode, and the system enters the safe
state. The Cortex-M7 cannot make stores precise, so the window applies to the S32K3. A QM task
reaches it only when it times a failing store against an exception. The safe state is then an
availability fault, not a dangerous fault. No bench test covers the window.

## What Sophron does not provide

- **No restart of a safety task.** A safety fault is an observed violation of an invariant of the
  safety function. The dangerous case is a system that continues to run after such a fault
  (SPH-STK-022).
- **No error return for a system call violation.** The kernel faults the caller, so the defect
  cannot be ignored (SPH-KRN-070).
- **No fault handler in task code.** The supervisor decides the policy, and the kernel applies the
  mechanism.
- **No restart policy in the kernel.** The kernel gives the restart mechanism. The supervisor gives
  the policy (SPH-KRN-063).

The guide [Debug tasks with gdb](../guides/debug-tasks-with-gdb.md) shows how to examine a faulted
task.
