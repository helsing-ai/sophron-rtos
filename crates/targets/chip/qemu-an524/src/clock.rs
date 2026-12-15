// @relation(SPH-CHIP-AN524-001, SPH-SHIM-013, SPH-SHIM-014, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The time arithmetic of the SSE-200 dual timer (SPH-CHIP-AN524-001).

/// The number of timer ticks in one microsecond: the system clock of mps3-an524 is 32 MHz.
pub const TICKS_PER_US: u64 = 32;
/// The interrupt of the SSE-200 dual timer, which the alarm uses.
pub const ALARM_IRQ: u8 = 5;

/// The 64-bit tick count from a 32-bit down-counter that wraps at zero. The counter is read at
/// least once in each wrap period, 134 s at 32 MHz, because the alarm of the kernel core is never
/// further away than the next budget or timer event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    last_count: u32,
    ticks: u64,
}

impl Clock {
    /// A clock at time zero, for a counter that starts at `u32::MAX`.
    pub const START: Clock = Clock {
        last_count: u32::MAX,
        ticks: 0,
    };

    /// Takes a new reading of the down-counter and gives the time in microseconds. The time is
    /// monotonic: the elapsed ticks are the difference modulo 2^32.
    pub fn update(&mut self, count: u32) -> u64 {
        let elapsed = self.last_count.wrapping_sub(count);
        self.last_count = count;
        self.ticks = self.ticks.saturating_add(u64::from(elapsed));
        self.ticks.checked_div(TICKS_PER_US).unwrap_or(0)
    }
}

/// Gives the load value of the one-shot alarm counter for an alarm at `at_us` when the time is
/// `now_us`: at least 1 tick, at most `u32::MAX` ticks. An alarm that comes too early is set again
/// by the shim core (SPH-SHIM-014).
pub fn alarm_ticks(now_us: u64, at_us: u64) -> u32 {
    let delta = at_us.saturating_sub(now_us).saturating_mul(TICKS_PER_US);
    u32::try_from(delta).unwrap_or(u32::MAX).max(1)
}
