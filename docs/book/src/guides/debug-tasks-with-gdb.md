<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Debug the tasks of a target with gdb

This guide shows how to see each task of an ARM system as a thread in gdb, with the debug proxy
`sophron-gdb`. The examples use the QEMU demonstration system on `mps2-an386`.

The proxy reads the task names from the image table in the kernel executable. For a task that does
not run, it gives the registers from the saved context of the task. The proxy knows the context
layout of the `armv7m-hf` and the `armv8m` architecture layers. It selects the layout from the
symbols and from the floating-point ABI in the ELF header of the kernel executable. It passes each
other request to the gdb server below it, without a change.

## Prerequisites

- `arm-none-eabi-gdb`, or a gdb that supports Arm targets.
- The release images. Each holds line tables and function names.

```sh
cargo build --release --target thumbv7em-none-eabihf -p hs-sophron-demo-qemu
cargo build -p hs-sophron-gdb
./scripts/seal-images.sh target/thumbv7em-none-eabihf/release kernel-qemu-an386 \
  supervisor console hello faults disk writer reader record
```

The seal step writes the image CRCs that the kernel checks at boot. Load each task image that the
step names: a task image that is not in memory fails the check.

## Start the target and the proxy

1. Start QEMU with its gdb server, halted at reset:

   ```sh
   images=target/thumbv7em-none-eabihf/release
   qemu-system-arm -M mps2-an386 -nographic -monitor none \
     -semihosting-config enable=on,target=native \
     -kernel $images/kernel-qemu-an386 \
     -device loader,file=$images/supervisor -device loader,file=$images/console \
     -device loader,file=$images/hello -device loader,file=$images/faults \
     -device loader,file=$images/disk -device loader,file=$images/writer \
     -device loader,file=$images/reader -device loader,file=$images/record \
     -gdb tcp:127.0.0.1:3340 -S
   ```

2. Start the proxy. Give it the kernel executable, the address of the gdb server, and the address
   for the debugger:

   ```sh
   ./target/debug/sophron-gdb $images/kernel-qemu-an386 127.0.0.1:3340 127.0.0.1:3341
   ```

   A debug probe server, for example OpenOCD or probe-rs, takes the place of QEMU in the same way.

## Connect gdb

Load the symbols of the kernel and of each task, and connect to the proxy:

```text
(gdb) file target/thumbv7em-none-eabihf/release/kernel-qemu-an386
(gdb) add-symbol-file target/thumbv7em-none-eabihf/release/supervisor
(gdb) add-symbol-file target/thumbv7em-none-eabihf/release/console
(gdb) add-symbol-file target/thumbv7em-none-eabihf/release/hello
(gdb) add-symbol-file target/thumbv7em-none-eabihf/release/faults
(gdb) target extended-remote 127.0.0.1:3341
```

Each task executable is linked at its final addresses, so no offset is necessary.

## See the tasks

Stop the core, for example at a breakpoint, and list the threads:

```text
(gdb) hbreak hello::image::task_main
(gdb) continue
(gdb) info threads
  Id   Target Id             Frame
* 1    Thread 1 (core)       hs_sophron_task::sys::Sys::now_us<...> () at crates/kernel/task/src/sys.rs:180
  2    Thread 2 (supervisor) 0x0004c26a in hs_sophron_task_rt::svc::supervisor_call ()
  3    Thread 3 (console)    0x000402b2 in hs_sophron_task_rt::svc::supervisor_call ()
  4    Thread 4 (hello)      hs_sophron_task::sys::Sys::now_us<...> () at crates/kernel/task/src/sys.rs:180
  5    Thread 5 (faults)     0x00044000 in _sophron_task_start ()
```

- Thread 1 is the context that runs on the core.
- Thread `n + 2` is task `n` of the image table.
- A task that has not run shows its entry point.
- A task that waits shows the system call where it waits. Select it with `thread <id>`, and use
  `bt` to see its call stack.

## Stop at each task fault

The recipe `just gdb-faults` starts the QEMU system, the proxy and gdb, with a breakpoint where the
kernel records a task fault. The `faults` task of the system commits each kind of task fault in
turn, and the supervisor restarts it.

```sh
just gdb-faults                    # mps2-an386
just gdb-faults machine=mps3-an524 # the ARMv8-M machine
```

When gdb stops, the script `scripts/gdb-faults.gdb` prints the task and the kind of the fault,
selects the thread of the faulting task, and shows the threads and the call stack:

```text
=== task fault: task 3, kind 0 (memory access)
[Switching to thread 5 (Thread 5)]
#2  faults::image::write_outside () at demos/qemu/src/faults.rs:69
```

- `info threads` gives each task by name.
- `continue` goes to the next fault.
- `thread 1` selects the kernel, where the core stopped.

## Limits

- The registers of a task that does not run are read-only.
- When the core stops in the kernel, each task shows its saved context, also the task that the
  kernel serves.
- Each task stops and resumes with the core. A step or a continue applies to the core.
- The release images hold no variable information, so gdb shows no local variables. Build with
  full debug information to see them. That build has different code from the release images.
