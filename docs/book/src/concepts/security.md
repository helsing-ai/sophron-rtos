<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Security

This page explains the security claim that the requirements of Sophron state: where the claim
holds, which attacker it holds against, and what the integrator must supply.

Helsing makes no security claim for Sophron. An integrator can use this page to see the boundary of
the claim before an evaluation.

## 1. The claim of the requirements

The isolation that protects a safety task from a QM defect also protects a task from a hostile task.
The claim has these parts:

- **Information flow control.** The manifest is the complete information flow policy. Data moves
  from one task to another task only through a channel that the manifest declares: a shared region,
  a cell, a ring, a request and its reply, a post or an interrupt (SPH-STK-050).
- **Access control.** A task or a bus master that a task programs reaches only the objects that the
  image table grants to that task. The objects are the memory regions, the peripherals, the
  interrupts and the privileged calls (SPH-STK-010, SPH-PORT-076, SPH-KRN-070).
- **Residual information.** A resource that passes to another user holds no earlier content: a
  region at boot, the memory and the peripherals of a restarted task, and the registers at each
  context switch (SPH-SHIM-004, SPH-SHIM-042, SPH-SUP-011, SPH-SHIM-032).
- **Self-protection.** A task cannot change the code, the data or the configuration of the kernel,
  the shim or the chip layer (SPH-STK-066, SPH-SHIM-030).
- **Fail-secure state.** At a failure that Sophron cannot assign to one task, Sophron stops each
  task and holds the controlled outputs inactive (SPH-SHIM-012, SPH-KRN-006).
- **Self-test.** Sophron tests the RAM, the images and the protection registers before the first
  task runs, and a safety task can repeat part of the tests (SPH-STK-054, SPH-SHIM-060).
- **Static management.** Sophron gives no operation that changes a grant, a band, a budget or the
  region plan at run time. The manifest at build time is the only source (SPH-STK-001,
  SPH-KRN-003).
- **Resource quotas.** Each task has a processor budget for each activation and for each period. A
  task of a lower band cannot take the processor from a task of a higher band (SPH-STK-020,
  SPH-KRN-052, SPH-STK-012).
- **Authenticated update.** The update path of the bootloader selects only an image with a valid
  Ed25519 signature and a security version that is not too low (SPH-BOOT-042, SPH-BOOT-043).

## 2. Where each claim holds

The claim holds only on a chip with a bus-level access controller, which lets a bus master reach
only the buffers of its task. A memory protection unit limits the processor only. A DMA transfer
passes it.

| Target | Bus master isolation | Security claim |
| --- | --- | --- |
| NXP S32K358 (`s32k3`) | The XRDC puts each bus master in a domain and locks the domains until the next reset. | Each part of section 1. This is the target of the evaluation. |
| STM32H7x3 (`stm32h7x3`) | None. The chip has no bus-level access controller. | No claim. A bus master of a task reaches each address. |
| RP2350 (`rp2350`) | ACCESSCTRL limits the peripherals at the bus, but the chip layer claims no DMA isolation. | No claim. |
| QEMU boards (`qemu-mps2`, `qemu-an524`) | None. | No claim. The boards are for development and test. |
| Host port (`host`) | None. Each task is a thread of one process. | No claim. |

On a target with no claim, the isolation still stops a defect in a task that programs no bus master.
It does not stop a hostile task that programs one.

## 3. The attacker model

The attacker runs code in a task. The attacker can get this position in two ways:

- The attacker sends input that a defect in a decoder turns into code execution. The decoder is in a
  task, so the attacker gets the grants of that task.
- The attacker supplies the code of a task, for example a third-party library in a QM task or an
  unclaimed task.

The attacker can do each thing that the grants of the task permit. The attacker can also make the
task fault, make it overrun its budget, and observe the time.

The claim holds against this attacker. The attacker gets no access past the grants of the task, no
flow past the declared channels, and no change to the kernel. At a fault of a QM task or an
unclaimed task, the kernel stops that task only, and the supervisor restarts it within the restart
limit.

The claim does not hold against these attackers:

- An attacker with access to the debug port. The debug port reads and writes each address.
- An attacker who can write the flash outside Sophron, for example through a ROM bootloader.
- An attacker with physical access to the chip, for example for fault injection or a side channel
  on the power.
- An attacker who controls the manifest, the build or the signing key. The integrator protects
  these.

## 4. What Sophron does not provide

Sophron gives mechanisms. The integrator chooses the policy, and supplies the parts that depend on
the product.

- **No key and no random bit generator.** Sophron generates no key and stores no key. The integrator
  supplies each key and each random value.
- **No authentication of a peer.** A task that talks to a network or to a maintenance interface
  authenticates its peer itself.
- **No authenticity check of the kernel at boot.** The kernel checks a CRC-32C of each image. A CRC
  detects a random fault, not a change that an attacker makes. The boot path of the integrator checks
  the authenticity of the image.
- **No security event record.** The kernel reports faults to the supervisor. The integrator decides
  which events to record, where, and for how long.
- **No bound on the timing channels.** The bands, the budgets and the periods limit a timing channel
  between two tasks, but no analysis states its capacity. The claim thus includes no limit on the
  capacity of a timing channel (SPH-STK-051).
- **No lock of the debug port.** The lock is specific to the chip and to the production process.

Earlier content stays in two cases. A cell or a ring of a restarted writer keeps its value for its
readers (SPH-SHIM-042). Sophron does not clear the buffers of a driver task between the requests of
its clients. A block driver task gives a client no data of another client (SPH-LIB-BLK-004).

## 5. Application conditions of the integrator

The claim holds only when the integrator meets the application conditions in
`docs/requirements/93-application-conditions.sdoc`. This table gives the conditions of the security
claim. The document gives the statement and the reason of each.

| Condition | The integrator |
| --- | --- |
| SPH-AC-030 | Locks the debug port of each fielded unit, and disables each ROM bootloader path that loads an image without an authenticity check. |
| SPH-AC-049 | Shows that no image starts before its authenticity is verified. |
| SPH-AC-057 | States when an application can replace the bootloader, or write-protects the bootloader in production. |
| SPH-AC-060 | Gives each peripheral that connects the unit to a network, a maintenance interface or a removable medium to a QM task or an unclaimed task. |
| SPH-AC-061 | Authenticates each peer that can change the unit. |
| SPH-AC-064 | Protects the private key that signs the images. |
| SPH-AC-065 | Holds each secret only in a secret data region. |
| SPH-AC-066 | Supplies the keys and the random values. |
| SPH-AC-068 | Runs only a release build on a fielded unit. |
| SPH-AC-069 | Shows that the budgets of the safety tasks hold under the load of each bus master. |
| SPH-AC-070 | Decides whether the system accepts each timing channel before two security domains share a processor. |
| SPH-AC-071 | Makes the timing of a task that holds a secret independent of the secret. |
| SPH-AC-072 | Gives each shared driver task to clients of one security domain only. |
| SPH-AC-073 | Keeps Secure self-hosted debug permitted on an ARMv8-M part. |
| SPH-AC-080 | Gives the DMA buffers and the block buffers of each bus domain only to tasks of one band. |
| SPH-AC-081 | Makes each safety task check each value from a lower band. |
| SPH-AC-085 | Makes each safety server bound the requests from a lower band. |
| SPH-AC-090 | States which security events the system records. |

This note explains SPH-AC-073. On an ARMv8-M part, Sophron runs each task in Secure state. A
breakpoint instruction of a task is a fault of that task only when the DebugMonitor exception is
Secure. If the part does not permit Secure self-hosted debug, the breakpoint escalates to HardFault,
and a QM task can command the safe state. On the RP2350, the OTP flag `CRIT1.SECURE_DEBUG_DISABLE`
and a valid debug key 5 each give that configuration. Self-hosted debug lets no debug probe in, so
this condition does not weaken the lock of SPH-AC-030.
