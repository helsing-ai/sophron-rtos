// @relation(SPH-BLD-042, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The list of DMA buffers of the kernel image: a fixed little-endian byte layout in the section
//! `.sophron.dma` (SPH-BLD-042).
//!
//! The build tool writes the list with [`encode_dma`]. The kernel reads it with [`dma_entry`] in a
//! constant, so that the build stops at a list that it cannot read.
//!
//! | Part | Size | Content |
//! | --- | --- | --- |
//! | Header | 8 | magic `u32` ([`DMA_MAGIC`]), version `u16` ([`DMA_VERSION`]), entry count `u16` |
//! | Entry | 24 each | bus master name `[u8; 16]`, printable ASCII padded with zero bytes, base `u32`, size `u32` |

/// The magic number at the start of the list: `SPHD` in ASCII, little-endian.
pub const DMA_MAGIC: u32 = 0x4448_5053;
/// The layout version of the list.
pub const DMA_VERSION: u16 = 1;
/// The header length in bytes.
pub const DMA_HEADER_LEN: usize = 8;
/// The entry length in bytes.
pub const DMA_ENTRY_LEN: usize = 24;
/// The length of the bus master name field in bytes.
pub const DMA_MASTER_LEN: usize = 16;

/// One DMA buffer of the list: the name of its bus master, its base and its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DmaEntry<'bytes> {
    /// The name of the bus master, without the padding.
    pub master: &'bytes [u8],
    /// The base address of the buffer.
    pub base: u32,
    /// The size of the buffer in bytes.
    pub size: u32,
}

/// A failure to encode the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmaEncodeError {
    /// The list holds more than `u16::MAX` entries.
    TooManyEntries,
    /// A bus master name is empty, longer than [`DMA_MASTER_LEN`] bytes, or not printable ASCII.
    BadMaster,
    /// The buffer is shorter than the list.
    BufferTooShort,
}

/// Gives the length of a list of `count` entries.
pub const fn dma_len(count: usize) -> usize {
    DMA_HEADER_LEN.saturating_add(count.saturating_mul(DMA_ENTRY_LEN))
}

/// Encodes the list of `(master, base, size)` entries into `buffer`, and gives its length.
///
/// # Errors
///
/// Gives an error for more than `u16::MAX` entries, a bus master name that the layout cannot hold,
/// or a buffer shorter than the list.
pub fn encode_dma(
    entries: &[(&str, u32, u32)],
    buffer: &mut [u8],
) -> Result<usize, DmaEncodeError> {
    let Ok(count) = u16::try_from(entries.len()) else {
        return Err(DmaEncodeError::TooManyEntries);
    };
    let length = dma_len(entries.len());
    let Some(out) = buffer.get_mut(..length) else {
        return Err(DmaEncodeError::BufferTooShort);
    };
    out.fill(0);
    let mut header = [0u8; DMA_HEADER_LEN];
    let [m0, m1, m2, m3, v0, v1, c0, c1] = &mut header;
    [*m0, *m1, *m2, *m3] = DMA_MAGIC.to_le_bytes();
    [*v0, *v1] = DMA_VERSION.to_le_bytes();
    [*c0, *c1] = count.to_le_bytes();
    let (head, body) = out.split_at_mut(DMA_HEADER_LEN);
    head.copy_from_slice(&header);
    for ((master, base, size), slot) in entries.iter().zip(body.chunks_exact_mut(DMA_ENTRY_LEN)) {
        if !valid_master(master.as_bytes()) {
            return Err(DmaEncodeError::BadMaster);
        }
        let (name, words) = slot.split_at_mut(DMA_MASTER_LEN);
        for (field, byte) in name.iter_mut().zip(master.as_bytes()) {
            *field = *byte;
        }
        let (base_field, size_field) = words.split_at_mut(4);
        base_field.copy_from_slice(&base.to_le_bytes());
        size_field.copy_from_slice(&size.to_le_bytes());
    }
    Ok(length)
}

/// Tells whether a name fits the field: 1 to [`DMA_MASTER_LEN`] bytes of printable ASCII.
const fn valid_master(name: &[u8]) -> bool {
    if name.is_empty() || name.len() > DMA_MASTER_LEN {
        return false;
    }
    let mut rest = name;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one byte of `rest`.
    while let [byte, tail @ ..] = rest {
        if !byte.is_ascii_graphic() {
            return false;
        }
        rest = tail;
    }
    true
}

/// Gives the bytes from `offset` on, or `None` when `offset` is past the end.
const fn after(bytes: &[u8], offset: usize) -> Option<&[u8]> {
    if offset > bytes.len() {
        return None;
    }
    let (_, rest) = bytes.split_at(offset);
    Some(rest)
}

/// Reads the `u16` at `offset`, or `None` outside the bytes.
const fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let Some([low, high, ..]) = after(bytes, offset) else {
        return None;
    };
    Some(u16::from_le_bytes([*low, *high]))
}

/// Reads the `u32` at `offset`, or `None` outside the bytes.
const fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let Some([b0, b1, b2, b3, ..]) = after(bytes, offset) else {
        return None;
    };
    Some(u32::from_le_bytes([*b0, *b1, *b2, *b3]))
}

/// Gives the entry count of a well-formed list: the magic, the version and a length that matches
/// the count. Gives `None` for each other byte array.
pub const fn dma_count(bytes: &[u8]) -> Option<usize> {
    let (Some(magic), Some(version), Some(count)) =
        (read_u32(bytes, 0), read_u16(bytes, 4), read_u16(bytes, 6))
    else {
        return None;
    };
    let count = usize_of(count);
    let header_ok = magic == DMA_MAGIC && version == DMA_VERSION;
    if !header_ok || bytes.len() != dma_len(count) {
        return None;
    }
    Some(count)
}

/// Widens a `u16` to a `usize`.
const fn usize_of(value: u16) -> usize {
    let [low, high] = value.to_le_bytes();
    usize::from_le_bytes({
        let mut bytes = [0u8; size_of::<usize>()];
        let [first, second, ..] = &mut bytes;
        *first = low;
        *second = high;
        bytes
    })
}

/// Gives entry `index` of a well-formed list, or `None` when the list is not well formed, the index
/// is not below the count, or the name of the entry is not valid.
pub const fn dma_entry(bytes: &[u8], index: usize) -> Option<DmaEntry<'_>> {
    let Some(count) = dma_count(bytes) else {
        return None;
    };
    if index >= count {
        return None;
    }
    let at = DMA_HEADER_LEN.saturating_add(index.saturating_mul(DMA_ENTRY_LEN));
    let Some(record) = after(bytes, at) else {
        return None;
    };
    if record.len() < DMA_ENTRY_LEN {
        return None;
    }
    let (name, words) = record.split_at(DMA_MASTER_LEN);
    let (Some(base), Some(size)) = (read_u32(words, 0), read_u32(words, 4)) else {
        return None;
    };
    let (master, padding) = name.split_at(name_length(name));
    if !valid_master(master) || !all_zero(padding) {
        return None;
    }
    Some(DmaEntry { master, base, size })
}

/// Gives the number of bytes before the first zero byte, or the length of the field.
const fn name_length(name: &[u8]) -> usize {
    let mut length = 0_usize;
    let mut rest = name;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one byte of `rest`.
    while let [byte, tail @ ..] = rest {
        if *byte == 0 {
            return length;
        }
        length = length.saturating_add(1);
        rest = tail;
    }
    length
}

/// Tells whether each byte is zero.
const fn all_zero(bytes: &[u8]) -> bool {
    let mut rest = bytes;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one byte of `rest`.
    while let [byte, tail @ ..] = rest {
        if *byte != 0 {
            return false;
        }
        rest = tail;
    }
    true
}

#[cfg(test)]
mod tests;
