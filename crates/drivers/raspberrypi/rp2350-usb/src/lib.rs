// @relation(SPH-PORT-030, SPH-DRV-RPUSB-001, SPH-DRV-USB-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the USB controller of the RP2350 in device mode at full speed (SPH-DRV-RPUSB-001),
//! behind the `UsbBus` trait of `usb-device`.
//!
//! The driver is a QM crate.
//!
//! # Use
//!
//! The controller is not a DWC2 core. It moves each packet through a buffer in its dual-port RAM,
//! and the processor and the controller hand each buffer over through its buffer control register
//! (RP2350 datasheet, section 12.7).
//!
//! - Implement [`Registers`] for the window of 128 KiB of the controller: the dual-port RAM at
//!   offset 0 and the registers at offset 0x10000. A task gives the peripheral handle that its
//!   start code creates. The host tests give a model of the controller.
//! - Create an [`Rp2350Bus`] with the registers and the [`Config`] of the board. It makes no
//!   access before `UsbBus::enable`.
//! - Give the bus to a `usb-device` `UsbBusAllocator`, and build the classes and the device on it.
//!
//! The chip layer releases the controller from reset and runs clk_usb at 48 MHz, with clk_sys at
//! least 10 % faster (RP2350 datasheet, erratum RP2350-E12). The stack of a task image has no
//! reachable panic (SPH-DRV-USB-002).
//!
//! # Features
//!
//! - `task`: implements [`Registers`] for the peripheral handle of the `hs-sophron-task-rt` crate
//!   (SPH-PORT-042).
//! - `model`: the access of a test to its model of the controller while the bus holds it.
//!
//! # Example
//!
//! A bus on a model whose words all read zero. The driver makes no access before `enable`.
//!
//! ```rust
//! use hs_sophron_rp2350_usb::{Config, Registers, Rp2350Bus};
//! use usb_device::bus::UsbBusAllocator;
//!
//! struct Silent;
//!
//! impl Registers for Silent {
//!     fn read(&mut self, _offset: u32) -> u32 {
//!         0
//!     }
//!     fn write(&mut self, _offset: u32, _value: u32) {}
//! }
//!
//! let bus = Rp2350Bus::new(Silent, Config { vbus_detect: false });
//! let allocator = UsbBusAllocator::new(bus);
//! // The classes of `usb-device` take the allocator, as in the demonstration.
//! drop(allocator);
//! ```
//!
//! For the driver with a mass storage class on a board, see `demos/rp2350/src/usb.rs`.
//!
//! # Requirements
//!
//! SPH-PORT-030, SPH-DRV-RPUSB-001 and SPH-DRV-USB-002.
#![cfg_attr(not(test), no_std)]
#![deny(unsafe_code)]
// HA-NO-PANIC: the stack of a task image has no reachable panic (SPH-DRV-USB-002).
#![deny(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic
)]

mod bus;
pub mod registers;
#[cfg(feature = "task")]
mod task;

pub use bus::{Config, Rp2350Bus};
pub use registers::Registers;

/// Copies the bytes of `source` into `target`, as many as the shorter of the two holds. A byte copy
/// with `zip` holds no length check, so it holds no panic (SPH-DRV-USB-002).
pub(crate) fn copy_bytes(target: &mut [u8], source: &[u8]) {
    for (byte, value) in target.iter_mut().zip(source) {
        *byte = *value;
    }
}
