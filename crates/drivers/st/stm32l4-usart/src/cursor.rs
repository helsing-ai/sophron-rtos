// @relation(SPH-DRV-STM32L4-031, SPH-DRV-STM32L4-036, SPH-DRV-STM32L4-040, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The arithmetic of the circular buffer that the DMA channel writes. DMA_CNDTRx counts down from
//! the buffer length N after each byte and reloads N after the last (RM0394, sections 11.4.5 and
//! 11.6.4), so the index of the next byte that the channel writes is (N - DMA_CNDTRx) modulo N.

/// The bits of one character: a start bit, 8 data bits and one stop bit.
pub const BITS_PER_CHARACTER: u64 = 10;
/// The number of microseconds in one second.
const MICROS_PER_SECOND: u64 = 1_000_000;

/// Gives the index of the next byte that the channel writes, from a value of DMA_CNDTRx, or `None`
/// for a value above `capacity` (SPH-DRV-STM32L4-040). A value of 0 is the instant of the reload,
/// which is the same index as `capacity`.
pub fn write_index(capacity: usize, remaining: u32) -> Option<usize> {
    let Ok(remaining) = usize::try_from(remaining) else {
        return None;
    };
    let Some(written) = capacity.checked_sub(remaining) else {
        return None;
    };
    written.checked_rem(capacity)
}

/// Gives the number of bytes from index `read` up to index `write`, in a circular buffer of
/// `capacity` bytes.
pub fn pending(read: usize, write: usize, capacity: usize) -> usize {
    let ahead = write.saturating_add(capacity).saturating_sub(read);
    ahead.checked_rem(capacity).unwrap_or(0)
}

/// Gives the index after `index`, in a circular buffer of `capacity` bytes.
pub fn next(index: usize, capacity: usize) -> usize {
    index.saturating_add(1).checked_rem(capacity).unwrap_or(0)
}

/// Tells whether `elapsed_us` is longer than the time of `capacity - 2` characters at `baud`
/// (SPH-DRV-STM32L4-036). The comparison multiplies both sides by `baud`, so it does not round. The
/// window of a buffer of at most 65 535 bytes does not saturate, so an elapsed time whose product
/// saturates is late.
pub fn is_late(elapsed_us: u64, baud: u32, capacity: usize) -> bool {
    let characters = u64::try_from(capacity.saturating_sub(2)).unwrap_or(u64::MAX);
    let window = characters
        .saturating_mul(BITS_PER_CHARACTER)
        .saturating_mul(MICROS_PER_SECOND);
    elapsed_us.saturating_mul(u64::from(baud)) > window
}

#[cfg(test)]
mod tests;
