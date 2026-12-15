// @relation(SPH-PORT-016, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The `embedded-hal` delay over the timer handle of a task (SPH-PORT-016).
//!
//! The timer handle is in the Safety task interface, which depends on no other crate. This adapter
//! borrows it, so a sensor driver that takes `DelayNs` runs unchanged in a task, and the borrow
//! still proves that the driver is the one user of the timer while it waits.

use embedded_hal::delay::DelayNs;
use hs_sophron_task::{Sys, Timer, microseconds_of};

/// A delay that waits with the timer handle that it borrows.
pub struct TimerDelay<'timer, S: Sys> {
    timer: &'timer mut Timer<S>,
}

impl<'timer, S: Sys> TimerDelay<'timer, S> {
    /// Borrows the timer handle for the delays of a driver.
    pub fn new(timer: &'timer mut Timer<S>) -> TimerDelay<'timer, S> {
        TimerDelay { timer }
    }
}

impl<S: Sys> DelayNs for TimerDelay<'_, S> {
    /// Rounds up to whole microseconds: the delay is never shorter than the request.
    fn delay_ns(&mut self, ns: u32) {
        self.timer.delay_us(microseconds_of(ns));
    }

    fn delay_us(&mut self, us: u32) {
        self.timer.delay_us(us);
    }

    fn delay_ms(&mut self, ms: u32) {
        self.timer.delay_us(ms.saturating_mul(1000));
    }
}
