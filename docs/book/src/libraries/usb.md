<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# USB

This page describes the USB crates: the device stack `usb-device`, the serial class `usbd-serial`,
and the mass storage class `hs-sophron-usbd-msc`. The controller drivers are on the page
[USB controllers](../drivers/usb-controllers.md).

A USB device has these parts:

- A `UsbBus` implementation, which is the controller driver.
- A `UsbBusAllocator` over the bus, which gives the endpoints to the classes.
- One or more classes, which implement `UsbClass`.
- A `UsbDevice`, which answers the standard requests and calls each class.

| Crate | Profile | Features | Requirements |
| --- | --- | --- | --- |
| `usb-device` | `qm` | `control-buffer-256`: a control buffer of 256 bytes in place of 128 bytes. | SPH-DRV-USB-002 |
| `usbd-serial` | `baseline` | none | SPH-DRV-USB-001, SPH-DRV-USB-002 |
| `hs-sophron-usbd-msc` | `qm` | none | `SPH-LIB-MSC` (`docs/requirements/libraries/90-usb-msc.sdoc`) |
| `hs-sophron-dwc2-usb` | `qm` | `task`, `model` | SPH-PORT-030, SPH-DRV-DWC2-001, SPH-DRV-USB-002 |
| `hs-sophron-rp2350-usb` | `qm` | `task`, `model` | SPH-PORT-030, SPH-DRV-RPUSB-001, SPH-DRV-USB-002 |

## `usb-device`

The crate is the `usb-device` crate of the Rust embedded community, version 0.3.2, in the
repository. It has these changes from upstream:

- It has no `defmt` and no `log` feature, so the trace macros give no code.
- It has no test class.
- Each panic path gives an error or a bounded value (SPH-DRV-USB-002). A `RefCell` borrow that fails,
  an index, a slice, an `unwrap`, an `expect` and an overflow are examples.

The crate keeps the upstream interface: `bus::UsbBus`, `bus::UsbBusAllocator`, `class::UsbClass`,
`device::UsbDevice` and `device::UsbDeviceBuilder`. The upstream documentation applies.

## `usbd-serial`

The crate is the `usbd-serial` crate, version 0.2.2, in the repository. It gives the CDC-ACM serial
port class `SerialPort` and the lower-level class `CdcAcmClass`. It has these changes from
upstream:

- It implements the `embedded-io` traits of the rest of the tree, in place of the `embedded-hal` 0.2
  serial traits (SPH-DRV-USB-001).
- It holds no `unsafe` code.
- A constructor gives the error of an endpoint allocation that fails, for example
  `SerialPort::new(&allocator)`, which gives a `Result` (SPH-DRV-USB-002).

## `hs-sophron-usbd-msc`

The crate presents one logical unit of a block medium as a USB mass storage interface
(SPH-LIB-MSC-001). It uses the SCSI transparent command set and the Bulk-Only Transport, with
interface class `USB_CLASS_MSC` (0x08), subclass 0x06 and protocol 0x50. The block size is `BLOCK`,
512 bytes.

The crate has two layers:

- `Transport` is the protocol. It takes the bytes of each bulk OUT packet, and gives the bytes of
  each bulk IN packet. It touches no endpoint and no medium, so a host test drives it with byte
  arrays.
- `MscClass<'a, B>` moves packets between the bulk endpoints of `usb-device` and the transport.

The class does not access the medium (SPH-LIB-MSC-012). For each block of a READ (10) or a WRITE (10),
`MscClass::request` gives a `BlockRequest`:

| Request | The owner of the class does this |
| --- | --- |
| `BlockRequest::Read(address)` | Reads the block, and gives it with `read_done(Some(&block))`, or `read_done(None)` when the read failed. |
| `BlockRequest::Write(address)` | Writes `block()` to the medium, and gives the result with `write_done(ok)`. |

The owner can answer in the same activation, or after a block driver task replies. The USB core
answers the host with NAK until then.

The class answers the SCSI commands that SPH-LIB-MSC-010 lists. It answers each other command with
command failed and the sense key ILLEGAL REQUEST. It refuses a block outside the medium, and moves no
block (SPH-LIB-MSC-011). A command block wrapper that is not valid stalls both bulk endpoints until a
Bulk-Only Mass Storage Reset (SPH-LIB-MSC-002).

The crate does not reference the allocator, and its implementation source holds no panic site
(SPH-LIB-MSC-013). The recipe `just storage-guard` shows both properties.

`MscClass::new(&allocator, max_packet_size, blocks, vendor, product)` creates the interface. The
tests in `crates/lib/usbd-msc/tests/transport.rs` drive the transport. No demonstration system uses the
class.

## Related pages

- [Libraries overview](overview.md)
- [Block devices and storage](storage.md)
- [USB controllers](../drivers/usb-controllers.md)
- [Demonstrations](../demos/demos.md)
