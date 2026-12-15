// @relation(DEMO-HOST-005, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The JSON text of one attitude message, written into a fixed buffer without an allocator.

use crate::types::Attitude;
use core::fmt::Write;

/// The largest JSON text of one message.
pub const MAX_JSON: usize = 160;

/// The JSON schema of the attitude channel.
pub const ATTITUDE_SCHEMA: &[u8] = br#"{"type":"object","properties":{"sequence":{"type":"integer"},"time_us":{"type":"integer"},"w":{"type":"number"},"x":{"type":"number"},"y":{"type":"number"},"z":{"type":"number"}}}"#;

/// A writer into a fixed buffer.
struct Text<'buffer> {
    buffer: &'buffer mut [u8; MAX_JSON],
    len: usize,
}

impl Write for Text<'_> {
    fn write_str(&mut self, text: &str) -> core::fmt::Result {
        let end = self.len.checked_add(text.len()).ok_or(core::fmt::Error)?;
        let target = self.buffer.get_mut(self.len..end).ok_or(core::fmt::Error)?;
        target.copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// Writes one component in millionths as a decimal number.
fn component(text: &mut Text<'_>, millionths: i32) -> core::fmt::Result {
    let sign = if millionths < 0 { "-" } else { "" };
    let magnitude = millionths.unsigned_abs();
    write!(
        text,
        "{sign}{}.{:06}",
        magnitude / 1_000_000,
        magnitude % 1_000_000
    )
}

/// Writes the JSON text of `sample` into `buffer`, and gives its length.
///
/// # Errors
///
/// Gives an error when the text does not fit, which a sample of this type cannot cause.
pub fn attitude(sample: &Attitude, buffer: &mut [u8; MAX_JSON]) -> Result<usize, core::fmt::Error> {
    let mut text = Text { buffer, len: 0 };
    let [w, x, y, z] = sample.quaternion;
    write!(
        text,
        r#"{{"sequence":{},"time_us":{},"w":"#,
        sample.sequence, sample.time_us
    )?;
    component(&mut text, w)?;
    text.write_str(r#","x":"#)?;
    component(&mut text, x)?;
    text.write_str(r#","y":"#)?;
    component(&mut text, y)?;
    text.write_str(r#","z":"#)?;
    component(&mut text, z)?;
    text.write_str("}")?;
    Ok(text.len)
}

#[cfg(test)]
mod tests;
