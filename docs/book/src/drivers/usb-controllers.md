<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# USB controllers

This page describes the USB controller drivers `hs-sophron-dwc2-usb` and `hs-sophron-rp2350-usb`.
Each implements the `UsbBus` trait of `usb-device`. Refer to [USB](../libraries/usb.md) for the
device stack and the classes.

## `hs-sophron-dwc2-usb`

The crate is the driver of the Synopsys DWC2 USB OTG core in device mode at full speed
(SPH-DRV-DWC2-001). `Dwc2Bus<R: Registers>` implements the `UsbBus` trait of `usb-device`. The core runs
in slave mode: the driver moves each packet through the FIFO windows, and uses no DMA.

The driver holds no detail of one chip family. The caller gives a `Config`:

| Field | Meaning |
| --- | --- |
| `fifo_words` | The size of the FIFO RAM, in words. |
| `endpoints` | The number of endpoints of each direction, endpoint 0 included. |
| `turnaround` | The USB turnaround time, `GUSBCFG.TRDT`, for the AHB clock of the chip. |
| `vbus_detect` | True when the board connects VBUS to the VBUS sensing input of the core. |

The `task` feature gives the register access through the peripheral handle of the task
(SPH-PORT-042). The `model` feature gives a test access to its model of the core.

A task that owns the USB2 core of the STM32H7 can present a CDC-ACM console. This example is its
start, in a shorter form:

```rust,ignore
use hs_sophron_dwc2_usb::{Config, Dwc2Bus};
use usb_device::bus::UsbBusAllocator;
use usb_device::device::{StringDescriptors, UsbDeviceBuilder, UsbVidPid};
use usbd_serial::{SerialPort, USB_CLASS_CDC};

let config = Config { fifo_words: 1024, endpoints: 9, turnaround: 6, vbus_detect };
let allocator = UsbBusAllocator::new(Dwc2Bus::new(peripherals.usb2, config));
let Ok(mut serial) = SerialPort::new(&allocator) else { return };
let strings = StringDescriptors::default().product("Sophron console");
let Ok(builder) = UsbDeviceBuilder::new(&allocator, UsbVidPid(0x1209, 0x0001)).strings(&[strings]) else { return };
let Ok(builder) = builder.max_packet_size_0(64) else { return };
let Ok(mut device) = builder.device_class(USB_CLASS_CDC).build() else { return };
sys.unmask_irq(ids::IRQ_101);
loop {
    if let Received::Request(request) = sys.recv(ids::IRQ_101_BIT, true) {
        // Serve a request of the console task.
        continue;
    }
    let _ = device.poll(&mut [&mut serial]);
    sys.unmask_irq(ids::IRQ_101);
}
```

## `hs-sophron-rp2350-usb`

The crate is the driver of the USB controller of the RP2350 in device mode at full speed
(SPH-DRV-RPUSB-001). `Rp2350Bus<R: Registers>` implements the `UsbBus` trait of `usb-device`. The
controller is not a DWC2 core: each endpoint has a buffer of 64 bytes in the dual-port RAM of the
controller, and the processor and the controller hand each buffer over through its buffer control
register. The driver writes the length and the data PID before the AVAILABLE bit, because the
controller runs on its own clock.

The register access reaches one window of 128 KiB: the dual-port RAM at offset 0 and the registers
at offset 0x10000. The board declares the controller as `usbctrl` with this window. The caller
gives a `Config` with one field, `vbus_detect`. When it is false, the driver holds the VBUS detect
of the controller valid, so that the controller connects its pull-up.

The chip layer runs clk_usb at 48 MHz and clk_sys at 150 MHz when a task owns the controller
(SPH-CHIP-RP2350-011). The driver serves control, bulk and interrupt endpoints, and refuses an
isochronous endpoint.

The task `usb` of the RP2350 demonstration presents the TF card as a USB drive with this driver and
the mass storage class: `demos/rp2350/src/usb.rs`. It polls the controller again while packets flow,
so that a transfer of many packets does not wait for one interrupt for each packet.

## Related pages

- [Peripheral drivers](overview.md)
- [USB](../libraries/usb.md)
- [Demonstrations](../demos/demos.md)
