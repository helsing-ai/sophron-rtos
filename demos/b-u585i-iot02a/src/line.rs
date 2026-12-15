// @relation(DEMO-U5-IOT-001, DEMO-U5-IOT-008, DEMO-U5-IOT-009, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A console line under construction. The coding standard forbids `core::fmt`, so the line writes
//! each number itself. The bench reads the
//! lines (DEMO-U5-IOT-008, DEMO-U5-IOT-009), so their form is fixed: a value with two decimal places,
//! a counter in decimal, and an address in hexadecimal with a `0x` prefix.

/// The length of the longest line.
pub const LINE_BYTES: usize = 128;

/// A console line under construction. A line that would pass [`LINE_BYTES`] is cut there.
pub struct Line {
    bytes: [u8; LINE_BYTES],
    length: usize,
}

impl Line {
    /// Starts a line with `text`.
    pub fn new(text: &str) -> Line {
        let mut line = Line {
            bytes: [0; LINE_BYTES],
            length: 0,
        };
        line.text(text);
        line
    }

    /// Adds one byte.
    pub fn byte(&mut self, byte: u8) -> &mut Line {
        if let Some(slot) = self.bytes.get_mut(self.length) {
            *slot = byte;
            self.length = self.length.saturating_add(1);
        }
        self
    }

    /// Adds `text`.
    pub fn text(&mut self, text: &str) -> &mut Line {
        for byte in text.bytes() {
            self.byte(byte);
        }
        self
    }

    /// Adds `value` in decimal.
    pub fn decimal(&mut self, value: u32) -> &mut Line {
        let mut digits = [0_u8; 10];
        let mut count = 0_usize;
        let mut rest = value;
        for slot in digits.iter_mut() {
            *slot = digit(rest % 10);
            count = count.saturating_add(1);
            rest /= 10;
            if rest == 0 {
                break;
            }
        }
        for index in (0..count).rev() {
            if let Some(byte) = digits.get(index) {
                self.byte(*byte);
            }
        }
        self
    }

    /// Adds `value` with two decimal places, rounded to the nearest hundredth, with a sign when it is
    /// negative. A value that is not finite, or whose magnitude is at least 2^32 hundredths, gives
    /// `nan` or `big`, so that the bench refuses it.
    pub fn fixed(&mut self, value: f32) -> &mut Line {
        if !value.is_finite() {
            return self.text("nan");
        }
        // The rounding adds a half and cuts, on the magnitude: `core` has no `f64::round`.
        let scaled = f64::from(value) * 100.0;
        let magnitude = scaled.abs() + 0.5;
        if magnitude >= 4_294_967_296.0 {
            return self.text("big");
        }
        let whole = magnitude as u64;
        if scaled < 0.0 && whole != 0 {
            self.byte(b'-');
        }
        let units = u32::try_from(whole / 100).unwrap_or(u32::MAX);
        let cents = u32::try_from(whole % 100).unwrap_or(0);
        self.decimal(units).byte(b'.');
        self.byte(digit(cents / 10)).byte(digit(cents % 10))
    }

    /// Adds `value` as two hexadecimal digits with a `0x` prefix.
    pub fn hex_byte(&mut self, value: u8) -> &mut Line {
        self.text("0x");
        self.byte(hex_digit(value >> 4))
            .byte(hex_digit(value & 0xF))
    }

    /// Adds `value` as four hexadecimal digits with a `0x` prefix.
    pub fn hex_word(&mut self, value: u16) -> &mut Line {
        self.text("0x");
        for byte in value.to_be_bytes() {
            self.byte(hex_digit(byte >> 4)).byte(hex_digit(byte & 0xF));
        }
        self
    }

    /// Adds the line end, and gives the bytes of the line.
    pub fn end(&mut self) -> &[u8] {
        self.byte(b'\n');
        self.bytes.get(..self.length).unwrap_or(&[])
    }
}

/// Gives the decimal digit of a value from 0 to 9.
fn digit(value: u32) -> u8 {
    b'0'.saturating_add(u8::try_from(value % 10).unwrap_or(0))
}

/// Gives the hexadecimal digit of the low four bits of `value`.
fn hex_digit(value: u8) -> u8 {
    let nibble = value & 0xF;
    if nibble < 10 {
        return b'0'.saturating_add(nibble);
    }
    b'a'.saturating_add(nibble.saturating_sub(10))
}

#[cfg(test)]
mod tests;
