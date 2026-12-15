<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Quick start

In this tutorial, you run the basic demonstration system on your computer. Then you run a second
system on emulated Arm boards. At the end, you can read the output of each run.

## What you need

You need a macOS or Linux computer with these tools:

- `git`.
- `rustup`. The repository selects its own Rust toolchain.
- `just`, the command runner.
- `python3`, version 3.11 or later. On macOS, Homebrew installs it with the `python` package.
- `jq`, the JSON processor.

The recipes use `python3` and `jq` to read the metadata of each crate. You install the tools for
the emulated boards later in this tutorial.

## Get the source code

1. Clone the repository:

   ```sh
   git clone https://github.com/helsing-ai/sophron-rtos sophron
   ```

2. Go into the repository:

   ```sh
   cd sophron
   ```

## Install the toolchain

The file `rust-toolchain.toml` names the Rust release, its components and its targets.
`rustup` reads this file in the repository.

1. Install the toolchain that the file names:

   ```sh
   rustup toolchain install
   ```

## Run the system on the host

1. Run the basic demonstration:

   ```sh
   just demo-basic
   ```

The recipe builds the system, and runs it on the host port for 3 seconds. The first build may take
a few minutes. Then the program prints a table like this one. Your numbers may be different.

```text
run ended: TimeLimit
label                     count       mean        p50        p99        max
abandon                       1          4          4          4          4
client_irq                   57          5          5          5          5
client_lost                 243          0          0          0          0
client_reply                243       1499       1500       2970       2990
client_samples              243         12         10         20         20
hog_work_us                  16      14000       2000      50000      50000
monitor_advance             599          5          5          5          5
restart                       3          4          4          4          4
sensor_late_us             2999        213        219        292       1782
QM restarts by the supervisor: 3
```

## Read the host output

`run ended: TimeLimit` tells you that the run stopped at its time limit, not in the safe state.

Each row of the table is one diagnostic label. A task writes a label with a value through the task
interface. The columns give the number of values, the mean, the median, the 99th percentile and the
largest value.

The system holds these tasks:

- `supervisor` receives the fault reports, and restarts a QM task that faulted.
- `sensor` is a safety task. It wakes each millisecond, and publishes a count in a cell and in a
  ring. `sensor_late_us` is how late it woke, in microseconds.
- `monitor` is a safety task. It reads the cell each 5 ms. `monitor_advance` is the number of
  sensor steps since its last read.
- `client` is a QM task. It reads the ring, and sends a request to `sensor`. `client_reply` is the
  count in the reply. `client_irq` counts an interrupt that the host raises each 50 ms.
- `hog` is a QM task. On each fourth activation, it computes for 50 ms, past its budget of 10 ms.

The kernel stops `hog` at each overrun, and reports the fault to the supervisor. The supervisor
restarts `hog`, up to 3 times. The line `QM restarts by the supervisor: 3` shows these restarts.
After the next fault, the supervisor abandons `hog`. The value 4 of `abandon` is the index of
`hog`. The safety tasks continue at their rate during each fault of `hog`.

The host port gives no memory protection. All tasks share one address space.

## Run the system on the emulated boards

You need these tools for the emulated boards:

- `qemu-system-arm`, the Arm emulator.
- `cargo-binutils`, which gives the commands `rust-nm`, `rust-objcopy` and `rust-objdump`.
- `timeout`, from GNU coreutils. On macOS, Homebrew installs it with the `coreutils` package.

1. Install `cargo-binutils`:

   ```sh
   cargo install cargo-binutils
   ```

2. Run the QEMU demonstration:

   ```sh
   just demo-qemu
   ```

The recipe builds one set of task images for the ARMv7-M boards, and one set for the ARMv8-M board,
then runs each board for 8 seconds. The first build may take a few minutes.

## Read the board output

For each board, the recipe prints one line for each check. This is the output for `mps2-an386`:

```text
mps2-an386: hello ran 3 times through the console task, and the supervisor restarted it twice
mps2-an386: each task fault ended one start of the faults task, and the supervisor restarted it
mps2-an386: two block clients reached the disk task, one through a shared buffer
mps2-an386: the task record read its read-only area of the board, and its write faulted
```

The lines tell you these facts:

- The `hello` task writes text through the `console` driver task, then ends. The supervisor
  restarts it two times.
- The `faults` task does a forbidden operation on each start. It writes outside its memory, pushes
  below its stack, runs past its budget, and executes an undefined instruction. The memory
  protection unit or the kernel stops it each time, and no other task stops.
- The `writer` and `reader` tasks read and write blocks through the `disk` driver task.
- The `record` task owns `product_record`, a read-only task memory area that the board declaration
  states. The task reads the area, then writes it. The memory protection unit stops the write.

The recipe then builds the same system with a supervisor that faults. At a fault of a safety task,
the kernel commands the safe state, and the recipe prints one line for each board:

```text
mps2-an386: a safety task fault commanded the safe state
```

The recipe writes the UART output of each board into `target/qemu`. Open
`target/qemu/mps2-an386-uart0.log` to see the text that the tasks wrote.

## Next step

Do the [beginner's guide](beginners-guide.md). In it, you add two tasks to the basic demonstration
system.
