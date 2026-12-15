<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Release notes

This is release `2026.4.0`, the first public release of Sophron. The release is source code under
the Apache License 2.0, as the [licensing page](../concepts/licensing.md) states.

## 1. State

- A release tag gives the version of a release: the year, the quarter from 1 to 4 and the release
  number in that quarter. The tag `2026.4.0` gives the version of this release. The manifest of each
  crate states the workspace version `0.1.0`.
- Each requirement has the status Draft.
- Helsing claims no systematic capability for the release, and no crate is qualified.
- No functional safety compliance packet comes with the release.
- Helsing publishes no crate of the release to a public registry.

## 2. Stable formats

These binary formats have the format version 1:

| Format | Identification | Defined by |
| --- | --- | --- |
| Image table | Magic `SPH1`, layout version 1 | SPH-BLD-007 |
| Image metadata record | Magic `SPHM`, format version 1 | SPH-LIB-IMG-004 to SPH-LIB-IMG-007 |
| Update image trailer | Magic `SPHOTA01` | SPH-LIB-IMG-001 |
| Update manifest | Magic `SPHUPD01` | SPH-LIB-IMG-001 |

A build of a later release may fail to read an image of this release.

## 3. Capabilities

These capabilities are in the release. Each has Draft requirements and tests on the host. The
[support matrix](../support-matrix.md) gives the support level of each board, architecture layer,
chip layer, peripheral driver, device core and demonstration system.

### 3.1 Kernel

- A kernel core as a deterministic state machine, with no allocation and no `unsafe` code.
- Fixed-priority preemptive scheduling, with the safety band above the QM band, and the QM band
  above an unclaimed band for code about which nothing is claimed.
- A processor budget for each activation and for each period of each task.
- Notifications, request and reply between tasks, and single-writer cells and rings.
- One timer for each task. A task can use its timer for several deadlines, through the
  `Deadlines` set of the task library.
- Interrupts that the manifest gives to one owner task.
- Privileged calls: the fault report and the task state query.
- An experimental multicore extension: one kernel runs on each core.

### 3.2 Fault handling

- Containment and restart of a QM task or an unclaimed task, with at most N restarts in any T
  seconds.
- A watchdog task with a watch window for each task, and the service of the hardware watchdogs.
- A safe state after a fault of a safety task, with the controlled pins of the board in their safe
  state.
- A reset of the peripherals of a restarted QM task, and of each GPIO pin that the task holds.
- A start-up test of each hardware safety mechanism that a chip layer states and can inject a
  fault into, and a read-back of the configuration of each mechanism, before the first task runs.
- On the S32K3: the EOUT signal on the pads of the board for each FCCU fault, and for each safe
  state after the FCCU configuration; the non-maskable interrupt of the FCCU FAULT state; and the
  clock monitors, which find a frequency fault of FXOSC, of the PLL or of FIRC.

### 3.3 Targets

- ARMv7-M architecture layers, in hard-float and soft-float variants.
- An ARMv8-M architecture layer in Secure state.
- An RV32 architecture layer, at support level 0.
- Chip layers for the QEMU MPS2 AN386 and AN500 machines, the QEMU MPS3 AN524 machine, the
  STM32H743 and STM32H753, the STM32L431 and STM32L433, the STM32U575 and STM32U585, the NXP
  S32K358 and the RP2350.
- A support level for each target component (SPH-PROC-040).
- A host port for POSIX, which runs the same tasks with no memory protection.
- One task executable for each board family, with board declarations for each board.

### 3.4 Tools

- A build tool that turns the manifest into the image table, the region plan, a linker script for
  each task and the start code.
- A coding-standard lint that runs from the build script, with the `unsafe` budget and size and
  complexity metrics.
- A debug proxy that shows each task as a gdb thread, a scheduler trace in the Perfetto format, a
  system monitor for a debug build, and flash images without debug sections.

### 3.5 Peripheral drivers

- GPIO, independent watchdog, SPI, DMA, FDCAN and SDMMC drivers for the STM32H7.
- An I2C driver for the STM32H7 and the STM32U5.
- USART, bxCAN, ADC and flash drivers for the STM32L4.
- Drivers of the Synopsys DWC Ethernet QoS MAC and of the Synopsys DWC2 USB core.
- A transmitter driver of the NXP LPUART, and a USB device driver of the RP2350.
- Drivers of the Arm CMSDK UART and of the Arm PL022 SPI controller.

### 3.6 Libraries

- Block devices for several clients, and an SD card protocol core.
- exFAT with no allocation and no panic site, and MCAP recording.
- Device cores for inertial, magnetic, pressure, distance, humidity and power sensors, and for the
  DroneCAN and CRSF protocols.
- Device cores for an Ethernet PHY and for a CAN FD controller on SPI.
- The alignment of a remote clock to the local clock, and AES-256-XTS encryption of a block device.
- Byte streams and a safety pin path between tasks, and a console over the debug port.
- A USB device stack with serial and mass storage classes.
- A frame device for a MAC driver with the smoltcp device over it, and a sans-IO NATS client for QM
  tasks.
- Signed update images with SHA-256 and ed25519.
- Command and reply records between cores, with a total check of each command on the safety core.

### 3.7 Demonstration systems

- Demonstration systems on the host port, on the QEMU machines, and on the RP2350-PiZero,
  NUCLEO-H753ZI, NUCLEO-L433RC-P, B-U585I-IOT02A and FRDM-A-S32K358 boards.
- A recorder on the host port, which records MCAP on exFAT through a block driver task over an
  encrypted host file.

### 3.8 Verification

The [verification scope](../verification-scope.md) page gives the methods that cover each crate,
and the crates that no method covers.

- Bounded proofs with Kani of the kernel crates, the memory protection encodings of the
  architecture layers, the pin restore of the STM32H7 and STM32U5 chip layers, the flash CRC of the
  STM32H7, STM32U5 and S32K3 chip layers, the bus drivers of the Safety profile, the device cores
  of the sensors, of the DroneCAN and CRSF protocols, of the Ethernet PHY and of the CAN FD
  controller, the clock alignment, the command records, exFAT and the update image format.
- Deductive proofs with hax and F\* of the kernel step, the restart policy, the period start, the
  cell and ring decisions, the image table reader, the watchdog window rules, the task capacity,
  and the buffer check and the source delivery of the shim core.
- MC/DC measurement of the `safety` crates.
- Fuzz targets for the kernel, the image table, the supervisor, the NATS client, exFAT, the device
  frames, the update images, and the USB control and mass storage commands.
- Requirements in StrictDoc, with the coverage of each requirement through tracey.
