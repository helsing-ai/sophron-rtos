<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Roadmap

This page lists the planned work for Sophron. The list has no dates, and its order is not a
priority. A planned item becomes work when a requirement covers it and a reviewer agrees the
requirement.

## 1. Development boards

These development boards are targets of support level 2 (SPH-PROC-040). Each one shows that
Sophron runs on a chip family. No product uses them. The NXP FRDM-A-S32K358 has level 2: its bench
recipe runs through its on-board PEmicro probe and reads the console over RTT. The ST B-U585I-IOT02A
has level 2 with the `armv8m-hf` architecture layer and the `stm32u5` chip layer, and drivers for
the sensors on its I2C bus. The planned work includes a decision on a claim of DMA isolation on the
STM32U5 with the GTZC.

The recipes flash and debug each board through its on-board probe: the ST boards through the
ST-LINK, with probe-rs or gdb, and the FRDM-A-S32K358 through the PEmicro server. A runner of
continuous integration therefore needs no other probe. The J-Link recipes stay for the boards that
have no on-board probe.

A board gets support level 3 only with a hardware test in continuous integration, and a component
only with an independent review of each change (SPH-PROC-040).

## 2. Multicore extension

The RP2350 is a microcontroller with two Arm Cortex-M33 cores and two Hazard3 RISC-V cores. Its
targets have support level 1 or 0. They show the multicore extension of
`docs/requirements/95-multicore.sdoc` (`SPH-MC`) on two Arm cores, and on an Arm core 0 with a
RISC-V core 1 (`crates/targets/arch/rv32`).

The requirements of the multicore extension state these properties:

- Each core runs its own instance of the kernel core, and the manifest assigns each task to one
  core (SPH-MC-002). The kernel core holds no rule for a second core.
- The safety core owns all hardware (SPH-MC-003).
- No task blocks on a task of another core. A task rings another core through its doorbell, a
  device region of the sender and an interrupt of the receiver (SPH-MC-010, SPH-MC-011).
- A bus-level controller isolates each domain, and the configuration is locked before the other
  cores run (SPH-MC-020, SPH-MC-022).
- The safe state of the safety core stops each other core (SPH-MC-032).
- The build tool writes the plans of each core (SPH-MC-040). The host port runs one virtual
  processor for each core (SPH-MC-042).

The build tool writes an image table part and a kernel image for each core. The image table part
names its core, and the shim core refuses the part of another core (SPH-MC-006). The RP2350 runs a
kernel on each Arm core, and its demonstration shows the domain of core 1, the doorbell and the safe
state of two cores on the bench (DEMO-RP2350-007). The compound USB demonstration runs with core 1
on RISC-V too, and it ran on its hardware (DEMO-RP2350-009). The build tool implements SPH-MC-040.
The host port runs one core only, so SPH-MC-042 is open.

The extension is experimental and optional. A system with one core obeys no requirement of it, and
Helsing excludes the extension from the claim of a release until the extension has its own
evidence.

## 3. Compliance packet production

A release for which Helsing claims a systematic capability needs a functional safety compliance
packet (SPH-STK-044). The packet is a set of Helsing documents, and is not part of this repository.
Helsing plans to make each deliverable a PDF document that a recipe generates from one revision.

## 4. Standard documents

A requirement cites a clause of a standard in its `RATIONALE` field. Helsing plans to add a
standard document for each standard that the requirements cite. Each document paraphrases each
clause that a requirement uses, and gives its section number. The UIDs have the form
`STD-<standard>-<clause>`.

The standards are IEC 61508, IEC 62443-4-1, IEC 62443-4-2 and Common Criteria (CC:2022). When the
documents exist, each clause citation becomes a `Parent` relation to a standard document, and
StrictDoc checks the relation.

## 5. Bench verification

The host tests and the QEMU runs do not show the behaviour of the real pins and the real USB core.
Helsing plans to verify these behaviours on a board whose debug port lets a test read each register
with no other instrument:

- The controlled pins of the board go to their safe state after a fault of a safety task, and hold
  their reset state before the kernel runs (SPH-PORT-059, SPH-PORT-061).
- A restarted QM task gets each pin that it holds back in the state that the pin had before the
  first task ran (SPH-SUP-011).
- The USB mass storage class gives a host access to the SD card, and refuses a block outside the
  medium (SPH-LIB-MSC-011).

The RP2350 runs verified the contract rules and the RP2350 chip layer. The NUCLEO-H753ZI runs
verified the controlled pin before the first task and in the safe state, the clock from the external
input of the board, the start, the faults and the restarts of the demonstration tasks, the Ethernet
link, and the restart of the network task after a fatal bus error of its DMA. A bench check of a
controlled pin that drives an actuator needs a PWM driver, which drives the output before the fault.

A target test traces each bench result to its requirement (SPH-PROC-010).

## 6. Network stack

The NUCLEO-H753ZI and the FRDM-A-S32K358 have Ethernet: a driver of the Synopsys DWC Ethernet QoS
MAC that reads the configuration of the IP from its feature registers, a Clause 22 PHY core for the
LAN8742A and the KSZ8091, and one QM network task that runs smoltcp. The task answers ICMP echo and
a UDP echo, with the address that the system manifest states, the link that the board states and a
MAC address from the device ID. Runs on each board verified the link, the ICMP echo and the UDP echo
through a direct link.

The planned work on the network stack:

- TCP in the network task, so that it serves the `embedded-nal` socket requests of SPH-PORT-033, and
  the messaging gateway runs on the board.
- A host fuzz target that drives `Interface::poll` with received frames, to show which panic of
  smoltcp a frame can reach. smoltcp holds panic calls, so no Safety crate depends on it.
- The two boards on one switch with the host: the S32K3 sends UDP echo requests to the NUCLEO-H753ZI
  at the peer address of the manifest.

## 7. Bus drivers of the Safety profile

The I2C, SPI and CAN drivers use the Safety coding profile, because a bus can carry a safety
function. The STM32H7 I2C, SPI and FDCAN drivers have target level 2, the target level of the
`stm32h7x3` chip layer, because this layer claims no DMA isolation. A bus driver of the S32K3 can
reach level 3, because the `s32k3` chip layer has target level 3. The FDCAN driver is at support
level 1: its internal loopback ran on a NUCLEO-H753ZI. Bench work with a transceiver and a bus is
open. These parts are not planned work:

- A safety protocol above CAN, and the encryption of CAN.
- The recovery of an I2C bus that a target holds low. It needs a means of the board, such as a
  switch of the bus power.
- The hardware tests in continuous integration, which wait for a test rig (SPH-PROC-040).

## 8. Sensors and storage devices

A sensor gets a protocol core in `hs-sophron-device-cores` (SPH-LIB-DEV-001). The task that owns
the sensor uses the core with a bus driver. Each new core and driver starts at support level 0
(SPH-PROC-040), and goes up when it runs on a board with the device. The
[support matrix](../support-matrix.md) gives each core and its level.

Helsing plans to support these sensors, which have no core:

- Inertial measurement unit: LSM6DSV.
- Magnetometer: IST8308.
- Distance: the VL53L5CX multizone time-of-flight sensor.
- Satellite navigation: an NMEA 0183 parser. Like the CRSF core, it decodes a byte stream, and it
  does not depend on the source of the stream.
- Power:
  - the ADS1115 analogue-to-digital converter;
  - battery voltage and current through the analogue-to-digital converter of the chip.

Helsing also plans to support these storage and communication devices:

- A ferroelectric RAM on an SPI bus.
- The MX25LM51245G NOR flash through the Octo-SPI controller of the chip, as a block device.
- The S25HS01GT NOR flash on a single-bit SPI bus, as a block device.
- CAN through the Texas Instruments TCAN4550 SPI CAN controller.
