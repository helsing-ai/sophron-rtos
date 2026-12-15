// @relation(SPH-DBG-040, SPH-DBG-042, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The framing of the gdb remote serial protocol: `$payload#checksum`, the acknowledgement bytes
//! and the interrupt byte.

/// The interrupt byte that a debugger sends to stop a running target.
pub const INTERRUPT: u8 = 0x03;

/// One unit that a peer sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unit {
    /// A packet payload, without the frame.
    Packet(Vec<u8>),
    /// The interrupt byte.
    Interrupt,
}

/// Gives the checksum of a payload: the sum of its bytes, modulo 256.
pub fn checksum(payload: &[u8]) -> u8 {
    payload
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_add(*byte))
}

/// Gives the framed packet of a payload.
pub fn frame(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 4);
    out.push(b'$');
    out.extend_from_slice(payload);
    out.extend_from_slice(format!("#{:02x}", checksum(payload)).as_bytes());
    out
}

/// Collects the bytes of a peer and gives each complete unit. It drops acknowledgement bytes,
/// because the proxy acknowledges each packet itself.
#[derive(Debug, Default)]
pub struct Reader {
    buffer: Vec<u8>,
}

impl Reader {
    /// Adds received bytes.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// Gives the next complete unit, or `None` when the bytes hold no complete unit.
    pub fn next_unit(&mut self) -> Option<Unit> {
        loop {
            let first = *self.buffer.first()?;
            if first == INTERRUPT {
                self.buffer.remove(0);
                return Some(Unit::Interrupt);
            }
            if first == b'$' {
                return self.take_packet();
            }
            self.buffer.remove(0);
        }
    }

    fn take_packet(&mut self) -> Option<Unit> {
        let end = self.buffer.iter().position(|byte| *byte == b'#')?;
        if self.buffer.len() < end + 3 {
            return None;
        }
        let payload = self.buffer.get(1..end)?.to_vec();
        self.buffer.drain(..end + 3);
        Some(Unit::Packet(payload))
    }
}

/// Gives the lowercase hex text of bytes.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Gives the bytes of hex text, or `None` for text that is not hex.
pub fn unhex(text: &[u8]) -> Option<Vec<u8>> {
    text.chunks(2)
        .map(|pair| {
            let digits = std::str::from_utf8(pair).ok()?;
            u8::from_str_radix(digits, 16).ok()
        })
        .collect()
}
