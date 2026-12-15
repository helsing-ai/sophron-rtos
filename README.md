<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
<p align="center"><img src="docs/book/src/images/sophron-logo.svg" alt="The Sophron logo" width="200"></p>

# Sophron: a static, isolated task executor for safety-related microcontrollers

Sophron is a **real-time task executor for microcontrollers** that lets safety-related tasks and
quality-managed (QM) tasks share one processor with **freedom from interference**. The memory
protection unit isolates each task, and the kernel enforces a processor budget for each task.

Sophron is based on these design principles:

- **Static system.** One manifest declares the tasks, their memory, their peers, their interrupts
  and their budgets. Nothing is created at run time, and nothing allocates.
- **Small trusted base.** The kernel core is a pure state machine with bounded proofs. Drivers,
  file systems and protocols are tasks, outside the kernel.
- **One task executable for each board.** A task holds no address of a board, so the same
  executable runs on each board of a board family, and the same source runs on a POSIX host.

Sophron is under active development at Helsing.

Helsing keeps internal tools, documents and targets for Sophron. They are not part of this
open-source release. This release builds and passes its checks without them.

## Getting started

- **Start here:** in the [quick start](docs/book/src/start/quick-start.md), you run the
  demonstrations on your computer and on emulated Arm targets.
- **Learn by doing:** in the [beginner's guide](docs/book/src/start/beginners-guide.md), you build
  a first system of tasks on the host port.
- **Read the book:** the [Sophron book](docs/book/src/README.md) explains each kernel feature,
  each library and each target, with guides and reference pages.
- **Explore the API:** `just api-docs` builds the documentation of each crate.

You need these tools for the recipes:

- The host demonstration, `just demo-basic`: `git`, `rustup`, `just`, Python 3.11 or later and
  `jq`. `rustup` installs the Rust toolchain that `rust-toolchain.toml` names.
- The emulated boards, `just demo-qemu`: also `qemu-system-arm`, `cargo-binutils` and GNU
  `timeout`. For `just demos`, you also need `clang++` with the Arm back end and
  `arm-none-eabi-gdb`.
- The full check, `just check`: also `cargo-nextest`, `cargo-deny`, `uv`, `rsync`, Nix with flakes
  enabled, and Node.js. The full check runs only on a host that
  `.config/registered-compiler.toml` names: macOS or Linux on 64-bit Arm.

```sh
just demos       # every demonstration, on the host port and on QEMU
just check-quick # the checks of the inner loop, in a few minutes
just check       # each check that CI runs, in parallel jobs
just book-serve  # the book, on http://localhost:4000
just             # each recipe, by group
```

## Features

- Platforms
  - Architecture layers for Arm Cortex-M with ARMv7-M and ARMv8-M memory protection, in hard-float
    and soft-float variants, and an RV32 architecture layer for RISC-V at support level 0.
  - Chip layers for the STM32H7 (STM32H743 and STM32H753), the STM32L4 (STM32L431 and STM32L433),
    the STM32U5 (STM32U575 and STM32U585), the NXP S32K3 (S32K358), the RP2350, and the QEMU MPS2
    and MPS3 machines.
  - A support level from 0 to 3 for each target component, in
    [the support matrix](docs/book/src/support-matrix.md).
  - A POSIX host port for development, which runs the same tasks with no memory protection.
- Kernel
  - Fixed-priority preemptive scheduling, with the safety band above the QM band, and an unclaimed
    band below the QM band for third-party code.
  - A processor budget for each activation and for each period of each task.
  - Notification bits, request and reply between tasks, and single-writer cells and rings.
  - One timer for each task. A task can use its timer for several deadlines, through the
    `Deadlines` set of the task library.
  - Interrupts that the manifest gives to one owner task.
  - A tickless kernel, and a wait for interrupt when no task runs.
  - One kernel runs on each core, and multicore support is experimental.
- Fault handling
  - Containment and restart of a QM task, with a limit of N restarts in T seconds.
  - A watchdog task with a watch window for each task, and the hardware watchdogs.
  - A safe state after a fault of a safety task, with the controlled pins of the board inactive.
- Verification
  - Bounded proofs with Kani, F\* proofs of the restart policy and of the cell and ring decisions,
    MC/DC measurement and fuzzing.
  - Requirements in StrictDoc, with code coverage of each requirement through tracey.
  - A security claim in the requirements, with an attacker model and the application conditions of
    the integrator.
- Peripheral drivers
  - STM32H7 GPIO, SPI, DMA, FDCAN, SDMMC and the independent watchdog.
  - I2C for the STM32H7 and the STM32U5.
  - STM32L4 USART, bxCAN, ADC and flash.
  - Arm PL022 SPI and CMSDK UART, the NXP LPUART as a transmitter, Synopsys DWC2 USB and the RP2350
    USB controller.
  - The Synopsys DWC Ethernet QoS MAC, with smoltcp in a QM network task.
- Libraries
  - Block devices for several clients, the SD card protocol in SD and SPI mode, exFAT and MCAP
    recording.
  - Device protocol cores: DroneCAN, CRSF, clock alignment, sector encryption, sensors on a bus and
    an Ethernet PHY on MDIO.
  - USB device with serial and mass storage classes, NATS messaging and signed update images.
- Debugging
  - A gdb proxy that shows each task as a thread, and a scheduler trace for Perfetto.

## Targets

Sophron runs on the POSIX host, on emulated Arm boards in QEMU, and on development boards with
STM32H7, STM32L4, STM32U5, NXP S32K3 and RP2350 chips. Each board, layer, driver, device core and
demonstration states a support level from 0 to 3 (SPH-PROC-040): 0 experimental, 1 unmaintained,
2 maintained and 3 assured. [The support matrix](docs/book/src/support-matrix.md) holds each board
with its layers and its level, and what Helsing commits to do at each level. A recipe writes the
matrix from the declarations.

The host port gives no spatial isolation: all tasks share one address space. It shows the
scheduling, the budgets and the fault policy. Its budgets include the jitter of the host operating
system, so they are not evidence for a target.

## Documentation

- [The Sophron book](docs/book/src/README.md): concepts, kernel features, targets, libraries,
  guides, reference and development.
- [The specification](docs/requirements/): the requirements in StrictDoc.
  `00-overview.sdoc` gives the structure of the RTOS set and of the library and demonstration
  sets.
- [The architecture model](architecture/), in LikeC4.

## Inspiration

Sophron takes ideas from several operating systems, and contains the kernel code of none of them.
Hubris gave the static task table, the separate task images and the supervisor. The L4 family and
seL4 gave the small, IPC-centred kernel and the use of formal proof. FreeRTOS gave the task
notifications and the structure of the documentation. Zephyr gave board declarations and memory
domains. RIOT gave the native host port and the structure of this file. The book describes what
Sophron took from each, and where it differs: see
[Inspiration and prior art](docs/book/src/concepts/prior-art.md).

## Contribute

Open an issue on [the public repository](https://github.com/helsing-ai/sophron-rtos/issues) to
report a defect or a need. Helsing does not accept pull requests or patches for Sophron from outside
the company. Helsing does not use code that a reporter puts in an issue.
[Contributing](docs/book/src/development/contributing.md) states the conditions.

Report a vulnerability to security-reports@helsing.ai, as [SECURITY.md](SECURITY.md) states.

## Licence

Sophron source code and documentation are licensed under the Apache License 2.0. Each file states
its licence in an SPDX header. Some vendored crates keep their own licences; see
[Licensing](docs/book/src/concepts/licensing.md).
