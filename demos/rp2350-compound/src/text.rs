// @relation(DEMO-RP2350-008, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A line of text with decimal numbers, with no allocation, and its transfer as chunks into a text
//! ring. The tasks of core 1 include this file.

use super::chunk::{CHUNK_BYTES, pack};
use hs_sophron_cell::RingWriter;

/// The longest line.
const LINE_BYTES: usize = 96;

/// One line of text.
pub struct Line {
    bytes: [u8; LINE_BYTES],
    length: usize,
}

impl Line {
    /// Gives a line that starts with `text`.
    pub fn new(text: &[u8]) -> Line {
        let mut line = Line {
            bytes: [0; LINE_BYTES],
            length: 0,
        };
        line.text(text);
        line
    }

    /// Adds `text`; the bytes past the end of the line are dropped.
    pub fn text(&mut self, text: &[u8]) {
        for byte in text {
            let Some(slot) = self.bytes.get_mut(self.length) else {
                return;
            };
            *slot = *byte;
            self.length = self.length.saturating_add(1);
        }
    }

    /// Adds `value` in decimal.
    pub fn decimal(&mut self, value: u32) {
        let mut power: u32 = 1_000_000_000;
        // Pass over the leading zeros; the last digit is written for each value.
        while power > 1 && value < power {
            power = power.checked_div(10).unwrap_or(0);
        }
        while power > 0 {
            let digit = value
                .checked_div(power)
                .unwrap_or(0)
                .checked_rem(10)
                .unwrap_or(0);
            self.text(&[b'0'.saturating_add(u8::try_from(digit).unwrap_or(0))]);
            power = power.checked_div(10).unwrap_or(0);
        }
    }

    /// Pushes the line, with a new line, as chunks into a ring of chunks.
    pub fn send<R: ChunkRing>(&mut self, ring: &mut R) {
        self.text(b"\r\n");
        self.send_raw(ring);
    }

    /// Pushes the text as chunks into a ring of chunks, with no new line.
    pub fn send_raw<R: ChunkRing>(&self, ring: &mut R) {
        let bytes = self.bytes.get(..self.length).unwrap_or(&[]);
        for part in bytes.chunks(CHUNK_BYTES) {
            let (words, _) = pack(part);
            ring.push_chunk(&words);
        }
    }
}

/// A ring that holds chunks of text: a ring of chunks, or the output ring of the shell, where a chunk is
/// a record of kind [`KIND_TEXT`].
pub trait ChunkRing {
    /// Pushes one chunk.
    fn push_chunk(&mut self, words: &[u32; 4]);
}

/// The kind of a record of the output ring of the shell that holds a chunk of text.
pub const KIND_TEXT: u32 = 1;
/// The kind of a record of the output ring of the shell that holds a command record.
pub const KIND_COMMAND: u32 = 2;

impl<const SLOTS: usize> ChunkRing for RingWriter<'static, [u32; 4], 4, SLOTS> {
    fn push_chunk(&mut self, words: &[u32; 4]) {
        self.push(words);
    }
}

impl<const SLOTS: usize> ChunkRing for RingWriter<'static, [u32; 5], 5, SLOTS> {
    fn push_chunk(&mut self, words: &[u32; 4]) {
        let [count, a, b, c] = *words;
        self.push(&[KIND_TEXT, count, a, b, c]);
    }
}
