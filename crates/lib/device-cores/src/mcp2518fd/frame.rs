// @relation(SPH-LIB-DEV-030, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! CAN identifiers and frames, the data length code, and the message objects of the MCP2518FD.
//!
//! The crate defines its own frame: the `embedded-can` frame has no CAN FD format. A transmit
//! object and a receive object without a time stamp share one layout of words 0 and 1 (tables 3-5
//! and 3-6, p. 66 and 67): word 0 holds the identifier, word 1 the flags and the data length code,
//! and the data bytes follow, low byte first in each word.

use super::regs::{
    OBJ_BRS, OBJ_DLC_MASK, OBJ_EID_MASK, OBJ_EID_SHIFT, OBJ_FDF, OBJ_IDE, OBJ_RTR, OBJ_SID_MASK,
};

/// The largest standard identifier.
pub const MAX_STANDARD_ID: u32 = 0x7FF;
/// The largest extended identifier.
pub const MAX_EXTENDED_ID: u32 = 0x1FFF_FFFF;
/// The most data bytes of a frame.
pub const MAX_DATA: usize = 64;
/// The most data bytes of a classic frame.
pub const MAX_CLASSIC_DATA: usize = 8;
/// The data length of each data length code of CAN FD.
pub const FD_LENGTHS: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 16, 20, 24, 32, 48, 64];
/// The bytes of the two header words of a message object.
pub const HEADER_BYTES: usize = 8;
/// The bytes of the largest message object: the header and 64 data bytes.
pub const MAX_OBJECT_BYTES: usize = HEADER_BYTES + MAX_DATA;

/// The bits of an extended identifier that go into the SID field of word 0.
const EXTENDED_SID_SHIFT: u32 = 18;

/// An identifier of 11 or 29 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Id {
    raw: u32,
    extended: bool,
}

impl Id {
    /// Gives a standard identifier, or `None` above 0x7FF.
    pub fn standard(raw: u32) -> Option<Id> {
        if raw > MAX_STANDARD_ID {
            return None;
        }
        Some(Id {
            raw,
            extended: false,
        })
    }

    /// Gives an extended identifier, or `None` above 0x1FFF_FFFF.
    pub fn extended(raw: u32) -> Option<Id> {
        if raw > MAX_EXTENDED_ID {
            return None;
        }
        Some(Id {
            raw,
            extended: true,
        })
    }

    /// Gives the value of the identifier.
    pub fn raw(self) -> u32 {
        self.raw
    }

    /// Tells whether the identifier has 29 bits.
    pub fn is_extended(self) -> bool {
        self.extended
    }

    /// Gives word 0 of a message object. An extended identifier puts its bits 28:18 in SID and its
    /// bits 17:0 in EID.
    fn object_word(self) -> u32 {
        if self.extended {
            let sid = (self.raw >> EXTENDED_SID_SHIFT) & OBJ_SID_MASK;
            let eid = self.raw & OBJ_EID_MASK;
            return (eid << OBJ_EID_SHIFT) | sid;
        }
        self.raw & OBJ_SID_MASK
    }

    /// Gives the identifier of word 0 of a message object.
    fn of_object_word(word: u32, extended: bool) -> Id {
        let sid = word & OBJ_SID_MASK;
        if extended {
            let eid = (word >> OBJ_EID_SHIFT) & OBJ_EID_MASK;
            return Id {
                raw: (sid << EXTENDED_SID_SHIFT) | eid,
                extended: true,
            };
        }
        Id {
            raw: sid,
            extended: false,
        }
    }
}

/// The format of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// A classic data frame of 0 to 8 bytes.
    Classic,
    /// A classic remote frame. It carries no data.
    Remote,
    /// A CAN FD frame, with bit rate switching in the data phase when `switched` is true.
    Fd {
        /// The data phase uses the data bit timing.
        switched: bool,
    },
}

/// A CAN frame. Each byte after the length holds zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    id: Id,
    format: Format,
    length: u8,
    data: [u8; MAX_DATA],
}

impl Frame {
    /// Gives a classic data frame, or `None` for more than 8 bytes.
    pub fn classic(id: Id, data: &[u8]) -> Option<Frame> {
        if data.len() > MAX_CLASSIC_DATA {
            return None;
        }
        Frame::with(id, Format::Classic, data)
    }

    /// Gives a classic remote frame that requests `length` bytes, or `None` above 8.
    pub fn remote(id: Id, length: u8) -> Option<Frame> {
        if usize::from(length) > MAX_CLASSIC_DATA {
            return None;
        }
        Some(Frame {
            id,
            format: Format::Remote,
            length,
            data: [0; MAX_DATA],
        })
    }

    /// Gives a CAN FD frame, or `None` for a length that no data length code holds.
    pub fn fd(id: Id, switched: bool, data: &[u8]) -> Option<Frame> {
        Frame::with(id, Format::Fd { switched }, data)
    }

    fn with(id: Id, format: Format, data: &[u8]) -> Option<Frame> {
        let length = u8::try_from(data.len()).ok()?;
        dlc_of(length)?;
        let mut frame = Frame {
            id,
            format,
            length,
            data: [0; MAX_DATA],
        };
        for (slot, byte) in frame.data.iter_mut().zip(data) {
            *slot = *byte;
        }
        Some(frame)
    }

    /// Gives the identifier.
    pub fn id(&self) -> Id {
        self.id
    }

    /// Gives the format.
    pub fn format(&self) -> Format {
        self.format
    }

    /// Tells whether the frame is a CAN FD frame.
    pub fn is_fd(&self) -> bool {
        matches!(self.format, Format::Fd { .. })
    }

    /// Gives the data length. For a remote frame it is the length that the frame requests.
    pub fn len(&self) -> usize {
        usize::from(self.length)
    }

    /// Tells whether the data length is zero.
    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// Gives the data bytes. The bytes of a remote frame hold zero.
    pub fn data(&self) -> &[u8] {
        self.data.get(..self.len()).unwrap_or(&[])
    }

    /// Gives the data length code of the frame.
    pub fn dlc(&self) -> u8 {
        dlc_of(self.length).unwrap_or(0)
    }
}

/// Gives the data length code of a length, or `None` for a length that CAN FD cannot hold.
pub fn dlc_of(length: u8) -> Option<u8> {
    let index = FD_LENGTHS
        .iter()
        .position(|candidate| *candidate == length)?;
    u8::try_from(index).ok()
}

/// Gives the data length of a data length code: the table of CAN FD for a CAN FD frame, and at
/// most 8 for a classic frame. Bits of `dlc` above bit 3 are ignored.
pub fn length_of(dlc: u8, fd: bool) -> u8 {
    let length = FD_LENGTHS
        .get(usize::from(dlc & 0x0F))
        .copied()
        .unwrap_or(0);
    if fd {
        return length;
    }
    length.min(8)
}

/// Gives `length` rounded up to whole words of 4 bytes.
pub fn word_bytes(length: usize) -> usize {
    length.div_ceil(4).saturating_mul(4)
}

/// Writes the transmit object of `frame` into `out`, and gives the number of bytes to write to the
/// RAM: the header and the data rounded up to whole words. The bytes after the data hold zero.
pub fn encode_object(frame: &Frame, out: &mut [u8; MAX_OBJECT_BYTES]) -> usize {
    *out = [0; MAX_OBJECT_BYTES];
    let mut flags = u32::from(frame.dlc()) & OBJ_DLC_MASK;
    if frame.id.extended {
        flags |= OBJ_IDE;
    }
    match frame.format {
        Format::Classic => {}
        Format::Remote => flags |= OBJ_RTR,
        Format::Fd { switched } => {
            flags |= OBJ_FDF;
            if switched {
                flags |= OBJ_BRS;
            }
        }
    }
    let (header, body) = out.split_at_mut(HEADER_BYTES);
    let (word0, word1) = header.split_at_mut(4);
    word0.copy_from_slice(&frame.id.object_word().to_le_bytes());
    word1.copy_from_slice(&flags.to_le_bytes());
    let data = frame.data();
    for (slot, byte) in body.iter_mut().zip(data) {
        *slot = *byte;
    }
    if let Format::Remote = frame.format {
        return HEADER_BYTES;
    }
    HEADER_BYTES.saturating_add(word_bytes(data.len()))
}

/// Gives the frame of a receive object without a time stamp: its header and the data bytes that
/// the RAM holds for it. Gives `None` when the data length code asks for more bytes than `data`
/// holds: the FIFO payload was shorter than the frame, and the controller kept only a part.
pub fn decode_object(header: &[u8; HEADER_BYTES], data: &[u8]) -> Option<Frame> {
    let [a, b, c, d, e, f, g, h] = *header;
    let word0 = u32::from_le_bytes([a, b, c, d]);
    let word1 = u32::from_le_bytes([e, f, g, h]);
    let id = Id::of_object_word(word0, word1 & OBJ_IDE != 0);
    let fd = word1 & OBJ_FDF != 0;
    let dlc = u8::try_from(word1 & OBJ_DLC_MASK).unwrap_or(0);
    let length = length_of(dlc, fd);
    let format = if fd {
        Format::Fd {
            switched: word1 & OBJ_BRS != 0,
        }
    } else if word1 & OBJ_RTR != 0 {
        return Some(Frame {
            id,
            format: Format::Remote,
            length,
            data: [0; MAX_DATA],
        });
    } else {
        Format::Classic
    };
    let bytes = data.get(..usize::from(length))?;
    Frame::with(id, format, bytes)
}
