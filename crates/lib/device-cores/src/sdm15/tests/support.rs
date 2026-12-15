// @relation(SPH-LIB-DEV-082, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The helpers of the unit tests. They build frames with their own sum, so that a test does not
//! rely on the code that it checks.

use crate::sdm15::Decoder;

/// The bytes of a frame on the wire: the header, the command, the length, the payload and the low
/// byte of the sum of each earlier byte.
pub fn wire(command: u8, payload: &[u8]) -> Vec<u8> {
    let mut bytes = vec![
        0xAA,
        0x55,
        command,
        u8::try_from(payload.len()).expect("fits"),
    ];
    bytes.extend_from_slice(payload);
    let sum = bytes.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    bytes.push(sum);
    bytes
}

/// The scan frame of the manual, section 3.1: 1682 mm, intensity 171, disturb 13.
pub fn manual_scan_frame() -> Vec<u8> {
    wire(0x60, &[0x92, 0x06, 0xAB, 0x0D])
}

/// Feeds the bytes to the decoder, and gives each frame as its command and payload.
pub fn feed(decoder: &mut Decoder, bytes: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut frames = Vec::new();
    for byte in bytes {
        if let Some(frame) = decoder.push(*byte) {
            frames.push((frame.command, frame.payload.to_vec()));
        }
    }
    frames
}

/// A pseudo-random generator (xorshift64*), so that each run gives the same bytes.
pub struct Rng(u64);

impl Rng {
    /// A generator with this seed.
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// The next 64 bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// The next byte.
    pub fn next_byte(&mut self) -> u8 {
        u8::try_from(self.next_u64() >> 56).expect("a byte")
    }

    /// A number below `limit`.
    pub fn below(&mut self, limit: usize) -> usize {
        usize::try_from(self.next_u64() % u64::try_from(limit).expect("fits")).expect("fits")
    }
}
