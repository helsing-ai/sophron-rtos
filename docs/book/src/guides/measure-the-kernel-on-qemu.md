<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Measure the kernel on QEMU

This guide shows how to measure the instruction count of each kernel path, the stack use and the
size of each executable on the QEMU machines, and how to read the report. Use it when a change can
make the kernel slower, use more stack, or grow.

Each count is a number of instructions on the named emulated machine. QEMU models no pipeline,
cache, flash wait state or bus, so a count is not a time and not a number of cycles. A time on a
target comes from a measurement on a board.

## Prerequisites

- `qemu-system-arm` with its plugin header, `qemu-plugin.h`, in the `include` directory next to its
  `bin` directory. Homebrew and nixpkgs both install it there.
- A C compiler as `cc`, or the compiler that `CC` names.
- `rust-nm`, `rust-objdump` and `rust-size` from `cargo-binutils`.

## Measure

Run the recipe:

```sh
just perf-qemu
```

The recipe builds the window plugin against the header of the QEMU on the path. It builds the
scenario system in `demos/qemu-perf` and `demos/qemu-perf-v8`, and runs it two times on each machine:
`mps2-an386`, `mps2-an500` and `mps3-an524`. It fails in these conditions:

- The two runs on one machine give different reports.
- A run holds no entry of a kernel path.
- A run does not end in the safe state that the supervisor of the scenario commands at its end.

The recipe writes the report to `build/perf-qemu/report.md`.

## Read the report

The report has one section for each machine.

| Part | What it gives |
| --- | --- |
| Kernel path table | The largest count of each kernel path in the run, and the task and the instruction address that started that entry. The address is the instruction before the entry: a system call instruction, a faulting instruction, or the instruction that an interrupt preempted. |
| Restart line | The size of each region that the restart of a task sets to zero. The count of the restart path is valid only for these sizes. |
| Function lists | The instructions of each kernel function in the largest entry of each path. Look here for the function that a change made more expensive. |
| Stack table | The largest use of the kernel stack and of each task stack in the run. |
| Executable table | The size of each section that each executable loads or reserves, and the code and read-only data that each crate gives to it. |

## What the scenario drives

The scenario system holds the largest value of each input that changes the length of a kernel path:

- the most tasks that the kernel permits;
- an interrupt record for each free line of the machine, with the woken interrupt in the last record;
- the region limit of the family for each task that traps or runs next;
- requests and replies of 128 bytes;
- a timer of each task that expires at one time;
- an active floating-point context on the hard-float machines;
- a fault and a restart of the task that each other task waits for, with the largest data region
  and a shared block buffer.

The emulated machines divide no interrupt line into sources. Measure the cost of the pending sources
of one divided line on a board.
