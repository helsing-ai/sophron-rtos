// @relation(DEMO-U5-IOT-007, SPH-LIB-DEV-055, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! When the sensor task reads a part with a data-ready line (DEMO-U5-IOT-007): on an edge of the
//! line, and on the timer when the line gave no edge for two sample periods of the part. A part that
//! holds its data-ready level until a read gives no further edge after a missed read
//! (SPH-LIB-DEV-055); the read on the timer clears the level, so the line starts again.

/// The state of the reads of one part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pace {
    /// The sample period of the part, in microseconds.
    period_us: u64,
    /// The time of the last read, in microseconds.
    last_read_us: u64,
}

impl Pace {
    /// Gives the state of a part with sample period `period_us`, with its first read due two sample
    /// periods after `now_us`.
    pub const fn new(period_us: u64, now_us: u64) -> Pace {
        Pace {
            period_us,
            last_read_us: now_us,
        }
    }

    /// Tells whether the part is to be read now: on an edge of its line, or when two sample periods
    /// passed since the last read. A read resets the time.
    pub fn due(&mut self, edge: bool, now_us: u64) -> bool {
        let quiet = now_us.saturating_sub(self.last_read_us) >= self.period_us.saturating_mul(2);
        if edge || quiet {
            self.last_read_us = now_us;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests;
