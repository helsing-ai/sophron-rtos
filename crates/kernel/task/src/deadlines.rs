// @relation(SPH-PORT-055, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Several deadlines on the one timer of a task (SPH-PORT-055).
//!
//! A [`Deadlines`] set holds up to `N` deadlines, each an absolute time in microseconds. The timer
//! handle stays the only way to arm the timer (SPH-PORT-014): each change of the set arms the timer
//! for the earliest deadline through the handle, or disarms it. After the timer posts its bit, the
//! task asks the set which deadlines the current time reached.

use crate::sys::Sys;
use crate::timer::Timer;

/// A set of `N` deadlines for the timer of a task.
pub struct Deadlines<const N: usize> {
    times: [Option<u64>; N],
}

impl<const N: usize> Deadlines<N> {
    /// Creates a set with no deadline.
    pub const fn new() -> Deadlines<N> {
        Deadlines { times: [None; N] }
    }

    /// The earliest deadline that is set, or `None`.
    pub fn earliest(&self) -> Option<u64> {
        let mut earliest: Option<u64> = None;
        for time in self.times.iter().flatten() {
            let Some(best) = earliest else {
                earliest = Some(*time);
                continue;
            };
            if *time < best {
                earliest = Some(*time);
            }
        }
        earliest
    }

    /// Sets deadline `index` to `deadline_us`, and arms the timer for the earliest deadline. An
    /// index outside the set changes nothing.
    pub fn set<S: Sys>(&mut self, timer: &mut Timer<S>, index: usize, deadline_us: u64) {
        if let Some(slot) = self.times.get_mut(index) {
            *slot = Some(deadline_us);
        }
        self.apply(timer);
    }

    /// Clears deadline `index`, and arms the timer for the earliest deadline that is left, or
    /// disarms it.
    pub fn clear<S: Sys>(&mut self, timer: &mut Timer<S>, index: usize) {
        if let Some(slot) = self.times.get_mut(index) {
            *slot = None;
        }
        self.apply(timer);
    }

    /// Tells whether deadline `index` is set.
    pub fn is_set(&self, index: usize) -> bool {
        let Some(slot) = self.times.get(index) else {
            return false;
        };
        slot.is_some()
    }

    /// Gives, as bit `i` for deadline `i`, each deadline that `now_us` reached, clears them, and
    /// arms the timer for the next deadline or disarms it. A task calls it after the timer posts its
    /// bit.
    pub fn expired<S: Sys>(&mut self, timer: &mut Timer<S>, now_us: u64) -> u32 {
        let mut reached = 0u32;
        for (index, slot) in self.times.iter_mut().enumerate() {
            let Some(time) = *slot else {
                continue;
            };
            let due = time <= now_us;
            let Some(bit) = bit_of(index) else {
                continue;
            };
            if due {
                reached |= bit;
                *slot = None;
            }
        }
        self.apply(timer);
        reached
    }

    /// Arms the timer for the earliest deadline, or disarms it.
    fn apply<S: Sys>(&self, timer: &mut Timer<S>) {
        let Some(earliest) = self.earliest() else {
            timer.disarm();
            return;
        };
        timer.arm(earliest);
    }
}

/// Gives bit `index` of a word, or `None` for an index of 32 or more.
fn bit_of(index: usize) -> Option<u32> {
    let Ok(shift) = u32::try_from(index) else {
        return None;
    };
    1u32.checked_shl(shift)
}

impl<const N: usize> Default for Deadlines<N> {
    fn default() -> Deadlines<N> {
        Deadlines::new()
    }
}
