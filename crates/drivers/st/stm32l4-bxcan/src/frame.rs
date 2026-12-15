// @relation(SPH-DRV-STM32L4-010, SPH-DRV-STM32L4-014, SPH-DRV-STM32L4-015, SPH-DRV-STM32L4-017, SPH-DRV-STM32L4-023, scope=file, role=Implements)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The data frames of the driver, and their encoding in the mailbox and filter registers.
//!
//! CAN_TIxR, CAN_RIxR and a 32-bit filter register hold a 29-bit identifier in bits 31:3, IDE in
//! bit 2 and RTR in bit 1 (RM0394 Rev 5, pages 1529 and 1531, and figure 491 on page 1510).
//! CAN_TDTxR and CAN_RDTxR hold the DLC in bits 3:0, and the TIME field in bits 31:16, which the
//! driver does not use (ES0318 Rev 11, section 2.21.1). CAN_TDLxR and CAN_RDLxR hold data bytes 0
//! to 3, and CAN_TDHxR and CAN_RDHxR hold data bytes 4 to 7, byte 0 in bits 7:0.

use crate::regs::{DLC_MASK, ID_IDE, ID_RTR, ID_SHIFT};

/// The highest 29-bit identifier.
pub const MAX_ID: u32 = 0x1FFF_FFFF;
/// The most data bytes of a classic CAN data frame.
pub const MAX_DATA: usize = 8;

/// A classic CAN data frame with a 29-bit identifier and 0 to 8 data bytes. Each byte after the
/// length holds zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    id: u32,
    length: u8,
    data: [u8; MAX_DATA],
}

impl Frame {
    /// Gives a frame, or `None` when `id` is above [`MAX_ID`] or `data` holds more than
    /// [`MAX_DATA`] bytes (SPH-DRV-STM32L4-017).
    pub fn new(id: u32, data: &[u8]) -> Option<Frame> {
        if id > MAX_ID {
            return None;
        }
        if data.len() > MAX_DATA {
            return None;
        }
        let Ok(length) = u8::try_from(data.len()) else {
            return None;
        };
        let mut bytes = [0; MAX_DATA];
        for (slot, byte) in bytes.iter_mut().zip(data) {
            *slot = *byte;
        }
        Some(Frame {
            id,
            length,
            data: bytes,
        })
    }

    /// Gives the 29-bit identifier.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// Gives the data bytes.
    pub fn data(&self) -> &[u8] {
        self.data.get(..usize::from(self.length)).unwrap_or(&[])
    }

    /// Gives each of the eight data bytes; the bytes after the length hold zero.
    pub fn bytes(&self) -> &[u8; MAX_DATA] {
        &self.data
    }

    /// Gives CAN_TIxR of the frame with TXRQ at 0: the identifier, IDE = 1 and RTR = 0.
    pub(crate) fn identifier_word(&self) -> u32 {
        (self.id << ID_SHIFT) | ID_IDE
    }

    /// Gives CAN_TDTxR of the frame: the DLC, with TGT and TIME at 0.
    pub(crate) fn length_word(&self) -> u32 {
        u32::from(self.length)
    }

    /// Gives CAN_TDLxR and CAN_TDHxR of the frame.
    pub(crate) fn data_words(&self) -> (u32, u32) {
        let [b0, b1, b2, b3, b4, b5, b6, b7] = self.data;
        (
            u32::from_le_bytes([b0, b1, b2, b3]),
            u32::from_le_bytes([b4, b5, b6, b7]),
        )
    }

    /// Gives the frame of the receive mailbox registers CAN_RIxR, CAN_RDTxR, CAN_RDLxR and
    /// CAN_RDHxR, or `None` for a standard frame or a remote frame (SPH-DRV-STM32L4-015). The
    /// length is the DLC, at most 8, and each byte after it is zero (SPH-DRV-STM32L4-014). The TIME
    /// field is not read (SPH-DRV-STM32L4-023).
    pub(crate) fn from_mailbox(identifier: u32, length: u32, low: u32, high: u32) -> Option<Frame> {
        let extended = identifier & ID_IDE != 0;
        let remote = identifier & ID_RTR != 0;
        if remote || !extended {
            return None;
        }
        let count = (length & DLC_MASK).min(8);
        let Ok(length) = u8::try_from(count) else {
            return None;
        };
        let (first, second) = (low.to_le_bytes(), high.to_le_bytes());
        let mut data = [0; MAX_DATA];
        let received = first.iter().chain(second.iter());
        for (slot, byte) in data.iter_mut().zip(received).take(usize::from(length)) {
            *slot = *byte;
        }
        Some(Frame {
            id: identifier >> ID_SHIFT,
            length,
            data,
        })
    }
}

/// The receive filter: one filter bank in 32-bit identifier mask mode, assigned to receive FIFO 0
/// (SPH-DRV-STM32L4-010).
///
/// An extended data frame passes when the bits of its identifier under `mask` equal those of `id`.
/// The filter always requires IDE = 1 and RTR = 0, so the hardware discards each standard frame and
/// each remote frame. A mask of zero passes each extended data frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filter {
    /// The identifier that the frame must match.
    pub id: u32,
    /// The bits of the identifier that must match; a bit at 0 is not compared.
    pub mask: u32,
}

impl Filter {
    /// The filter that passes each extended data frame.
    pub const ALL: Filter = Filter { id: 0, mask: 0 };

    /// Gives CAN_F0R1 and CAN_F0R2 of the filter, or `None` when the identifier or the mask has a
    /// bit set above bit 28 (SPH-DRV-STM32L4-003).
    pub fn registers(self) -> Option<(u32, u32)> {
        if self.id > MAX_ID || self.mask > MAX_ID {
            return None;
        }
        let identifier = (self.id << ID_SHIFT) | ID_IDE;
        let mask = (self.mask << ID_SHIFT) | ID_IDE | ID_RTR;
        Some((identifier, mask))
    }
}

#[cfg(test)]
mod tests;
