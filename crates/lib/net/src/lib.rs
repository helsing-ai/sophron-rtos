// @relation(SPH-LIB-NET-001, SPH-LIB-NET-002, SPH-LIB-NET-003, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Network frames for a Sophron task: the frame device trait that a MAC driver implements
//! (SPH-LIB-NET-001), a locally administered MAC address from the device ID (SPH-LIB-NET-003),
//! and, behind the `smoltcp` feature, the smoltcp `phy::Device` over each frame device
//! (SPH-LIB-NET-002).
//!
//! # Use
//!
//! A MAC driver implements [`FrameDevice`] with a receive part and a transmit part, which the owner
//! borrows at the same time. The driver depends on this crate only, not on a network stack. The
//! task that owns the MAC gives the driver to `SmoltcpDevice`, and the smoltcp interface polls
//! it. The crate holds no `unsafe` code, no allocator and no panic of its own.
//!
//! # Features
//!
//! - `smoltcp`: the smoltcp 0.14 device over each frame device (SPH-LIB-NET-002). smoltcp holds
//!   panic paths, so a Safety crate never enables this feature.
//!
//! # Example
//!
//! A MAC address from a device ID:
//!
//! ```rust
//! use hs_sophron_net::mac_address;
//! use hs_sophron_task::DeviceId;
//!
//! let id = DeviceId::new([0x0012_0034, 0x3456_7801, 0x4142_4344, 0], 96).expect("an ID");
//! let mac = mac_address(&id);
//! assert_eq!(mac[0] & 0b11, 0b10, "locally administered and unicast");
//! ```
//!
//! # Requirements
//!
//! SPH-LIB-NET-001, SPH-LIB-NET-002 and SPH-LIB-NET-003.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

mod address;
#[cfg(feature = "smoltcp")]
mod device;

pub use address::mac_address;
#[cfg(feature = "smoltcp")]
pub use device::SmoltcpDevice;
/// The smoltcp crate with the feature set of this crate, so that a task names one version and one
/// feature set (SPH-LIB-NET-002).
#[cfg(feature = "smoltcp")]
pub use smoltcp;

/// The largest Ethernet frame without the frame check sequence: 14 bytes of header and 1500 bytes
/// of payload.
pub const MAX_FRAME: usize = 1514;

/// The receive part of a frame device.
pub trait Receive {
    /// Tells whether the device holds a received frame.
    fn has_frame(&mut self) -> bool;

    /// Lends the next received frame to `f`, then gives its buffer back to the device. Gives `f`
    /// back, not called, when the device holds no received frame.
    fn receive<R, F: FnOnce(&[u8]) -> R>(&mut self, f: F) -> Result<R, F>;
}

/// The transmit part of a frame device.
pub trait Transmit {
    /// Tells whether the device has a free transmit buffer.
    fn can_send(&mut self) -> bool;

    /// Lends a free transmit buffer of `len` bytes to `f`, which writes the frame, then sends the
    /// frame. Gives `f` back, not called, when the device has no free buffer or `len` is larger
    /// than [`MAX_FRAME`].
    fn send<R, F: FnOnce(&mut [u8]) -> R>(&mut self, len: usize, f: F) -> Result<R, F>;
}

/// A device that receives and sends Ethernet frames, as two parts that the owner can borrow at the
/// same time (SPH-LIB-NET-001).
pub trait FrameDevice {
    /// The receive part.
    type Rx: Receive;
    /// The transmit part.
    type Tx: Transmit;

    /// Gives the receive part and the transmit part.
    fn parts(&mut self) -> (&mut Self::Rx, &mut Self::Tx);
}
