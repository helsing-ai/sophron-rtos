<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Libraries overview

A library is a generic crate that a Sophron system can use. A library holds no code or value that
is specific to one application. The kernel does not depend on a library, and no requirement of the
RTOS specification depends on a library requirement (SPH-OV-002).

Each library is a `no_std` crate with no allocator. Most libraries run in a QM task. A safety task
does not take input from a library that decodes data from outside the unit.

## Profiles

Each crate declares one profile in the `[package.metadata.helsing]` table of its `Cargo.toml`.
The rules of the Sophron High-Assurance Rust Coding Standard that apply to a crate depend on its
profile.

| Profile | Use |
| --- | --- |
| `safety` | Code that goes into a safety-related executable. |
| `qm` | Code that goes into a product executable but not into a safety function. |
| `tool` | A tool whose result a safety argument uses. |
| `baseline` | Code that goes into no product executable. |

## Library crates

| Crate | Profile | Purpose | Requirements | Page |
| --- | --- | --- | --- | --- |
| `hs-sophron-block-device` | `qm` | The blocking block device interface. | `SPH-LIB-BLK` | [Storage](storage.md) |
| `hs-sophron-sd` | `qm` | The protocol core of an SD memory card in SD mode and SPI mode. | `SPH-LIB-SD` | [Storage](storage.md) |
| `hs-sophron-exfat` | `qm` | Blocking exFAT with no allocator and no panic. | `SPH-LIB-EXFAT` | [Storage](storage.md) |
| `hs-sophron-storage` | `qm` | exFAT formatting and the partition table. | `SPH-LIB-EXFAT` | [Storage](storage.md) |
| `hs-sophron-mcap` | `qm` | An MCAP record writer. | `SPH-LIB-MCAP` | [Storage](storage.md) |
| `hs-sophron-io` | `qm` | Byte streams, sockets, block devices and DMA between tasks. | `SPH-PORT` | [Storage](storage.md) |
| `hs-sophron-rtt` | `qm` | A console in a SEGGER RTT up-buffer of the task, which a debugger reads through the debug port. A write never waits. | `SPH-LIB-RTT` | [Targets and board families](../targets/targets.md) |
| `hs-sophron-safe-io` | `safety` | The GPIO driver task, its remote pin, the SPI device with a remote chip select, and the delay over the timer handle. | `SPH-PORT` | [Peripheral drivers](../drivers/overview.md) |
| `hs-sophron-device-cores` | `qm` | Portable protocol cores for devices. | `SPH-LIB-DEV`, `SPH-LIB-XTS` | [Device protocol cores](device-cores.md) |
| `usb-device` | `qm` | A vendored USB device stack with no reachable panic. | `SPH-DRV-USB` | [USB](usb.md) |
| `usbd-serial` | `baseline` | A vendored USB CDC-ACM serial port class. | `SPH-DRV-USB` | [USB](usb.md) |
| `hs-sophron-usbd-msc` | `qm` | The USB mass storage class. | `SPH-LIB-MSC` | [USB](usb.md) |
| `hs-sophron-nats` | `qm` | A sans-IO NATS client. | `SPH-LIB-MSG` | [Messaging](messaging.md) |
| `hs-sophron-net` | `qm` | The frame device of a MAC driver, a MAC address from the device ID, and the smoltcp device. | `SPH-LIB-NET` | [The Ethernet MAC driver](../drivers/ethernet.md) |
| `hs-sophron-ota-format` | `qm` | The firmware image trailer and the image metadata record. | `SPH-LIB-IMG` | [Update images](update-images.md) |
| `hs-sophron-command` | `safety` | Command and reply records between cores, and the check of a command on the safety core. | `SPH-LIB-CMD` | [Commands between cores](commands.md) |

The requirement documents of the libraries are in `docs/requirements/libraries/`. A crate with the
prefix `SPH-PORT` implements a part of the portability contract, and has no library document of
its own. The peripheral drivers are not libraries: refer to
[Peripheral drivers](../drivers/overview.md).

## The driver task pattern

A driver task owns a peripheral, and serves the operations of the peripheral to other tasks as
requests (SPH-PORT-031). A client task holds no address of the peripheral. The crate
`hs-sophron-io` gives the client side and the serving loop for byte streams, sockets, block devices
and DMA. These are QM. The Safety crate `hs-sophron-safe-io` gives the GPIO driver task, its remote
pin and the SPI device with a remote chip select, so a safety task can select a sensor. In a peripheral driver crate, the `task` feature gives the register access through
the peripheral handle that the start code gives a task (SPH-PORT-042).

## Related pages

- [Demonstrations](../demos/demos.md) use the libraries in complete systems.
- [API documentation](../reference/api.md) gives the full interface of each crate.
