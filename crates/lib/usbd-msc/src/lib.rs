// @relation(SPH-LIB-MSC-001, SPH-LIB-MSC-012, SPH-LIB-MSC-013, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! USB mass storage class for `usb-device`: one logical unit with the SCSI transparent command set over
//! the Bulk-Only Transport (SPH-LIB-MSC-001).
//!
//! # Use
//!
//! Use the crate to show a medium to a USB host as a removable disk. The class has two layers.
//!
//! - [`Transport`] is the protocol. It takes the bytes of each bulk OUT packet with
//!   [`Transport::take_out`], and gives the bytes of each bulk IN packet with [`Transport::next_in`].
//!   It asks its caller for each block of a read or a write with a [`BlockRequest`]
//!   (SPH-LIB-MSC-012). It touches no endpoint and no medium, so a host test drives it with byte
//!   arrays.
//! - [`MscClass`] moves packets between the bulk endpoints of `usb-device` and the transport.
//!
//! The task that owns the class answers each [`BlockRequest`] from its medium, in the same activation
//! or after a block driver task replies. The USB core answers the host with NAK in the meantime. The
//! crate does not allocate and has no panic site (SPH-LIB-MSC-013).
//!
//! # Example
//!
//! Drive the transport as a host does. The host sends a READ CAPACITY(10) command block wrapper. The
//! transport gives the capacity of the unit, then the command status wrapper.
//!
//! ```rust
//! use hs_sophron_usbd_msc::{BLOCK, CSW_LEN, InPacket, Transport};
//!
//! let mut transport = Transport::new(64, *b"HELSING ", *b"SOPHRON CARD    ");
//!
//! // A command block wrapper: signature, tag, data length, direction IN, length of the command.
//! let mut cbw = [0u8; 31];
//! cbw[0..4].copy_from_slice(&0x4342_5355u32.to_le_bytes());
//! cbw[4..8].copy_from_slice(&1u32.to_le_bytes());
//! cbw[8..12].copy_from_slice(&8u32.to_le_bytes());
//! cbw[12] = 0x80;
//! cbw[14] = 10;
//! cbw[15] = 0x25;
//! assert!(transport.take_out(&cbw));
//!
//! let mut packet = [0u8; 64];
//! // The data stage: the last block address and the block size, both big-endian.
//! assert_eq!(transport.next_in(&mut packet), Some(InPacket::Data(8)));
//! assert_eq!(packet[0..4], 63u32.to_be_bytes());
//! assert_eq!(packet[4..8], u32::try_from(BLOCK).unwrap_or(0).to_be_bytes());
//! // The status stage: the wrapper and a status of zero.
//! assert_eq!(transport.next_in(&mut packet), Some(InPacket::Data(CSW_LEN)));
//! assert_eq!(packet[12], 0);
//! ```
//!
//! # Requirements
//!
//! SPH-LIB-MSC-001, SPH-LIB-MSC-012 and SPH-LIB-MSC-013.
#![cfg_attr(not(test), no_std)]

mod class;
mod scsi;
mod transport;

pub use class::{MscClass, USB_CLASS_MSC};
pub use transport::{BlockRequest, CSW_LEN, InPacket, Transport};

/// The size of a block of the medium.
pub const BLOCK: usize = 512;

/// Copies the bytes of `source` into `target`, as many as the shorter of the two holds. A byte copy
/// with `zip` holds no length check, so it holds no panic (SPH-LIB-MSC-013); `copy_from_slice`
/// panics on a length mismatch that the compiler cannot rule out.
pub(crate) fn copy_bytes(target: &mut [u8], source: &[u8]) {
    for (byte, value) in target.iter_mut().zip(source) {
        *byte = *value;
    }
}
