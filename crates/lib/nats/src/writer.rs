// @relation(SPH-LIB-MSG-004, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Writes protocol commands into a caller buffer.

/// Appends bytes to a caller buffer. A write past the end sets the overflow flag and writes
/// nothing more.
pub struct Out<'buffer> {
    buffer: &'buffer mut [u8],
    len: usize,
    overflow: bool,
}

impl<'buffer> Out<'buffer> {
    /// Starts after the bytes that the buffer already holds.
    pub fn new(buffer: &'buffer mut [u8], len: usize) -> Out<'buffer> {
        Out {
            buffer,
            len,
            overflow: false,
        }
    }

    /// Appends bytes.
    pub fn bytes(&mut self, data: &[u8]) {
        let end = self.len.saturating_add(data.len());
        let Some(target) = self.buffer.get_mut(self.len..end) else {
            self.overflow = true;
            return;
        };
        target.copy_from_slice(data);
        self.len = end;
    }

    /// Appends a decimal number.
    pub fn number(&mut self, mut value: usize) {
        let mut digits = [0u8; 20];
        let mut count = 0;
        loop {
            let digit = u8::try_from(value % 10).unwrap_or(0);
            if let Some(slot) = digits.get_mut(count) {
                *slot = b'0' + digit;
            }
            count += 1;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        for index in (0..count).rev() {
            let Some(digit) = digits.get(index) else {
                continue;
            };
            self.bytes(&[*digit]);
        }
    }

    /// Gives the new length, or `None` when the buffer overflowed.
    pub fn finish(self) -> Option<usize> {
        if self.overflow {
            return None;
        }
        Some(self.len)
    }
}
