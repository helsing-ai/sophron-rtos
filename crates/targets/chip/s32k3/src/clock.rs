// @relation(SPH-CHIP-S32K3-005, SPH-SHIM-013, SPH-SHIM-014, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The time arithmetic of STM_0 (SPH-CHIP-S32K3-005). STM_0 counts up at 1 MHz in 32 bits, and
//! [`Clock`] extends the count to 64 bits.

/// The interrupt of STM_0, whose compare channel 0 is the kernel alarm.
pub const ALARM_IRQ: u8 = 39;
/// The smallest distance of an alarm from the present time in microseconds. A shorter alarm can
/// pass before the write of the compare register arms it.
pub const MIN_ALARM_US: u64 = 2;
/// The largest distance of an alarm: the compare register holds 32 bits. The shim core sets an alarm
/// again when it comes early (SPH-SHIM-014).
pub const MAX_ALARM_US: u64 = 0xFFFF_0000;

/// The 64-bit time from a 32-bit up-counter at 1 MHz. The counter is read at least once in each wrap
/// period of 71 minutes, because the alarm of the kernel core is never further away than
/// [`MAX_ALARM_US`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    last_count: u32,
    time_us: u64,
}

impl Clock {
    /// A clock at time zero, for a counter that starts at zero.
    pub const START: Clock = Clock {
        last_count: 0,
        time_us: 0,
    };

    /// Takes a new reading of the counter and gives the time in microseconds. The time is monotonic:
    /// the elapsed count is the difference modulo 2^32.
    pub fn update(&mut self, count: u32) -> u64 {
        let elapsed = count.wrapping_sub(self.last_count);
        self.last_count = count;
        self.time_us = self.time_us.saturating_add(u64::from(elapsed));
        self.time_us
    }
}

/// Gives the value of the compare register for an alarm at `at_us` when the time is `now_us` and the
/// counter reads `count`: at least [`MIN_ALARM_US`] and at most [`MAX_ALARM_US`] after the present
/// time.
pub fn alarm_compare(now_us: u64, count: u32, at_us: u64) -> u32 {
    let delta = at_us
        .saturating_sub(now_us)
        .clamp(MIN_ALARM_US, MAX_ALARM_US);
    count.wrapping_add(u32::try_from(delta).unwrap_or(u32::MAX))
}
