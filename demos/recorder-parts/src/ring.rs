// @relation(DEMO-REC-003, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The buffer between the producers and the card (DEMO-REC-003).
//!
//! Storage write latency is unbounded in the worst case — a card can disappear
//! into its own garbage collection for hundreds of milliseconds — and the
//! producers are sensor acquisition at 1.6 kHz and an estimator on a deadline.
//! Neither can wait for a card, so nothing hands bytes to storage directly: they
//! go in here, and a drain task moves them out at whatever rate the card allows.
//!
//! Two properties make it safe to drop from:
//!
//! A push is all-or-nothing. A record that does not fit is refused whole, so the
//! file never contains half a record — a reader would resynchronise eventually,
//! but only by discarding everything up to the next record it could parse, and
//! the recording would lie about what happened in between.
//!
//! A push never waits. Refusing costs one record and is counted; waiting would
//! stall a producer, and a producer stalled behind a card is how a diagnostic aid
//! becomes a flight problem (REC-009).
//!

/// A byte ring with all-or-nothing writes.
///
/// Generic over its capacity so the buffer is a plain array the caller places
/// where it wants — there is no allocator, and on the target this lives in the
/// SRAM the network stack does not want.
pub struct Ring<const N: usize> {
    buf: [u8; N],
    /// Next byte to read.
    head: usize,
    /// Bytes currently held.
    len: usize,
    /// Most bytes ever held at once. The margin against a stalling card, which is
    /// otherwise invisible until the day it is not enough.
    high_water: usize,
    /// Records refused for want of room.
    dropped: u32,
    /// Bytes in the refused records, which is what says whether the shortfall was
    /// a burst of small records or one large one.
    dropped_bytes: u64,
}

impl<const N: usize> Default for Ring<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Ring<N> {
    /// Make an empty ring with zero counters.
    pub const fn new() -> Self {
        Self {
            buf: [0; N],
            head: 0,
            len: 0,
            high_water: 0,
            dropped: 0,
            dropped_bytes: 0,
        }
    }

    /// The number of bytes the ring can hold.
    pub const fn capacity(&self) -> usize {
        N
    }

    /// The number of bytes the ring holds.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Whether the ring holds no bytes.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The number of bytes that a push can add.
    pub const fn free(&self) -> usize {
        N - self.len
    }

    /// Peak occupancy since boot, as a fraction of capacity in percent. Reported
    /// in the session provenance and on the health stream: a peak near capacity
    /// means the next stall drops records.
    pub const fn high_water_percent(&self) -> u32 {
        if N == 0 {
            return 0;
        }
        (self.high_water * 100 / N) as u32
    }

    /// Records refused for want of room, and their total size.
    pub const fn dropped(&self) -> (u32, u64) {
        (self.dropped, self.dropped_bytes)
    }

    /// Append one record, given as the pieces it is made of.
    ///
    /// Taking pieces rather than one slice is what lets the hot path avoid
    /// staging: a message is a fixed prefix plus a payload the caller already
    /// holds, and neither has to be copied anywhere before landing here.
    ///
    /// Returns `false` if the whole record does not fit, having written nothing
    /// and counted the loss.
    pub fn push(&mut self, pieces: &[&[u8]]) -> bool {
        let total: usize = pieces.iter().map(|p| p.len()).sum();
        if total > self.free() {
            self.dropped = self.dropped.saturating_add(1);
            self.dropped_bytes = self.dropped_bytes.saturating_add(total as u64);
            return false;
        }
        for piece in pieces {
            let mut at = (self.head + self.len) % N;
            let mut rest: &[u8] = piece;
            while !rest.is_empty() {
                let run = rest.len().min(N - at);
                self.buf[at..at + run].copy_from_slice(&rest[..run]);
                self.len += run;
                rest = &rest[run..];
                at = 0;
            }
        }
        if self.len > self.high_water {
            self.high_water = self.len;
        }
        true
    }

    /// Copy out up to `out.len()` bytes, returning how many.
    ///
    /// Byte-oriented rather than record-oriented on purpose: what leaves here goes
    /// to a filesystem that wants whole sectors, and record boundaries are the
    /// reader's problem, not the card's.
    pub fn read(&mut self, out: &mut [u8]) -> usize {
        let n = self.len.min(out.len());
        let mut written = 0;
        while written < n {
            let at = (self.head + written) % N;
            let run = (n - written).min(N - at);
            out[written..written + run].copy_from_slice(&self.buf[at..at + run]);
            written += run;
        }
        self.head = (self.head + n) % N;
        self.len -= n;
        n
    }

    /// The largest contiguous run available to read, so a caller can hand the
    /// bytes straight to a device without copying them twice.
    pub fn contiguous(&self) -> &[u8] {
        let run = self.len.min(N - self.head);
        &self.buf[self.head..self.head + run]
    }

    /// Discard `n` bytes previously observed through [`Self::contiguous`].
    pub fn consume(&mut self, n: usize) {
        let n = n.min(self.len);
        self.head = (self.head + n) % N;
        self.len -= n;
    }
}

#[cfg(test)]
mod tests;
