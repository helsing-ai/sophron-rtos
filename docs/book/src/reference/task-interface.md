<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# The task interface

The crate `hs-sophron-task` (`crates/kernel/task`) holds the task interface. Task code reaches the kernel
only through the trait `Sys` (SPH-PORT-003). The start code gives the task its implementation of
`Sys` as a parameter of the entry function (SPH-PORT-004). The crate is a Safety crate. It is
`no_std` and holds no unsafe code.

The rustdoc of the crate is at [`hs_sophron_task`](../api/hs_sophron_task/index.html).

## The entry of a task

The manifest key `entry` names a type that implements the trait `Task` (SPH-PORT-093). The start
code calls `run` of that type through the trait (SPH-BLD-047), so a wrong signature fails at the
`impl` of the task. `run` takes these arguments:

| Argument | Type | Meaning | Requirement |
| --- | --- | --- | --- |
| `sys` | `&S`, where `S: Sys` | The task interface. | SPH-PORT-004 |
| `start` | `Start` | `Start::Boot` for the first start after boot, `Start::Restart` for a restart by the supervisor. | SPH-PORT-017 |
| `timer` | `Timer<S>` | The timer handle of the task. | SPH-PORT-013, SPH-PORT-014 |
| `handles` | generated type | The handles of the cells, rings, peers, peripherals, devices and pin grants of the task. The build tool generates the type from the manifest. | SPH-PORT-041 |

The trait `Task` has one associated type, `Handles`, which names the generated handle type of
the task. The entry of the sensor task of `demos/basic` is:

```rust
pub struct Sensor;

impl Task for Sensor {
    type Handles = SensorHandles;

    fn run<S: Sys>(sys: &S, start: Start, timer: Timer<S>, handles: SensorHandles) {
        // The task loop.
    }
}
```

A return from `run` is a task fault (SPH-TGT-010).

### The binary entry contract

The kernel sees the task executable only, not its source language. A task executable that is not
built from Rust obeys these rules (SPH-PORT-094):

- The entry point is the base of the code region of the task (SPH-BLD-010).
- The first argument register holds the start kind: 0 for the first start, 1 for a restart
  (SPH-ARCH-V7M-007, SPH-PORT-017).
- The entry point does not return.
- The task reaches the kernel only through the system call instruction of the architecture, with
  the call words of `hs-sophron-task` (`encode_call`, `decode_return`). Each result word that the
  kind of the result does not use is zero (SPH-SHIM-080).

## Constants

| Name | Value | Meaning | Requirement |
| --- | --- | --- | --- |
| `MAX_TASKS` | 32, 64 or 128: the task capacity of the build, 32 by default | The largest number of tasks in a system, and the width of a `TaskMask`. | SPH-KRN-087 |
| `MAX_PAYLOAD` | 128 | The largest payload of a request or a reply, in bytes. | SPH-KRN-005 |

## The `Sys` trait

Each port implements `syscall` and `log`. The trait defines each other method one time, for each
port. The methods hold no task state, so they need no exclusive access (SPH-PORT-015).

A kernel result that does not agree with the call is a kernel defect. A provided method then makes
the panic system call, so that the fault policy of the band of the caller applies.

| Method | Returns | Meaning | Requirement |
| --- | --- | --- | --- |
| `syscall(call, outbox, inbox)` | `SyscallReturn` | Makes one system call. `outbox` holds the bytes that the call sends. `inbox` receives the bytes of a request or a reply. | SPH-KRN-002 |
| `call(call)` | `SyscallReturn` | Makes a system call that sends and receives no bytes. | SPH-KRN-002 |
| `log(label, value)` | `()` | Writes a diagnostic event: a static label and one `i64` value. It does not block and does not change the kernel state. A port can discard it. | SPH-PORT-005 |
| `recv(mask, accept_requests)` | `Received` | Waits for notification bits in `mask`, or for a request when `accept_requests` is true. The inbox holds `MAX_PAYLOAD` bytes, so the kernel never cuts a request. | SPH-KRN-024 |
| `post(to, bits)` | `()` | Sets notification bits of task `to`. | SPH-KRN-023 |
| `send(to, op, payload, reply)` | `SendOutcome` | Sends a request with operation code `op` and waits for the reply in `reply`. A reply longer than `reply` is cut. A payload of more than `MAX_PAYLOAD` bytes faults the caller. | SPH-KRN-040 |
| `reply(to, code, payload)` | `ReplyOutcome` | Replies to the request of the sender `to` with result code `code`. | SPH-KRN-041 |
| `now_us()` | `u64` | Reads the monotonic time in microseconds. | SPH-KRN-020 |
| `device_id()` | `Option<DeviceId>` | Reads the unique ID of the device, or `None` when the device has none. Each task makes this call, with no grant. | SPH-PORT-079, SPH-KRN-084 |
| `unmask_irq(irq)` | `()` | Unmasks an interrupt that the caller owns. | SPH-KRN-031 |
| `restart(task)` | `()` | Restarts a QM task. Only the supervisor makes this call. | SPH-KRN-063 |
| `faults()` | `FaultRecord` | Reads the fault record, one part for each 32 tasks of the task capacity. Only the supervisor makes this call. | SPH-KRN-064 |
| `report_fault(task)` | `()` | Faults another task with the kind `Reported`. Only a task with the grant `fault_report` makes this call. | SPH-KRN-080 |
| `task_state(task)` | `TaskStatus` | Reads whether a task is stopped, and its generation. Only a task with the grant `task_state` makes this call. | SPH-KRN-081 |
| `self_test()` | `StepResult` | Runs the next step of the self-test list of the target, and gives its index and whether it passed. Only a safety task with the grant `self_test` makes this call. The time of the step counts against the budget of the caller. | SPH-SHIM-060 |
| `fail()` | `!` | Faults the caller with the kind `Panic`. The kernel does not return from this call. | SPH-KRN-060 |
| `expect_done(result)` | `()` | Faults the caller unless `result` is `SyscallReturn::Done`. | SPH-KRN-002 |

`Sys` holds no call that arms or disarms the timer. Only the timer handle makes these calls
(SPH-PORT-014).

## `Syscall`

`Syscall` is the system call that a task makes.

| Variant | Fields | Meaning | Requirement |
| --- | --- | --- | --- |
| `Recv` | `mask: u32`, `accept_requests: bool` | Waits for notifications in `mask`, and for requests when `accept_requests` is true. | SPH-KRN-024 |
| `Post` | `to: TaskIndex`, `bits: u32` | Sets notification bits of a task. | SPH-KRN-023 |
| `Send` | `to: TaskIndex`, `op: u16`, `len: u16`, `reply_capacity: u16` | Sends the first `len` bytes of the outbox as a request, and waits for the reply in the inbox. | SPH-KRN-040 |
| `Reply` | `to: TaskId`, `code: u16`, `len: u16` | Replies to a request with the first `len` bytes of the outbox. | SPH-KRN-041 |
| `SetTimer` | `deadline_us: u64`, `bits: u32` | Arms the timer of the caller to post `bits` at the absolute deadline. | SPH-KRN-021, SPH-PORT-014 |
| `ClearTimer` | none | Disarms the timer of the caller. | SPH-PORT-014 |
| `Now` | none | Reads the monotonic time. | SPH-KRN-020 |
| `UnmaskIrq` | `irq: u8` | Unmasks an interrupt that the caller owns. | SPH-KRN-031 |
| `Panic` | none | Faults the caller with the kind `Panic`. | SPH-KRN-060 |
| `Restart` | `task: TaskIndex` | Restarts a QM task. Supervisor only. | SPH-KRN-063 |
| `Faults` | `part: u8` | Reads part `part` of the fault record: tasks `32 × part` to `32 × part + 31`. A part at or above `FAULT_PARTS` is a system call violation. Supervisor only. | SPH-KRN-064 |
| `ReportFault` | `task: TaskIndex` | Faults another task with the kind `Reported`. Only a task with the grant. | SPH-KRN-080 |
| `TaskState` | `task: TaskIndex` | Reads whether a task is stopped, and its generation. Only a task with the grant. | SPH-KRN-081 |
| `DeviceId` | none | Reads the unique ID of the device. Each task. | SPH-KRN-083, SPH-KRN-084 |
| `SelfTest` | none | Runs the next step of the self-test list of the target. Only a task with the grant. | SPH-SHIM-060 |

## `SyscallReturn`

`SyscallReturn` is the result of a system call.

| Variant | Fields | Meaning | Requirement |
| --- | --- | --- | --- |
| `Done` | none | The call is complete and has no value. | SPH-KRN-002 |
| `Notified` | `u32` | A receive returned these notification bits. | SPH-KRN-024 |
| `Request` | `Request` | A receive returned a request. The payload bytes are in the inbox of the receiver. | SPH-KRN-024 |
| `Reply` | `code: u16`, `len: u16` | A send received this reply. The reply bytes are in the inbox of the sender. | SPH-KRN-040 |
| `ReceiverFailed` | none | A send ended because the receiver faulted or restarted. | SPH-KRN-042 |
| `ReplyDiscarded` | none | The kernel discarded a reply, because no matching sender waits. | SPH-KRN-041 |
| `Now` | `u64` | The time in microseconds. | SPH-KRN-020 |
| `Faults` | `FaultPart` | One part of the fault record. | SPH-KRN-064 |
| `TaskState` | `TaskStatus` | The state of the task that a task state query names. | SPH-KRN-081 |
| `DeviceId` | `Option<DeviceId>` | The unique ID of the device, or `None` when the device has none. | SPH-KRN-083 |
| `SelfTest` | `StepResult` | The result of the self-test step that the call ran. | SPH-SHIM-060 |
| `SelfTestGranted` | none | The kernel core granted a self-test call. Only the shim core sees it: the shim core runs the step and gives the task `SelfTest`. | SPH-SHIM-060 |

## Values of the system calls

| Type | Contents | Requirement |
| --- | --- | --- |
| `TaskIndex(u8)` | The position of a task in the task table. `bit()` gives the bit of the task in a `TaskMask`, or 0 for an index at or above the task capacity. | SPH-KRN-005 |
| `TaskMask` | A set of tasks: `u32`, `u64` or `u128` for a task capacity of 32, 64 or 128. `MAX_TASKS` is its width. | SPH-KRN-087 |
| `IrqMask` | A set of interrupt records: `u32`, `u64` or `u128` for an interrupt capacity of 32, 64 or 128. `MAX_INTERRUPTS` is its width. | SPH-KRN-087 |
| `TaskId` | `index: TaskIndex` and `generation: u16`, the number of restarts modulo 2^16. A reply names this identity, so a reply never reaches a later instance of the sender. | SPH-KRN-041 |
| `Request` | `sender: TaskId`, `op: u16` and `len: u16`. | SPH-KRN-024 |
| `FaultKind` | `MemoryAccess`, `IllegalInstruction`, `Panic`, `BudgetOverrun`, `SyscallViolation` or `Reported`. | SPH-KRN-060 |
| `FaultRecord` | `faults: [Option<FaultKind>; MAX_TASKS]`, the fault of each task index. `FaultRecord::CLEAR` holds no fault. `part(n)` gives part `n`, and `apply(n, part)` writes part `n` into the record. | SPH-KRN-064 |
| `FaultPart` | `kinds: [Option<FaultKind>; 32]`, the faults of the 32 tasks of the part that the query names. | SPH-KRN-064 |
| `TaskStatus` | `stopped: bool` and `generation: u16`. | SPH-KRN-081 |
| `StepResult` | `step: u8`, the index of the step in the self-test list, and `passed: bool`, true when the step found no fault and ended within its bound. | SPH-SHIM-060 |
| `DeviceId` | The unique ID of a device: 1 to `MAX_DEVICE_ID_BITS` (128) bits. `words()` gives four `u32` words, with bit 0 of the ID in bit 0 of word 0 and each bit above the length 0. `bits()` gives the length. `DeviceId::new` refuses a length of 0 or above 128, a set bit above the length, and an ID whose bits are all 0 or all 1. | SPH-KRN-085, SPH-PORT-080 |

The unique ID of each chip layer:

| Chip layer | Device ID | Source | Requirement |
| --- | --- | --- | --- |
| `stm32h7x3` | 96 bits | The unique device ID register at 0x1FF1_E800 (RM0433, section 61.1). | SPH-CHIP-H7-031 |
| `rp2350`, core 0 | 64 bits | The OTP rows CHIPID0 to CHIPID3, through the guarded ECC alias at 0x4013_8000 (RP2350 datasheet, table 1481). | SPH-CHIP-RP2350-024, SPH-CHIP-RP2350-026 |
| `rp2350`, core 1 | None | Core 1 does not reach OTP. | SPH-CHIP-RP2350-025 |
| `s32k3` | 64 bits | The UID in the UTEST area at 0x1B00_0040 (S32K3 reference manual, table 202). | SPH-CHIP-S32K3-015 |
| `qemu-mps2`, `qemu-an524` | None | The emulated machines hold no unique ID. | SPH-CHIP-MPS2-003, SPH-CHIP-AN524-004 |
| Host port | The ID that `System::with_device_id` states, else none | No chip. | SPH-HOST-012 |

## `Received`

`Received` is the result of `Sys::recv`.

| Variant | Contents |
| --- | --- |
| `Notified(u32)` | The notification bits. |
| `Request(Incoming)` | A request. |

`Incoming` holds the `sender: TaskId`, the operation code `op: u16` and the `payload: Payload`.
`Payload` holds `len: u16` and `bytes: [u8; MAX_PAYLOAD]`. Only the first `len` bytes are valid.
`Payload::as_slice` gives the valid bytes, or `None` when `len` is more than `MAX_PAYLOAD`.

A notification bit means at least one event since the last receive that returned the bit
(SPH-PORT-056).

## `SendOutcome` and `ReplyOutcome`

`SendOutcome` is the result of `Sys::send`.

| Variant | Contents |
| --- | --- |
| `Replied { code, len }` | The receiver replied with result code `code: u16`. The first `len: usize` bytes of the reply buffer hold the reply. |
| `ReceiverFailed` | The receiver faulted or restarted before it replied (SPH-KRN-042). |

`ReplyOutcome` is the result of `Sys::reply`.

| Variant | Meaning |
| --- | --- |
| `Delivered` | The sender received the reply. |
| `Discarded` | No sender with that identity waits. The kernel discarded the reply. |

## `Timer`

A task has one timer. The start code gives the task one `Timer<S>`, which holds the task interface
and the notification bit of the timer (SPH-PORT-013). Task code cannot make a timer handle. Each
method that arms or disarms the timer takes the handle by exclusive reference. The compiler thus
proves that a period and a delay do not use the timer at the same time (SPH-PORT-014).

| Method | Meaning | Requirement |
| --- | --- | --- |
| `bit()` | Gives the notification bit that the timer posts. The build tool gives this bit. | SPH-BLD-017 |
| `arm(deadline_us)` | Arms the timer to post its bit at the absolute time `deadline_us`. | SPH-PORT-014 |
| `disarm()` | Disarms the timer. | SPH-PORT-014 |
| `delay_us(us)` | Blocks the task for at least `us` microseconds. The kernel charges the task no processor time while it waits. A timer notification that was pending before the call does not end the delay early. The timer is disarmed at the end. | SPH-PORT-013 |

The function `microseconds_of(ns)` gives the smallest number of whole microseconds that is at least
`ns` nanoseconds.

The Safety crate `hs-sophron-safe-io` gives the `embedded-hal` delay trait over the timer handle
(SPH-PORT-016).

## `Deadlines`

`Deadlines<N>` is a set of `N` deadlines on the one timer of a task (SPH-PORT-055). Each deadline is
an absolute time in microseconds. Each method that changes the set arms the timer for the earliest
deadline through the timer handle, or disarms it. The timer handle thus stays the only way to arm
the timer.

| Method | Meaning |
| --- | --- |
| `new()` | Makes a set with no deadline. `Default` gives the same set. |
| `earliest()` | Gives the earliest deadline that is set, or `None`. |
| `set(timer, index, deadline_us)` | Sets deadline `index`, and arms the timer for the earliest deadline. An index outside the set changes nothing. |
| `clear(timer, index)` | Clears deadline `index`, and arms the timer for the earliest deadline that is left, or disarms it. |
| `is_set(index)` | Tells whether deadline `index` is set. |
| `expired(timer, now_us)` | Gives a word with bit `i` set for each deadline `i` that `now_us` reached, clears these deadlines, and arms the timer for the next deadline or disarms it. |

## Example

The sensor task of `demos/basic` runs a 1 ms loop. It serves requests while it waits for its timer:

```rust
let mut deadline = sys.now_us();
loop {
    deadline += 1_000;
    timer.arm(deadline);
    loop {
        let received = sys.recv(timer.bit(), true);
        if let Received::Request(request) = received {
            sys.reply(request.sender, 0, &count.to_le_bytes());
            continue;
        }
        break;
    }
    count += 1;
    handles.reading_writer.publish(&count);
}
```

## Wiring types

The crate also holds the types that the generated start code uses to give a task its devices and
buffers (SPH-PORT-041, SPH-BLD-015). Task code cannot make or copy a device handle.

| Type | Meaning | Requirement |
| --- | --- | --- |
| `SpiDeviceHandle` | A device on an SPI bus that the task owns: the GPIO driver task, port and pin of the chip select, the clock mode and the highest clock. | SPH-BLD-015 |
| `I2cDeviceHandle` | A device on an I2C bus that the task owns: its 7-bit address. | SPH-BLD-015 |
| `OutputPinHandle` | An output pin of the board that the task drives through the GPIO driver task of its port: the driver, the port and the pin. `RemotePin::output_of` gives the `OutputPin` of it. | SPH-BLD-058 |
| `PinGrant` | An output pin of a GPIO driver task: its client or none, its level before the client drives it, and its `OutputType`. A pin with no client keeps that level. | SPH-BLD-015, SPH-PORT-040 |
| `DmaGrant` | A DMA buffer of a client of a DMA task. A client names the buffer by its index. | SPH-BLD-019 |
| `BlockClient` | A client of a block driver task, with its range of blocks and its priority. | SPH-BLD-029 |
| `BlockBufferGrant` | A block buffer that a client shares with its block driver task. | SPH-BLD-030 |
| `SharedMemory` | A trait for memory that a task shares with another task or with a bus master: `index()` and `bytes()`. | SPH-BLD-018, SPH-BLD-030 |
