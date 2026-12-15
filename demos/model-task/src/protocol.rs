// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The requests between the plant task and the controller task. Each value is an `f64` in
//! little-endian order.

/// Runs one model step. The request holds the airspeed command, the airspeed, the height and the
/// mass; the reply holds the thrust fraction, the airspeed error and the integrator.
pub const OP_STEP: u16 = 1;
/// Makes the C code write through a wild pointer.
pub const OP_DEFECT_WILD_WRITE: u16 = 2;
/// Makes the C code loop for ever.
pub const OP_DEFECT_ENDLESS_LOOP: u16 = 3;

/// The reply code of a step.
pub const CODE_DONE: u16 = 0;

/// The number of values in a step request.
pub const STEP_INPUTS: usize = 4;
/// The number of values in a step reply.
pub const STEP_OUTPUTS: usize = 3;

/// Writes values into a payload buffer.
pub fn encode<const N: usize>(values: [f64; N], bytes: &mut [u8]) {
    for (chunk, value) in bytes.chunks_exact_mut(8).zip(values) {
        chunk.copy_from_slice(&value.to_le_bytes());
    }
}

/// Reads values from a payload, or gives `None` when the payload is too short.
pub fn decode<const N: usize>(bytes: &[u8]) -> Option<[f64; N]> {
    let mut values = [0.0; N];
    if bytes.len() < N * 8 {
        return None;
    }
    for (value, chunk) in values.iter_mut().zip(bytes.chunks_exact(8)) {
        let mut word = [0u8; 8];
        word.copy_from_slice(chunk);
        *value = f64::from_le_bytes(word);
    }
    Some(values)
}
