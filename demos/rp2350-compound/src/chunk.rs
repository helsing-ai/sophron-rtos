// @relation(DEMO-RP2350-008, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A chunk of bytes in four words of a ring: word 0 holds the byte count, words 1 to 3 hold up to
//! 12 bytes, little-endian. The tasks of both cores include this file.

/// The largest number of bytes of one chunk.
pub const CHUNK_BYTES: usize = 12;

/// Gives the chunk of up to [`CHUNK_BYTES`] bytes of `bytes`, and the number of bytes it holds.
pub fn pack(bytes: &[u8]) -> ([u32; 4], usize) {
    let count = bytes.len().min(CHUNK_BYTES);
    let mut packed = [0u8; CHUNK_BYTES];
    for (slot, byte) in packed.iter_mut().zip(bytes.iter()) {
        *slot = *byte;
    }
    let mut words = [u32::try_from(count).unwrap_or(0), 0, 0, 0];
    for (word, four) in words.iter_mut().skip(1).zip(packed.chunks_exact(4)) {
        *word = u32::from_le_bytes([
            four.first().copied().unwrap_or(0),
            four.get(1).copied().unwrap_or(0),
            four.get(2).copied().unwrap_or(0),
            four.get(3).copied().unwrap_or(0),
        ]);
    }
    (words, count)
}

/// Gives the bytes of a chunk, and their number. A count above [`CHUNK_BYTES`] gives none: the
/// writer is on another core, so the reader checks the count.
pub fn unpack(words: &[u32; 4]) -> ([u8; CHUNK_BYTES], usize) {
    let mut bytes = [0u8; CHUNK_BYTES];
    let Ok(count) = usize::try_from(words[0]) else {
        return (bytes, 0);
    };
    if count > CHUNK_BYTES {
        return (bytes, 0);
    }
    for (four, word) in bytes.chunks_exact_mut(4).zip(words.iter().skip(1)) {
        four.copy_from_slice(&word.to_le_bytes());
    }
    (bytes, count)
}
