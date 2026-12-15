// @relation(SPH-PORT-030, SPH-DRV-DWC2-001, SPH-DRV-USB-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the Synopsys DWC2 USB OTG core in device mode at full speed (SPH-DRV-DWC2-001), behind the
//! `UsbBus` trait of `usb-device`.
//!
//! The driver is a QM crate.
//!
//! # Use
//!
//! Many chip families use the same core, so the driver holds no detail of one family. A [`Config`]
//! that the caller gives holds the size of the FIFO RAM, the number of endpoints, the USB turnaround
//! time and the VBUS sensing of the board.
//!
//! - Implement [`Registers`] for the registers of the core. A task gives the peripheral handle that its
//!   start code creates. The host tests give a model of the core.
//! - Create a [`Dwc2Bus`] with the registers and the [`Config`]. It makes no access before
//!   `UsbBus::enable`.
//! - Give the bus to a `usb-device` `UsbBusAllocator`, and build the classes and the device on it.
//!
//! The core runs in slave mode. The driver moves each packet through the FIFO windows, and uses no DMA.
//! The stack of a task image has no reachable panic (SPH-DRV-USB-002).
//!
//! # Features
//!
//! - `task`: implements [`Registers`] for the peripheral handle of the `hs-sophron-task-rt` crate
//!   (SPH-PORT-042).
//! - `model`: the access of a test to its model of the core while the bus holds it.
//!
//! # Example
//!
//! A bus on a model of a core whose registers all read zero. The driver makes no access before
//! `enable`, so it reports that the core has not started.
//!
//! ```rust
//! use hs_sophron_dwc2_usb::{Config, Dwc2Bus, Registers};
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
//! let config = Config {
//!     fifo_words: 1024,
//!     endpoints: 9,
//!     turnaround: 6,
//!     vbus_detect: false,
//! };
//! let bus = Dwc2Bus::new(Silent, config);
//! assert!(!bus.is_started());
//! let allocator = UsbBusAllocator::new(bus);
//! // The classes of `usb-device` take the allocator, as in the demonstration.
//! drop(allocator);
//! ```
//!
//! For a USB device on a board, see `demos/rp2350/src/usb.rs`, which uses the same `usb-device`
//! interface with the RP2350 controller.
//!
//! # Requirements
//!
//! SPH-PORT-030, SPH-DRV-DWC2-001 and SPH-DRV-USB-002.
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
mod endpoints;
pub mod registers;
#[cfg(feature = "task")]
mod task;

pub use bus::{Config, Dwc2Bus};
pub use registers::Registers;

/// Copies the bytes of `source` into `target`, as many as the shorter of the two holds. A byte copy
/// with `zip` holds no length check, so it holds no panic (SPH-DRV-USB-002).
pub(crate) fn copy_bytes(target: &mut [u8], source: &[u8]) {
    for (byte, value) in target.iter_mut().zip(source) {
        *byte = *value;
    }
}
