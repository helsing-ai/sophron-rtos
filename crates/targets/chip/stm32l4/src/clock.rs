// @relation(SPH-CHIP-L4-016, SPH-CHIP-L4-017, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The time arithmetic of TIM2: a 32-bit up-counter at 1 MHz (SPH-CHIP-L4-016), and the compare value of
//! the alarm on its channel 1 (SPH-CHIP-L4-017). TIM2 is the 32-bit timer of the chip (RM0394, section
//! 27.2).

/// The interrupt of TIM2, which the alarm uses: position 28 of the vector table (RM0394, table 51).
pub const ALARM_IRQ: u8 = 28;
/// The largest distance of an alarm, in microseconds: half the period of the 32-bit counter, so
/// that the compare value is never behind the counter when the alarm is set.
pub const MAX_ALARM_US: u64 = 1 << 31;

/// The 64-bit time in microseconds from the 32-bit up-counter at 1 MHz. The counter is read at
/// least once in each wrap period, 71 minutes, because the alarm of the kernel core is never further
/// away than [`MAX_ALARM_US`] (SPH-CHIP-L4-016).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    last_count: u32,
    us: u64,
}

impl Clock {
    /// A clock at time zero, for a counter that reads `count` now.
    pub const fn start(count: u32) -> Clock {
        Clock {
            last_count: count,
            us: 0,
        }
    }

    /// Takes a new reading of the counter and gives the time in microseconds. The time is
    /// monotonic: the elapsed count is the difference modulo 2^32.
    pub fn update(&mut self, count: u32) -> u64 {
        let elapsed = count.wrapping_sub(self.last_count);
        self.last_count = count;
        self.us = self.us.saturating_add(u64::from(elapsed));
        self.us
    }
}

/// Gives the compare value and the distance in microseconds of an alarm at `at_us`, when the time is
/// `now_us` and the counter reads `count`. The distance is at least 1 and at most [`MAX_ALARM_US`]
/// (SPH-CHIP-L4-017). An alarm that comes too early is set again by the shim core (SPH-SHIM-014).
pub fn alarm_compare(count: u32, now_us: u64, at_us: u64) -> (u32, u32) {
    let delta = at_us.saturating_sub(now_us).clamp(1, MAX_ALARM_US);
    let delta = u32::try_from(delta).unwrap_or(u32::MAX);
    (count.wrapping_add(delta), delta)
}

/// Tells whether the counter passed the compare value between the read `count` that gave it and the
/// read `after` that followed the write of the compare value. The alarm is then forced with
/// TIMx_EGR.CC1G, or it would wait a full wrap (SPH-CHIP-L4-017).
pub const fn passed(count: u32, after: u32, delta: u32) -> bool {
    after.wrapping_sub(count) >= delta
}

#[cfg(test)]
mod tests;
